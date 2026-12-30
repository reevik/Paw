//! What starts factory runs besides Run a task, in the background process:
//!
//! - `every: 15m`: a run every so often (the first one `every` after Paw starts).
//! - `at: "09:00, 17:30"`: a run at these times of day.
//! - `watch: <command>` + `every`: the command is checked that often; a run
//!   starts when it *starts* succeeding (it has to fail before it fires again,
//!   so a long spike starts one run, not one per check).
//! - `webhook: true` (or a secret): `POST http://127.0.0.1:<port>/factories/<id>`
//!   starts a run; the request's body goes to the nodes as the trigger payload.
//! - `file: <path>`: a run when the file (or anything in the folder) changes,
//!   once it has been quiet for a moment.
//! - `topic: slack` (or `slack/*`, `*`; `match: <regex>` to pick): a run per
//!   event on the topic (see `events.rs`), the event as its payload. Events
//!   come from plugins, from `POST /events/<topic>` on the webhook port, and
//!   from Paw (`factory/<id>` when a run of that factory ends).
//!
//! Wait nodes are the other way round: a run waits at one until its event
//! comes (`POST /factories/<id>/signal/<node>` for a wait on a webhook); what
//! comes when no run waits there is turned away (409), so a signal resumes a
//! run once, never starts one.
//!
//! A trigger has at most `parallel` runs of a factory going at once (default 1);
//! what fires beyond that waits its turn (one waiting run per project folder).
//! A webhook can name the project folder a run works in (`?folder=` or an
//! `X-Paw-Folder` header). A factory's trigger can be paused (kept in
//! `~/.paw/factories/.paused.json`).

use super::runner::Runner;
use super::*;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};
use tauri::{AppHandle, Manager};

pub const DEFAULT_PORT: u16 = 4747;
const RESCAN: Duration = Duration::from_secs(5);
pub(super) const FILE_POLL: Duration = Duration::from_secs(2);
pub(super) const FILE_QUIET: Duration = Duration::from_secs(2);
const BODY_LIMIT: usize = 1 << 20;
const FILE_LIMIT: usize = 5000; // files looked at under a watched folder

#[derive(Debug, Clone, Serialize, Default)]
pub struct Check {
    pub at: u64,
    pub ok: bool,
    pub output: String,
}

/// One factory's trigger, as windows see it.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Status {
    pub kinds: Vec<String>,
    pub paused: bool,
    /// When `every` or `at` starts the next run (ms since the epoch).
    pub next: Option<u64>,
    pub last_fired: Option<u64>,
    /// What happened the last time it fired ("started", or why it didn't).
    pub last_note: String,
    pub last_check: Option<Check>,
    pub webhook: Option<String>,
    pub webhook_secret: bool,
    pub watching_file: Option<String>,
    /// The topic pattern it listens to.
    pub topic: Option<String>,
    /// Runs it may have going at once (the file's `parallel`, default 1).
    pub parallel: usize,
    /// Runs waiting for their turn.
    pub waiting: usize,
}

#[derive(Default)]
struct Entry {
    modified: u64,
    trigger: Option<Trigger>,
    folder: PathBuf,
    status: Status,
    next_due: Option<Instant>,
    next_check: Option<Instant>,
    checking: bool,
    was_ok: Option<bool>,
    fired_at: HashSet<String>, // "<day>-<hh:mm>" already fired
    file_sig: Option<(u64, usize)>,
    file_changed: Option<Instant>,
    next_file_poll: Option<Instant>,
    /// Runs triggers may have going at once (the factory's `parallel`).
    parallel: usize,
    /// Fired while there was no room: starts when a run ends.
    queued: Vec<Fired>,
}

/// A trigger that fired: why, its payload, the project folder ("": the factory's).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Fired {
    why: String,
    payload: Option<String>,
    folder: String,
    /// Each one counts (a webhook's body, a `fires: each` check): never merged.
    #[serde(default)]
    own: bool,
}

/// Runs that may wait per factory (Settings › General), 0: no limit.
fn max_waiting() -> usize {
    crate::paths::home()
        .and_then(|h| std::fs::read_to_string(h.join("settings.json")).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.pointer("/general/max_waiting").and_then(Value::as_u64))
        .map_or(20, |n| n as usize)
}

/// Where a factory's waiting runs are kept, so a restart doesn't lose them.
fn waiting_path(id: &str) -> Option<PathBuf> {
    valid_id(id).then(|| super::runner::factories_dir().map(|d| d.join(id).join(".waiting.json"))).flatten()
}

impl Entry {
    /// Wait for a turn: false when the queue is full. A schedule's, a file's
    /// or a watch's event stands in for an earlier one of the same kind (one
    /// more run is enough); an event with its own content always waits.
    fn enqueue(&mut self, f: Fired, max: usize) -> bool {
        if !f.own {
            if let Some(q) = self.queued.iter_mut().find(|q| !q.own && q.folder == f.folder) {
                *q = f;
                return true;
            }
        }
        if max > 0 && self.queued.len() >= max {
            return false;
        }
        self.queued.push(f);
        true
    }
}

pub struct Triggers {
    app: AppHandle,
    runner: Arc<Runner>,
    entries: Mutex<HashMap<String, Entry>>,
    paused: Mutex<HashSet<String>>,
    pub port: u16,
    server: Mutex<Option<String>>, // the webhook server's error, if it couldn't start
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Local time: (a day number, hour, minute).
fn local_now() -> (i64, u32, u32) {
    let t = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    (tm.tm_year as i64 * 400 + tm.tm_yday as i64, tm.tm_hour as u32, tm.tm_min as u32)
}

/// When the next `at` time comes, in ms since the epoch.
fn next_at(times: &[(u32, u32)]) -> Option<u64> {
    let (_, h, m) = local_now();
    let now_min = h * 60 + m;
    let mins = times.iter().map(|(h, m)| h * 60 + m).map(|t| if t > now_min { t - now_min } else { t + 24 * 60 - now_min }).min()?;
    let secs = SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some((secs - secs % 60 + mins as u64 * 60) * 1000)
}

/// The first of these times of day after `after_ms` (ms since the epoch), in
/// ms: where a wait node waiting since then goes on.
pub(super) fn next_after(times: &[(u32, u32)], after_ms: u64) -> Option<u64> {
    let secs = after_ms / 1000;
    let t = secs as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    let now_min = tm.tm_hour as u32 * 60 + tm.tm_min as u32;
    let mins = times.iter().map(|(h, m)| h * 60 + m).map(|t| if t > now_min { t - now_min } else { t + 24 * 60 - now_min }).min()?;
    Some((secs - secs % 60 + mins as u64 * 60) * 1000)
}

fn paused_path() -> Option<PathBuf> {
    super::runner::factories_dir().map(|d| d.join(".paused.json"))
}

/// (newest modification, how many files) of a file or a folder's files.
pub(super) fn file_signature(path: &Path) -> Option<(u64, usize)> {
    let mtime = |m: &std::fs::Metadata| m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_dir() {
        return Some((mtime(&meta), 1));
    }
    let (mut newest, mut count) = (mtime(&meta), 0usize);
    let mut todo = vec![path.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue; // .git and such
            }
            let Ok(m) = e.metadata() else { continue };
            newest = newest.max(mtime(&m));
            count += 1;
            if count > FILE_LIMIT {
                return Some((newest, count));
            }
            if m.is_dir() {
                todo.push(e.path());
            }
        }
    }
    Some((newest, count))
}

impl Triggers {
    pub fn new(app: &AppHandle, runner: Arc<Runner>) -> Arc<Triggers> {
        let paused: HashSet<String> = paused_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
            .unwrap_or_default()
            .into_iter()
            .collect();
        let port = crate::paths::home()
            .and_then(|h| std::fs::read_to_string(h.join("settings.json")).ok())
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.pointer("/factories/webhook_port").and_then(Value::as_u64))
            .and_then(|p| u16::try_from(p).ok())
            .unwrap_or_else(|| crate::edition::current().webhook_port());
        for id in &paused {
            runner.set_paused(id, true);
        }
        let t = Arc::new(Triggers { app: app.clone(), runner, entries: Mutex::default(), paused: Mutex::new(paused), port, server: Mutex::default() });
        let me = t.clone();
        tauri::async_runtime::spawn(async move {
            let mut last_scan: Option<Instant> = None;
            let mut files = None;
            loop {
                // An editor or an agent changed a factory's file (or added or
                // deleted one): its trigger follows now, and the windows show it.
                let now = super::runner::factories_dir().as_deref().map(super::stamps).unwrap_or_default();
                let changed = files.as_ref().is_some_and(|f| *f != now);
                files = Some(now);
                if changed || last_scan.is_none_or(|s| s.elapsed() >= RESCAN) {
                    me.rescan();
                    last_scan = Some(Instant::now());
                }
                if changed {
                    if let Some(d) = me.app.try_state::<crate::daemon::DaemonState>() {
                        d.server.publish("factory:files", json!({}));
                    }
                }
                me.tick();
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        });
        let me = t.clone();
        tauri::async_runtime::spawn(async move { me.serve().await });
        if let Some(events) = app.try_state::<Arc<crate::events::Events>>() {
            let me = Arc::downgrade(&t);
            events.listen(move |e| {
                if let Some(me) = me.upgrade() {
                    me.on_event(e);
                }
            });
        }
        t
    }

    /// An event on a topic: each factory listening to it (and not paused)
    /// gets a run, the event as its payload. A run's own end doesn't start
    /// its factory again (no loops through `factory/<id>`). What each did is
    /// noted with the event, also when it didn't start (the event console).
    fn on_event(self: &Arc<Self>, e: &crate::events::Event) {
        let text = serde_json::to_string_pretty(&json!({ "topic": e.topic, "source": e.source, "time": e.time, "data": e.data })).unwrap_or_default();
        let mut heard: Vec<(String, Option<&'static str>)> = {
            let entries = self.entries.lock().unwrap();
            entries
                .iter()
                .filter_map(|(id, x)| Some((id.clone(), hears(id, x.trigger.as_ref()?, x.status.paused, &e.topic, &text)?.err())))
                .collect()
        };
        if heard.is_empty() {
            return;
        }
        heard.sort();
        let me = self.clone();
        let (event, why) = (e.id, format!("an event on {}", e.topic));
        // Not on the producer's thread: starting a run reads files.
        tauri::async_runtime::spawn(async move {
            for (factory, not) in heard {
                let (outcome, note, run) = match not {
                    Some(why_not) => (why_not, String::new(), None),
                    None => {
                        let (note, run) = me.fire(&factory, Fired { why: why.clone(), payload: Some(text.clone()), own: true, ..Default::default() });
                        // Its words without "an event on …: ", which the event itself says.
                        let said = note.strip_prefix(&format!("{why}: ")).unwrap_or(&note).to_string();
                        (outcome_of(&said, run.is_some()), said, run)
                    }
                };
                me.note(event, crate::events::Heard { factory, outcome, note, run });
            }
        });
    }

    /// Keep what a factory did with an event, and tell the windows.
    fn note(&self, event: u64, heard: crate::events::Heard) {
        let Some(events) = self.app.try_state::<Arc<crate::events::Events>>() else { return };
        if !events.note(event, heard.clone()) {
            return;
        }
        if let Some(d) = self.app.try_state::<crate::daemon::DaemonState>() {
            d.server.publish("paw:event_heard", json!({ "event": event, "heard": heard }));
        }
    }

    /// Read the factory files again; a changed file starts its trigger afresh.
    pub fn rescan(&self) {
        let found = super::runner::factories_dir().as_deref().map(load_all).unwrap_or_default();
        let mut changed = false;
        {
            let mut entries = self.entries.lock().unwrap();
            let paused = self.paused.lock().unwrap().clone();
            let wants = |x: &Factory| x.runs_here() && (x.trigger.is_some() || repeat_of(x).is_some());
            entries.retain(|id, _| found.iter().any(|f| &f.id == id && f.factory.as_ref().is_some_and(wants)));
            for f in &found {
                let Some(def) = f.factory.as_ref().filter(|d| wants(d)) else { continue };
                let none = Trigger::default();
                let trig = def.trigger.as_ref().unwrap_or(&none);
                // The same trigger (another part of the file changed, like
                // `parallel`): it goes on as it was, schedule and watch included.
                let here = {
                    let d = def.folder.trim();
                    crate::agents::expand_home(if d.is_empty() { "~" } else { d })
                };
                if let Some(e) = entries.get_mut(&f.id) {
                    let same = e.trigger.as_ref() == Some(trig) && e.folder == here && e.status.kinds.iter().any(|k| k == "repeat") == repeat_of(def).is_some();
                    if same {
                        if e.modified != f.modified || e.parallel != def.parallel_runs() {
                            e.modified = f.modified;
                            e.parallel = def.parallel_runs();
                            e.status.parallel = e.parallel;
                            changed = true;
                        }
                        continue;
                    }
                }
                changed = true;
                let folder = {
                    let d = def.folder.trim();
                    crate::agents::expand_home(if d.is_empty() { "~" } else { d })
                };
                let every = trig.every.as_deref().and_then(parse_duration);
                let mut e = Entry { modified: f.modified, trigger: Some(trig.clone()), folder: folder.clone(), parallel: def.parallel_runs(), ..Default::default() };
                let mut old = entries.remove(&f.id);
                // Waiting runs carry over (from disk, when Paw has just started).
                e.queued = match old.as_mut() {
                    Some(o) => std::mem::take(&mut o.queued),
                    None => waiting_path(&f.id).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default(),
                };
                e.status = Status {
                    kinds: [
                        trig.watch.as_ref().map(|_| "watch"),
                        (trig.every.is_some() && trig.watch.is_none()).then_some("every"),
                        trig.at.as_ref().map(|_| "at"),
                        webhook_secret(trig).map(|_| "webhook"),
                        trig.file.as_ref().map(|_| "file"),
                        trig.topic.as_ref().map(|_| "topic"),
                        repeat_of(def).map(|_| "repeat"),
                    ]
                    .into_iter()
                    .flatten()
                    .map(String::from)
                    .collect(),
                    paused: paused.contains(&f.id),
                    last_fired: old.as_ref().and_then(|o| o.status.last_fired),
                    last_note: old.as_ref().map(|o| o.status.last_note.clone()).unwrap_or_default(),
                    webhook: webhook_secret(trig).map(|_| format!("http://127.0.0.1:{}/factories/{}", self.port, f.id)),
                    webhook_secret: webhook_secret(trig).is_some_and(|s| !s.is_empty()),
                    topic: trig.topic.as_ref().map(|t| t.trim().to_string()),
                    watching_file: trig.file.as_ref().map(|p| {
                        let p = p.trim();
                        if p.starts_with('/') || p.starts_with('~') { crate::agents::expand_home(p) } else { folder.join(p) }.to_string_lossy().into_owned()
                    }),
                    ..Default::default()
                };
                if trig.watch.is_some() {
                    e.next_check = Some(Instant::now()); // check right away
                } else if let Some(d) = every {
                    e.next_due = Some(Instant::now() + d);
                }
                if let Some(path) = &e.status.watching_file {
                    e.file_sig = file_signature(Path::new(path));
                    e.next_file_poll = Some(Instant::now() + FILE_POLL);
                }
                entries.insert(f.id.clone(), e);
            }
        }
        if changed {
            self.publish();
        }
    }

    /// Once a second: start what's due.
    fn tick(self: &Arc<Self>) {
        let now = Instant::now();
        let today = local_now();
        let mut fire: Vec<(String, Fired)> = vec![];
        let mut status_changed = false;
        let mut checks: Vec<(String, String, PathBuf)> = vec![];
        {
            let mut entries = self.entries.lock().unwrap();
            for (id, e) in entries.iter_mut() {
                let Some(t) = e.trigger.clone() else { continue };
                // The next `every`/`at` time, for the view.
                let next_every = e.next_due.map(|d| now_ms() + d.saturating_duration_since(now).as_millis() as u64);
                let next_at = t.at.as_deref().and_then(at_times).and_then(|ts| next_at(&ts));
                let next = [next_every, next_at].into_iter().flatten().min();
                if e.status.next != next {
                    e.status.next = next;
                }
                // How many may go at once, and how many wait (for the view).
                let (parallel, waiting) = (e.parallel.max(1), e.queued.len());
                if (e.status.parallel, e.status.waiting) != (parallel, waiting) {
                    (e.status.parallel, e.status.waiting) = (parallel, waiting);
                    status_changed = true;
                }
                if e.status.paused {
                    continue;
                }
                // Fired when there was no room: their turn comes as runs end.
                if !e.queued.is_empty() {
                    let room = e.parallel.max(1).saturating_sub(self.runner.running(id));
                    let n = room.min(e.queued.len());
                    if n > 0 {
                        for f in e.queued.drain(..n) {
                            fire.push((id.clone(), f));
                        }
                        save_waiting(id, &e.queued);
                    }
                }
                if let (Some(cmd), Some(due)) = (&t.watch, e.next_check) {
                    if now >= due && !e.checking {
                        e.checking = true;
                        e.next_check = Some(now + t.every.as_deref().and_then(parse_duration).unwrap_or(Duration::from_secs(60)));
                        checks.push((id.clone(), cmd.clone(), e.folder.clone()));
                    }
                } else if let Some(due) = e.next_due {
                    if now >= due {
                        e.next_due = Some(now + t.every.as_deref().and_then(parse_duration).unwrap_or(Duration::from_secs(3600)));
                        fire.push((id.clone(), Fired { why: format!("every {}", t.every.as_deref().unwrap_or("")), ..Default::default() }));
                    }
                }
                if let Some(times) = t.at.as_deref().and_then(at_times) {
                    let (day, h, m) = today;
                    if let Some((h, m)) = times.into_iter().find(|&(th, tm)| th == h && tm == m) {
                        let key = format!("{day}-{h:02}:{m:02}");
                        if e.fired_at.insert(key) {
                            fire.push((id.clone(), Fired { why: format!("at {h:02}:{m:02}"), ..Default::default() }));
                        }
                    }
                }
                if let (Some(path), Some(poll)) = (e.status.watching_file.clone(), e.next_file_poll) {
                    if now >= poll {
                        e.next_file_poll = Some(now + FILE_POLL);
                        let sig = file_signature(Path::new(&path));
                        if sig != e.file_sig {
                            e.file_sig = sig;
                            e.file_changed = Some(now);
                        } else if e.file_changed.is_some_and(|c| now.duration_since(c) >= FILE_QUIET) {
                            e.file_changed = None;
                            fire.push((id.clone(), Fired { why: "a file change".into(), payload: Some(format!("{path} changed.")), ..Default::default() }));
                        }
                    }
                }
            }
        }
        for (id, cmd, folder) in checks {
            let me = self.clone();
            tauri::async_runtime::spawn(async move {
                let out = tauri::async_runtime::spawn_blocking(move || super::runner::check(&cmd, &folder)).await.unwrap_or_else(|e| (false, e.to_string()));
                let fire = {
                    let mut entries = me.entries.lock().unwrap();
                    let Some(e) = entries.get_mut(&id) else { return };
                    e.checking = false;
                    // fires: each — every success is a new event; else only a change to success.
                    let each = e.trigger.as_ref().and_then(|t| t.fires.as_deref()) == Some("each");
                    let rose = out.0 && (each || e.was_ok != Some(true));
                    e.was_ok = Some(out.0);
                    e.status.last_check = Some(Check { at: now_ms(), ok: out.0, output: out.1.chars().rev().take(400).collect::<String>().chars().rev().collect() });
                    rose && !e.status.paused
                };
                if fire {
                    let own = me.entries.lock().unwrap().get(&id).and_then(|e| e.trigger.as_ref()).and_then(|t| t.fires.as_deref()) == Some("each");
                    me.fire(&id, Fired { why: "its watch".into(), payload: Some(out.1), own, ..Default::default() });
                }
                me.publish();
            });
        }
        for (id, f) in fire {
            self.fire(&id, f);
        }
        if status_changed {
            self.publish();
        }
    }

    /// Is there room for one more run from a trigger?
    fn room(&self, id: &str) -> bool {
        let parallel = self.entries.lock().unwrap().get(id).map_or(1, |e| e.parallel.max(1));
        self.runner.running(id) < parallel
    }

    /// Start a run (if there's room, else it waits its turn); what happened,
    /// and the run's execution id. None and no note: the queue was full.
    fn fire(self: &Arc<Self>, id: &str, f: Fired) -> (String, Option<String>) {
        let why = f.why.clone();
        let (note, run) = if !self.room(id) {
            let max = max_waiting();
            let queued = self.entries.lock().unwrap().get_mut(id).map(|e| {
                let ok = e.enqueue(f, max);
                save_waiting(id, &e.queued);
                e.status.waiting = e.queued.len();
                ok
            });
            if queued == Some(false) {
                (format!("{why}: {max} runs were already queued, so this one was turned away (Settings › General › Queued runs)"), None)
            } else {
                (format!("{why}: runs were going, so this one is queued"), None)
            }
        } else {
            let folder = Some(f.folder).filter(|s| !s.is_empty());
            match self.runner.start(id, &why, f.payload, folder) {
                Ok(run) => (format!("{why}: started a run"), Some(run)),
                Err(e) => (format!("{why}: couldn't start ({e})"), None),
            }
        };
        if let Some(e) = self.entries.lock().unwrap().get_mut(id) {
            e.status.last_fired = Some(now_ms());
            e.status.last_note = note.clone();
        }
        self.publish();
        (note, run)
    }

    pub fn set_paused(&self, id: &str, paused: bool) {
        self.runner.set_paused(id, paused);
        {
            let mut p = self.paused.lock().unwrap();
            if paused {
                p.insert(id.to_string());
            } else {
                p.remove(id);
            }
            if let Some(path) = paused_path() {
                let list: Vec<&String> = p.iter().collect();
                let _ = std::fs::write(path, serde_json::to_string(&list).unwrap_or_default());
            }
        }
        if let Some(e) = self.entries.lock().unwrap().get_mut(id) {
            e.status.paused = paused;
            if !paused {
                // Coming back: a watch looks again now; `every` counts afresh.
                e.was_ok = None;
                if e.trigger.as_ref().is_some_and(|t| t.watch.is_some()) {
                    e.next_check = Some(Instant::now());
                } else if let Some(d) = e.trigger.as_ref().and_then(|t| t.every.as_deref()).and_then(parse_duration) {
                    e.next_due = Some(Instant::now() + d);
                }
            }
        }
        self.publish();
    }

    pub fn status(&self) -> Value {
        let entries = self.entries.lock().unwrap();
        let map: serde_json::Map<String, Value> = entries.iter().map(|(id, e)| (id.clone(), serde_json::to_value(&e.status).unwrap_or(Value::Null))).collect();
        json!({ "port": self.port, "server_error": *self.server.lock().unwrap(), "factories": map })
    }

    fn publish(&self) {
        if let Some(d) = self.app.try_state::<crate::daemon::DaemonState>() {
            d.server.publish("factory:triggers", json!({ "triggers": self.status() }));
        }
    }

    // ---------- the webhook ----------

    async fn serve(self: Arc<Self>) {
        let listener = match tokio::net::TcpListener::bind(("127.0.0.1", self.port)).await {
            Ok(l) => l,
            Err(e) => {
                *self.server.lock().unwrap() = Some(format!("Webhooks can't listen on port {}: {e}", self.port));
                return;
            }
        };
        loop {
            let Ok((stream, _)) = listener.accept().await else { continue };
            let me = self.clone();
            tauri::async_runtime::spawn(async move {
                let _ = tokio::time::timeout(Duration::from_secs(15), me.handle(stream)).await;
            });
        }
    }

    async fn handle(self: &Arc<Self>, mut stream: tokio::net::TcpStream) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut buf = Vec::new();
        let mut chunk = [0u8; 8192];
        // Headers, then as much body as Content-Length says.
        let head_end = loop {
            match stream.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break i + 4;
            }
            if buf.len() > 64 * 1024 {
                return;
            }
        };
        let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
        let mut lines = head.lines();
        let mut first = lines.next().unwrap_or("").split_whitespace();
        let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
        let headers: HashMap<String, String> =
            lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string())).collect();
        let length: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
        let (code, body) = if length > BODY_LIMIT {
            (413, json!({ "error": "The body is too large (1 MB at most)." }))
        } else {
            while buf.len() < head_end + length {
                match stream.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                }
            }
            let body = String::from_utf8_lossy(&buf[head_end..(head_end + length).min(buf.len())]).into_owned();
            self.route(method, target, &headers, body)
        };
        let text = body.to_string();
        let reason = match code {
            202 => "Accepted",
            200 => "OK",
            400 => "Bad Request",
            401 => "Unauthorized",
            404 => "Not Found",
            405 => "Method Not Allowed",
            409 => "Conflict",
            429 => "Too Many Requests",
            413 => "Payload Too Large",
            _ => "Error",
        };
        let reply = format!("HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len());
        let _ = stream.write_all(reply.as_bytes()).await;
        let _ = stream.shutdown().await;
    }

    fn route(self: &Arc<Self>, method: &str, target: &str, headers: &HashMap<String, String>, body: String) -> (u16, Value) {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
        // POST /events/<topic>: send an event (the body: JSON, or text); GET /events: the recent ones.
        if parts.first() == Some(&"events") {
            let Some(events) = self.app.try_state::<Arc<crate::events::Events>>() else {
                return (500, json!({ "error": "Events aren't running." }));
            };
            let topic = parts[1..].join("/");
            if method == "GET" {
                let pattern = if topic.is_empty() { "*".to_string() } else { topic };
                return (200, json!({ "events": events.recent(&pattern, 100), "topics": events.topics() }));
            }
            if method != "POST" {
                return (405, json!({ "error": "Use POST /events/<topic>." }));
            }
            let data = serde_json::from_str::<Value>(&body).unwrap_or_else(|_| Value::String(body.clone()));
            return match events.emit(&topic, "http", data) {
                Ok(ev) => (202, json!({ "id": ev.id })),
                Err(e) if e.contains("in a minute") => (429, json!({ "error": e })),
                Err(e) => (400, json!({ "error": e })),
            };
        }
        if parts.first() != Some(&"factories") {
            return (404, json!({ "error": "Use POST /factories/<id> or POST /events/<topic>." }));
        }
        let Some(id) = parts.get(1).filter(|id| valid_id(id)) else {
            // GET /factories: which factories take webhooks.
            let entries = self.entries.lock().unwrap();
            let ids: Vec<&String> = entries.iter().filter(|(_, e)| e.status.webhook.is_some()).map(|(id, _)| id).collect();
            return (200, json!({ "factories": ids }));
        };
        if method != "POST" {
            return (405, json!({ "error": "Use POST." }));
        }
        // POST /factories/<id>/signal/<node>[?run=<run>]: resume the runs
        // waiting at that node (a wait node with `webhook`).
        if parts.get(2) == Some(&"signal") {
            let Some(node) = parts.get(3).filter(|n| !n.is_empty()) else {
                return (404, json!({ "error": "Use POST /factories/<id>/signal/<node>." }));
            };
            let q = |k: &str| query.split('&').find_map(|kv| kv.strip_prefix(&format!("{k}="))).map(url_decode);
            let token = headers.get("x-paw-token").cloned().or_else(|| q("token"));
            let payload = (!body.trim().is_empty()).then_some(body);
            return match self.runner.signal(id, node, q("run").as_deref(), token.as_deref(), payload) {
                Ok(runs) => (200, json!({ "resumed": runs })),
                Err((code, e)) => (code, json!({ "error": e })),
            };
        }
        let secret = {
            let entries = self.entries.lock().unwrap();
            match entries.get(*id).and_then(|e| e.trigger.as_ref()).and_then(webhook_secret) {
                Some(s) => s,
                None => return (404, json!({ "error": format!("No factory “{id}” takes webhooks (give it trigger: webhook: true).") })),
            }
        };
        if !secret.is_empty() {
            let given = headers.get("x-paw-token").cloned().or_else(|| {
                query.split('&').find_map(|kv| kv.strip_prefix("token=")).map(str::to_string)
            });
            if given.as_deref() != Some(secret.as_str()) {
                return (401, json!({ "error": "Wrong or missing token (X-Paw-Token header, or ?token=)." }));
            }
        }
        if self.entries.lock().unwrap().get(*id).is_some_and(|e| e.status.paused) {
            return (409, json!({ "error": "This factory's trigger is paused." }));
        }
        // The project folder this run works in, if the caller names one.
        let folder = headers
            .get("x-paw-folder")
            .cloned()
            .or_else(|| query.split('&').find_map(|kv| kv.strip_prefix("folder=")).map(url_decode))
            .map(|f| f.trim().to_string())
            .unwrap_or_default();
        if !folder.is_empty() && !crate::agents::expand_home(&folder).is_dir() {
            return (400, json!({ "error": format!("The folder doesn't exist: {folder}") }));
        }
        let payload = (!body.trim().is_empty()).then_some(body);
        match self.fire(id, Fired { why: "its webhook".into(), payload, folder, own: true }) {
            (_, Some(run)) => (202, json!({ "run": run })),
            (note, None) if note.contains("couldn't start") => (500, json!({ "error": note })),
            (note, None) if note.contains("turned away") => (429, json!({ "error": "Too many runs are queued; try again later." })),
            _ => (202, json!({ "queued": true })),
        }
    }

}

/// Does this factory's trigger take an event on `topic` (its JSON: `text`)?
/// None: it doesn't listen to the topic. Err: it does, and why this one
/// starts nothing (see `events::Heard::outcome`).
fn hears(id: &str, t: &Trigger, paused: bool, topic: &str, text: &str) -> Option<Result<(), &'static str>> {
    if !crate::events::matches(t.topic.as_deref()?.trim(), topic) {
        return None;
    }
    let picks = |m: &str| regex::RegexBuilder::new(m).case_insensitive(true).build().is_ok_and(|r| r.is_match(text));
    Some(if topic == format!("factory/{id}") {
        Err("own")
    } else if paused {
        Err("paused")
    } else if !t.matches.as_deref().map_or(true, picks) {
        Err("no_match")
    } else {
        Ok(())
    })
}

/// What `fire` did, by what it said.
fn outcome_of(note: &str, started: bool) -> &'static str {
    match note {
        _ if started => "started",
        n if n.contains("turned away") => "refused",
        n if n.contains("couldn't start") => "failed",
        _ => "queued",
    }
}

/// Keep a factory's waiting runs on disk (none: no file).
fn save_waiting(id: &str, queued: &[Fired]) {
    let Some(p) = waiting_path(id) else { return };
    if queued.is_empty() {
        let _ = std::fs::remove_file(p);
    } else if let Ok(text) = serde_json::to_string(queued) {
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, text);
    }
}

/// `%xx` and `+` in a query value.
fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => match std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                Some(x) => {
                    out.push(x);
                    i += 2;
                }
                None => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_values_are_decoded() {
        assert_eq!(url_decode("~%2FDeveloper%2Fmy+app"), "~/Developer/my app");
        assert_eq!(url_decode("100%"), "100%");
        assert_eq!(url_decode("a%zzb"), "a%zzb");
    }

    #[test]
    fn a_listening_factory_says_why_an_event_starts_nothing() {
        let t = Trigger { topic: Some(" team/* ".into()), matches: Some("deploy|incident".into()), ..Default::default() };
        let hears = |paused, topic: &str, text: &str| hears("ops", &t, paused, topic, text);
        assert_eq!(hears(false, "slack", "deploy"), None, "another topic");
        assert_eq!(hears(false, "team/alerts", "A DEPLOY failed"), Some(Ok(())));
        assert_eq!(hears(false, "team/alerts", "lunch?"), Some(Err("no_match")));
        assert_eq!(hears(true, "team/alerts", "deploy"), Some(Err("paused")));
        let all = Trigger { topic: Some("*".into()), ..Default::default() };
        assert_eq!(super::hears("ops", &all, false, "factory/ops", ""), Some(Err("own")), "no loop through its own end");
        assert_eq!(super::hears("ops", &all, false, "factory/other", ""), Some(Ok(())));
        assert_eq!(super::hears("ops", &Trigger { every: Some("1h".into()), ..Default::default() }, false, "slack", ""), None);
        assert_eq!(outcome_of("started a run", true), "started");
        assert_eq!(outcome_of("runs were going, so this one is queued", false), "queued");
        assert_eq!(outcome_of("20 runs were already queued, so this one was turned away (Settings › General › Queued runs)", false), "refused");
        assert_eq!(outcome_of("couldn't start (no such folder)", false), "failed");
    }

    #[test]
    fn events_with_content_all_wait_and_schedules_merge() {
        let mut e = Entry::default();
        let ev = |why: &str, folder: &str, own: bool| Fired { why: why.into(), folder: folder.into(), own, ..Default::default() };
        assert!(e.enqueue(ev("tick", "a", false), 5));
        assert!(e.enqueue(ev("tick 2", "a", false), 5), "a schedule stands in for its earlier event");
        assert!(e.enqueue(ev("query 1", "", true), 5));
        assert!(e.enqueue(ev("query 2", "", true), 5), "each webhook body waits, same folder or not");
        assert!(e.enqueue(ev("tick", "b", false), 5));
        assert_eq!(e.queued.iter().map(|f| f.why.as_str()).collect::<Vec<_>>(), ["tick 2", "query 1", "query 2", "tick"]);
        assert!(e.enqueue(ev("query 3", "", true), 5));
        assert!(!e.enqueue(ev("query 4", "", true), 5), "full: turned away");
        assert!(e.enqueue(ev("tick 3", "a", false), 5), "a merge needs no room");
        assert!(e.enqueue(ev("query 5", "", true), 0), "0: no limit");
    }

    #[test]
    fn next_at_is_within_a_day() {
        let n = next_at(&[(0, 0), (12, 0)]).unwrap();
        let now = now_ms();
        assert!(n > now && n <= now + 24 * 3600 * 1000);
    }

    #[test]
    fn a_folder_signature_changes_when_a_file_does() {
        let d = std::env::temp_dir().join(format!("paw-trig-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        let a = file_signature(&d).unwrap();
        std::fs::write(d.join("sub/new.txt"), "x").unwrap();
        let b = file_signature(&d).unwrap();
        std::fs::remove_dir_all(&d).ok();
        assert_ne!(a, b);
    }
}
