//! Learning on a schedule (Settings › General › Learn from past sessions):
//! the daemon does what `/learn` does, this often, with Settings' default
//! model, in a session of its own that no tab shows. It skips a round when
//! there's nothing new to learn from, or a `/learn` is going on.

use super::memory::{self, LastLearn, Store};
use super::{PawAgents, StartOpts};
use std::time::Duration;
use tauri::Manager;

/// How often the daemon looks whether learning is due.
const TICK: Duration = Duration::from_secs(10 * 60);
/// The first look, a while after the daemon started.
const FIRST: Duration = Duration::from_secs(2 * 60);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Settings' `general.learn_every`, read fresh (the window may have changed it).
fn setting() -> String {
    crate::paths::home()
        .and_then(|h| std::fs::read_to_string(h.join("settings.json")).ok())
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.pointer("/general/learn_every").and_then(|s| s.as_str()).map(str::to_string))
        .unwrap_or_default()
}

/// Start looking (the daemon, once).
pub fn start(app: &tauri::AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST).await;
        loop {
            tick(&app).await;
            tokio::time::sleep(TICK).await;
        }
    });
}

async fn tick(app: &tauri::AppHandle) {
    let Some(every) = memory::every(&setting()) else { return };
    let (Some(store), Some(home)) = (Store::default(), memory::paw_home()) else { return };
    let now = now_ms();
    if !memory::due(&memory::last_learn(&store), every, now) {
        return;
    }
    // A /learn going on: it covers this round.
    let Some(learning) = memory::Learning::take() else { return };
    let pasts = tauri::async_runtime::spawn_blocking(move || memory::unlearned(&store, &home, None).len()).await.unwrap_or(0);
    let Some(store) = Store::default() else { return };
    let mut last = LastLearn { at: now, ..Default::default() };
    if pasts == 0 {
        memory::set_last_learn(&store, &last);
        return;
    }
    let model = crate::factories::runner::default_model();
    if !model.contains('/') {
        last.error = "No model to learn with: set a default model in Settings › Models.".into();
        memory::set_last_learn(&store, &last);
        return;
    }
    // Ours until the session's learn() takes it (it takes its own).
    drop(learning);
    match learn_with(app, &store, &model).await {
        Ok(o) => {
            last.sessions = o.sessions;
            last.saved = o.saved;
            last.deleted = o.deleted;
            last.failed = o.failed;
        }
        Err(e) => last.error = e,
    }
    memory::set_last_learn(&store, &last);
}

/// One learning in a session of its own: no tools, no MCP servers, its
/// (empty) conversation kept beside the memories, not among the tabs'.
async fn learn_with(app: &tauri::AppHandle, store: &Store, model: &str) -> Result<memory::Outcome, String> {
    let provider = model.split('/').next().unwrap_or("").to_string();
    let opts = StartOpts {
        name: "Paw memory".into(),
        provider,
        model: model.to_string(),
        base_url: String::new(),
        cwd: "~".into(),
        approval: "plan".into(),
        allow_rules: vec![],
        session: None,
        key_source: String::new(),
        paw_session: None,
        tools: Some(vec![]),
        skills: Some(vec![]),
        mcp: Some(vec![]),
        dir: Some(store.root().join(".learner")),
        ask: false,
        shared: None,
        sandbox: None,
        system: None,
        app: None,
    };
    let reply = super::paw_agent_start(app.clone(), app.state(), app.state(), opts).await?;
    let id = reply.info.id;
    let paw = app.state::<PawAgents>();
    let outcome = match paw.learn(id) {
        Ok(run) => Ok(run.await),
        Err(e) => Err(e),
    };
    paw.close(id);
    outcome
}
