//! Topics: events that producers send and consumers hear, in the background
//! process (the daemon).
//!
//! - Producers: plugins (`paw.events.emit(topic, data)`), anything on this Mac
//!   (`POST http://127.0.0.1:<port>/events/<topic>`, the webhook port), and Paw
//!   itself (`factory/<id>` when one of its runs ends).
//! - Consumers: factories (`trigger: { topic: slack }` starts a run per event,
//!   the event as its payload), plugins (`paw.events.on(topic, fn)`), and the
//!   windows (`paw:event`).
//!
//! A topic is a name like `slack` or `scraper/team-chat`; a consumer's pattern
//! is a topic, `slack/*` (anything under it, and `slack` itself) or `*`.
//! Events aren't stored on disk: the newest ones are kept in memory for
//! `recent`, and a consumer that isn't there when one comes doesn't get it.
//! With each, what the factories listening to it did (`Heard`) is kept for the
//! event console (`history`, ui/events.js).

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Events kept in memory, all topics together.
pub const KEEP: usize = 500;
/// An event's data as JSON text, at most.
pub const DATA_LIMIT: usize = 64 * 1024;
/// Per producer: at most this many events in RATE_WINDOW (a loop can't flood).
const RATE: usize = 300;
const RATE_WINDOW: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Event {
    /// Numbered from 1 since the background process started.
    pub id: u64,
    pub topic: String,
    /// Who sent it: `plugin:<id>`, `http`, `paw`, `user` (/event).
    pub source: String,
    /// When (ms since the epoch).
    pub time: u64,
    pub data: Value,
}

/// What a factory listening to an event's topic did with it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Heard {
    pub factory: String,
    /// `started`, `queued`, `refused` (its queue is full), `failed` (the run
    /// couldn't start), `paused`, `no_match` (its `match`), or `own` (the end
    /// of its own run).
    pub outcome: &'static str,
    /// More about it, in words ("" if there's nothing to add).
    pub note: String,
    /// The run it started.
    pub run: Option<String>,
}

/// An event with what came of it, as the event console shows it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Past {
    #[serde(flatten)]
    pub event: Event,
    pub heard: Vec<Heard>,
}

type Listener = Box<dyn Fn(&Event) + Send + Sync>;

#[derive(Default)]
pub struct Events {
    seq: Mutex<u64>,
    recent: Mutex<VecDeque<Past>>,
    sent: Mutex<HashMap<String, VecDeque<Instant>>>,
    listeners: Mutex<Vec<Arc<Listener>>>,
}

/// A topic: 1–100 of a-z, 0-9, `.`, `_`, `-`, in parts split by `/`.
pub fn valid_topic(t: &str) -> bool {
    !t.is_empty()
        && t.len() <= 100
        && t.split('/').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-')))
}

/// A consumer's pattern: a topic, `<topic>/*` or `*`.
pub fn valid_pattern(p: &str) -> bool {
    p == "*" || valid_topic(p.strip_suffix("/*").unwrap_or(p))
}

/// Does the pattern take this topic? `slack/*` takes `slack` and `slack/x/y`.
pub fn matches(pattern: &str, topic: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    match pattern.strip_suffix("/*") {
        Some(base) => topic == base || topic.strip_prefix(base).is_some_and(|r| r.starts_with('/')),
        None => pattern == topic,
    }
}

impl Events {
    /// Hear every event (factories' triggers do).
    pub fn listen(&self, f: impl Fn(&Event) + Send + Sync + 'static) {
        self.listeners.lock().unwrap().push(Arc::new(Box::new(f)));
    }

    /// Send an event: the listeners hear it, then it's kept for `recent`.
    /// Returns it, or why it was refused.
    pub fn emit(&self, topic: &str, source: &str, data: Value) -> Result<Event, String> {
        let topic = topic.trim();
        if !valid_topic(topic) {
            return Err(format!("“{topic}” isn't a topic: lowercase letters, digits, . _ - in parts split by / (like slack or scraper/team-chat)"));
        }
        if data.to_string().len() > DATA_LIMIT {
            return Err(format!("The event's data is too large ({} KB at most)", DATA_LIMIT / 1024));
        }
        {
            let mut sent = self.sent.lock().unwrap();
            let q = sent.entry(source.to_string()).or_default();
            let now = Instant::now();
            while q.front().is_some_and(|t| now.duration_since(*t) > RATE_WINDOW) {
                q.pop_front();
            }
            if q.len() >= RATE {
                return Err(format!("{source} sent {RATE} events in a minute; wait a little"));
            }
            q.push_back(now);
        }
        let id = {
            let mut s = self.seq.lock().unwrap();
            *s += 1;
            *s
        };
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let ev = Event { id, topic: topic.to_string(), source: source.to_string(), time, data };
        {
            let mut r = self.recent.lock().unwrap();
            r.push_back(Past { event: ev.clone(), heard: vec![] });
            while r.len() > KEEP {
                r.pop_front();
            }
        }
        // Outside the locks: a listener may emit in turn.
        let listeners: Vec<Arc<Listener>> = self.listeners.lock().unwrap().clone();
        for l in listeners {
            l(&ev);
        }
        Ok(ev)
    }

    /// The newest events on a pattern (`*`: all), oldest first.
    pub fn recent(&self, pattern: &str, limit: usize) -> Vec<Event> {
        let r = self.recent.lock().unwrap();
        let mut out: Vec<Event> = r.iter().rev().map(|p| &p.event).filter(|e| matches(pattern, &e.topic)).take(limit).cloned().collect();
        out.reverse();
        out
    }

    /// Note what a factory did with an event. False when it's no longer kept.
    pub fn note(&self, id: u64, heard: Heard) -> bool {
        let mut r = self.recent.lock().unwrap();
        match r.iter_mut().rev().find(|p| p.event.id == id) {
            Some(p) => {
                p.heard.push(heard);
                true
            }
            None => false,
        }
    }

    /// Every event kept, oldest first, each with what came of it.
    pub fn history(&self) -> Vec<Past> {
        self.recent.lock().unwrap().iter().cloned().collect()
    }

    /// The topics seen lately, with how many events each and the newest's time.
    pub fn topics(&self) -> Value {
        let r = self.recent.lock().unwrap();
        let mut m: HashMap<&str, (usize, u64)> = HashMap::new();
        for e in r.iter().map(|p| &p.event) {
            let x = m.entry(&e.topic).or_default();
            x.0 += 1;
            x.1 = x.1.max(e.time);
        }
        let mut v: Vec<Value> = m.into_iter().map(|(t, (n, last))| json!({ "topic": t, "events": n, "last": last })).collect();
        v.sort_by(|a, b| a["topic"].as_str().cmp(&b["topic"].as_str()));
        Value::Array(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topics_and_patterns() {
        assert!(valid_topic("slack") && valid_topic("scraper/team-chat") && valid_topic("factory/a_b.c"));
        assert!(!valid_topic("") && !valid_topic("Slack") && !valid_topic("a//b") && !valid_topic("/a") && !valid_topic("a b"));
        assert!(valid_pattern("*") && valid_pattern("slack/*") && !valid_pattern("sl*ck"));
        assert!(matches("slack", "slack") && !matches("slack", "slack/x"));
        assert!(matches("slack/*", "slack") && matches("slack/*", "slack/x/y") && !matches("slack/*", "slacker"));
        assert!(matches("*", "anything/at/all"));
    }

    #[test]
    fn listeners_hear_and_recent_keeps() {
        let ev = Events::default();
        let heard = Arc::new(Mutex::new(vec![]));
        let h = heard.clone();
        ev.listen(move |e| h.lock().unwrap().push(e.topic.clone()));
        ev.emit("slack", "test", json!({ "text": "hi" })).unwrap();
        ev.emit("github/pr", "test", json!(1)).unwrap();
        assert!(ev.emit("Bad Topic", "test", json!(1)).is_err());
        assert_eq!(*heard.lock().unwrap(), ["slack", "github/pr"]);
        assert_eq!(ev.recent("github/*", 10).len(), 1);
        assert_eq!(ev.recent("*", 1)[0].topic, "github/pr");
        assert!(ev.emit("x", "test", json!("y".repeat(DATA_LIMIT))).is_err());
    }

    #[test]
    fn history_tells_what_came_of_an_event() {
        let ev = Events::default();
        let a = ev.emit("slack", "test", json!(1)).unwrap().id;
        let b = ev.emit("slack", "test", json!(2)).unwrap().id;
        let heard = Heard { factory: "triage".into(), outcome: "started", note: String::new(), run: Some("r1".into()) };
        assert!(ev.note(a, heard.clone()));
        assert!(!ev.note(99, heard.clone()), "not an event that's kept");
        let h = ev.history();
        assert_eq!((h[0].event.id, h[1].event.id), (a, b), "oldest first");
        assert_eq!((h[0].heard.clone(), h[1].heard.len()), (vec![heard], 0));
        let v = serde_json::to_value(&h[0]).unwrap();
        assert_eq!((v["topic"].as_str(), v["heard"][0]["run"].as_str()), (Some("slack"), Some("r1")));
        // Plugins and GET /events see the event alone.
        assert!(serde_json::to_value(&ev.recent("*", 1)).unwrap()[0].get("heard").is_none());
    }

    #[test]
    fn a_flood_is_refused() {
        let ev = Events::default();
        for _ in 0..RATE {
            ev.emit("x", "loop", json!(1)).unwrap();
        }
        assert!(ev.emit("x", "loop", json!(1)).unwrap_err().contains("in a minute"));
        assert!(ev.emit("x", "other", json!(1)).is_ok(), "per producer");
    }
}
