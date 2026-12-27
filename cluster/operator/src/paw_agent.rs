//! In Paw this is the agent. Here it's the same calls (`paw_agent_start`,
//! `PawAgents`' send, answer, approve, cancel, close), but each agent works
//! in a sandbox of its own, one per node and run. The factory runner
//! (`factories/runner.rs`, Paw's own) doesn't know the difference: it gets
//! the same events (`agent:output`, `paw:question`, `paw:approval`).

pub mod sandbox;

use crate::substrate::{self, Failure, Make};
use crate::{config, factories, project};
use reqwest::Method;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;

pub const ASK_TOOL: &str = "ask_user";
/// Every node has a copy of the project of its own, so they needn't take turns.
pub const OWN_FOLDERS: bool = true;

/// How long a node that asks waits awake for the answer.
const AWAKE: Duration = Duration::from_secs(3);
/// A finished run's sandboxes: a failed one's are kept this long, for a retry.
const KEPT: Duration = Duration::from_secs(3600);
/// A node whose sandbox crashed starts over in a new one, this often.
const NEW_STARTS: u32 = 2;
const SHORT: Duration = Duration::from_secs(60);
const LONG: Duration = Duration::from_secs(280);
/// A wait that checks less often than this sleeps in between.
const NAP: Duration = Duration::from_secs(20);
/// How long a node's setup may take (its own timeout counts too).
const SETUP: Duration = Duration::from_secs(1800);

/// What the runner starts an agent with (Paw's `StartOpts`).
#[derive(Serialize, Debug, Clone)]
pub struct StartOpts {
    pub name: String,
    pub provider: String,
    pub model: String,
    pub base_url: String,
    pub cwd: String,
    pub approval: String,
    pub allow_rules: Vec<String>,
    pub session: Option<String>,
    pub key_source: String,
    pub paw_session: Option<String>,
    pub tools: Option<Vec<String>>,
    pub skills: Option<Vec<String>>,
    pub mcp: Option<Vec<String>>,
    #[serde(skip)]
    pub dir: Option<PathBuf>,
    #[serde(skip)]
    pub ask: bool,
    #[serde(skip)]
    pub shared: Option<PathBuf>,
    pub sandbox: Option<sandbox::Policy>,
    pub system: Option<String>,
    pub app: Option<String>,
}

pub struct Info {
    pub id: u32,
}
pub struct StartReply {
    pub info: Info,
}

/// One node's sandbox in one run.
pub struct Sandbox {
    /// Its name in Substrate; another one after a crash, none before it's made.
    actor: Mutex<String>,
    make: Make,
    /// Run in the project before the agent starts, once in each sandbox.
    setup: String,
    ready: AtomicBool,
    factory: String,
    run: String,
    node: String,
    run_dir: PathBuf,
    /// new, working, asleep, crashed, gone
    state: Mutex<&'static str>,
    /// Times it was put to sleep.
    slept: AtomicU64,
    /// Counts the node's rounds, so an old one's end doesn't touch a new one.
    round: AtomicU64,
    /// Held while it's put to sleep, deleted or spoken to.
    turn: tokio::sync::Mutex<()>,
    ended: Mutex<Option<Instant>>,
    /// A wait node's: its command runs in it now and then, no agent.
    waits: bool,
    /// Which of the node's waits has its inputs in it (when that began).
    fed: AtomicU64,
}

impl Sandbox {
    fn actor(&self) -> String {
        self.actor.lock().unwrap().clone()
    }

    /// Make it in Substrate, under a new name.
    async fn make(&self, note: impl Fn(&str)) -> Result<(), String> {
        let actor = actor_name(&self.run, &self.node);
        log(self, &format!("a new sandbox, {actor}"));
        substrate::create(&actor, &self.make, note).await?;
        self.ready.store(false, Ordering::SeqCst);
        *self.actor.lock().unwrap() = actor;
        *self.state.lock().unwrap() = "new";
        Ok(())
    }
}

enum Say {
    Answer { request: u64, text: String },
    Approve { request: u64, decision: String, rule: Option<String> },
}

struct Agent {
    id: u32,
    sandbox: Arc<Sandbox>,
    round: u64,
    opts: StartOpts,
    /// What the user said, on its way to the sandbox.
    say: Mutex<VecDeque<Say>>,
    news: Notify,
    stopped: AtomicBool,
}

#[derive(Default)]
pub struct PawAgents {
    next: AtomicU32,
    app: Mutex<Option<AppHandle>>,
    agents: Mutex<HashMap<u32, Arc<Agent>>>,
    /// (run, node) → its sandbox.
    sandboxes: Mutex<HashMap<(String, String), Arc<Sandbox>>>,
}

fn log(s: &Sandbox, what: &str) {
    println!("{}/{} {}: {what}", s.factory, &s.run[..8.min(s.run.len())], s.node);
}

/// `<factories>/<factory>/<run>/nodes/<node>`: which node this is.
fn whose(dir: &Path) -> Option<(String, String, String, PathBuf)> {
    let run_dir = dir.parent()?.parent()?.to_path_buf();
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    Some((name(run_dir.parent()?)?, name(&run_dir)?, name(dir)?, run_dir))
}

/// A name for a sandbox, never used twice: `<node>-<run>-<random>`.
pub fn actor_name(run: &str, node: &str) -> String {
    use ring::rand::SecureRandom;
    let mut b = [0u8; 4];
    let _ = ring::rand::SystemRandom::new().fill(&mut b);
    let n: String = node.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(30).collect();
    format!("n-{}-{}-{}", n.trim_matches('-'), &run[..8.min(run.len())], b.iter().map(|x| format!("{x:02x}")).collect::<String>())
}

/// A node's sandbox as its factory and the cluster want it, and what's run in
/// it before the agent starts.
fn make_of(factory: &str, def: &factories::Factory, node: &factories::Node, provider: Option<String>, offline: bool) -> Result<(Make, String), String> {
    let spec = config::spec(factory);
    let (image, cpu, memory) = spec.sandbox_of(&node.id, config::get());
    let h = def.harness_for(node).filled(crate::kube::harness)?;
    // `network: false` in the factory: only its model.
    let (hosts, secrets) = if offline { (vec![], vec![]) } else { ([spec.egress, h.egress.clone().unwrap_or_default()].concat(), h.secrets.clone().unwrap_or_default()) };
    let setup = h.setup.clone().unwrap_or_default();
    Ok((Make { image, harness: h, cpu, memory, provider, hosts, secrets }, setup))
}

/// The sandbox a node has in this run, or a new one (made when it's first used).
fn sandbox_of(paw: &PawAgents, factory: String, run: String, node: String, run_dir: PathBuf, provider: Option<String>, offline: bool) -> Result<Arc<Sandbox>, String> {
    let key = (run.clone(), node.clone());
    if let Some(s) = paw.sandboxes.lock().unwrap().get(&key).filter(|s| *s.state.lock().unwrap() != "gone") {
        return Ok(s.clone());
    }
    let r = factories::runner::global().and_then(|r| r.get(&run)).ok_or("The run is gone.")?;
    let me = r.def.nodes.iter().find(|n| n.id == node).ok_or("The node is gone.")?;
    let (make, setup) = make_of(&factory, &r.def, me, provider, offline)?;
    let s = Arc::new(Sandbox {
        actor: Mutex::default(),
        make,
        setup,
        ready: AtomicBool::new(false),
        factory,
        run,
        node,
        run_dir,
        state: Mutex::new("new"),
        slept: AtomicU64::new(0),
        round: AtomicU64::new(0),
        turn: Default::default(),
        ended: Mutex::default(),
        waits: me.is_wait(),
        fed: AtomicU64::new(0),
    });
    paw.sandboxes.lock().unwrap().insert(key, s.clone());
    Ok(s)
}

/// Give a node its sandbox: a new one, or the one it had in an earlier round
/// of this run. A new one is made when its turn starts (`send`).
pub async fn paw_agent_start(
    app: AppHandle,
    _procs: tauri::State<'_, crate::agents::AgentManager>,
    paw: tauri::State<'_, PawAgents>,
    mut opts: StartOpts,
) -> Result<StartReply, String> {
    *paw.app.lock().unwrap() = Some(app);
    let (factory, run, node, run_dir) = opts.dir.as_deref().and_then(whose).ok_or("Only a factory's nodes run here.")?;
    let (provider, _) = opts.model.split_once('/').unwrap_or((&opts.provider, ""));
    let provider = provider.to_string();
    if opts.base_url.is_empty() {
        opts.base_url = config::get().models.get(&provider).map(|m| m.url.clone()).unwrap_or_default();
    }
    let offline = opts.sandbox.as_ref().is_some_and(|p| p.network == "off");
    let sandbox = sandbox_of(&paw, factory, run, node, run_dir, Some(provider), offline)?;
    // The sandbox is the whole actor: Paw's own, for the commands in it, is off.
    opts.sandbox = None;
    let round = sandbox.round.fetch_add(1, Ordering::SeqCst) + 1;
    *sandbox.ended.lock().unwrap() = None;
    let id = paw.next.fetch_add(1, Ordering::SeqCst) + 1;
    let agent = Arc::new(Agent { id, sandbox, round, opts, say: Mutex::default(), news: Notify::new(), stopped: AtomicBool::new(false) });
    paw.agents.lock().unwrap().insert(id, agent);
    Ok(StartReply { info: Info { id } })
}

impl PawAgents {
    fn agent(&self, id: u32) -> Result<Arc<Agent>, String> {
        self.agents.lock().unwrap().get(&id).cloned().ok_or("This Paw Agent session has ended".into())
    }

    /// Start the node's turn. The future runs it to its end.
    pub fn send(&self, id: u32, prompt: String) -> Result<impl std::future::Future<Output = ()> + Send + 'static, String> {
        let a = self.agent(id)?;
        let app = self.app.lock().unwrap().clone().ok_or("The operator is starting.")?;
        Ok(async move {
            let s = &a.sandbox;
            let note = |text: &str| {
                let _ = app.emit("agent:output", json!({ "id": a.id, "seq": 0, "stream": "system", "text": text }));
            };
            let mut starts = 0;
            let mut end = Ok(());
            if s.actor().is_empty() {
                let _turn = s.turn.lock().await;
                end = s.make(note).await;
            }
            if end.is_ok() {
                end = work(&app, &a, &prompt).await;
            }
            // What it had done since it started is lost with a crashed sandbox:
            // from the beginning, on the same inputs.
            while end.is_err() && *s.state.lock().unwrap() == "crashed" && starts < NEW_STARTS && !a.stopped.load(Ordering::SeqCst) {
                starts += 1;
                note("Its sandbox crashed. It starts over in a new one.");
                a.say.lock().unwrap().clear();
                end = {
                    let _turn = s.turn.lock().await;
                    let _ = substrate::delete(&s.actor()).await;
                    s.make(note).await
                };
                if end.is_ok() {
                    end = work(&app, &a, &prompt).await;
                }
            }
            if let Err(e) = end {
                if !a.stopped.load(Ordering::SeqCst) {
                    log(s, &format!("failed: {e}"));
                    let text = json!({ "type": "result", "subtype": "error", "is_error": true, "result": e }).to_string();
                    let _ = app.emit("agent:output", json!({ "id": a.id, "seq": 0, "stream": "stdout", "text": text }));
                }
            }
        })
    }

    pub fn answer(&self, id: u32, request: u64, text: String) -> Result<(), String> {
        self.tell(id, Say::Answer { request, text })
    }

    pub fn approve(&self, id: u32, request: u64, decision: &str, rule: Option<String>) -> Result<(), String> {
        self.tell(id, Say::Approve { request, decision: decision.to_string(), rule })
    }

    fn tell(&self, id: u32, what: Say) -> Result<(), String> {
        let a = self.agent(id)?;
        a.say.lock().unwrap().push_back(what);
        a.news.notify_one();
        Ok(())
    }

    /// Stop the node's turn; `close` then sees to its sandbox.
    pub fn cancel(&self, id: u32) {
        if let Ok(a) = self.agent(id) {
            a.stopped.store(true, Ordering::SeqCst);
            a.news.notify_one();
        }
    }

    /// The node's turn is over. Its sandbox is deleted, or sleeps when the
    /// node may go on in it: it's in a loop, or failed and can be retried.
    pub fn close(&self, id: u32) {
        let Some(a) = self.agents.lock().unwrap().remove(&id) else { return };
        a.stopped.store(true, Ordering::SeqCst);
        a.news.notify_one();
        tauri::async_runtime::spawn(async move {
            let s = a.sandbox.clone();
            let _turn = s.turn.lock().await;
            if s.round.load(Ordering::SeqCst) != a.round || *s.state.lock().unwrap() == "gone" {
                return; // it's at work again
            }
            *s.ended.lock().unwrap() = Some(Instant::now());
            let run = crate::factories::runner::global().and_then(|r| r.get(&s.run));
            let again = run.is_some_and(|r| {
                let state = r.nodes.iter().find(|n| n.id == s.node).map(|n| n.state.clone()).unwrap_or_default();
                state == "failed" || (r.state == "running" && project::in_loop(&r.def.nodes, &s.node))
            });
            if !again || !sleep(&s).await {
                gone(&s).await;
            }
        });
    }

    /// A run's sandboxes, for whoever looks at it: node → name, state, sleeps.
    pub fn sandboxes(&self, run: &str) -> Value {
        let all = self.sandboxes.lock().unwrap();
        let mine = all.iter().filter(|((r, _), _)| r == run).map(|((_, n), s)| {
            (n.clone(), json!({ "actor": s.actor(), "state": *s.state.lock().unwrap(), "slept": s.slept.load(Ordering::SeqCst), "rounds": s.round.load(Ordering::SeqCst) }))
        });
        Value::Object(mine.collect())
    }

    /// Delete the sandboxes nothing needs any more. Once a minute.
    pub async fn sweep(&self) {
        let runner = crate::factories::runner::global();
        let all: Vec<_> = self.sandboxes.lock().unwrap().iter().map(|(k, s)| (k.clone(), s.clone())).collect();
        for (key, s) in all {
            let run = runner.as_ref().and_then(|r| r.get(&s.run));
            // A wait that was stopped or took too long: nobody closes it.
            if s.waits && !run.as_ref().and_then(|r| r.nodes.iter().find(|n| n.id == s.node)).is_some_and(|n| n.state == "running") {
                s.ended.lock().unwrap().get_or_insert_with(Instant::now);
            }
            let over = s.ended.lock().unwrap().is_some_and(|t| match run.as_ref().map(|r| r.state.as_str()) {
                Some("running") => false,
                Some("failed") => t.elapsed() > KEPT,
                _ => true,
            });
            if over {
                let _turn = s.turn.lock().await;
                if s.ended.lock().unwrap().is_some() && gone(&s).await && run.is_none() {
                    self.sandboxes.lock().unwrap().remove(&key);
                }
            }
        }
        // Ones from before the operator started: no run knows them any more.
        let mut known: Vec<String> = self.sandboxes.lock().unwrap().values().map(|s| s.actor()).collect();
        known.extend(crate::git_box::live());
        for (name, _) in substrate::list().await.unwrap_or_default() {
            if (name.starts_with("n-") || name.starts_with("g-")) && !known.contains(&name) && self.unknown_twice(&name) {
                println!("{name}: a sandbox no run uses, deleted");
                let _ = substrate::delete(&name).await;
            }
        }
    }

    /// A sandbox being made isn't in the table yet, so only the second time counts.
    fn unknown_twice(&self, name: &str) -> bool {
        static SEEN: Mutex<Vec<String>> = Mutex::new(vec![]);
        let mut seen = SEEN.lock().unwrap();
        if seen.iter().any(|n| n == name) {
            seen.retain(|n| n != name);
            return true;
        }
        seen.push(name.to_string());
        false
    }
}

/// Put a sandbox to sleep (its `turn` is held).
async fn sleep(s: &Sandbox) -> bool {
    if *s.state.lock().unwrap() != "working" {
        return *s.state.lock().unwrap() == "asleep";
    }
    match substrate::suspend(&s.actor()).await {
        Ok(()) => {
            *s.state.lock().unwrap() = "asleep";
            s.slept.fetch_add(1, Ordering::SeqCst);
            if !s.waits {
                log(s, "asleep");
            }
            true
        }
        Err(e) => {
            log(s, &format!("couldn't be put to sleep: {e}"));
            false
        }
    }
}

/// Delete a sandbox (its `turn` is held).
async fn gone(s: &Sandbox) -> bool {
    if *s.state.lock().unwrap() == "gone" {
        return true;
    }
    if s.actor().is_empty() {
        *s.state.lock().unwrap() = "gone"; // it was never made
        return true;
    }
    match substrate::delete(&s.actor()).await {
        Ok(()) => {
            *s.state.lock().unwrap() = "gone";
            log(s, "its sandbox is deleted");
            true
        }
        Err(e) => {
            log(s, &format!("its sandbox couldn't be deleted: {e}"));
            false
        }
    }
}

/// A request to the sandbox, again for a while when it can't be reached.
async fn call(s: &Sandbox, method: Method, path: &str, query: &[(&str, &str)], body: Option<Vec<u8>>, limit: Duration) -> Result<substrate::Reply, String> {
    let mut tries = 0;
    loop {
        match substrate::call(&s.actor(), method.clone(), path, query, body.clone(), limit).await {
            Ok(r) => {
                let mut st = s.state.lock().unwrap();
                if *st != "working" {
                    if *st == "asleep" && !s.waits {
                        log(s, "awake");
                    }
                    *st = "working";
                }
                return Ok(r);
            }
            Err(Failure::Away(e)) if tries < 8 => {
                tries += 1;
                log(s, &format!("try {tries}: {e}"));
                tokio::time::sleep(Duration::from_millis(500 * tries)).await;
            }
            Err(f) => {
                if matches!(f, Failure::Crashed) {
                    *s.state.lock().unwrap() = "crashed";
                }
                return Err(f.text());
            }
        }
    }
}

fn bytes(v: Value) -> Option<Vec<u8>> {
    Some(v.to_string().into_bytes())
}

/// The project into a sandbox, as the nodes before left it: the files in conflict.
async fn bring_project(s: &Sandbox, def: &factories::Factory, cwd: &str) -> Result<Vec<String>, String> {
    let project = config::spec(&s.factory).project;
    let (inputs, bundle, branch, base) = {
        let lock = run_lock(&s.run);
        let _one = lock.lock().await;
        let sign_in = project.as_ref().and_then(|p| crate::git_box::sign_in(def, p));
        let repo = project::prepare(&s.run_dir, project.as_ref(), sign_in.as_deref()).await?;
        let inputs = project::inputs(&repo, &def.nodes, &s.node).await?;
        let bundle = project::bundle_for(&repo, &inputs, &s.node).await?;
        let branch = project::branch_for(&repo, &inputs);
        (inputs, bundle, branch, project::base_branch(&repo))
    };
    log(s, &format!("starts from {} on {branch}", inputs.iter().map(|r| r.trim_start_matches("refs/nodes/").trim_start_matches("refs/heads/")).collect::<Vec<_>>().join(" + ")));
    let inputs = inputs.join(",");
    let mut query = vec![("dir", cwd), ("inputs", inputs.as_str()), ("branch", branch.as_str())];
    if let Some(p) = &project {
        query.extend([("origin", p.git.as_str()), ("base", base.as_str())]);
    }
    let got = call(s, Method::PUT, "/project", &query, Some(bundle), LONG).await?.json()?;
    Ok(got["conflicts"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect())
}

/// Check once what a wait node waits for, in a sandbox of its own: the project
/// as the nodes before left it, the run's files and the node's harness. It
/// sleeps until the next check, unless that's soon. An error: there's no
/// sandbox to check in, so the node can't go on.
pub async fn check_wait(app: &AppHandle, run: &str, node: &str, command: &str, folder: &Path, env: &[(String, String)], every: Duration) -> Result<(bool, String), String> {
    let paw = app.state::<PawAgents>();
    let r = factories::runner::global().and_then(|r| r.get(run)).ok_or("The run is gone.")?;
    let since = r.nodes.iter().find(|n| n.id == node).and_then(|n| n.waiting_since).unwrap_or(1);
    let run_dir = factories::runner::run_dir(&r.factory, run).ok_or("The run has no folder.")?;
    let s = sandbox_of(&paw, r.factory.clone(), run.into(), node.into(), run_dir.clone(), None, false)?;
    let _turn = s.turn.lock().await;
    *s.ended.lock().unwrap() = None;
    if s.actor().is_empty() || *s.state.lock().unwrap() == "crashed" {
        if !s.actor().is_empty() {
            let _ = substrate::delete(&s.actor()).await;
        }
        s.make(|_| ()).await?;
        s.fed.store(0, Ordering::SeqCst);
    }
    let cwd = folder.to_string_lossy();
    let files = run_dir.join("files");
    let done: Result<(bool, String), String> = async {
        if s.fed.load(Ordering::SeqCst) != since {
            bring_project(&s, &r.def, &cwd).await?;
            let vars = json!({ "dir": &*cwd, "env": config::sign_in_env(config::get(), &s.make.secrets), "run": "" });
            call(&s, Method::POST, "/setup", &[], bytes(vars), SHORT).await?;
            s.fed.store(since, Ordering::SeqCst);
        }
        call(&s, Method::PUT, "/files", &[("dir", &files.to_string_lossy())], Some(crate::tar_of(&files).await?), LONG).await?;
        let v = call(&s, Method::POST, "/check", &[], bytes(json!({ "dir": &*cwd, "env": env, "command": command })), LONG).await?.json()?;
        Ok((v["ok"] == true, v["output"].as_str().unwrap_or("").to_string()))
    }
    .await;
    // One that failed before it got there may work the next time.
    let out = done.unwrap_or_else(|e| (false, e));
    let again = !out.0 || project::in_loop(&r.def.nodes, node);
    if out.0 {
        *s.ended.lock().unwrap() = Some(Instant::now());
    }
    if !again || ((out.0 || every >= NAP) && !sleep(&s).await && out.0) {
        gone(&s).await;
    }
    Ok(out)
}

/// The node's turn: its inputs in, the agent to its end, its results out.
async fn work(app: &AppHandle, a: &Agent, prompt: &str) -> Result<(), String> {
    let s = &*a.sandbox;
    let run = crate::factories::runner::global().and_then(|r| r.get(&s.run)).ok_or("The run is gone.")?;
    let me = run.def.nodes.iter().find(|n| n.id == s.node).ok_or("The node is gone.")?;
    let cwd = a.opts.cwd.as_str();
    let shared = a.opts.shared.clone().unwrap_or_else(|| s.run_dir.join("files"));
    let shared_text = shared.to_string_lossy().into_owned();
    let mut after;
    {
        let _turn = s.turn.lock().await;
        let conflicts = bring_project(s, &run.def, cwd).await?;
        if !conflicts.is_empty() {
            log(s, &format!("conflicts in {}", conflicts.join(", ")));
            if !me.edits {
                return Err(format!("The nodes before it changed the same lines ({}), and this node only reads. Put a node that may edit before it, to merge them.", conflicts.join(", ")));
            }
        }
        // Its sign-ins' variables, and once in each sandbox what the factory sets up.
        if !s.ready.load(Ordering::SeqCst) {
            if !s.setup.trim().is_empty() {
                log(s, "sets up the project");
                let _ = app.emit("agent:output", json!({ "id": a.id, "seq": 0, "stream": "system", "text": format!("Setting up: {}", s.setup.trim()) }));
            }
            let body = json!({ "dir": cwd, "env": config::sign_in_env(config::get(), &s.make.secrets), "run": s.setup });
            let r = substrate::job(&s.actor(), "/setup", body.to_string().into_bytes(), SETUP, || a.stopped.load(Ordering::SeqCst)).await;
            if a.stopped.load(Ordering::SeqCst) {
                return Ok(());
            }
            r.map_err(|e| format!("Its setup failed: {e}"))?;
            s.ready.store(true, Ordering::SeqCst);
        }
        // The run's shared files.
        let tar = crate::tar_of(&shared).await?;
        call(s, Method::PUT, "/files", &[("dir", &shared_text)], Some(tar), LONG).await?;
        let start = json!({ "opts": a.opts, "dir": a.opts.dir, "shared": shared, "prompt": prompt });
        let r = call(s, Method::POST, "/start", &[], bytes(start), LONG).await?.json()?;
        after = r["after"].as_u64().unwrap_or(0);
    }
    // Asking since; `None`: at work.
    let mut asking: Option<Instant> = None;
    loop {
        if a.stopped.load(Ordering::SeqCst) {
            return Ok(());
        }
        // What the user said goes in first; it wakes a sleeping sandbox.
        let say = a.say.lock().unwrap().pop_front();
        if let Some(say) = say {
            let _turn = s.turn.lock().await;
            let (path, body) = match say {
                Say::Answer { request, text } => ("/answer", json!({ "request": request, "text": text })),
                Say::Approve { request, decision, rule } => ("/approve", json!({ "request": request, "decision": decision, "rule": rule })),
            };
            if let Err(e) = call(s, Method::POST, path, &[], bytes(body), LONG).await {
                if *s.state.lock().unwrap() != "working" {
                    return Err(e);
                }
                // An answer to something it no longer asks: nothing to stop for.
                log(s, &format!("{path}: {e}"));
            }
            asking = None;
            continue;
        }
        if let Some(since) = asking {
            if *s.state.lock().unwrap() == "asleep" {
                a.news.notified().await;
                continue;
            }
            // Nothing is open to it now: that's when it can go to sleep.
            if since.elapsed() >= AWAKE {
                {
                    let _turn = s.turn.lock().await;
                    let _ = sleep(s).await;
                }
                if *s.state.lock().unwrap() != "asleep" {
                    let _ = tokio::time::timeout(Duration::from_secs(30), a.news.notified()).await;
                }
                continue;
            }
            let _ = tokio::time::timeout(AWAKE - since.elapsed().min(AWAKE), a.news.notified()).await;
            continue;
        }
        let from = after.to_string();
        let query = [("after", from.as_str()), ("wait", "20")];
        let new = tokio::select! {
            r = call(s, Method::GET, "/events", &query, None, SHORT) => r?.json()?,
            _ = a.news.notified() => continue,
        };
        for e in new["events"].as_array().cloned().unwrap_or_default() {
            after = e["n"].as_u64().unwrap_or(after);
            let mut p = e["payload"].clone();
            p["id"] = json!(a.id);
            let name = e["event"].as_str().unwrap_or("").to_string();
            if name == "paw:question" || name == "paw:approval" {
                asking = Some(Instant::now());
            } else {
                asking = None;
            }
            let result = name == "agent:output" && p["stream"] == "stdout" && p["text"].as_str().is_some_and(|t| t.contains("\"type\":\"result\""));
            // Its work comes out before the runner hears it's done and starts the next nodes.
            if result {
                let _turn = s.turn.lock().await;
                take(a, s, &me.label().to_string(), cwd, &shared).await?;
            }
            let _ = app.emit(&name, p);
            if result {
                return Ok(());
            }
        }
    }
}

/// Bring out what the node made: its commit, the shared files, the conversation.
async fn take(a: &Agent, s: &Sandbox, label: &str, cwd: &str, shared: &Path) -> Result<(), String> {
    let r = call(s, Method::POST, "/finish", &[], bytes(json!({ "dir": cwd, "message": label })), LONG).await?;
    let commit = r.commit.clone().unwrap_or_default();
    {
        let lock = run_lock(&s.run);
        let _one = lock.lock().await;
        project::keep(&project::repo(&s.run_dir), &s.node, &commit, r.branch.as_deref().unwrap_or(""), &r.body).await?;
    }
    log(s, &format!("done, {}", if r.body.is_empty() { "nothing changed".into() } else { format!("commit {}", &commit[..8]) }));
    let files = call(s, Method::GET, "/files", &[("dir", &shared.to_string_lossy())], None, LONG).await?;
    crate::untar(shared, &files.body).await?;
    if let (Some(dir), Some(session)) = (&a.opts.dir, &a.opts.paw_session) {
        let lines = call(s, Method::GET, "/conversation", &[], None, SHORT).await?;
        let to = dir.join("conversations");
        let _ = std::fs::create_dir_all(&to);
        let _ = std::fs::write(to.join(format!("{session}.json")), &lines.body);
    }
    Ok(())
}

/// One Git command at a time in a run's repository.
pub fn run_lock(run: &str) -> Arc<tokio::sync::Mutex<()>> {
    static LOCKS: Mutex<Vec<(String, Arc<tokio::sync::Mutex<()>>)>> = Mutex::new(vec![]);
    let mut l = LOCKS.lock().unwrap();
    if let Some((_, m)) = l.iter().find(|(r, _)| r == run) {
        return m.clone();
    }
    let m = Arc::new(tokio::sync::Mutex::new(()));
    l.push((run.to_string(), m.clone()));
    m
}

/// A node's conversation, as `take` saved it: the lines a tab shows.
pub fn conversation_lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}
