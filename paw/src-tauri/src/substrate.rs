//! What Agent Substrate has on a Kubernetes cluster, for plugins with the
//! "cluster" permission (`paw.cluster.substrate`): its worker pools, workers,
//! templates, actors, snapshots and atespaces, and what changed. Read only.
//!
//! The background process reads it through `kubectl` and Substrate's
//! `kubectl-ate`, so with your own access to the cluster, while someone looks
//! and a while after. Substrate keeps no history: what changed is found by
//! comparing one look with the next.

use crate::cluster;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};
use tokio::sync::Notify;

/// Between two looks: at actors and workers, and at the rest, which changes less.
const EVERY: Duration = Duration::from_secs(3);
const REST_EVERY: Duration = Duration::from_secs(12);
/// Nobody asked for this long: it looks less often, and then not at all.
const SLOW_AFTER: Duration = Duration::from_secs(20);
const SLOW: Duration = Duration::from_secs(20);
const STOP_AFTER: Duration = Duration::from_secs(15 * 60);
const EVENTS: usize = 1000;
/// Two hours of samples at full speed.
const SAMPLES: usize = 2400;
const CALL: Duration = Duration::from_secs(40);

#[derive(Default)]
pub struct Substrate {
    watches: Mutex<HashMap<String, Arc<Watch>>>,
}

struct Watch {
    s: Mutex<Seen>,
    changed: Notify,
}

struct Seen {
    asked: Instant,
    going: bool,
    /// When it was first looked at (its events' numbers belong to it).
    since: u64,
    at: u64,
    error: String,
    /// What each part said instead of its list.
    errors: Map<String, Value>,
    view: Value,
    seq: u64,
    events: VecDeque<Value>,
    samples: VecDeque<Value>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The view, and the events after number `events` and samples after time `samples`.
pub async fn ask(app: &AppHandle, a: &Value) -> Result<Value, String> {
    let context = match a["context"].as_str().map(str::trim).filter(|c| !c.is_empty()) {
        Some(c) if cluster::contexts().await?.iter().any(|x| x == c) => c.to_string(),
        Some(c) => return Err(format!("kubectl has no context “{c}”.")),
        None => match cluster::connected(app) {
            c if !c.is_empty() => c,
            _ => cluster::kubectl(&["config", "current-context"], None, CALL).await.map_err(|_| "kubectl has no current context: pick a cluster.")?.trim().to_string(),
        },
    };
    let w = {
        let state = app.state::<Substrate>();
        let mut all = state.watches.lock().unwrap();
        all.entry(context.clone()).or_insert_with(|| Arc::new(Watch::new())).clone()
    };
    let start = {
        let mut s = w.s.lock().unwrap();
        s.asked = Instant::now();
        !std::mem::replace(&mut s.going, true)
    };
    if start {
        let (app, w, context) = (app.clone(), w.clone(), context.clone());
        tauri::async_runtime::spawn(async move { w.follow(&app, &context).await });
    }
    // The first look takes a moment.
    loop {
        let n = w.changed.notified();
        tokio::pin!(n);
        n.as_mut().enable();
        {
            let s = w.s.lock().unwrap();
            if s.at > 0 || !s.error.is_empty() {
                return Ok(s.answer(&context, a["events"].as_u64().unwrap_or(0), a["samples"].as_u64().unwrap_or(0)));
            }
        }
        n.await;
    }
}

impl Watch {
    fn new() -> Watch {
        let s = Seen { asked: Instant::now(), going: false, since: now(), at: 0, error: String::new(), errors: Map::new(), view: Value::Null, seq: 0, events: VecDeque::new(), samples: VecDeque::new() };
        Watch { s: Mutex::new(s), changed: Notify::new() }
    }

    async fn follow(&self, app: &AppHandle, context: &str) {
        let mut rest_at: Option<Instant> = None;
        loop {
            let rest = rest_at.is_none_or(|t| t.elapsed() >= REST_EVERY);
            let parts = look(context, rest).await;
            if rest {
                rest_at = Some(Instant::now());
            }
            let runs = cluster::runs(app, context);
            let pause = {
                let mut s = self.s.lock().unwrap();
                s.take(parts, &runs, now());
                let quiet = s.asked.elapsed();
                if quiet > STOP_AFTER {
                    s.going = false;
                    return;
                }
                if quiet > SLOW_AFTER { SLOW } else { EVERY }
            };
            self.changed.notify_waiters();
            // Someone looks again: not at the slow pace any more.
            let until = Instant::now() + pause;
            while Instant::now() < until {
                tokio::time::sleep(Duration::from_millis(500)).await;
                if pause == SLOW && self.s.lock().unwrap().asked.elapsed() < Duration::from_secs(2) {
                    break;
                }
            }
        }
    }
}

impl Seen {
    fn answer(&self, context: &str, events: u64, samples: u64) -> Value {
        json!({
            "context": context, "since": self.since, "at": self.at, "error": self.error, "errors": self.errors, "view": self.view,
            "events": self.events.iter().filter(|e| e["seq"].as_u64() > Some(events)).collect::<Vec<_>>(),
            "samples": self.samples.iter().filter(|p| p[0].as_u64() > Some(samples)).collect::<Vec<_>>(),
        })
    }

    /// One look's answers. A part that failed stays as it was seen last: it isn't gone.
    fn take(&mut self, parts: Vec<(&'static str, Result<Value, String>)>, runs: &[Value], now: u64) {
        let old = self.view.clone();
        let mut view = old.as_object().cloned().unwrap_or_default();
        let failed: Vec<String> = parts.iter().filter_map(|(_, r)| r.as_ref().err().cloned()).collect();
        // Nothing answered: one reason for all, and what was seen stays.
        if failed.len() == parts.len() {
            self.error = failed.into_iter().next().unwrap_or_default();
            return;
        }
        self.error.clear();
        for (part, r) in parts {
            match r {
                Ok(v) => {
                    self.errors.remove(part);
                    view.insert(part.into(), tidy(part, &v, runs));
                }
                Err(e) => {
                    self.errors.insert(part.into(), json!(e));
                }
            }
        }
        self.view = Value::Object(view);
        self.at = now;
        let mut events = changes(&old, &self.view, now);
        events.sort_by_key(|e| e["at"].as_u64());
        for mut e in events {
            self.seq += 1;
            e["seq"] = json!(self.seq);
            self.events.push_back(e);
        }
        while self.events.len() > EVENTS {
            self.events.pop_front();
        }
        if self.view["actors"].is_array() && self.view["workers"].is_array() {
            self.samples.push_back(sample(&self.view, now));
            if self.samples.len() > SAMPLES {
                self.samples.pop_front();
            }
        }
    }
}

// ---------- reading ----------

/// Substrate's `kubectl` plugin: on the PATH, or where `cluster/` keeps it.
fn ate_path() -> Option<String> {
    let own = std::env::var("PAW_CLUSTER_HOME").unwrap_or_else(|_| "~/.paw-cluster".into());
    ["kubectl-ate".to_string(), format!("{own}/tools/bin/kubectl-ate")].iter().find_map(|b| crate::registry::which(b))
}

async fn ate(context: &str, args: &[&str]) -> Result<Value, String> {
    let path = tauri::async_runtime::spawn_blocking(ate_path).await.ok().flatten();
    let path = path.ok_or("Paw needs Substrate's kubectl-ate to read it, and can't find it on your PATH.")?;
    let at = format!("--context={context}");
    let mut all = vec![at.as_str(), "get"];
    all.extend(args);
    all.extend(["-o", "json"]);
    let text = cluster::run(&path, &all, None, CALL).await.map_err(|e| ate_error(&e))?;
    serde_json::from_str(&text).map_err(|e| format!("Substrate's answer can't be read: {e}"))
}

/// What went wrong, without the notes before it and the help after it.
fn ate_error(e: &str) -> String {
    let line = e.lines().find_map(|l| l.trim().strip_prefix("Error: ")).or_else(|| e.lines().rfind(|l| !l.trim().is_empty())).unwrap_or("kubectl-ate failed").trim();
    if line.contains("namespaces \"ate-system\" not found") || line.contains("services \"api\" not found") || line.contains("serviceaccounts \"ate-client\" not found") {
        return "Agent Substrate isn't installed in this cluster.".into();
    }
    if ["connection refused", "no such host", "i/o timeout", "no route to host"].iter().any(|w| line.contains(w)) {
        return "The cluster can't be reached. Is it running?".into();
    }
    line.chars().take(400).collect()
}

async fn pools(context: &str) -> Result<Value, String> {
    let at = format!("--context={context}");
    let text = cluster::kubectl(&[&at, "get", "workerpools.ate.dev", "-A", "-o", "json"], None, CALL).await.map_err(|e| {
        if e.contains("doesn't have a resource type") { "Agent Substrate isn't installed in this cluster.".to_string() } else { e }
    })?;
    serde_json::from_str(&text).map_err(|e| format!("The worker pools can't be read: {e}"))
}

async fn look(context: &str, rest: bool) -> Vec<(&'static str, Result<Value, String>)> {
    let first = async { tokio::join!(ate(context, &["workers"]), ate(context, &["actors", "-A"])) };
    if !rest {
        let (w, a) = first.await;
        return vec![("workers", w), ("actors", a)];
    }
    let more = async { tokio::join!(pools(context), ate(context, &["actor-templates", "-A"]), ate(context, &["tags", "-A"]), ate(context, &["atespaces"])) };
    let ((w, a), (p, t, g, s)) = tokio::join!(first, more);
    vec![("workers", w), ("actors", a), ("pools", p), ("templates", t), ("tags", g), ("spaces", s)]
}

// ---------- in Paw's words ----------

/// Milliseconds since 1970 of a Kubernetes time (2026-12-25T15:51:31.795070930Z).
fn ms(v: &Value) -> Option<u64> {
    let t = v.as_str()?.strip_suffix('Z')?;
    let (date, time) = t.split_once('T')?;
    let d: Vec<i64> = date.split('-').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let (clock, part) = time.split_once('.').unwrap_or((time, "0"));
    let c: Vec<i64> = clock.split(':').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let ([y, m, day], [h, min, sec]) = (<[i64; 3]>::try_from(d).ok()?, <[i64; 3]>::try_from(c).ok()?);
    let millis: i64 = format!("{part:0<3}").get(..3)?.parse().ok()?;
    // Days since 1970, counting years from March.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = 365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + day - 1 - 719_468;
    u64::try_from((((days * 24 + h) * 60 + min) * 60 + sec) * 1000 + millis).ok()
}

/// A number that may be written as text (protobuf's 64-bit ones are).
fn num(v: &Value) -> u64 {
    v.as_u64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0)
}

/// `ACTOR_STATE_RUNNING` → `running`.
fn word(v: &Value, prefix: &str) -> String {
    let w = v.as_str().unwrap_or("").trim_start_matches(prefix).to_lowercase();
    if w == "unspecified" { String::new() } else { w }
}

fn tidy(part: &str, v: &Value, runs: &[Value]) -> Value {
    let key = match part {
        "templates" => "actorTemplates",
        "spaces" => "atespaces",
        "pools" => "items",
        p => p,
    };
    let empty = Vec::new();
    let mut out: Vec<Value> = v[key].as_array().unwrap_or(&empty).iter().map(|x| tidy_one(part, x, runs)).collect();
    out.sort_by_key(|x| id(x));
    Value::Array(out)
}

fn tidy_one(part: &str, x: &Value, runs: &[Value]) -> Value {
    let (meta, st) = (&x["metadata"], &x["status"]);
    let size = |v: &Value| json!({ "actors": num(&v["actors"]), "cpu": num(&v["cpuMillicores"]), "memory": num(&v["memoryBytes"]) });
    let mut out = match part {
        "pools" => json!({
            "space": meta["namespace"], "created": ms(&meta["creationTimestamp"]), "wanted": num(&x["spec"]["replicas"]), "ready": num(&st["readyReplicas"]),
            "classes": x["spec"]["sandboxClasses"].as_array().into_iter().flatten().filter_map(|c| c["name"].as_str()).collect::<Vec<_>>(),
            "image": x["spec"]["workerImage"],
            "problem": st["sandboxClasses"].as_array().into_iter().flatten().flat_map(|c| c["conditions"].as_array().into_iter().flatten()).find(|c| c["status"] == "False").map(|c| c["message"].clone()),
        }),
        "workers" => json!({
            "space": x["workerNamespace"], "pod": x["workerPod"], "pool": x["workerPool"], "node": x["nodeName"], "state": word(&st["state"], "WORKER_STATE_"),
            "used": size(&st["allocated"]), "room": size(&st["capacity"]), "ip": st["ips"][0],
            "classes": st["sandboxClasses"].as_array().into_iter().flatten().filter_map(|c| c["sandboxClass"].as_str()).collect::<Vec<_>>(),
        }),
        "templates" => {
            let g = &st["goldenSnapshotStatus"];
            let error = g["errorMessage"].as_str().unwrap_or("");
            // Without a snapshot of its own to start from, one is ready as it is.
            let plain = word(&x["snapshotConfig"]["goldenSnapshotConfig"]["mode"], "GOLDEN_SNAPSHOT_MODE_") == "disabled";
            json!({
                "state": if !error.is_empty() { "failed" } else if plain || g["goldenTag"]["name"].is_string() { "ready" } else { "preparing" },
                "error": error, "ready_at": ms(&g["snapshotTime"]), "tag": g["goldenTag"]["name"],
                "images": x["containers"].as_array().into_iter().flatten().filter_map(|c| c["image"].as_str()).collect::<Vec<_>>(),
                "cpu": num(&x["resources"]["limits"]["cpuMillicores"]), "memory": num(&x["resources"]["limits"]["memoryBytes"]),
                "keeps": word(&x["snapshotConfig"]["preferredFidelity"], "SNAPSHOT_FIDELITY_"),
            })
        }
        "actors" => {
            let w = &st["workerAssignment"];
            let crash = ["errorMessage", "message", "statusMessage", "reason"].iter().find_map(|k| st["crash"][k].as_str());
            json!({
                "state": word(&st["state"], "ACTOR_STATE_"), "template": x["actorTemplate"]["name"], "worker": w["worker"]["name"], "pod": w["workerPod"], "pool": w["workerPool"],
                // Counts up each time it's put to sleep.
                "generation": num(&st["lastAssignedGeneration"]),
                "snapshots": st["snapshots"].as_array().into_iter().flatten().filter(|s| s["owner"] == "SNAPSHOT_OWNER_ACTOR").count(),
                "tag": x["sourceTag"]["name"], "crash": crash, "for": meta["name"].as_str().and_then(|n| made_for(n, runs)),
            })
        }
        "tags" => json!({
            "scope": word(&x["scope"], "TAG_SCOPE_"), "actor": x["sourceActor"]["name"], "keeps": word(&st["snapshot"]["fidelity"], "SNAPSHOT_FIDELITY_"),
            "state": if word(&st["snapshot"]["durableSnapshot"]["state"], "SNAPSHOT_STORAGE_STATE_") == "completed" { "ready" } else { "saving" },
        }),
        _ => json!({}),
    };
    out["name"] = meta["name"].clone();
    out["uid"] = meta["uid"].clone();
    if part != "pools" {
        out["created"] = json!(ms(&meta["createTime"]));
        out["updated"] = json!(ms(&meta["updateTime"]));
    }
    if part != "pools" && part != "workers" {
        out["space"] = meta["atespace"].clone();
    }
    out
}

/// Which node of which run a sandbox works for. Paw's operator names one
/// `n-<node>-<the run's first 8 letters>-<random>`, the node in small letters.
fn made_for(actor: &str, runs: &[Value]) -> Option<Value> {
    let mut parts = actor.strip_prefix("n-")?.rsplitn(3, '-');
    let (_, run, node) = (parts.next()?, parts.next()?, parts.next()?);
    let r = runs.iter().find(|r| run.len() == 8 && r["id"].as_str().is_some_and(|i| i.starts_with(run)))?;
    let plain = |n: &str| n.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(30).collect::<String>().trim_matches('-').to_string();
    let known = r["nodes"].as_array().into_iter().flatten().filter_map(Value::as_str).find(|n| plain(n) == node);
    Some(json!({ "factory": r["factory"], "node": known.unwrap_or(node), "run": r["id"] }))
}

fn id(x: &Value) -> String {
    format!("{}/{}", x["space"].as_str().unwrap_or(""), x["name"].as_str().unwrap_or(""))
}

fn sample(view: &Value, now: u64) -> Value {
    let list = |k: &str| view[k].as_array().cloned().unwrap_or_default();
    let (actors, workers) = (list("actors"), list("workers"));
    let count = |s: &str| actors.iter().filter(|a| a["state"] == s).count();
    json!([now, count("running"), count("suspended"), actors.len(), workers.iter().filter(|w| num(&w["used"]["actors"]) > 0).count(), workers.len()])
}

// ---------- what changed ----------

/// What happened between two looks. The first look tells what the lists say of
/// before: when each thing was made.
fn changes(old: &Value, new: &Value, now: u64) -> Vec<Value> {
    let mut out = Vec::new();
    for part in ["pools", "workers", "templates", "actors", "tags", "spaces"] {
        let (was, is) = (old[part].as_array(), new[part].as_array());
        let Some(is) = is else { continue };
        // By uid: one deleted and made again with its name is another.
        let key = |x: &Value| x["uid"].as_str().map_or_else(|| id(x), str::to_string);
        let before: HashMap<String, &Value> = was.into_iter().flatten().map(|x| (key(x), x)).collect();
        for x in is {
            let mut tell = |what: &str, at: Option<u64>, more: Value| out.push(event(part, what, at.unwrap_or(now), x, more));
            match before.get(&key(x)) {
                None => {
                    tell("made", x["created"].as_u64(), json!({}));
                    // Where it got to since, when that's not how one begins.
                    match (part, x["state"].as_str().unwrap_or("")) {
                        ("actors", "" | "suspended") => {}
                        ("actors", s) => tell(s, x["updated"].as_u64(), json!({})),
                        ("templates", s @ ("ready" | "failed")) => tell(s, x["ready_at"].as_u64().or(x["updated"].as_u64()), json!({})),
                        _ => {}
                    }
                }
                Some(b) => {
                    let at = x["updated"].as_u64();
                    match part {
                        "pools" if b["wanted"] != x["wanted"] => tell("scaled", None, json!({ "from": b["wanted"], "to": x["wanted"] })),
                        "actors" => {
                            let slept = num(&x["generation"]) > num(&b["generation"]);
                            if b["state"] != x["state"] {
                                tell(x["state"].as_str().unwrap_or(""), at, json!({}));
                            } else if slept && x["state"] == "suspended" {
                                tell("ran", at, json!({}));
                            } else if x["state"] == "running" && (slept || b["worker"] != x["worker"]) {
                                tell("woke", at, json!({}));
                            }
                        }
                        "workers" | "templates" if b["state"] != x["state"] => tell(x["state"].as_str().unwrap_or(""), if part == "templates" { x["ready_at"].as_u64().or(at) } else { at }, json!({})),
                        _ => {}
                    }
                }
            }
        }
        let there: std::collections::HashSet<String> = is.iter().map(key).collect();
        for x in was.into_iter().flatten().filter(|x| !there.contains(&key(x))) {
            out.push(event(part, "gone", now, x, json!({})));
        }
    }
    out
}

fn event(part: &str, what: &str, at: u64, x: &Value, more: Value) -> Value {
    let mut e = json!({ "at": at, "kind": part.trim_end_matches('s'), "what": what, "space": x["space"], "name": x["name"], "uid": x["uid"] });
    for k in ["pod", "for", "crash", "error", "pool"] {
        if x[k].as_str().is_some_and(|s| !s.is_empty()) || x[k].is_object() {
            e[k] = x[k].clone();
        }
    }
    for (k, v) in more.as_object().into_iter().flatten() {
        e[k] = v.clone();
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(name: &str, state: &str, generation: u64, worker: &str) -> Value {
        json!({
            "actorTemplate": { "atespace": "paw", "name": "node-1" },
            "metadata": { "atespace": "paw", "name": name, "uid": format!("u-{name}"), "createTime": "2026-12-25T23:07:21.896534347Z", "updateTime": "2026-12-25T23:07:22.069056972Z" },
            "status": { "state": format!("ACTOR_STATE_{state}"), "lastAssignedGeneration": generation,
                "workerAssignment": if worker.is_empty() { Value::Null } else { json!({ "worker": { "name": worker }, "workerPod": format!("pod-{worker}"), "workerPool": "factories" }) } },
        })
    }
    fn worker(name: &str, actors: u64) -> Value {
        json!({ "metadata": { "name": name, "uid": name, "createTime": "2026-12-25T15:51:31Z", "updateTime": "2026-12-25T15:51:31Z" }, "workerNamespace": "paw-workers", "workerPod": format!("pod-{name}"), "workerPool": "factories",
            "status": { "state": "WORKER_STATE_ACTIVE", "allocated": { "actors": actors, "cpuMillicores": "1000", "memoryBytes": "536870912" }, "capacity": { "actors": 1000, "cpuMillicores": "12000", "memoryBytes": "8150642688" } } })
    }
    fn seen() -> Seen {
        Seen { asked: Instant::now(), going: true, since: 1, at: 0, error: String::new(), errors: Map::new(), view: Value::Null, seq: 0, events: VecDeque::new(), samples: VecDeque::new() }
    }
    fn whats(s: &Seen, after: u64) -> Vec<String> {
        s.answer("c", after, 0)["events"].as_array().unwrap().iter().map(|e| format!("{} {} {}", e["kind"].as_str().unwrap(), e["name"].as_str().unwrap(), e["what"].as_str().unwrap())).collect()
    }

    #[test]
    fn times_are_read() {
        assert_eq!(ms(&json!("1970-01-01T00:00:00Z")), Some(0));
        assert_eq!(ms(&json!("2026-12-25T23:07:21.896534347Z")), Some(1_798_240_041_896));
        assert_eq!(ms(&json!("2024-02-29T12:00:00.5Z")), Some(1_709_208_000_500));
        assert_eq!(ms(&json!("yesterday")), None);
        assert_eq!(ms(&Value::Null), None);
    }

    #[test]
    fn looks_are_compared() {
        let mut s = seen();
        let none: [Value; 0] = [];
        let put = |s: &mut Seen, actors: Vec<Value>, at: u64| s.take(vec![("workers", Ok(json!({ "workers": [worker("w1", 1), worker("w2", 0)] }))), ("actors", Ok(json!({ "actors": actors })))], &none, at);
        // The first look: what's there, with when it was made.
        put(&mut s, vec![actor("a", "RUNNING", 1, "w1")], 1000);
        assert_eq!(whats(&s, 0), ["worker w1 made", "worker w2 made", "actor a made", "actor a running"]);
        assert_eq!(s.events[2]["at"], 1_798_240_041_896u64);
        assert_eq!(s.view["workers"][0]["used"], json!({ "actors": 1, "cpu": 1000, "memory": 536_870_912u64 }));
        assert_eq!(s.samples[0], json!([1000, 1, 0, 1, 1, 2]));
        // Asleep; then awake and asleep again between two looks; then gone.
        let mut n = s.seq;
        put(&mut s, vec![actor("a", "SUSPENDED", 2, "")], 2000);
        assert_eq!(whats(&s, n), ["actor a suspended"]);
        n = s.seq;
        put(&mut s, vec![actor("a", "SUSPENDED", 3, "")], 3000);
        assert_eq!(whats(&s, n), ["actor a ran"]);
        n = s.seq;
        put(&mut s, vec![actor("a", "SUSPENDED", 3, "")], 4000);
        assert!(whats(&s, n).is_empty(), "nothing changed");
        put(&mut s, vec![actor("a", "RUNNING", 3, "w1")], 5000);
        n = s.seq;
        put(&mut s, vec![actor("a", "RUNNING", 4, "w2")], 6000);
        assert_eq!(whats(&s, n), ["actor a woke"]);
        n = s.seq;
        put(&mut s, vec![], 7000);
        assert_eq!(whats(&s, n), ["actor a gone"]);
        assert_eq!(s.events.back().unwrap()["at"], 7000);
        assert_eq!(s.answer("c", 0, 6000)["samples"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_part_that_fails_isnt_gone() {
        let mut s = seen();
        let runs = [json!({ "id": "0591fbd0-1abf-4b28", "factory": "shop", "nodes": ["plan", "Run_tests"] })];
        let a = "n-run-tests-0591fbd0-af4bff10";
        assert_eq!(made_for("n-gone-0591fbd0-af4bff10", &runs).unwrap()["node"], "gone");
        assert!(made_for("n-plan-0591fbd1-af4bff10", &runs).is_none() && made_for("p-0591fbd0", &runs).is_none() && made_for("mine", &runs).is_none());
        s.take(vec![("workers", Ok(json!({ "workers": [worker("w1", 1)] }))), ("actors", Ok(json!({ "actors": [actor(a, "RUNNING", 1, "w1")] })))], &runs, 1000);
        assert_eq!(s.view["actors"][0]["for"], json!({ "factory": "shop", "node": "Run_tests", "run": "0591fbd0-1abf-4b28" }));
        let n = s.seq;
        s.take(vec![("workers", Err("forbidden".into())), ("actors", Ok(json!({})))], &runs, 2000);
        assert_eq!((s.errors["workers"].as_str(), s.view["workers"].as_array().unwrap().len()), (Some("forbidden"), 1));
        assert_eq!(whats(&s, n), [format!("actor {a} gone")], "an empty list has no key at all");
        s.take(vec![("workers", Err("no route".into())), ("actors", Err("no route".into()))], &runs, 3000);
        assert_eq!((s.error.as_str(), s.at), ("no route", 2000), "the last look stays");
        s.take(vec![("workers", Ok(json!({ "workers": [worker("w1", 0)] }))), ("actors", Ok(json!({})))], &runs, 4000);
        assert!(s.error.is_empty() && s.errors.is_empty());
    }

    #[test]
    fn templates_and_pools() {
        let t = |g: Value| json!({ "actorTemplates": [{ "metadata": { "atespace": "paw", "name": "t", "uid": "t", "createTime": "2026-12-25T15:51:22Z", "updateTime": "2026-12-25T15:51:44Z" }, "containers": [{ "image": "x@sha256:1" }],
            "resources": { "limits": { "cpuMillicores": "1000", "memoryBytes": "536870912" } }, "status": { "goldenSnapshotStatus": g } }] });
        let p = |n: u64| json!({ "items": [{ "metadata": { "namespace": "paw-workers", "name": "factories", "uid": "p", "creationTimestamp": "2026-12-25T15:43:59Z" }, "spec": { "replicas": n, "sandboxClasses": [{ "name": "gvisor" }] }, "status": { "readyReplicas": 2 } }] });
        let none: [Value; 0] = [];
        let mut s = seen();
        s.take(vec![("templates", Ok(t(json!({})))), ("pools", Ok(p(2)))], &none, 1000);
        assert_eq!((s.view["templates"][0]["state"].as_str(), s.view["pools"][0]["ready"].as_u64()), (Some("preparing"), Some(2)));
        let n = s.seq;
        s.take(vec![("templates", Ok(t(json!({ "goldenTag": { "name": "g" }, "snapshotTime": "2026-12-25T15:51:44.186Z" })))), ("pools", Ok(p(3)))], &none, 2000);
        assert_eq!(whats(&s, n), ["pool factories scaled", "template t ready"]);
        assert_eq!((s.events[2]["from"].as_u64(), s.events[2]["to"].as_u64()), (Some(2), Some(3)));
        s.take(vec![("templates", Ok(t(json!({ "errorMessage": "no such image" }))))], &none, 3000);
        assert_eq!((s.view["templates"][0]["state"].as_str(), s.events.back().unwrap()["error"].as_str()), (Some("failed"), Some("no such image")));
        assert!(s.samples.is_empty(), "no sample without actors and workers");
    }

    #[test]
    fn its_errors_are_short() {
        assert_eq!(ate_error("\nWarning: no --token-file given; acting as…\nError: rpc error: denied\n\nUsage:\n  kubectl-ate get actor\n"), "rpc error: denied");
        assert_eq!(ate_error("Error: getting api service: Get \"http://127.0.0.1:1/api\": dial tcp 127.0.0.1:1: connect: connection refused"), "The cluster can't be reached. Is it running?");
        assert_eq!(ate_error("Error: creating token: namespaces \"ate-system\" not found"), "Agent Substrate isn't installed in this cluster.");
    }
}
