//! One node of a factory, in a sandbox of its own (a Substrate actor).
//!
//! This is Paw Agent as it runs in the app (the modules below are links to
//! `paw/src-tauri/src`), behind a small HTTP API that only the operator
//! reaches, through Substrate's router. The operator brings everything in and
//! takes everything out; the sandbox itself opens no connection but the ones
//! its egress policy allows (the model, and what the factory lists).
//!
//! The sandbox's image is the harness, any image with bash, git and tar: this
//! program is put beside it. What the harness runs before the agent is `POST
//! /setup` (in the project); `GET /job` tells when it's done. A wait node has
//! no agent, but `POST /check`: its command, once. `GET /bundle` is for the
//! operator's own sandboxes, which fetch and push projects with a sign-in.
//!
//! In order: `PUT /project` (the work of the nodes before, as a git bundle),
//! `PUT /files` (the run's shared folder, a tar), `POST /start`, then
//! `GET /events` until the agent's result, `POST /finish` (its commit, as a
//! bundle), `GET /files`, `GET /conversation`. Between two calls nothing is
//! open, so the sandbox can be put to sleep while it waits for an answer.

#![allow(dead_code, unused_imports, deprecated)]

mod agents;
mod events;
mod factories;
mod mcp;
mod paths;
mod paw_agent;
mod platform;
mod registry;
mod skills;

/// What the modules above use of the app and a node doesn't have.
mod plugins {
    pub const SKILL_LIMIT: usize = 16 * 1024;
}
mod tab_windows {
    pub const PREFIX: &str = "tab-";
}
mod notify {
    pub fn send(_title: &str, _body: &str, _target: serde_json::Value) {}
}
mod daemon {
    pub struct Server;
    impl Server {
        pub fn publish(&self, _event: &str, _payload: serde_json::Value) {}
    }
    pub struct DaemonState {
        pub server: Server,
    }
    pub fn fill_provider(_app: &tauri::AppHandle, _provider: &str, _model: &str, _base_url: &mut String, _key_source: &mut String) {}
}

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use paw_agent::{PawAgents, StartOpts};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{Listener, Manager};
use tokio::io::AsyncWriteExt;

const BODY_LIMIT: usize = 512 * 1024 * 1024;

#[derive(Default)]
struct Log {
    /// (number, event, payload), numbered from 1 for as long as the sandbox lives.
    events: Vec<(u64, String, Value)>,
    seq: u64,
}

struct Node {
    app: tauri::AppHandle,
    log: Mutex<Log>,
    more: tokio::sync::Notify,
    /// The agent at work: its session and where its conversation is kept.
    session: Mutex<Option<(u32, PathBuf)>>,
    /// Files with conflicts from the last `PUT /project`, for the agent to settle.
    conflicts: Mutex<Vec<String>>,
    /// The setup at work: `None` until it's over, then what went wrong.
    job: tokio::sync::watch::Sender<Option<Option<String>>>,
}

type Shared = Arc<Node>;

struct Failed(StatusCode, String);
impl IntoResponse for Failed {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}
impl From<String> for Failed {
    fn from(e: String) -> Self {
        Failed(StatusCode::INTERNAL_SERVER_ERROR, e)
    }
}
type Reply<T> = Result<T, Failed>;

fn main() {
    tauri::async_runtime::block_on(async {
        if let Err(e) = serve().await {
            eprintln!("paw-node: {e}");
            std::process::exit(1);
        }
    });
}

async fn serve() -> Result<(), String> {
    // The sandbox is the whole machine here, so Paw's own (bubblewrap) is off.
    if let Some(home) = paths::home() {
        let settings = home.join("settings.json");
        if !settings.exists() {
            std::fs::create_dir_all(&home).and_then(|_| std::fs::write(&settings, r#"{"sandbox":{"enabled":false}}"#)).map_err(|e| format!("{}: {e}", settings.display()))?;
        }
    }
    let app = tauri::AppHandle::default();
    app.manage(agents::AgentManager::default());
    app.manage(registry::Registry::default());
    app.manage(PawAgents::default());
    let node = Arc::new(Node { app: app.clone(), log: Mutex::default(), more: tokio::sync::Notify::new(), session: Mutex::default(), conflicts: Mutex::default(), job: tokio::sync::watch::Sender::new(Some(None)) });
    for event in ["agent:output", "paw:approval", "paw:question"] {
        let n = node.clone();
        app.listen_any(event, move |e| n.record(event, serde_json::from_str(e.payload()).unwrap_or(Value::Null)));
    }
    let routes = Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/project", put(put_project))
        .route("/files", put(put_files).get(get_files))
        .route("/bundle", get(bundle))
        .route("/setup", post(setup))
        .route("/check", post(check))
        .route("/job", get(job_end))
        .route("/start", post(start))
        .route("/events", get(events_after))
        .route("/answer", post(answer))
        .route("/approve", post(approve))
        .route("/cancel", post(cancel))
        .route("/finish", post(finish))
        .route("/conversation", get(conversation))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .with_state(node);
    let port = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(80u16);
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await.map_err(|e| format!("port {port}: {e}"))?;
    println!("paw-node listens on port {port}");
    axum::serve(listener, routes).await.map_err(|e| e.to_string())
}

impl Node {
    fn record(&self, event: &str, payload: Value) {
        {
            let mut log = self.log.lock().unwrap();
            log.seq += 1;
            let n = log.seq;
            log.events.push((n, event.to_string(), payload));
        }
        self.more.notify_waiters();
    }

    fn agent(&self) -> Reply<u32> {
        self.session.lock().unwrap().as_ref().map(|s| s.0).ok_or(Failed(StatusCode::CONFLICT, "No agent has been started here.".into()))
    }
}

// ---------- the project ----------

/// Run a program to its end: its output, or what it said went wrong.
async fn run(dir: &Path, program: &str, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let mut child = tokio::process::Command::new(program)
        .args(args)
        .current_dir(dir)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| missing(program, e))?;
    if let (Some(bytes), Some(mut stdin)) = (input, child.stdin.take()) {
        let bytes = bytes.to_vec();
        tokio::spawn(async move {
            let _ = stdin.write_all(&bytes).await;
        });
    }
    let out = child.wait_with_output().await.map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Err(format!("{program} {}: {}", args.first().unwrap_or(&""), said.trim()))
}

fn missing(program: &str, e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        return format!("The harness's image has no {program}. An image for a harness needs bash, git and tar.");
    }
    format!("{program}: {e}")
}

async fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    run(dir, "git", args, None).await.map(|o| String::from_utf8_lossy(&o).trim().to_string())
}

#[derive(Deserialize)]
struct ProjectQuery {
    /// Where the project goes: the path the operator's prompt names.
    dir: PathBuf,
    /// The refs in the bundle to put together, the first one checked out.
    inputs: String,
    /// The branch it's checked out as.
    #[serde(default)]
    branch: String,
    /// Where the project is from, and its own branch there (`refs/heads/base` in the bundle).
    #[serde(default)]
    origin: String,
    #[serde(default)]
    base: String,
}

/// The project as the nodes before left it: the first one's commit, with the
/// others merged into it (and into what this node made in an earlier round).
async fn put_project(State(node): State<Shared>, Query(q): Query<ProjectQuery>, body: Bytes) -> Reply<Json<Value>> {
    let dir = q.dir.as_path();
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let fresh = !dir.join(".git").is_dir();
    if fresh {
        git(dir, &["init", "--quiet"]).await?;
        git(dir, &["config", "user.name", "Paw"]).await?;
        git(dir, &["config", "user.email", "paw@localhost"]).await?;
    } else {
        // What the agent left uncommitted (a failed round): kept, under the inputs.
        commit(dir, "Work in progress").await?;
    }
    let bundle = std::env::temp_dir().join("in.bundle");
    std::fs::write(&bundle, &body).map_err(|e| e.to_string())?;
    let fetched = git(dir, &["fetch", "--quiet", "--force", &bundle.to_string_lossy(), "refs/*:refs/paw/*"]).await;
    let _ = std::fs::remove_file(&bundle);
    fetched?;
    let inputs: Vec<String> = q.inputs.split(',').filter(|s| !s.is_empty()).map(|s| s.replacen("refs/", "refs/paw/", 1)).collect();
    let mut rest = inputs.iter();
    if fresh {
        let first = rest.next().ok_or("The project came without a commit.".to_string())?;
        let branch = if q.branch.is_empty() { "work" } else { q.branch.as_str() };
        git(dir, &["checkout", "--quiet", "--no-track", "-B", branch, first]).await?;
        if !q.origin.is_empty() {
            git(dir, &["remote", "add", "origin", &q.origin]).await?;
        }
        if !q.base.is_empty() {
            // As after a clone: `git diff origin/main...` works, and so does `gh`.
            git(dir, &["update-ref", &format!("refs/remotes/origin/{}", q.base), "refs/paw/heads/base"]).await?;
            if q.base != branch {
                git(dir, &["update-ref", &format!("refs/heads/{}", q.base), "refs/paw/heads/base"]).await?;
            }
        }
    }
    let mut conflicts: Vec<String> = vec![];
    for r in rest {
        if git(dir, &["merge", "--quiet", "--no-edit", r]).await.is_ok() {
            continue;
        }
        let files = git(dir, &["diff", "--name-only", "--diff-filter=U"]).await?;
        if files.is_empty() {
            return Err(Failed(StatusCode::CONFLICT, format!("Git couldn't merge {r}.")));
        }
        conflicts.extend(files.lines().map(str::to_string));
        // Committed with its markers, so the next merge can go on; the agent settles them.
        commit(dir, "Merge, with conflicts to settle").await?;
    }
    conflicts.sort();
    conflicts.dedup();
    *node.conflicts.lock().unwrap() = conflicts.clone();
    Ok(Json(json!({ "conflicts": conflicts })))
}

/// Commit everything there is, if anything changed.
async fn commit(dir: &Path, message: &str) -> Result<(), String> {
    git(dir, &["add", "-A"]).await?;
    let merging = dir.join(".git").join("MERGE_HEAD").exists();
    if merging || git(dir, &["diff", "--cached", "--quiet"]).await.is_err() {
        git(dir, &["commit", "--quiet", "--no-verify", "--allow-empty", "-m", message]).await?;
    }
    Ok(())
}

#[derive(Deserialize)]
struct Finish {
    dir: PathBuf,
    message: String,
}

/// The branch that's checked out (none: a commit is, or its name can't be told).
async fn branch_of(dir: &Path) -> String {
    git(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"]).await.ok().filter(|b| b.bytes().all(|c| c.is_ascii_graphic())).unwrap_or_default()
}

/// A repository's checked-out branch as a bundle (`refs/heads/base`), its name in `x-paw-branch`.
async fn bundle(Query(q): Query<Dir>) -> Reply<Response> {
    let branch = branch_of(&q.dir).await;
    git(&q.dir, &["update-ref", "refs/heads/base", "HEAD"]).await?;
    let bytes = run(&q.dir, "git", &["bundle", "create", "--quiet", "-", "refs/heads/base"], None).await?;
    Ok(([("x-paw-branch", branch)], bytes).into_response())
}

/// What the node made: a bundle of its commits (nothing: it changed nothing),
/// the commit's id in `x-paw-commit` and the branch it's on in `x-paw-branch`.
async fn finish(State(node): State<Shared>, Json(f): Json<Finish>) -> Reply<Response> {
    let dir = f.dir.as_path();
    let left: Vec<String> = node.conflicts.lock().unwrap().iter().filter(|p| has_markers(&dir.join(p))).cloned().collect();
    if !left.is_empty() {
        return Err(Failed(StatusCode::CONFLICT, format!("These files still have merge conflicts: {}.", left.join(", "))));
    }
    node.conflicts.lock().unwrap().clear();
    commit(dir, &f.message).await?;
    let head = git(dir, &["rev-parse", "HEAD"]).await?;
    let new = git(dir, &["rev-list", "--count", "HEAD", "--not", "--glob=refs/paw/*"]).await?;
    let bytes = if new == "0" {
        vec![]
    } else {
        git(dir, &["update-ref", "refs/heads/result", "HEAD"]).await?;
        let out = std::env::temp_dir().join("out.bundle");
        git(dir, &["bundle", "create", "--quiet", &out.to_string_lossy(), "refs/heads/result", "--not", "--glob=refs/paw/*"]).await?;
        let b = std::fs::read(&out).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&out);
        b
    };
    Ok(([("x-paw-commit", head), ("x-paw-branch", branch_of(dir).await)], bytes).into_response())
}

fn has_markers(p: &Path) -> bool {
    std::fs::read(p).is_ok_and(|b| String::from_utf8_lossy(&b).lines().any(|l| l.starts_with("<<<<<<< ") || l.starts_with(">>>>>>> ")))
}

// ---------- the harness ----------

/// Run a command on its own; `GET /job` has its end. Its output goes to a
/// file, so something it leaves running doesn't hold it up.
fn job(node: &Shared, mut command: tokio::process::Command) -> Reply<StatusCode> {
    if node.job.borrow().is_none() {
        // The same request again (its answer got lost): that one goes on.
        return Ok(StatusCode::ACCEPTED);
    }
    let path = std::env::temp_dir().join("paw-job.log");
    let log = std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let also = log.try_clone().map_err(|e| e.to_string())?;
    let mut child = command.stdin(Stdio::null()).stdout(log).stderr(also).spawn().map_err(|e| missing("bash", e))?;
    node.job.send_replace(None);
    let node = node.clone();
    tokio::spawn(async move {
        let end = child.wait().await;
        let said = std::fs::read(&path).map(|b| String::from_utf8_lossy(&b).trim().to_string()).unwrap_or_default();
        let _ = std::fs::remove_file(&path);
        node.job.send_replace(Some(match end {
            Ok(s) if s.success() => None,
            Ok(s) => Some(format!("{s}\n{}", tail(&said, 3000)).trim().to_string()),
            Err(e) => Some(e.to_string()),
        }));
    });
    Ok(StatusCode::ACCEPTED)
}

/// The end of a long text, from the start of a line where there is one.
fn tail(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let from = (s.len() - max..s.len()).find(|i| s.is_char_boundary(*i)).unwrap_or(s.len());
    let t = &s[from..];
    t.split_once('\n').map_or(t, |(_, rest)| rest)
}

#[derive(Deserialize)]
struct Setup {
    dir: PathBuf,
    /// Variables for it, the agent and what the agent runs.
    env: std::collections::BTreeMap<String, String>,
    run: String,
}

async fn setup(State(node): State<Shared>, Json(s): Json<Setup>) -> Reply<StatusCode> {
    for (k, v) in &s.env {
        std::env::set_var(k, v); // nothing else runs here yet
    }
    if s.run.trim().is_empty() {
        return Ok(StatusCode::ACCEPTED);
    }
    let mut c = tokio::process::Command::new("bash");
    c.args(["-eo", "pipefail", "-c", &s.run]).current_dir(&s.dir);
    job(&node, c)
}

#[derive(Deserialize)]
struct Check {
    dir: PathBuf,
    env: Vec<(String, String)>,
    command: String,
}

/// A wait node's command, once: is it true, and what it said.
async fn check(Json(c): Json<Check>) -> Reply<Json<Value>> {
    let (ok, output) = tokio::task::spawn_blocking(move || factories::runner::check_with(&c.command, &c.dir, &c.env)).await.map_err(|e| e.to_string())?;
    Ok(Json(json!({ "ok": ok, "output": output })))
}

#[derive(Deserialize)]
struct Wait {
    #[serde(default)]
    wait: u64,
}

async fn job_end(State(node): State<Shared>, Query(q): Query<Wait>) -> Json<Value> {
    let mut job = node.job.subscribe();
    let end = tokio::time::timeout(Duration::from_secs(q.wait.min(30)), job.wait_for(Option::is_some)).await;
    Json(match end {
        Ok(Ok(e)) => json!({ "done": true, "error": *e }),
        _ => json!({ "done": false }),
    })
}

// ---------- the run's shared files ----------

#[derive(Deserialize)]
struct Dir {
    dir: PathBuf,
}

async fn put_files(Query(q): Query<Dir>, body: Bytes) -> Reply<StatusCode> {
    std::fs::create_dir_all(&q.dir).map_err(|e| format!("{}: {e}", q.dir.display()))?;
    if !body.is_empty() {
        run(&q.dir, "tar", &["--no-same-owner", "-xf", "-"], Some(&body)).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn get_files(Query(q): Query<Dir>) -> Reply<Vec<u8>> {
    std::fs::create_dir_all(&q.dir).map_err(|e| format!("{}: {e}", q.dir.display()))?;
    Ok(run(&q.dir, "tar", &["-cf", "-", "."], None).await?)
}

// ---------- the agent ----------

#[derive(Deserialize)]
struct Start {
    opts: StartOpts,
    /// The parts of `opts` that don't come from outside in the app.
    dir: PathBuf,
    shared: PathBuf,
    prompt: String,
}

/// Start the agent on its prompt. A node that runs again (a loop, a retry)
/// starts a new conversation in the same sandbox, over what it left there.
async fn start(State(node): State<Shared>, Json(s): Json<Start>) -> Reply<Json<Value>> {
    let paw = node.app.state::<PawAgents>();
    let old = node.session.lock().unwrap().take();
    if let Some((id, _)) = old {
        paw.cancel(id);
        paw.close(id);
    }
    let after = node.log.lock().unwrap().seq;
    let mut opts = s.opts;
    opts.dir = Some(s.dir.clone());
    opts.shared = Some(s.shared);
    opts.ask = true;
    let reply = paw_agent::paw_agent_start(node.app.clone(), node.app.state(), node.app.state(), opts).await?;
    let id = reply.info.id;
    *node.session.lock().unwrap() = Some((id, s.dir.join("conversations").join(format!("{}.json", reply.session))));
    let conflicts = node.conflicts.lock().unwrap().clone();
    let prompt = if conflicts.is_empty() {
        s.prompt
    } else {
        format!(
            "Before your task: the work of the nodes before yours was put together with git, and it conflicts in: {}. \
             Those files hold conflict markers (<<<<<<<, =======, >>>>>>>). Settle each conflict first, keeping what both sides meant, \
             and remove the markers. If you can't tell which side is right, ask the user.\n\n{}",
            conflicts.join(", "),
            s.prompt
        )
    };
    let turn = paw.send(id, prompt)?;
    tauri::async_runtime::spawn(turn);
    Ok(Json(json!({ "after": after })))
}

#[derive(Deserialize)]
struct After {
    after: u64,
    /// Seconds to wait for something new.
    #[serde(default)]
    wait: u64,
}

async fn events_after(State(node): State<Shared>, Query(q): Query<After>) -> Json<Value> {
    let until = tokio::time::Instant::now() + Duration::from_secs(q.wait.min(30));
    loop {
        let more = node.more.notified();
        tokio::pin!(more);
        more.as_mut().enable(); // before looking, so nothing falls between
        let new: Vec<Value> = {
            let log = node.log.lock().unwrap();
            log.events.iter().filter(|(n, ..)| *n > q.after).map(|(n, e, p)| json!({ "n": n, "event": e, "payload": p })).collect()
        };
        if !new.is_empty() || tokio::time::timeout_at(until, more).await.is_err() {
            return Json(json!({ "events": new }));
        }
    }
}

#[derive(Deserialize)]
struct Answer {
    request: u64,
    text: String,
}

async fn answer(State(node): State<Shared>, Json(a): Json<Answer>) -> Reply<StatusCode> {
    let id = node.agent()?;
    node.app.state::<PawAgents>().answer(id, a.request, a.text).map_err(|e| Failed(StatusCode::CONFLICT, e))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Approve {
    request: u64,
    decision: String,
    #[serde(default)]
    rule: Option<String>,
}

async fn approve(State(node): State<Shared>, Json(a): Json<Approve>) -> Reply<StatusCode> {
    let id = node.agent()?;
    node.app.state::<PawAgents>().approve(id, a.request, &a.decision, a.rule).map_err(|e| Failed(StatusCode::CONFLICT, e))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn cancel(State(node): State<Shared>) -> Reply<StatusCode> {
    node.app.state::<PawAgents>().cancel(node.agent()?);
    Ok(StatusCode::NO_CONTENT)
}

/// The conversation as the lines a tab shows.
async fn conversation(State(node): State<Shared>) -> Reply<Json<Vec<String>>> {
    let path = node.session.lock().unwrap().as_ref().map(|s| s.1.clone());
    Ok(Json(path.map(|p| paw_agent::conversation_lines(&p)).unwrap_or_default()))
}
