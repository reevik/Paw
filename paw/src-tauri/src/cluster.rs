//! Factories that run on Kubernetes (`cluster/`), in Paw's own factory view.
//!
//! The background process holds the connection: it reads the operator's
//! factories and runs, follows its events, and passes the view's commands on
//! (`route`). So the window treats them like the ones here, and a node that
//! needs you sends a notification with the window closed too.
//!
//! Everything goes through `kubectl` and the Kubernetes API's proxy to the
//! operator's service: your access to the cluster is what lets Paw in, and Paw
//! keeps no credentials of its own.
//!
//! What's from the cluster is told apart by its ids: a factory's id starts with
//! `cluster:`, and its nodes' agents are numbered from `AGENTS` on.

use crate::factories::harness::{Named, BASIC};
use crate::factories::{self, Factory, RunsOn};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tokio::io::AsyncWriteExt;
use tokio::sync::Notify;

pub const PREFIX: &str = "cluster:";
/// The operator's service, through the Kubernetes API.
const OPERATOR: &str = "/api/v1/namespaces/paw-system/services/paw-operator:http/proxy";
/// Where the cluster's own programs reach it (its webhooks).
const INSIDE: &str = "http://paw-operator.paw-system.svc";
/// Agents in the cluster: far above the ones here. Each time the operator's
/// numbering starts over, a new block of `BLOCK` ids, so an old one's events
/// aren't taken for a new one's.
const AGENTS: u32 = 2_000_000_000;
const BLOCK: u32 = 1_000_000;
const BLOCKS: u32 = 2000;

const CALL: Duration = Duration::from_secs(40);
/// One look at the events waits this long (seconds) for a new one.
const WAIT: u64 = 15;
/// The list is read again after events, but not more often than this.
const LIST_EVERY: Duration = Duration::from_secs(3);

#[derive(Default)]
struct State {
    /// The kubectl context (empty: not connected).
    context: String,
    /// Changes with each connect and disconnect: a loop of an older one ends.
    turn: u64,
    /// connecting, connected, error
    state: &'static str,
    error: String,
    block: u32,
    factories: Vec<Value>,
    triggers: serde_json::Map<String, Value>,
    /// Its harnesses: `{ id, spec, status }`. Null: an operator from before them.
    harnesses: Value,
    /// Its runs as last heard of, by id.
    runs: HashMap<String, Value>,
    /// What you've been told of (`needs`' keys), so nothing is told twice.
    told: HashSet<String>,
}

#[derive(Default)]
pub struct Cluster {
    s: Mutex<State>,
    changed: Notify,
}

impl State {
    fn base(&self) -> u32 {
        AGENTS + (self.block % BLOCKS) * BLOCK
    }

    fn status(&self) -> Value {
        if self.context.is_empty() {
            return Value::Null;
        }
        json!({ "context": self.context, "state": self.state, "error": self.error })
    }

    /// The operator's list, as the view takes it. True: something is different.
    fn take_list(&mut self, v: &Value) -> bool {
        let base = self.base();
        let was = (std::mem::take(&mut self.factories), std::mem::take(&mut self.triggers), self.runs.len());
        let harnesses = std::mem::replace(&mut self.harnesses, v["harnesses"].clone());
        self.factories = v["factories"].as_array().into_iter().flatten().filter_map(factory_out).collect();
        for (id, t) in v.pointer("/triggers/factories").and_then(Value::as_object).into_iter().flatten() {
            let mut t = t.clone();
            // The address it has for itself is the pod's own.
            if t["webhook"].is_string() {
                t["webhook"] = json!(format!("{INSIDE}/factories/{id}"));
            }
            self.triggers.insert(format!("{PREFIX}{id}"), t);
        }
        let old = std::mem::take(&mut self.runs);
        let mut fresh = false;
        for r in v["runs"].as_array().into_iter().flatten() {
            let mut r = r.clone();
            run_out(&mut r, base);
            let Some(id) = r["id"].as_str().map(str::to_string) else { continue };
            fresh |= old.get(&id).is_none_or(|o| o["state"] != r["state"]);
            self.runs.insert(id, r);
        }
        fresh || harnesses != self.harnesses || was.0 != self.factories || was.1 != self.triggers || was.2 != self.runs.len()
    }
}

impl State {
    fn harness(&self, id: &str) -> Option<&Value> {
        self.harnesses.as_array()?.iter().find(|h| h["id"] == id)
    }

    /// Where a factory of here is in the cluster, and whether it's the same
    /// there, with its harnesses: `{ id, same }`. Null: it isn't there.
    fn deployed(&self, f: &Value, mine: &[Value]) -> Value {
        let def = serde_json::from_value::<Factory>(f["factory"].clone()).ok();
        if !def.as_ref().map_or(f["substrate"] == true, |d| d.runs_on == RunsOn::Substrate) {
            return Value::Null;
        }
        let Ok(name) = resource_name(f["id"].as_str().unwrap_or("")) else { return Value::Null };
        let id = format!("{PREFIX}{name}");
        let Some(there) = self.factories.iter().find(|x| x["id"] == id.as_str()) else { return Value::Null };
        // One whose file has a mistake is still that one.
        let Some(def) = def else { return json!({ "id": id, "same": false, "problem": there["problem"] }) };
        let harnesses = names(&def).iter().all(|n| match mine.iter().find(|h| h["id"] == n.as_str()) {
            Some(h) => self.harness(n).is_some_and(|t| same_harness(&t["spec"], &h["harness"])),
            None => true, // only there
        });
        json!({ "id": id, "same": harnesses && same_def(&there["factory"], &f["factory"]), "problem": there["problem"] })
    }
}

/// A factory of the operator's list, with the view's id and the layout kept here.
fn factory_out(f: &Value) -> Option<Value> {
    let id = f["id"].as_str()?;
    let mut f = f.clone();
    let full = format!("{PREFIX}{id}");
    f["layout"] = layouts().remove(&full).unwrap_or(Value::Null);
    f["id"] = json!(full);
    // Its file is in the operator's pod: nothing here can open it.
    f["path"] = json!("");
    f["cluster"] = json!(true);
    Some(f)
}

fn run_out(r: &mut Value, base: u32) {
    if let Some(f) = r["factory"].as_str().filter(|f| !f.starts_with(PREFIX)) {
        r["factory"] = json!(format!("{PREFIX}{f}"));
    }
    r["cluster"] = json!(true);
    for n in r["nodes"].as_array_mut().into_iter().flatten() {
        if let Some(a) = n["agent"].as_u64().and_then(|a| agent_out(a, base)) {
            n["agent"] = json!(a);
        }
    }
}

fn agent_out(id: u64, base: u32) -> Option<u32> {
    (id < BLOCK as u64).then(|| base + id as u32)
}

/// The operator's number of an agent; None for one from before it restarted.
fn agent_in(id: u32, base: u32) -> Option<u32> {
    id.checked_sub(base).filter(|n| *n < BLOCK)
}

/// What a run needs from you now: (its key, the node, what to say).
fn needs(run: &Value) -> Vec<(String, String, String)> {
    let mut out = vec![];
    for n in run["nodes"].as_array().into_iter().flatten() {
        let (what, text) = if n["question"].is_object() {
            (format!("question {}", n["question"]["request"]), n["question"]["question"].as_str().unwrap_or("A question for you").to_string())
        } else if n["approval"].is_object() {
            let a = &n["approval"];
            let label = a["label"].as_str().filter(|l| !l.is_empty()).or(a["tool"].as_str()).unwrap_or("a tool call");
            (format!("approval {}", a["request"]), format!("Waiting for your approval: {label}"))
        } else if n["gate"] == true {
            (format!("gate {}", n["ended_at"]), "Done: its answer waits for your approval.".to_string())
        } else {
            continue;
        };
        let id = n["id"].as_str().unwrap_or("").to_string();
        out.push((format!("{}/{id}/{}/{what}", run["id"], n["agent"]), id, text));
    }
    out
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { s.chars().take(n - 1).chain(['…']).collect() }
}

// ---------- kept on this Mac ----------

fn file(name: &str) -> Option<std::path::PathBuf> {
    crate::paths::home().map(|h| h.join(name))
}

fn saved_context() -> String {
    let text = file("cluster.json").and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    serde_json::from_str::<Value>(&text).ok().and_then(|v| v["context"].as_str().map(str::to_string)).unwrap_or_default()
}

fn save_context(context: &str) -> Result<(), String> {
    let p = file("cluster.json").ok_or("Paw can't find its folder (~/.paw).")?;
    if context.is_empty() {
        return match std::fs::remove_file(&p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    std::fs::write(p, json!({ "context": context }).to_string()).map_err(|e| e.to_string())
}

/// Where you moved these factories' boxes and lines, by factory.
fn layouts() -> serde_json::Map<String, Value> {
    let text = file("cluster-layouts.json").and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

fn set_layout(id: &str, layout: Value) -> Result<(), String> {
    let mut all = layouts();
    if layout.is_null() {
        all.remove(id);
    } else if layout.is_object() && layout.to_string().len() <= 256 * 1024 {
        all.insert(id.to_string(), layout);
    } else {
        return Err("That isn't a layout Paw can keep.".into());
    }
    let p = file("cluster-layouts.json").ok_or("Paw can't find its folder (~/.paw).")?;
    std::fs::write(p, Value::Object(all).to_string()).map_err(|e| e.to_string())
}

// ---------- kubectl ----------

pub async fn kubectl(args: &[&str], input: Option<String>, limit: Duration) -> Result<String, String> {
    let path = tauri::async_runtime::spawn_blocking(|| crate::registry::which("kubectl")).await.ok().flatten();
    let path = path.ok_or("Paw needs kubectl to reach a cluster, and can't find it.")?;
    run(&path, args, input, limit).await.map_err(|e| plain_error(&e))
}

/// A program's output; its error is what it wrote about it.
pub async fn run(path: &str, args: &[&str], input: Option<String>, limit: Duration) -> Result<String, String> {
    let (ok, out, err) = output(path, args, input, limit).await?;
    if ok { Ok(out) } else { Err(err) }
}

/// kubectl's answer whole: did it work, what it wrote, and what it wrote about problems.
pub async fn kubectl_out(args: &[&str], input: Option<String>, limit: Duration) -> Result<(bool, String, String), String> {
    let path = tauri::async_runtime::spawn_blocking(|| crate::registry::which("kubectl")).await.ok().flatten();
    output(&path.ok_or("Paw needs kubectl to reach a cluster, and can't find it.")?, args, input, limit).await
}

async fn output(path: &str, args: &[&str], input: Option<String>, limit: Duration) -> Result<(bool, String, String), String> {
    let mut c = tokio::process::Command::new(path);
    // Sign-in helpers (cloud providers') are found by the shell's PATH.
    c.args(args).env("PATH", crate::registry::login_path()).kill_on_drop(true);
    c.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| format!("{path}: {e}"))?;
    if let (Some(mut stdin), Some(text)) = (child.stdin.take(), input) {
        let _ = stdin.write_all(text.as_bytes()).await;
    }
    let out = tokio::time::timeout(limit, child.wait_with_output()).await.map_err(|_| "The cluster didn't answer in time.")?.map_err(|e| e.to_string())?;
    Ok((out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned()))
}

/// kubectl's message without its wrapping, or what it means for Paw.
fn plain_error(e: &str) -> String {
    let e = e.trim();
    if e.contains("NotFound") && e.contains("paw-operator") || e.contains("namespaces \"paw-system\" not found") {
        return "Paw's operator isn't installed in this cluster.".into();
    }
    if e.contains("no endpoints available") {
        return "Paw's operator isn't running in this cluster right now.".into();
    }
    let last = e.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("kubectl failed");
    let text = last.strip_prefix("Error from server").map(|r| r.split_once("): ").map_or(r, |(_, m)| m)).unwrap_or(last);
    clip(text.trim_start_matches("error: ").trim_start_matches(": "), 400)
}

fn at(context: &str) -> String {
    format!("--context={context}")
}

async fn ask(context: &str, command: &str, args: &Value) -> Result<Value, String> {
    let text = kubectl(&[&at(context), "create", "--raw", &format!("{OPERATOR}/call/{command}"), "-f", "-"], Some(args.to_string()), CALL).await?;
    if text.trim().is_empty() { Ok(Value::Null) } else { serde_json::from_str(&text).map_err(|e| format!("The operator's answer can't be read: {e}")) }
}

async fn events(context: &str, after: u64, wait: u64) -> Result<Value, String> {
    let text = kubectl(&[&at(context), "get", "--raw", &format!("{OPERATOR}/events?after={after}&wait={wait}")], None, CALL).await?;
    serde_json::from_str(&text).map_err(|e| format!("The operator's events can't be read: {e}"))
}

pub async fn contexts() -> Result<Vec<String>, String> {
    Ok(kubectl(&["config", "get-contexts", "-o", "name"], None, CALL).await?.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
}

/// The context a plugin asks for: one kubectl has. None named: the connected
/// one, else kubectl's current.
pub async fn pick_context(app: &AppHandle, name: &str) -> Result<String, String> {
    match name.trim() {
        "" => match connected(app) {
            c if !c.is_empty() => Ok(c),
            _ => Ok(kubectl(&["config", "current-context"], None, CALL).await.map_err(|_| "kubectl has no current context: pick a cluster.")?.trim().to_string()),
        },
        c if contexts().await?.iter().any(|x| x == c) => Ok(c.to_string()),
        c => Err(format!("kubectl has no context “{c}”.")),
    }
}

// ---------- following it ----------

/// In the background process: connect again to the cluster it had.
pub fn start(app: &AppHandle) {
    app.manage(Cluster::default());
    app.manage(crate::substrate::Substrate::default());
    let context = saved_context();
    if !context.is_empty() {
        follow(app, &context);
    }
}

fn publish(app: &AppHandle, event: &str, payload: Value) {
    if let Some(d) = app.try_state::<crate::daemon::DaemonState>() {
        d.server.publish(event, payload);
    }
}

fn follow(app: &AppHandle, context: &str) {
    let turn = {
        let c = app.state::<Cluster>();
        let mut s = c.s.lock().unwrap();
        let (turn, block) = (s.turn + 1, s.block + 1);
        *s = State { context: context.to_string(), turn, block, state: "connecting", ..State::default() };
        turn
    };
    app.state::<Cluster>().changed.notify_waiters();
    let (app, context) = (app.clone(), context.to_string());
    tauri::async_runtime::spawn(async move {
        // Stops waiting for the operator as soon as you disconnect.
        let gone = async {
            loop {
                let c = app.state::<Cluster>();
                let n = c.changed.notified();
                tokio::pin!(n);
                n.as_mut().enable();
                if c.s.lock().unwrap().turn != turn {
                    return;
                }
                n.await;
            }
        };
        tokio::select! { _ = gone => {}, _ = keep_following(&app, &context, turn) => {} }
    });
}

async fn keep_following(app: &AppHandle, context: &str, turn: u64) {
    let mut at = At::default();
    let mut pause = 2;
    loop {
        let end = follow_once(app, context, turn, &mut at).await;
        if at.heard {
            pause = 2;
            at.heard = false;
        }
        let new = {
            let c = app.state::<Cluster>();
            let mut s = c.s.lock().unwrap();
            if s.turn != turn {
                return;
            }
            let new = s.state != "error" || s.error != end;
            s.state = "error";
            s.error = end;
            new
        };
        if new {
            publish(app, "factory:cluster", json!({}));
        }
        tokio::time::sleep(Duration::from_secs(pause)).await;
        pause = (pause * 2).min(30);
    }
}

/// How far it has read, over lost connections.
#[derive(Default)]
struct At {
    /// The operator's process: another one numbers its events and agents anew.
    instance: String,
    after: u64,
    heard: bool,
}

/// Follow the events until the connection fails: why.
async fn follow_once(app: &AppHandle, context: &str, turn: u64, at: &mut At) -> String {
    let mut listed: Option<Instant> = None;
    let mut wait = 0;
    loop {
        let v = match events(context, at.after, wait).await {
            Ok(v) => v,
            Err(e) => return e,
        };
        at.heard = true;
        let instance = v["instance"].as_str().unwrap_or("").to_string();
        let c = app.state::<Cluster>();
        // What it kept from before we came isn't news.
        let mut quiet = false;
        if instance != at.instance {
            let again = !at.instance.is_empty();
            *at = At { instance, after: 0, heard: true };
            quiet = true;
            if again {
                c.s.lock().unwrap().block += 1;
                listed = None;
                wait = 0;
                continue;
            }
        }
        let news = v["events"].as_array().cloned().unwrap_or_default();
        // A run may be of a factory that's new too: the list first.
        if listed.is_none_or(|t| t.elapsed() >= LIST_EVERY) {
            let list = match ask(context, "factory_list", &json!({})).await {
                Ok(l) => l,
                Err(e) => return e,
            };
            let mut s = c.s.lock().unwrap();
            if s.turn != turn {
                return String::new();
            }
            let changed = s.take_list(&list) | (s.state != "connected");
            s.state = "connected";
            s.error.clear();
            drop(s);
            listed = Some(Instant::now());
            if changed {
                publish(app, "factory:cluster", json!({}));
            }
        }
        for e in news {
            pass_on(app, turn, e, quiet);
        }
        at.after = v["last"].as_u64().unwrap_or(at.after);
        wait = WAIT;
    }
}

/// One event of the operator's, for the windows here.
fn pass_on(app: &AppHandle, turn: u64, mut e: Value, quiet: bool) {
    let name = e["event"].as_str().unwrap_or("").to_string();
    let mut p = e["payload"].take();
    let c = app.state::<Cluster>();
    match name.as_str() {
        "factory:run" => {
            let (news, run) = {
                let mut s = c.s.lock().unwrap();
                let base = s.base();
                run_out(&mut p["run"], base);
                let run = p["run"].clone();
                let Some(id) = run["id"].as_str().filter(|_| s.turn == turn).map(str::to_string) else { return };
                s.runs.insert(id, run.clone());
                (needs(&run).into_iter().filter(|n| s.told.insert(n.0.clone())).collect::<Vec<_>>(), run)
            };
            if !quiet {
                for (_, node, text) in news {
                    let title = run.pointer("/def/nodes").and_then(Value::as_array).into_iter().flatten().find(|n| n["id"] == node.as_str()).and_then(|n| n["title"].as_str()).filter(|t| !t.trim().is_empty());
                    let who = format!("{} · {}", run.pointer("/def/name").and_then(Value::as_str).unwrap_or(""), title.unwrap_or(&node));
                    crate::notify::send(&clip(&who, 80), &clip(&text, 200), json!({ "factory": run["factory"], "run": run["id"], "node": node }));
                }
            }
            publish(app, "factory:run", p);
        }
        // What a node's agent says and does: for a tab with its session.
        "agent:output" | "paw:delta" | "paw:approval" => {
            let base = {
                let s = c.s.lock().unwrap();
                if s.turn != turn {
                    return;
                }
                s.base()
            };
            if let Some(id) = p["id"].as_u64().and_then(|i| agent_out(i, base)) {
                p["id"] = json!(id);
                publish(app, &name, p);
            }
        }
        _ => {}
    }
}

// ---------- commands ----------

/// The factories and harnesses here and the cluster's, in one list. One of
/// here that's there too says so (`deployed`): it's shown once.
pub fn add_to_list(app: &AppHandle, v: &mut Value) {
    let c = app.state::<Cluster>();
    let s = c.s.lock().unwrap();
    v["cluster"] = s.status();
    let mine: Vec<Value> = v["harnesses"].as_array().cloned().unwrap_or_default();
    if let Some(l) = v["harnesses"].as_array_mut() {
        for h in l.iter_mut() {
            h["deployed"] = s.harness(h["id"].as_str().unwrap_or("")).map_or(Value::Null, |t| json!({ "same": same_harness(&t["spec"], &h["harness"]), "status": t["status"] }));
        }
        let only_there = s.harnesses.as_array().into_iter().flatten().filter(|t| !mine.iter().any(|h| h["id"] == t["id"]));
        l.extend(only_there.map(|t| json!({ "id": t["id"], "path": "", "harness": t["spec"], "error": null, "cluster": true, "deployed": { "same": true, "status": t["status"] } })));
    }
    if let Some(l) = v["factories"].as_array_mut() {
        for f in l.iter_mut() {
            f["deployed"] = s.deployed(f, &mine);
        }
        l.extend(s.factories.iter().cloned());
    }
    if let Some(l) = v["runs"].as_array_mut() {
        l.extend(s.runs.values().map(|r| {
            // Lists come without the nodes' logs.
            let mut r = r.clone();
            for n in r["nodes"].as_array_mut().into_iter().flatten() {
                n["log"] = json!([]);
            }
            r
        }));
    }
    if let Some(m) = v.pointer_mut("/triggers/factories").and_then(Value::as_object_mut) {
        m.extend(s.triggers.iter().map(|(k, t)| (k.clone(), t.clone())));
    }
}

/// The kubectl context of the connected cluster (empty: none).
pub fn connected(app: &AppHandle) -> String {
    app.try_state::<Cluster>().map(|c| c.s.lock().unwrap().context.clone()).unwrap_or_default()
}

/// The runs there, for telling whose sandbox is whose: `{ id, factory, nodes }`.
pub fn runs(app: &AppHandle, context: &str) -> Vec<Value> {
    let Some(c) = app.try_state::<Cluster>() else { return Vec::new() };
    let s = c.s.lock().unwrap();
    if s.context != context {
        return Vec::new();
    }
    let nodes = |r: &Value| r["nodes"].as_array().into_iter().flatten().map(|n| n["id"].clone()).collect::<Vec<_>>();
    s.runs.values().map(|r| json!({ "id": r["id"], "factory": r["factory"].as_str().unwrap_or("").trim_start_matches(PREFIX), "nodes": nodes(r) })).collect()
}

/// A tab with a node's session: its agent, while it's at work there.
pub fn agent_info(app: &AppHandle, id: u32) -> Option<Value> {
    let c = app.try_state::<Cluster>()?;
    let s = c.s.lock().unwrap();
    agent_in(id, s.base())?;
    let node = s.runs.values().flat_map(|r| r["nodes"].as_array().into_iter().flatten()).find(|n| n["agent"] == id)?;
    let info = json!({ "id": id, "name": "Paw Agent", "command": "", "cwd": "", "pid": 0, "status": "running", "exit_code": null, "started_at": node["started_at"], "ended_at": null });
    matches!(node["state"].as_str(), Some("running" | "needs")).then(|| json!({ "info": info, "paw": true, "working": true }))
}

/// A command that's about the cluster: its answer. None: it's about what runs here.
pub async fn route(app: &AppHandle, cmd: &str, a: &Value) -> Option<Result<Value, String>> {
    if let Some(r) = crate::kube::route(app, cmd, a).await {
        return Some(r);
    }
    match cmd {
        "cluster_contexts" => return Some(contexts().await.map(|l| json!(l))),
        "cluster_connect" => return Some(connect(app, a["context"].as_str().unwrap_or("").trim()).await),
        "cluster_substrate" => return Some(crate::substrate::ask(app, a).await),
        "cluster_deploy" => return Some(deploy(app, a).await),
        "cluster_harness" => return Some(harness(app, a).await),
        "cluster_disconnect" => {
            {
                let c = app.state::<Cluster>();
                let mut s = c.s.lock().unwrap();
                *s = State { turn: s.turn + 1, block: s.block, ..State::default() };
                c.changed.notify_waiters();
            }
            let done = save_context("");
            publish(app, "factory:cluster", json!({}));
            return Some(done.map(|_| Value::Null));
        }
        _ => {}
    }
    let c = app.try_state::<Cluster>()?;
    let (context, base) = {
        let s = c.s.lock().unwrap();
        let mine = a["factory"].as_str().is_some_and(|f| f.starts_with(PREFIX))
            || a["run"].as_str().is_some_and(|r| s.runs.contains_key(r))
            || (cmd.starts_with("paw_agent_") && a["id"].as_u64().is_some_and(|i| i >= AGENTS as u64));
        if !mine {
            return None;
        }
        (s.context.clone(), s.base())
    };
    Some(remote(app, &context, base, cmd, a.clone()).await)
}

async fn connect(app: &AppHandle, context: &str) -> Result<Value, String> {
    if !contexts().await?.iter().any(|c| c == context) {
        return Err(format!("kubectl has no context “{context}”."));
    }
    // Is the operator there? Only then it's kept.
    ask(context, "factory_list", &json!({})).await?;
    save_context(context)?;
    follow(app, context);
    Ok(Value::Null)
}

async fn remote(app: &AppHandle, context: &str, base: u32, cmd: &str, mut a: Value) -> Result<Value, String> {
    if let Some(f) = a["factory"].as_str().map(str::to_string) {
        if cmd == "factory_set_layout" {
            set_layout(&f, a["layout"].clone())?;
            let c = app.state::<Cluster>();
            let mut s = c.s.lock().unwrap();
            if let Some(x) = s.factories.iter_mut().find(|x| x["id"] == f.as_str()) {
                x["layout"] = a["layout"].clone();
            }
            return Ok(Value::Null);
        }
        a["factory"] = json!(f.trim_start_matches(PREFIX));
    }
    if context.is_empty() {
        return Err("Paw isn't connected to a cluster.".into());
    }
    match cmd {
        "factory_get" | "factory_stop" | "factory_retry" | "factory_skip" | "factory_answer" | "factory_decide" | "factory_conversation" | "factory_pause" => {}
        // It works in a sandbox of its own: there's no folder here to give it.
        "factory_run" => a = json!({ "factory": a["factory"], "payload": a["payload"] }),
        "paw_agent_approve" => {
            let id = a["id"].as_u64().and_then(|i| agent_in(i as u32, base)).ok_or("That agent isn't there any more.")?;
            a["id"] = json!(id);
        }
        _ => return Err("That isn't possible for a factory in the cluster.".into()),
    }
    let mut v = ask(context, cmd, &a).await?;
    // A new run is known from now on, before its first event comes.
    let started = match v.as_str().filter(|_| cmd == "factory_run") {
        Some(id) => ask(context, "factory_get", &json!({ "run": id })).await.ok().filter(Value::is_object),
        None => None,
    };
    let c = app.state::<Cluster>();
    let mut s = c.s.lock().unwrap();
    match cmd {
        "factory_get" if v.is_object() => run_out(&mut v, base),
        "factory_run" => {
            if let (Some(id), Some(mut r)) = (v.as_str(), started) {
                run_out(&mut r, base);
                s.runs.entry(id.to_string()).or_insert(r);
            }
        }
        "factory_pause" => {
            let id = format!("{PREFIX}{}", a["factory"].as_str().unwrap_or(""));
            if let Some(t) = s.triggers.get_mut(&id) {
                t["paused"] = a["paused"].clone();
            }
        }
        _ => {}
    }
    Ok(v)
}

// ---------- deploying a factory from here ----------

/// The namespace of the Factory resources the operator reads.
const NAMESPACE: &str = "paw";
/// The operator reads the resources every few seconds.
const PICKED_UP: Duration = Duration::from_secs(20);

/// A factory's name as a Kubernetes resource: lower case, `-` for `_`.
fn resource_name(id: &str) -> Result<String, String> {
    let name = id.to_lowercase().replace('_', "-");
    let name = name.trim_matches('-');
    if name.is_empty() || name.len() > 63 {
        return Err(format!("“{id}” can't be a name in Kubernetes: rename the factory's file."));
    }
    Ok(name.to_string())
}

/// A factory file's text as a resource's `spec.factory`. Its folder is on this
/// Mac, so it stays here. `model`: the one nodes that name none use here, so
/// they use the same there.
fn for_cluster(text: &str, model: Option<&str>) -> Result<(Value, Factory), String> {
    let def = factories::parse(text)?;
    let mut v: Value = serde_yaml::from_str(text).map_err(|e| e.to_string())?;
    let m = v.as_object_mut().ok_or("The factory's file can't be read.")?;
    m.shift_remove("folder");
    // Everything there does.
    m.shift_remove("runs_on");
    if def.model.trim().is_empty() && def.nodes.iter().any(|n| !n.is_wait() && n.model.trim().is_empty()) {
        if let Some(model) = model.filter(|m| m.contains('/')) {
            m.insert("model".into(), json!(model));
        }
    }
    let def: Factory = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
    factories::check_for_cluster(&def)?;
    Ok((v, def))
}

/// Two definitions the same, but for what the cluster has its own of: the
/// folder, and the project and default model when only one says them.
fn same_def(there: &Value, here: &Value) -> bool {
    let read = |v: &Value| serde_json::from_value::<Factory>(v.clone()).ok();
    let (Some(mut a), Some(mut b)) = (read(there), read(here)) else { return false };
    for f in [&mut a, &mut b] {
        f.folder.clear();
        f.runs_on = RunsOn::Substrate;
    }
    if b.project.is_none() {
        a.project = None;
    }
    if b.model.trim().is_empty() {
        (a.model, b.model) = Default::default();
    }
    a == b
}

fn same_harness(a: &Value, b: &Value) -> bool {
    let read = |v: &Value| serde_json::from_value::<Named>(v.clone()).ok();
    read(a).is_some_and(|a| Some(a) == read(b))
}

/// The harnesses with a file of their own that its nodes use.
fn names(def: &Factory) -> Vec<String> {
    let mut out: Vec<String> = def.nodes.iter().filter(|n| n.works()).filter_map(|n| def.harness_for(n).uses).filter(|n| n != BASIC).collect();
    out.sort();
    out.dedup();
    out
}

/// The model providers its nodes use.
fn providers(def: &Factory) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for n in def.nodes.iter().filter(|n| !n.is_wait()) {
        let model = [&n.model, &def.model].into_iter().map(|m| m.trim()).find(|m| !m.is_empty()).unwrap_or("");
        if model.is_empty() {
            continue;
        }
        let p = crate::paw_agent::split_provider("", model).0.to_string();
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// What the operator is set up with; nothing when we may not read it.
async fn operator_config(context: &str) -> Option<Value> {
    let text = kubectl(&[&at(context), "-n", "paw-system", "get", "configmap", "paw-config", "-o", "jsonpath={.data.config\\.json}"], None, CALL).await.ok()?;
    serde_json::from_str(&text).ok()
}

/// A Secret (`<namespace>/<name>/<key>`) that isn't there: its namespace and
/// name. One we may not look at counts as there.
async fn missing_secret(context: &str, secret: &str) -> Option<String> {
    let mut parts = secret.split('/');
    let (ns, name) = (parts.next().filter(|s| !s.is_empty())?, parts.next()?);
    // As a table: Kubernetes sends the name and age then, not what's in it.
    let there = kubectl(&[&at(context), "-n", ns, "get", "secret", name, "--no-headers", "--ignore-not-found"], None, CALL).await;
    there.is_ok_and(|t| t.trim().is_empty()).then(|| format!("{ns}/{name}"))
}

/// The secrets its nodes' harnesses name.
fn secrets(def: &Factory) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for s in def.nodes.iter().filter(|n| n.works()).flat_map(|n| def.harness_for(n).secrets.unwrap_or_default()) {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

/// The first secret the operator doesn't know: it wouldn't take the factory.
fn unknown_secret(config: &Value, def: &Factory) -> Option<String> {
    secrets(def).into_iter().find(|s| !config["secrets"][s].is_object())
}

/// Those whose Secret isn't in the cluster yet: `{name, secret}`.
async fn missing_secrets(context: &str, config: &Value, def: &Factory) -> Vec<Value> {
    let mut out = vec![];
    for name in secrets(def) {
        let mut seen: Vec<&str> = vec![];
        for r in config["secrets"][&name]["requests"].as_array().into_iter().flatten() {
            let secret = r["secret"].as_str().unwrap_or("");
            let whole = secret.rsplit_once('/').map_or(secret, |(s, _)| s);
            if seen.contains(&whole) {
                continue;
            }
            seen.push(whole);
            if let Some(s) = missing_secret(context, secret).await {
                out.push(json!({ "name": name, "secret": s }));
            }
        }
    }
    out
}

/// Which of the models' providers the cluster can't use, and why: `unset` (the
/// operator doesn't know the provider) or `key` (its Secret isn't there).
async fn missing_models(context: &str, config: &Value, def: &Factory) -> Vec<Value> {
    let mut out = vec![];
    for p in providers(def) {
        let m = &config["models"][&p];
        if !m.is_object() {
            out.push(json!({ "provider": p, "why": "unset" }));
            continue;
        }
        if let Some(s) = missing_secret(context, m["secret"].as_str().unwrap_or("")).await {
            out.push(json!({ "provider": p, "why": "key", "secret": s }));
        }
    }
    out
}

/// Put a factory of this Mac into the cluster, or a new version of it. With
/// `check`: only say what that would do. What the resource says besides the
/// factory (its project, hosts, sandboxes) stays as it is.
async fn deploy(app: &AppHandle, a: &Value) -> Result<Value, String> {
    let c = app.state::<Cluster>();
    let (context, turn) = {
        let s = c.s.lock().unwrap();
        (s.context.clone(), s.turn)
    };
    if context.is_empty() {
        return Err("Paw isn't connected to a cluster.".into());
    }
    let id = a["factory"].as_str().unwrap_or("");
    let dir = factories::runner::factories_dir().ok_or("Paw can't find its folder (~/.paw).")?;
    let found = factories::load_all(&dir).into_iter().find(|f| f.id == id).ok_or_else(|| format!("There's no factory “{id}”."))?;
    let text = std::fs::read_to_string(&found.path).map_err(|e| e.to_string())?;
    let (value, def) = for_cluster(&text, a["model"].as_str())?;
    if found.factory.as_ref().is_some_and(|f| f.runs_on == RunsOn::Local) {
        return Err(format!("“{}” runs on this computer. Make a Substrate copy of it, and deploy that.", def.name));
    }
    let name = resource_name(id)?;
    let config = operator_config(&context).await;
    if config.as_ref().is_some_and(|c| c["basic_image"].is_null()) {
        return Err(OLD_OPERATOR.into());
    }
    if let Some(s) = config.as_ref().and_then(|c| unknown_secret(c, &def)) {
        return Err(format!("Its harness names the secret “{s}”, which this cluster isn't set up for (ConfigMap paw-config in paw-system, secrets)."));
    }
    let there = kubectl(&[&at(&context), "-n", NAMESPACE, "get", "factories.paw.dev", &name, "--ignore-not-found", "-o", "json"], None, CALL).await?;
    let mut there: Value = if there.trim().is_empty() { Value::Null } else { serde_json::from_str(&there).map_err(|e| e.to_string())? };
    // Its generation counts what the resource says, not its status (which changes with every run).
    let mut harnesses = vec![];
    for n in names(&def) {
        harnesses.push(HarnessThere::look(&context, &n).await?);
    }
    let version = json!([version_of(&there), harnesses.iter().map(|h| version_of(&h.there)).collect::<Vec<_>>()]);
    if a["check"] == true {
        let was = match &there["spec"]["factory"] {
            Value::String(t) => serde_yaml::from_str(t).unwrap_or(Value::Null),
            v => v.clone(),
        };
        return Ok(json!({
            "name": name,
            "context": context,
            "version": version,
            "exists": there.is_object(),
            "same": same_def(&was, &value),
            "project": def.project.as_ref().map(|p| json!(p.git)).or_else(|| there.pointer("/spec/project/git").cloned()),
            "starts": def.trigger.is_some() || factories::repeat_of(&def).is_some(),
            "own": def.nodes.iter().any(|n| n.skills.as_ref().is_some_and(|s| !s.is_empty()) || n.mcp.as_ref().is_some_and(|m| !m.is_empty())),
            "sandbox": def.sandbox.is_some() || def.nodes.iter().any(|n| n.sandbox.is_some()),
            "models": match &config { Some(c) => missing_models(&context, c, &def).await, None => vec![] },
            "secrets": secrets(&def),
            "harnesses": harnesses.iter().map(|h| json!({ "name": h.name, "state": h.state(), "used_by": c.s.lock().unwrap().users(&h.name, &name) })).collect::<Vec<_>>(),
            "missing_secrets": match &config { Some(c) => missing_secrets(&context, c, &def).await, None => vec![] },
        }));
    }
    // You agreed to replace what was there then (or to a new one).
    if a["version"] != version {
        return Err("It has changed in the cluster meanwhile. Deploy it again to see what's there now.".into());
    }
    for h in &harnesses {
        h.put(&context).await?;
    }
    let verb = if there.is_object() { "replace" } else { "create" };
    if there.is_object() {
        there["spec"]["factory"] = value.clone();
    } else {
        there = json!({ "apiVersion": "paw.dev/v1alpha1", "kind": "Factory", "metadata": { "name": name, "namespace": NAMESPACE }, "spec": { "factory": value } });
    }
    kubectl(&[&at(&context), "-n", NAMESPACE, verb, "-f", "-"], Some(there.to_string()), CALL).await?;
    // The diagram looks as it does here, unless you moved its boxes there.
    let full = format!("{PREFIX}{name}");
    if let Some(l) = found.layout.filter(|_| !layouts().contains_key(&full)) {
        let _ = set_layout(&full, l);
    }
    // Until the operator has it, so it's in the list when we say it's done.
    let picked = picked_up(app, &context, turn, |list| list["factories"].as_array().into_iter().flatten().any(|f| f["id"] == name.as_str() && f["problem"].is_null() && same_def(&f["factory"], &value))).await;
    if !picked {
        let status = kubectl(&[&at(&context), "-n", NAMESPACE, "get", "factories.paw.dev", &name, "-o", "jsonpath={.status.message}"], None, CALL).await.unwrap_or_default();
        if !status.trim().is_empty() {
            return Err(format!("The cluster can't use it: {}", status.trim()));
        }
    }
    Ok(json!({ "id": full, "context": context, "picked": picked }))
}

/// Wait until the operator has what was just deployed, and show its list then.
async fn picked_up(app: &AppHandle, context: &str, turn: u64, there: impl Fn(&Value) -> bool) -> bool {
    let since = Instant::now();
    while since.elapsed() < PICKED_UP {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let Ok(list) = ask(context, "factory_list", &json!({})).await else { continue };
        if there(&list) {
            let c = app.state::<Cluster>();
            {
                let mut s = c.s.lock().unwrap();
                if s.turn == turn {
                    s.take_list(&list);
                }
            }
            publish(app, "factory:cluster", json!({}));
            return true;
        }
    }
    false
}

const OLD_OPERATOR: &str = "Paw's operator in this cluster is older than this Paw. Update it with cluster/deploy.sh.";

/// Changes with what a resource says, not with its status.
fn version_of(r: &Value) -> Value {
    if r.is_object() { json!(format!("{}/{}", r["metadata"]["uid"].as_str().unwrap_or(""), r["metadata"]["generation"])) } else { Value::Null }
}

/// A harness on its way: its file here and its resource there.
struct HarnessThere {
    name: String,
    /// None: it has no file here, only the cluster has it.
    here: Option<Value>,
    there: Value,
}

impl HarnessThere {
    async fn look(context: &str, name: &str) -> Result<Self, String> {
        let dir = factories::harness::dir().ok_or("Paw can't find its folder (~/.paw).")?;
        let here = match factories::harness::load_all(&dir).into_iter().find(|h| h.id == name) {
            Some(h) => Some(json!(h.harness.ok_or(format!("The harness “{name}” has a mistake: {}", h.error.unwrap_or_default()))?)),
            None => None,
        };
        let there = kubectl(&[&at(context), "-n", NAMESPACE, "get", "harnesses.paw.dev", name, "--ignore-not-found", "-o", "json"], None, CALL).await.map_err(|e| if e.contains("resource type") { OLD_OPERATOR.to_string() } else { e })?;
        let there: Value = if there.trim().is_empty() { Value::Null } else { serde_json::from_str(&there).map_err(|e| e.to_string())? };
        if here.is_none() && there.is_null() {
            return Err(format!("There's no harness “{name}”, neither here nor in the cluster."));
        }
        Ok(HarnessThere { name: name.into(), here, there })
    }

    /// `new`, `changed`, `same`, or `there`: only the cluster has it.
    fn state(&self) -> &'static str {
        match &self.here {
            None => "there",
            Some(_) if self.there.is_null() => "new",
            Some(h) if same_harness(&self.there["spec"], h) => "same",
            Some(_) => "changed",
        }
    }

    async fn put(&self, context: &str) -> Result<(), String> {
        let Some(here) = self.here.as_ref().filter(|_| ["new", "changed"].contains(&self.state())) else { return Ok(()) };
        let (verb, mut r) = if self.there.is_object() { ("replace", self.there.clone()) } else { ("create", json!({ "apiVersion": "paw.dev/v1alpha1", "kind": "Harness", "metadata": { "name": self.name, "namespace": NAMESPACE } })) };
        r["spec"] = here.clone();
        kubectl(&[&at(context), "-n", NAMESPACE, verb, "-f", "-"], Some(r.to_string()), CALL).await.map(|_| ())
    }
}

impl State {
    /// The other factories there that use a harness, by name.
    fn users(&self, harness: &str, but: &str) -> Vec<String> {
        let but = format!("{PREFIX}{but}");
        self.factories
            .iter()
            .filter(|f| f["id"] != but.as_str())
            .filter_map(|f| serde_json::from_value::<Factory>(f["factory"].clone()).ok())
            .filter(|d| names(d).iter().any(|n| n == harness))
            .map(|d| d.name)
            .collect()
    }
}

/// A harness on its own: `deploy` puts it into the cluster (with `check`, only
/// says what that would do), `build` has its image looked up or built again.
async fn harness(app: &AppHandle, a: &Value) -> Result<Value, String> {
    let c = app.state::<Cluster>();
    let (context, turn) = {
        let s = c.s.lock().unwrap();
        (s.context.clone(), s.turn)
    };
    if context.is_empty() {
        return Err("Paw isn't connected to a cluster.".into());
    }
    let name = a["harness"].as_str().unwrap_or("");
    if a["action"] == "build" {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        kubectl(&[&at(&context), "-n", NAMESPACE, "annotate", "--overwrite", "harnesses.paw.dev", name, &format!("paw.dev/build-again={now}")], None, CALL).await?;
        // Its state in the next list is that of the new try, or its end.
        picked_up(app, &context, turn, |_| true).await;
        return Ok(Value::Null);
    }
    let h = HarnessThere::look(&context, name).await?;
    if a["check"] == true {
        return Ok(json!({ "state": h.state(), "context": context, "version": version_of(&h.there), "used_by": c.s.lock().unwrap().users(name, "") }));
    }
    if a["version"] != version_of(&h.there) {
        return Err("It has changed in the cluster meanwhile. Deploy it again to see what's there now.".into());
    }
    h.put(&context).await?;
    if let Some(here) = &h.here {
        picked_up(app, &context, turn, |list| list["harnesses"].as_array().into_iter().flatten().any(|x| x["id"] == name && same_harness(&x["spec"], here))).await;
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(state: &str, node: Value) -> Value {
        json!({ "id": "r1", "factory": "greeter", "state": state, "nodes": [node], "def": { "name": "Greeter", "nodes": [] } })
    }

    #[test]
    fn what_is_from_the_cluster_has_its_own_ids() {
        let mut s = State { block: 1, ..State::default() };
        let list = json!({
            "factories": [{ "id": "greeter", "path": "/data/home/factories/greeter.yaml", "factory": null, "error": null, "modified": 1 }],
            "runs": [run("running", json!({ "id": "plan", "agent": 3, "log": [] }))],
            "triggers": { "factories": { "greeter": { "kinds": ["webhook"], "webhook": "http://127.0.0.1:4747/factories/greeter" } } },
        });
        assert!(s.take_list(&list));
        assert_eq!(s.factories[0]["id"], "cluster:greeter");
        assert_eq!(s.factories[0]["path"], "");
        assert_eq!(s.runs["r1"]["factory"], "cluster:greeter");
        let agent = s.runs["r1"]["nodes"][0]["agent"].as_u64().unwrap() as u32;
        assert!(agent >= AGENTS);
        assert_eq!(agent_in(agent, s.base()), Some(3));
        assert_eq!(s.triggers["cluster:greeter"]["webhook"], "http://paw-operator.paw-system.svc/factories/greeter");
        // The same again is no news; a run that ended is.
        assert!(!s.take_list(&list));
        let mut later = list.clone();
        later["runs"][0]["state"] = json!("done");
        assert!(s.take_list(&later));
        // The operator restarted: an agent from before isn't a new one's.
        s.block += 1;
        assert_eq!(agent_in(agent, s.base()), None);
        // Never twice (an event's run may have been through already).
        let mut r = s.runs["r1"].clone();
        let was = r.clone();
        run_out(&mut r, s.base());
        assert_eq!(r, was);
    }

    #[test]
    fn what_a_node_needs_has_one_key_each() {
        let q = |request: u32| run("running", json!({ "id": "plan", "agent": 2_001_000_003u32, "question": { "request": request, "question": "Which name?" }, "gate": false }));
        let one = needs(&q(1));
        assert_eq!((one[0].1.as_str(), one[0].2.as_str()), ("plan", "Which name?"));
        assert_eq!(one, needs(&q(1)));
        assert_ne!(one[0].0, needs(&q(2))[0].0);
        assert!(needs(&run("running", json!({ "id": "plan", "question": null, "approval": null, "gate": false }))).is_empty());
        let gate = |t: u64| needs(&run("running", json!({ "id": "plan", "agent": null, "gate": true, "ended_at": t })));
        assert_ne!(gate(1)[0].0, gate(2)[0].0);
        let call = run("running", json!({ "id": "plan", "agent": 5, "approval": { "request": 7, "label": "$ make" } }));
        assert_eq!(needs(&call)[0].2, "Waiting for your approval: $ make");
    }

    #[test]
    fn a_factory_from_here_as_the_clusters() {
        let text = "name: Ship it\nfolder: ~/code/app\nnodes:\n- id: a\n  prompt: Look.\n- id: b\n  needs: [a]\n  model: anthropic/claude-x\n  prompt: Do.\n";
        let (v, def) = for_cluster(text, Some("ollama/gemma4")).unwrap();
        assert!(v.get("folder").is_none());
        assert_eq!((v["model"].as_str(), v["nodes"][1]["model"].as_str()), (Some("ollama/gemma4"), Some("anthropic/claude-x")));
        // Only what the file says, not every setting it could have.
        assert_eq!(v["nodes"][0], json!({ "id": "a", "prompt": "Look." }));
        assert_eq!(providers(&def), ["ollama", "anthropic"]);
        // The operator's own reading of it is the same; another prompt isn't.
        let mut back = json!(def);
        back["folder"] = json!("/work/ship-it");
        assert!(same_def(&back, &v));
        back["nodes"][0]["prompt"] = json!("Look twice.");
        assert!(!same_def(&back, &v));
        assert!(!same_def(&Value::Null, &v));
        // A model of its own stays.
        assert_eq!(for_cluster(&text.replace("name: Ship it", "name: Ship it\nmodel: ollama/x"), Some("a/b")).unwrap().0["model"], "ollama/x");
        // What a cluster can't do is said before anything is sent.
        // The secrets its harness names, once each; a wait node has none.
        let (_, def) = for_cluster("name: H\nharness: { secrets: [github] }\nnodes:\n- { id: a, prompt: x }\n- { id: b, prompt: x, harness: { secrets: [github, jira] } }\n- { id: c, prompt: x, harness: { secrets: [] } }\n", None).unwrap();
        assert_eq!(secrets(&def), ["github", "jira"]);
        assert_eq!(unknown_secret(&json!({ "secrets": { "github": {} } }), &def).as_deref(), Some("jira"));
        assert_eq!(unknown_secret(&json!({ "secrets": { "github": {}, "jira": {} } }), &def), None);
        assert_eq!(unknown_secret(&json!({}), &def).as_deref(), Some("github"), "an operator from before harnesses");
        // One that waits for a command does that in a sandbox, with the factory's harness.
        let (v, def) = for_cluster("name: W\nruns_on: substrate\nharness: { use: gh-tools, secrets: [github] }\nnodes:\n- id: w\n  wait: gh pr checks\n- { id: t, wait: { approval: ok }, needs: [w] }\n", None).unwrap();
        assert_eq!((v.get("runs_on"), names(&def), secrets(&def)), (None, vec!["gh-tools".to_string()], vec!["github".to_string()]));
        assert!(for_cluster(&format!("{text}trigger: {{ file: ~/in }}\n"), None).unwrap_err().contains("watches"));
        // Every reason at once.
        assert_eq!(for_cluster("name: W\ntrigger: { file: ~/in }\nnodes:\n- id: a\n  wait: test -f x\n- id: b\n  wait: { file: ~/x }\n- id: c\n  wait: test -f y\n", None).unwrap_err(),
            "“b” waits for a file. On a cluster a node can wait for a command, your approval, a time or a webhook. Its trigger watches a file. On a cluster a factory starts on a schedule, a webhook or a topic.");
        assert_eq!(resource_name("My_Factory-").unwrap(), "my-factory");
        assert!(resource_name("__").is_err());
    }

    #[test]
    fn a_factory_of_here_knows_where_it_is_there() {
        let def = json!({ "name": "Ship", "runs_on": "substrate", "harness": "gh-tools", "nodes": [{ "id": "a", "prompt": "x" }] });
        let mine = [json!({ "id": "gh-tools", "harness": { "packages": ["github-cli"] } })];
        let mut s = State::default();
        let here = json!({ "id": "My_Ship", "factory": def });
        assert_eq!(s.deployed(&here, &mine), Value::Null);
        // The operator's has a folder, the project of its resource and the model of the one who deployed it.
        let mut there = def.clone();
        there["folder"] = json!("/work/my-ship");
        there["project"] = json!({ "git": "https://github.com/a/b.git" });
        there["model"] = json!("ollama/x");
        s.take_list(&json!({ "factories": [{ "id": "my-ship", "factory": there }], "harnesses": [{ "id": "gh-tools", "spec": { "packages": ["github-cli"] }, "status": {} }] }));
        assert_eq!(s.deployed(&here, &mine), json!({ "id": "cluster:my-ship", "same": true, "problem": null }));
        assert_eq!((s.users("gh-tools", "other"), s.users("gh-tools", "my-ship")), (vec!["Ship".to_string()], vec![]));
        // A change of its harness is one of its own.
        assert_eq!(s.deployed(&here, &[json!({ "id": "gh-tools", "harness": { "packages": ["github-cli", "jq"] } })])["same"], false);
        let mut local = here.clone();
        local["factory"]["runs_on"] = json!("local");
        assert_eq!(s.deployed(&local, &mine), Value::Null);
    }

    #[test]
    fn kubectls_errors_read_like_paws() {
        assert_eq!(plain_error("Error from server (BadRequest): No such run."), "No such run.");
        assert_eq!(plain_error("Error from server (NotFound): services \"paw-operator:http\" not found"), "Paw's operator isn't installed in this cluster.");
        assert_eq!(plain_error("Error from server (ServiceUnavailable): no endpoints available for service \"paw-operator:http\""), "Paw's operator isn't running in this cluster right now.");
        assert_eq!(plain_error("E1225 noise\nerror: context \"x\" does not exist\n"), "context \"x\" does not exist");
        assert_eq!(plain_error("The connection to the server 127.0.0.1:1 was refused - did you specify the right host or port?"), "The connection to the server 127.0.0.1:1 was refused - did you specify the right host or port?");
    }
}
