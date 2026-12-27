//! Runs Paw factories on Kubernetes. The graph (order, branches, loops,
//! waits, approvals, triggers) is Paw's own code (`factories/`, linked from
//! `paw/src-tauri/src`); each node's agent works in a Substrate sandbox of its
//! own (`paw_agent.rs`), and the factories come from `Factory` resources
//! (`kube.rs`).

#![allow(dead_code, unused_imports, deprecated)]

mod config;
mod events;
mod factories;
mod git_box;
mod images;
mod kube;
mod paths;
mod paw_agent;
mod project;
mod substrate;

/// What the modules above use of the app, on a server.
mod agents {
    use std::path::PathBuf;

    #[derive(Default)]
    pub struct AgentManager;

    pub fn expand_home(p: &str) -> PathBuf {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
        match p.strip_prefix("~/") {
            Some(rest) => PathBuf::from(home).join(rest),
            None if p.is_empty() || p == "~" => PathBuf::from(home),
            None => PathBuf::from(p),
        }
    }
}
mod registry {
    #[derive(Default)]
    pub struct Registry;
    impl Registry {
        pub fn forget(&self) {}
    }
    pub fn login_path() -> &'static str {
        "/usr/local/bin:/usr/bin:/bin"
    }
}
mod notify {
    pub fn send(title: &str, body: &str, _target: serde_json::Value) {
        println!("{title}: {body}");
    }
}
/// Paw's windows follow numbered events; whoever watches a factory here does too.
mod daemon {
    use serde_json::{json, Value};
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use tokio::sync::Notify;

    const KEPT: usize = 4000;

    #[derive(Default)]
    pub struct Server {
        log: Mutex<(u64, VecDeque<(u64, Value)>)>,
        pub more: Notify,
    }
    impl Server {
        pub fn publish(&self, event: &str, payload: Value) {
            {
                let mut l = self.log.lock().unwrap();
                l.0 += 1;
                let n = l.0;
                // A run's event holds all of it: only the newest is of use.
                if event == "factory:run" {
                    let id = payload["run"]["id"].clone();
                    l.1.retain(|(_, e)| e["event"] != "factory:run" || e["payload"]["run"]["id"] != id);
                }
                l.1.push_back((n, json!({ "n": n, "event": event, "payload": payload })));
                if l.1.len() > KEPT {
                    l.1.pop_front();
                }
            }
            self.more.notify_waiters();
        }
        pub fn after(&self, n: u64) -> (u64, Vec<Value>) {
            let l = self.log.lock().unwrap();
            (l.0, l.1.iter().filter(|(i, _)| *i > n).map(|(_, v)| v.clone()).collect())
        }
    }
    #[derive(Default)]
    pub struct DaemonState {
        pub server: Server,
        /// This process: another one numbers events and agents from 1 again.
        pub instance: u64,
    }
    /// An address and a key come from the operator's configuration.
    pub fn fill_provider(_app: &tauri::AppHandle, _provider: &str, _model: &str, _base_url: &mut String, _key_source: &mut String) {}
}

use axum::body::Bytes;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use factories::{runner::Runner, triggers::Triggers};
use paw_agent::PawAgents;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Listener, Manager};
use tokio::io::AsyncWriteExt;

fn main() {
    tauri::async_runtime::block_on(async {
        if let Err(e) = serve().await {
            eprintln!("paw-operator: {e}");
            std::process::exit(1);
        }
    });
}

async fn serve() -> Result<(), String> {
    config::load()?;
    let home = paths::home().ok_or("PAW_CONFIG_DIR isn't set.")?;
    std::fs::create_dir_all(&home).map_err(|e| format!("{}: {e}", home.display()))?;
    let c = config::get();
    let settings = json!({ "general": { "max_agents": c.max_agents }, "models": { "default": c.default_model }, "sandbox": { "enabled": false } });
    std::fs::write(home.join("settings.json"), settings.to_string()).map_err(|e| e.to_string())?;

    let app = AppHandle::default();
    app.manage(agents::AgentManager);
    app.manage(registry::Registry);
    app.manage(PawAgents::default());
    let instance = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    app.manage(daemon::DaemonState { instance, ..Default::default() });
    // What the nodes' agents say, for whoever has their session open.
    for ev in ["agent:output", "paw:delta", "paw:approval"] {
        let a = app.clone();
        app.listen_any(ev, move |e| {
            if let Ok(v) = serde_json::from_str::<Value>(e.payload()) {
                a.state::<daemon::DaemonState>().inner().server.publish(ev, v);
            }
        });
    }
    app.manage(Arc::new(events::Events::default()));
    let runner = Runner::new(&app);
    app.manage(runner.clone());
    app.manage(Triggers::new(&app, runner.clone()));

    // The factories in the cluster, and their status.
    let mut kube = kube::Kube::default();
    let r = runner.clone();
    tauri::async_runtime::spawn(async move {
        let mut last = String::new();
        loop {
            let e = kube.sync(&r).await.err().unwrap_or_default();
            if e != last && !e.is_empty() {
                eprintln!("{e}");
            }
            last = e;
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    });
    // Finished runs: their result branch, and their sandboxes away.
    let (a, r) = (app.clone(), runner.clone());
    tauri::async_runtime::spawn(async move {
        let mut n = 0u32;
        loop {
            finish_runs(&r).await;
            if n % 30 == 0 {
                a.state::<PawAgents>().sweep().await;
            }
            n += 1;
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });

    let routes = Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/call/{command}", post(call))
        .route("/events", get(events_after))
        .route("/runs/{run}/bundle", get(bundle))
        // Webhooks and topics: Paw's own server for them, inside the pod.
        .route("/factories", any(webhook))
        .route("/factories/{*rest}", any(webhook))
        .route("/topics/{*rest}", any(webhook))
        .with_state(app);
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", 8080)).await.map_err(|e| e.to_string())?;
    println!("paw-operator listens on port 8080");
    axum::serve(listener, routes).await.map_err(|e| e.to_string())
}

/// Put a finished run's work on its branch, once per end.
async fn finish_runs(runner: &Arc<Runner>) {
    static DONE: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    let runs: Vec<(String, String, u64)> = runner.list()["runs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["state"] == "done")
        .filter_map(|r| Some((r["id"].as_str()?.to_string(), r["factory"].as_str()?.to_string(), r["ended_at"].as_u64()?)))
        .collect();
    for (id, factory, ended) in runs {
        let Some(dir) = factories::runner::factories_dir().map(|d| d.join(&factory).join(&id)) else { return };
        let key = format!("{id}@{ended}");
        let first = DONE.lock().unwrap().get_or_insert_default().insert(key);
        let made = std::fs::read_to_string(dir.join("result.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
        if !first || made.is_some_and(|v| v["ended_at"] == ended) || !project::repo(&dir).join("ready").exists() {
            continue;
        }
        let Some(run) = runner.get(&id) else { continue };
        let lock = paw_agent::run_lock(&id);
        let _one = lock.lock().await;
        let mut result = project::finish(&run, &dir, config::spec(&factory).project.as_ref()).await.unwrap_or_else(|e| json!({ "note": e }));
        println!("{factory}/{}: result {}", &id[..8.min(id.len())], result);
        result["ended_at"] = json!(ended);
        let _ = std::fs::write(dir.join("result.json"), result.to_string());
    }
}

/// A folder as a tar.
pub async fn tar_of(dir: &Path) -> Result<Vec<u8>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let out = tokio::process::Command::new("tar").args(["-cf", "-", "."]).current_dir(dir).stdin(Stdio::null()).output().await.map_err(|e| format!("tar: {e}"))?;
    if out.status.success() { Ok(out.stdout) } else { Err(format!("tar: {}", String::from_utf8_lossy(&out.stderr).trim())) }
}

/// Unpack what a sandbox gave. Only plain files and folders below `dir`: it
/// isn't trusted, so a tar with a link or a path outside is refused.
pub async fn untar(dir: &Path, tar: &[u8]) -> Result<(), String> {
    let run = |args: &'static [&'static str]| {
        let (dir, tar) = (dir.to_path_buf(), tar.to_vec());
        async move {
            let mut c = tokio::process::Command::new("tar")
                .args(args)
                .current_dir(&dir)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| format!("tar: {e}"))?;
            let mut stdin = c.stdin.take().unwrap();
            tokio::spawn(async move {
                let _ = stdin.write_all(&tar).await;
            });
            let out = c.wait_with_output().await.map_err(|e| e.to_string())?;
            if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) } else { Err(format!("tar: {}", String::from_utf8_lossy(&out.stderr).trim())) }
        }
    };
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let odd = |l: &&str| !(l.starts_with('-') || l.starts_with('d')) || l.contains(" /") || l.split(['/', ' ']).any(|x| x == "..");
    if let Some(l) = run(&["-tvf", "-"]).await?.lines().find(odd) {
        return Err(format!("The node's shared files hold something other than files and folders: {l}"));
    }
    run(&["--no-same-owner", "-xf", "-"]).await.map(|_| ())
}

// ---------- the API ----------

struct Failed(String);
impl IntoResponse for Failed {
    fn into_response(self) -> Response {
        // As Kubernetes words its own errors, so kubectl shows the message.
        let status = json!({ "kind": "Status", "apiVersion": "v1", "metadata": {}, "status": "Failure", "message": self.0, "reason": "BadRequest", "code": 400 });
        (StatusCode::BAD_REQUEST, Json(status)).into_response()
    }
}

fn arg<T: DeserializeOwned>(a: &Value, k: &str) -> Result<T, Failed> {
    serde_json::from_value(a.get(k).cloned().unwrap_or(Value::Null)).map_err(|e| Failed(format!("{k}: {e}")))
}

/// The same commands Paw's window sends its background process, so a window
/// can follow a factory here as it does its own.
async fn call(State(app): State<AppHandle>, UrlPath(command): UrlPath<String>, body: Bytes) -> Result<Json<Value>, Failed> {
    let a: Value = if body.is_empty() { json!({}) } else { serde_json::from_slice(&body).map_err(|e| Failed(e.to_string()))? };
    let runner = app.state::<Arc<Runner>>().inner().clone();
    let v = match command.as_str() {
        "factory_list" => {
            let mut v = runner.list();
            v["triggers"] = app.state::<Arc<Triggers>>().status();
            v["harnesses"] = kube::harnesses();
            let mut problems = kube::problems();
            if let Some(l) = v["factories"].as_array_mut() {
                for f in l.iter_mut() {
                    f["problem"] = json!(problems.remove(f["id"].as_str().unwrap_or("")));
                }
                // One it could never use has no file of its own here.
                l.extend(problems.into_iter().map(|(id, p)| json!({ "id": id, "path": "", "factory": null, "error": p, "substrate": true, "modified": 0, "problem": p })));
            }
            v
        }
        "factory_get" => {
            let run: String = arg(&a, "run")?;
            let mut v = serde_json::to_value(runner.get(&run)).unwrap_or_default();
            if let Some(f) = v["factory"].as_str().map(str::to_string) {
                v["sandboxes"] = app.state::<PawAgents>().sandboxes(&run);
                let made = factories::runner::factories_dir().and_then(|d| std::fs::read_to_string(d.join(f).join(&run).join("result.json")).ok());
                v["result"] = made.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
            }
            v
        }
        "factory_run" if kube::problems().contains_key(&arg::<String>(&a, "factory")?) => {
            return Err(Failed(format!("The cluster can't use it as it is there: {}", kube::problems().remove(&arg::<String>(&a, "factory")?).unwrap_or_default())))
        }
        "factory_run" => json!(runner.start(&arg::<String>(&a, "factory")?, "manual", arg(&a, "payload")?, None).map_err(Failed)?),
        "factory_stop" => json!(runner.stop(&arg::<String>(&a, "run")?).map_err(Failed)?),
        "factory_retry" => json!(runner.retry(&arg::<String>(&a, "run")?, &arg::<String>(&a, "node")?).map_err(Failed)?),
        "factory_skip" => json!(runner.skip(&arg::<String>(&a, "run")?, &arg::<String>(&a, "node")?).map_err(Failed)?),
        "factory_answer" => json!(runner.answer(&arg::<String>(&a, "run")?, &arg::<String>(&a, "node")?, &arg::<String>(&a, "text")?).map_err(Failed)?),
        "factory_decide" => json!(runner.decide(&arg::<String>(&a, "run")?, &arg::<String>(&a, "node")?, arg(&a, "approve")?, arg(&a, "text")?).map_err(Failed)?),
        "factory_conversation" => json!(runner.conversation(&arg::<String>(&a, "run")?, &arg::<String>(&a, "node")?).map_err(Failed)?),
        "factory_pause" => {
            app.state::<Arc<Triggers>>().set_paused(&arg::<String>(&a, "factory")?, arg(&a, "paused")?);
            Value::Null
        }
        "paw_agent_approve" => json!(app
            .state::<PawAgents>()
            .approve(arg(&a, "id")?, arg(&a, "request")?, &arg::<String>(&a, "decision")?, arg(&a, "rule")?)
            .map_err(Failed)?),
        c => return Err(Failed(format!("There's no command “{c}”."))),
    };
    Ok(Json(v))
}

#[derive(Deserialize)]
struct After {
    #[serde(default)]
    after: u64,
    #[serde(default)]
    wait: u64,
}

async fn events_after(State(app): State<AppHandle>, Query(q): Query<After>) -> Json<Value> {
    let d = app.state::<daemon::DaemonState>().inner();
    let until = tokio::time::Instant::now() + Duration::from_secs(q.wait.min(30));
    loop {
        let more = d.server.more.notified();
        tokio::pin!(more);
        more.as_mut().enable();
        let (last, new) = d.server.after(q.after);
        if !new.is_empty() || tokio::time::timeout_at(until, more).await.is_err() {
            return Json(json!({ "instance": d.instance.to_string(), "last": last, "events": new }));
        }
    }
}

/// A finished run's branch as a Git bundle: `git fetch <file> 'paw/*:paw/*'`.
async fn bundle(State(app): State<AppHandle>, UrlPath(run): UrlPath<String>) -> Result<Vec<u8>, Failed> {
    let r = app.state::<Arc<Runner>>().get(&run).ok_or(Failed("No such run.".into()))?;
    let dir = factories::runner::factories_dir().ok_or(Failed("no factories folder".into()))?.join(&r.factory).join(&r.id);
    let lock = paw_agent::run_lock(&r.id);
    let _one = lock.lock().await;
    let branch = format!("refs/heads/paw/{}", &r.id[..8.min(r.id.len())]);
    project::bundle(&project::repo(&dir), &[branch], "result").await.map_err(|_| Failed("This run has no result yet.".into()))
}

async fn webhook(method: Method, uri: Uri, headers: HeaderMap, body: Bytes) -> Response {
    let path = uri.path_and_query().map(|p| p.as_str().replacen("/topics/", "/events/", 1)).unwrap_or_default();
    let mut r = reqwest::Client::new().request(method, format!("http://127.0.0.1:{}{path}", factories::triggers::DEFAULT_PORT)).body(body);
    if let Some(t) = headers.get("x-paw-token") {
        r = r.header("x-paw-token", t);
    }
    match r.send().await {
        Ok(res) => {
            let status = res.status();
            (status, [("content-type", "application/json")], res.bytes().await.unwrap_or_default()).into_response()
        }
        Err(e) => (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    }
}
