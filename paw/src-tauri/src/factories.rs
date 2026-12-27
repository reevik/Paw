//! Factories: pipelines of agent nodes, described in YAML files in
//! `~/.paw/factories/<id>.yaml`, run by the background process.
//!
//! A factory's nodes form a graph through `needs`: nodes that don't need each
//! other run side by side, a node with several inputs waits for all of them
//! (`join: all`) or the first (`join: any`), and `when` makes a branch (the node
//! runs only if an earlier node's answer matches). A `wait` node holds the run
//! until something happens: a command succeeds, you approve, a file changes,
//! its webhook is called, a time of day comes (see [`Wait`]); triggers start
//! runs, wait nodes resume them. Each agent node runs Paw Agent with its own model,
//! skills, built-in tools and MCP servers.
//!
//! This file reads and checks factory files; `runner` (below) runs them.

use crate::paw_agent::sandbox::Policy;
pub use harness::Harness;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub mod harness;
pub mod node_edit;
pub mod runner;
pub mod to_substrate;
pub mod triggers;

/// The tools Paw Agent has built in; a node may name a subset.
pub const BUILTIN_TOOLS: &[&str] = &["read", "edit", "write", "search", "list", "shell"];
pub const MAX_NODES: usize = 40;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Factory {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// The folder the nodes work in (default: home).
    #[serde(default)]
    pub folder: String,
    /// The model nodes run on unless they name one ("provider/model").
    #[serde(default)]
    pub model: String,
    /// Approval level for nodes that change files (default: auto).
    #[serde(default)]
    pub approval: String,
    /// What starts a run besides Run a task (schedule, watch, webhook, file).
    #[serde(default)]
    pub trigger: Option<Trigger>,
    /// Start again when a run finishes: `true`, or `{ after: 10s, on_failure: continue }`.
    #[serde(default)]
    pub repeat: Option<Repeat>,
    /// How many runs triggers and repeat may have going at once (default 1).
    /// Run a task always starts one.
    #[serde(default)]
    pub parallel: Option<u32>,
    /// Its nodes' sandbox: on, with what it says over Settings' policy
    /// (`write`, `run`, `network`); `enabled: false` turns it off.
    #[serde(default)]
    pub sandbox: Option<crate::paw_agent::sandbox::Spec>,
    /// Where it runs: `local` (this computer) or `substrate` (a cluster).
    #[serde(default)]
    pub runs_on: RunsOn,
    /// On Substrate: the repository its nodes work on, instead of `folder`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<Project>,
    /// What its nodes' sandboxes have on a cluster (`harness.rs`). On this
    /// computer nodes use what's installed, so it says nothing here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<Harness>,
    pub nodes: Vec<Node>,
}

/// Where a factory runs.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RunsOn {
    /// This computer, with what's installed on it.
    #[default]
    Local,
    /// A Kubernetes cluster with Agent Substrate: each node in a sandbox with a harness.
    Substrate,
}

/// The project of a factory on Substrate: a Git repository its nodes get a copy of.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Project {
    /// Its address (`https://github.com/you/app.git`).
    pub git: String,
    /// The branch to start from; left out: the repository's own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub branch: String,
    /// Push a finished run's result as `paw/<run>`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub push: bool,
}

impl Project {
    fn check(&self) -> Result<(), String> {
        let bad = |s: &str| s.starts_with('-') || s.chars().any(|c| c.is_whitespace() || c.is_control());
        if self.git.trim().is_empty() || bad(&self.git) || !(self.git.contains("://") || self.git.contains('/')) {
            return Err(format!("The project's git “{}” isn't an address like https://github.com/you/app.git.", self.git));
        }
        if self.git.split_once("://").is_some_and(|(_, r)| r.split('/').next().unwrap_or("").contains('@')) && !self.git.starts_with("ssh://") {
            return Err("The project's address has a sign-in in it. Leave it out: the cluster adds the ones in secrets.".into());
        }
        if bad(&self.branch) {
            return Err(format!("The project's branch “{}” can't be one.", self.branch));
        }
        Ok(())
    }
}

pub const PARALLEL_MAX: u32 = 20;

impl Factory {
    /// Does it run where this program is? Paw's own runs those of this
    /// computer; the operator in a cluster runs all it has.
    pub fn runs_here(&self) -> bool {
        self.runs_on == RunsOn::Local || crate::paw_agent::OWN_FOLDERS
    }

    /// A node's sandbox: its own section over the factory's, over Settings'.
    /// None: neither says anything, so Settings' as it is.
    pub fn sandbox_for(&self, node: &Node, settings: impl FnOnce() -> Policy) -> Option<Policy> {
        if self.sandbox.is_none() && node.sandbox.is_none() {
            return None;
        }
        Some([&self.sandbox, &node.sandbox].into_iter().flatten().fold(settings(), |p, s| s.over(&p)))
    }
    /// What a node's sandbox on a cluster has: its own harness over the factory's.
    #[allow(dead_code)] // for the cluster's operator, and before deploying there
    pub fn harness_for(&self, node: &Node) -> Harness {
        [&self.harness, &node.harness].into_iter().flatten().fold(Harness::default(), |base, h| h.over(&base))
    }
    /// Runs triggers may have going at once.
    pub fn parallel_runs(&self) -> usize {
        self.parallel.unwrap_or(1).clamp(1, PARALLEL_MAX) as usize
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Repeat {
    On(bool),
    With(RepeatOpts),
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RepeatOpts {
    /// Wait this long before the next run (at least 5s).
    #[serde(default)]
    pub after: Option<String>,
    /// stop (the default): a failed run ends the loop; continue: it goes on.
    #[serde(default)]
    pub on_failure: Option<String>,
}

pub const MIN_REPEAT: Duration = Duration::from_secs(5);

/// (how long to wait before the next run, go on after a failed run) when the factory repeats.
pub fn repeat_of(f: &Factory) -> Option<(Duration, bool)> {
    match f.repeat.as_ref()? {
        Repeat::On(false) => None,
        Repeat::On(true) => Some((MIN_REPEAT, false)),
        Repeat::With(o) => Some((
            o.after.as_deref().and_then(parse_duration).unwrap_or(MIN_REPEAT).max(MIN_REPEAT),
            o.on_failure.as_deref() == Some("continue"),
        )),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    /// Run every so often ("15m", "1h").
    #[serde(default)]
    pub every: Option<String>,
    /// Run at a time of day ("09:00").
    #[serde(default)]
    pub at: Option<String>,
    /// A command checked every `every`; the run starts when it succeeds.
    #[serde(default)]
    pub watch: Option<String>,
    /// change (default): a run when the watch starts succeeding; each: on every
    /// success (for a check that succeeds once per new event, like a new commit).
    #[serde(default)]
    pub fires: Option<String>,
    /// Start when something posts to the local webhook (true, or a secret).
    #[serde(default)]
    pub webhook: Option<serde_yaml::Value>,
    /// Start when a file or folder changes.
    #[serde(default)]
    pub file: Option<String>,
    /// Start a run for each event on this topic (`slack`, `slack/*`, `*`),
    /// the event as the payload. A plugin, a POST to /events/<topic> or Paw
    /// (`factory/<id>` when a run ends) sends them.
    #[serde(default)]
    pub topic: Option<String>,
    /// With topic: only events whose JSON matches this regex (case-insensitive).
    #[serde(default, rename = "match")]
    pub matches: Option<String>,
}

/// What a wait node waits until. `wait: "<command>"`: the command succeeds
/// (checked every `every`). `wait: { approval | file | webhook | at | command }`:
/// that happens. Only what happens while the node waits counts: an event from
/// before, or once it went on, is ignored.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Wait {
    Command(String),
    Until(WaitFor),
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WaitFor {
    /// Until this command succeeds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Until you approve in Paw; what you're asked (may be empty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
    /// Until this file, or anything in this folder, changes (relative to the run's folder).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Until something posts to `/factories/<id>/signal/<node>` (true, or a secret).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webhook: Option<serde_yaml::Value>,
    /// Until this time of day ("09:00", or several: "09:00, 17:30").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

/// A wait node's wait, checked.
#[derive(Debug, Clone, PartialEq)]
pub enum WaitKind {
    Command(String),
    Approval(String),
    File(String),
    /// Its secret ("": none).
    Webhook(String),
    At(Vec<(u32, u32)>),
}

impl Wait {
    pub fn kind(&self) -> Result<WaitKind, String> {
        let w = match self {
            Wait::Command(c) if c.trim().is_empty() => return Err("its wait command is empty.".into()),
            Wait::Command(c) => return Ok(WaitKind::Command(c.trim().to_string())),
            Wait::Until(w) => w,
        };
        let mut kinds = vec![];
        if let Some(c) = &w.command {
            kinds.push(if c.trim().is_empty() { Err("its wait command is empty.".to_string()) } else { Ok(WaitKind::Command(c.trim().to_string())) });
        }
        if let Some(a) = &w.approval {
            kinds.push(Ok(WaitKind::Approval(a.trim().to_string())));
        }
        if let Some(f) = &w.file {
            kinds.push(if f.trim().is_empty() { Err("its wait file is empty.".to_string()) } else { Ok(WaitKind::File(f.trim().to_string())) });
        }
        if let Some(h) = &w.webhook {
            kinds.push(match h {
                serde_yaml::Value::Bool(true) => Ok(WaitKind::Webhook(String::new())),
                serde_yaml::Value::String(s) if !s.trim().is_empty() => Ok(WaitKind::Webhook(s.trim().to_string())),
                _ => Err("its wait webhook is true, or a secret.".to_string()),
            });
        }
        if let Some(t) = &w.at {
            kinds.push(at_times(t).map(WaitKind::At).ok_or_else(|| format!("its wait time “{t}” isn't like 09:00 (or 09:00, 17:30).")));
        }
        match kinds.len() {
            0 => Err("its wait says what to wait for: command, approval, file, webhook or at.".into()),
            1 => kinds.pop().unwrap(),
            _ => Err("its wait waits for one thing: command, approval, file, webhook or at.".into()),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Join {
    #[default]
    All,
    Any,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct When {
    /// The node whose answer decides.
    pub from: String,
    /// Run when the answer matches this (a regular expression, case-insensitive).
    #[serde(default)]
    pub matches: Option<String>,
    /// Run when the answer doesn't match this.
    #[serde(default)]
    pub not_matches: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: String,
    #[serde(default)]
    pub title: String,
    /// What the node is for (shown beside the graph).
    #[serde(default)]
    pub description: String,
    /// The instructions the agent gets.
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub needs: Vec<String>,
    #[serde(default)]
    pub join: Join,
    #[serde(default)]
    pub when: Option<When>,
    #[serde(default)]
    pub model: String,
    /// false: the node only reads (Paw Agent's read-only level).
    #[serde(default = "yes")]
    pub edits: bool,
    #[serde(default)]
    pub approval: String,
    /// The node's own sandbox: what it says over the factory's (else over
    /// Settings'); on, unless `enabled: false`. Unset: the factory's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<crate::paw_agent::sandbox::Spec>,
    /// The node's own harness: what it says over the factory's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<Harness>,
    /// Skills the node may use (by name); unset: all of them.
    #[serde(default)]
    pub skills: Option<Vec<String>>,
    /// Built-in tools the node may use; unset: all of them.
    #[serde(default)]
    pub tools: Option<Vec<String>>,
    /// MCP servers the node may use (by name); unset: all that are on.
    #[serde(default)]
    pub mcp: Option<Vec<String>>,
    /// A wait node: what it holds the run until (a command succeeds, or an
    /// event: your approval, a file changing, its webhook, a time of day).
    #[serde(default)]
    pub wait: Option<Wait>,
    /// How often a wait node checks (default 30s).
    #[serde(default)]
    pub every: Option<String>,
    /// Give up after this long (wait nodes, and agent nodes' turns).
    #[serde(default)]
    pub timeout: Option<String>,
    /// Send the run back to an earlier node until this node's answer meets a
    /// condition, for at most `max` rounds.
    #[serde(default, rename = "loop")]
    pub repeat_until: Option<Loop>,
    /// When it's done, the run waits for you to approve its answer (you may
    /// edit it first) or reject it (with a loop: another round with your
    /// feedback; without one, the run stops).
    #[serde(default)]
    pub approve: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Loop {
    /// The node the run goes back to (this one, or one it needs).
    pub back_to: String,
    /// The loop ends when this node's answer matches (or doesn't match) this.
    /// A node with `approve` may leave it out: then you decide each round.
    #[serde(default)]
    pub until: Option<Until>,
    /// At most this many rounds, the first one included (default 3).
    #[serde(default)]
    pub max: Option<u32>,
    /// When the last round still doesn't meet it: fail (default) or continue.
    #[serde(default)]
    pub on_max: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Until {
    #[serde(default)]
    pub matches: Option<String>,
    #[serde(default)]
    pub not_matches: Option<String>,
}

pub const LOOP_MAX: u32 = 20;

impl Loop {
    pub fn max_rounds(&self) -> u32 {
        self.max.unwrap_or(3).clamp(1, LOOP_MAX)
    }
    /// Does the answer end the loop? (Without `until`: yes; you decide.)
    pub fn done(&self, answer: &str) -> bool {
        let Some(u) = &self.until else { return true };
        when_holds(&When { from: String::new(), matches: u.matches.clone(), not_matches: u.not_matches.clone() }, answer)
    }
}

/// The nodes a loop runs again: `back_to`, `node`, and every node on a path
/// between them (`back_to` .. `node`), in the factory's order.
pub fn loop_region(nodes: &[Node], back_to: &str, node: &str) -> Vec<String> {
    if back_to == node {
        return vec![node.to_string()];
    }
    let up = ancestors(nodes, node);
    let mut out = vec![];
    for n in nodes {
        let between = n.id == back_to || n.id == node || (up.contains(&n.id) && ancestors(nodes, &n.id).contains(back_to));
        if between {
            out.push(n.id.clone());
        }
    }
    out
}

fn yes() -> bool {
    true
}

impl Node {
    pub fn is_wait(&self) -> bool {
        self.wait.is_some()
    }
    /// Does it run something: an agent, or a command it waits for? On a
    /// cluster it has a sandbox then.
    pub fn works(&self) -> bool {
        self.wait.as_ref().is_none_or(|w| matches!(w.kind(), Ok(WaitKind::Command(_))))
    }
    pub fn label(&self) -> &str {
        if self.title.trim().is_empty() { &self.id } else { self.title.trim() }
    }
}

/// "30s", "2m", "1h", "1h30m", "90" (seconds).
pub fn parse_duration(s: &str) -> Option<Duration> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(n) = s.parse::<u64>() {
        return Some(Duration::from_secs(n));
    }
    let (mut total, mut num) = (0u64, String::new());
    for c in s.chars() {
        if c.is_ascii_digit() {
            num.push(c);
            continue;
        }
        let n: u64 = num.parse().ok()?;
        num.clear();
        total += n * match c {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            'd' => 86_400,
            _ => return None,
        };
    }
    if !num.is_empty() {
        return None;
    }
    (total > 0).then(|| Duration::from_secs(total))
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn regex(pattern: &str) -> Result<regex::Regex, String> {
    regex::RegexBuilder::new(pattern).case_insensitive(true).build().map_err(|e| e.to_string())
}

/// Does `when` let its node run, given the answer of `when.from`?
pub fn when_holds(when: &When, answer: &str) -> bool {
    let yes = when.matches.as_deref().map_or(true, |p| regex(p).is_ok_and(|r| r.is_match(answer)));
    let no = when.not_matches.as_deref().is_some_and(|p| regex(p).is_ok_and(|r| r.is_match(answer)));
    yes && !no
}

/// Nodes in an order where each comes after what it needs (None: a circle).
pub fn topo_order(nodes: &[Node]) -> Option<Vec<usize>> {
    let index: HashMap<&str, usize> = nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    let mut state = vec![0u8; nodes.len()]; // 0 new, 1 visiting, 2 done
    let mut out = Vec::with_capacity(nodes.len());
    fn visit(i: usize, nodes: &[Node], index: &HashMap<&str, usize>, state: &mut [u8], out: &mut Vec<usize>) -> bool {
        match state[i] {
            1 => return false,
            2 => return true,
            _ => {}
        }
        state[i] = 1;
        for n in &nodes[i].needs {
            if let Some(&j) = index.get(n.as_str()) {
                if !visit(j, nodes, index, state, out) {
                    return false;
                }
            }
        }
        state[i] = 2;
        out.push(i);
        true
    }
    for i in 0..nodes.len() {
        if !visit(i, nodes, &index, &mut state, &mut out) {
            return None;
        }
    }
    Some(out)
}

/// Every node a node depends on, directly or not.
fn ancestors(nodes: &[Node], id: &str) -> HashSet<String> {
    let by_id: HashMap<&str, &Node> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut seen = HashSet::new();
    let mut todo: Vec<&str> = by_id.get(id).map(|n| n.needs.iter().map(String::as_str).collect()).unwrap_or_default();
    while let Some(x) = todo.pop() {
        if seen.insert(x.to_string()) {
            if let Some(n) = by_id.get(x) {
                todo.extend(n.needs.iter().map(String::as_str));
            }
        }
    }
    seen
}

/// Read and check a factory file's text. Errors say what to fix, with the node.
pub fn parse(text: &str) -> Result<Factory, String> {
    let f: Factory = serde_yaml::from_str(text).map_err(|e| {
        let msg = e.to_string();
        // The usual YAML slip: a value with ": " in it, unquoted.
        if msg.contains("mapping values are not allowed") {
            format!("{msg}. Text with “: ” in it needs quotes, or write it as a block (prompt: > and the text on the next lines, indented).")
        } else {
            msg
        }
    })?;
    check(&f)?;
    Ok(f)
}

/// What a factory may not have on a cluster (`cluster/`): there's no computer
/// whose files it could watch.
#[allow(dead_code)] // not in a node's own program
pub fn check_for_cluster(f: &Factory) -> Result<(), String> {
    // All of it at once: not the next one after you changed the first.
    let (mut files, mut why) = (vec![], vec![]);
    for n in &f.nodes {
        match n.wait.as_ref().map(|w| w.kind()) {
            Some(Ok(WaitKind::File(_))) => files.push(format!("“{}”", n.id)),
            _ => {}
        }
    }
    match files.as_slice() {
        [] => {}
        [one] => why.push(format!("{one} waits for a file.")),
        [some @ .., last] => why.push(format!("{} and {last} wait for a file.", some.join(", "))),
    }
    if !why.is_empty() {
        why.push("On a cluster a node can wait for a command, your approval, a time or a webhook.".into());
    }
    if let Some(t) = f.trigger.as_ref().filter(|t| t.watch.is_some() || t.file.is_some()) {
        why.push(format!("Its trigger watches {}. On a cluster a factory starts on a schedule, a webhook or a topic.", if t.watch.is_none() { "a file" } else if t.file.is_none() { "a command" } else { "a command and a file" }));
    }
    if why.is_empty() { Ok(()) } else { Err(why.join(" ")) }
}

pub fn check(f: &Factory) -> Result<(), String> {
    if f.name.trim().is_empty() {
        return Err("The factory needs a name.".into());
    }
    if let Some(sb) = &f.sandbox {
        sb.check()?;
    }
    if let Some(h) = &f.harness {
        h.check().map_err(|e| format!("The factory: {e}"))?;
    }
    if f.parallel.is_some_and(|p| p == 0 || p > PARALLEL_MAX) {
        return Err(format!("parallel should be 1 to {PARALLEL_MAX} runs."));
    }
    if f.nodes.is_empty() {
        return Err("The factory has no nodes.".into());
    }
    if f.nodes.len() > MAX_NODES {
        return Err(format!("A factory can have up to {MAX_NODES} nodes."));
    }
    let mut ids = HashSet::new();
    for n in &f.nodes {
        if !valid_id(&n.id) {
            return Err(format!("Node id “{}”: use letters, digits, - and _ only.", n.id));
        }
        if !ids.insert(n.id.as_str()) {
            return Err(format!("Two nodes are called “{}”.", n.id));
        }
    }
    for n in &f.nodes {
        let at = |what: String| format!("Node “{}”: {what}", n.id);
        for need in &n.needs {
            if !ids.contains(need.as_str()) {
                return Err(at(format!("it needs “{need}”, which isn't a node.")));
            }
            if need == &n.id {
                return Err(at("it can't need itself.".into()));
            }
        }
        match (&n.wait, n.prompt.trim().is_empty()) {
            (Some(w), _) => {
                w.kind().map_err(at)?;
            }
            (None, true) => return Err(at("it needs a prompt (or a wait).".into())),
            _ => {}
        }
        if let Some(sb) = &n.sandbox {
            if n.wait.is_some() {
                return Err(at("sandbox is for agent nodes, not wait nodes (a wait's command runs without one).".into()));
            }
            sb.check().map_err(at)?;
        }
        if let Some(h) = &n.harness {
            if n.wait.is_some() && !n.works() {
                return Err(at("harness is for nodes that run something: agents, and waits for a command.".into()));
            }
            h.check().map_err(at)?;
        }
        if n.approve && n.wait.is_some() {
            return Err(at("approve is for agent nodes, not wait nodes.".into()));
        }
        if n.join == Join::Any && n.needs.len() < 2 {
            return Err(at("join: any needs at least two nodes in needs.".into()));
        }
        if let Some(w) = &n.when {
            if !ids.contains(w.from.as_str()) {
                return Err(at(format!("its condition reads “{}”, which isn't a node.", w.from)));
            }
            if !n.needs.contains(&w.from) && !ancestors(&f.nodes, &n.id).contains(&w.from) {
                return Err(at(format!("its condition reads “{}”, so it has to need that node (directly or through another).", w.from)));
            }
            if w.matches.is_none() && w.not_matches.is_none() {
                return Err(at("its condition needs matches or not_matches.".into()));
            }
            for p in [&w.matches, &w.not_matches].into_iter().flatten() {
                regex(p).map_err(|e| at(format!("its condition “{p}” isn't a valid pattern ({e}).")))?;
            }
        }
        if let Some(l) = &n.repeat_until {
            if l.back_to != n.id && !ancestors(&f.nodes, &n.id).contains(&l.back_to) {
                return Err(at(format!("its loop goes back to “{}”, which has to be this node or one it needs (directly or not).", l.back_to)));
            }
            match &l.until {
                None if !n.approve => return Err(at("its loop needs until: { matches: … } or { not_matches: … } (or approve: true, so you decide each round).".into())),
                Some(u) if u.matches.is_none() && u.not_matches.is_none() => {
                    return Err(at("its loop's until needs matches or not_matches.".into()));
                }
                _ => {}
            }
            for p in l.until.iter().flat_map(|u| [&u.matches, &u.not_matches]).flatten() {
                regex(p).map_err(|e| at(format!("its loop's “{p}” isn't a valid pattern ({e}).")))?;
            }
            if l.max.is_some_and(|m| m == 0 || m > LOOP_MAX) {
                return Err(at(format!("its loop's max should be 1 to {LOOP_MAX} rounds.")));
            }
            if let Some(x) = &l.on_max {
                if x != "fail" && x != "continue" {
                    return Err(at(format!("its loop's on_max “{x}” should be fail or continue.")));
                }
            }
        }
        if let Some(tools) = &n.tools {
            if let Some(t) = tools.iter().find(|t| !BUILTIN_TOOLS.contains(&t.as_str())) {
                return Err(at(format!("there's no built-in tool “{t}” (use {}).", BUILTIN_TOOLS.join(", "))));
            }
        }
        for (what, v) in [("every", &n.every), ("timeout", &n.timeout)] {
            if let Some(v) = v {
                if parse_duration(v).is_none() {
                    return Err(at(format!("{what}: “{v}” isn't a duration (like 30s, 2m, 1h).")));
                }
            }
        }
        for a in [&n.approval, &f.approval] {
            if !a.is_empty() && !["ask", "edits", "auto", "plan", "full"].contains(&a.as_str()) {
                return Err(format!("Approval “{a}” isn't one of ask, edits, auto, plan or full."));
            }
        }
    }
    if topo_order(&f.nodes).is_none() {
        return Err("The nodes need each other in a circle.".into());
    }
    // (The operator gives every factory a folder: the project's in its sandboxes.)
    let there = crate::paw_agent::OWN_FOLDERS;
    if let Some(p) = &f.project {
        if f.runs_on == RunsOn::Local && !there {
            return Err("project is for factories on Substrate (runs_on: substrate). On this computer it's folder.".into());
        }
        p.check()?;
    }
    if f.runs_on == RunsOn::Substrate && !there {
        if !f.folder.trim().is_empty() {
            return Err("It runs on Substrate, where your folders aren't: write project: { git: … } instead of folder, or leave it out to start with an empty project.".into());
        }
        if f.harness.is_none() {
            if let Some(n) = f.nodes.iter().find(|n| n.works() && n.harness.is_none()) {
                return Err(format!("It runs on Substrate, so “{}” needs a harness: harness: basic, or one of your own.", n.id));
            }
        }
        check_for_cluster(f)?;
    }
    if let Some(Repeat::With(o)) = &f.repeat {
        if let Some(a) = &o.after {
            if parse_duration(a).is_none() {
                return Err(format!("repeat after: “{a}” isn't a duration (like 10s, 5m)."));
            }
        }
        if let Some(x) = &o.on_failure {
            if x != "stop" && x != "continue" {
                return Err(format!("repeat on_failure: “{x}” should be stop or continue."));
            }
        }
    }
    if let Some(t) = &f.trigger {
        if t.matches.is_some() && t.topic.is_none() {
            return Err("Trigger match: goes with topic.".into());
        }
        if t.every.is_none() && t.at.is_none() && t.watch.is_none() && t.file.is_none() && t.topic.is_none() && webhook_secret(t).is_none() {
            return Err("The trigger is empty: give it every, at, watch, webhook, file or topic (or remove it).".into());
        }
        if let Some(tp) = &t.topic {
            if !crate::events::valid_pattern(tp.trim()) {
                return Err(format!("Trigger topic: “{tp}” should be a topic like slack or scraper/team-chat, slack/* (everything under it) or *."));
            }
        }
        if let Some(m) = &t.matches {
            if t.topic.is_none() {
                return Err("Trigger match: goes with topic.".into());
            }
            regex(m).map_err(|e| format!("Trigger match: {e}"))?;
        }
        if let Some(v) = &t.every {
            match parse_duration(v) {
                None => return Err(format!("Trigger every: “{v}” isn't a duration (like 15m, 1h).")),
                Some(d) if d < Duration::from_secs(5) => return Err("Trigger every: at least 5s.".into()),
                _ => {}
            }
        }
        if t.watch.as_deref().is_some_and(|w| w.trim().is_empty()) {
            return Err("The trigger's watch command is empty.".into());
        }
        if t.watch.is_some() && t.every.is_none() {
            return Err("A watch trigger also needs every: how often to check.".into());
        }
        if let Some(x) = &t.fires {
            if t.watch.is_none() {
                return Err("Trigger fires: goes with watch.".into());
            }
            if x != "each" && x != "change" {
                return Err(format!("Trigger fires: “{x}” should be each or change."));
            }
        }
        if let Some(at) = &t.at {
            if at_times(at).is_none() {
                return Err(format!("Trigger at: “{at}” should be times of day like 09:00, or \"09:00, 17:30\"."));
            }
        }
        if t.file.as_deref().is_some_and(|f| f.trim().is_empty()) {
            return Err("The trigger's file is empty.".into());
        }
        if let Some(w) = &t.webhook {
            if !matches!(w, serde_yaml::Value::Bool(_) | serde_yaml::Value::String(_)) {
                return Err("Trigger webhook: true, or a secret the caller must send (a string).".into());
            }
        }
    }
    Ok(())
}

/// "09:00, 17:30" → [(9, 0), (17, 30)].
pub fn at_times(s: &str) -> Option<Vec<(u32, u32)>> {
    let times: Option<Vec<(u32, u32)>> = s
        .split(',')
        .map(|t| {
            let (h, m) = t.trim().split_once(':')?;
            let (h, m): (u32, u32) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
            (h < 24 && m < 60).then_some((h, m))
        })
        .collect();
    times.filter(|t| !t.is_empty())
}

/// A webhook trigger: None (off), Some("") (on, no secret) or Some(secret).
pub fn webhook_secret(t: &Trigger) -> Option<String> {
    match t.webhook.as_ref()? {
        serde_yaml::Value::Bool(true) => Some(String::new()),
        serde_yaml::Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    }
}

/// A factory file as found on disk: checked, or with what's wrong with it.
#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub id: String,
    pub path: PathBuf,
    pub factory: Option<Factory>,
    pub error: Option<String>,
    /// It says `runs_on: substrate`: known also when the rest can't be read.
    pub substrate: bool,
    pub modified: u64,
    /// Where you moved its boxes and lines' ends (`<id>/layout.json`), if you did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<serde_json::Value>,
}

pub fn dir(paw_home: &Path) -> PathBuf {
    paw_home.join("factories")
}

/// Every `*.yaml` / `*.yml` file in the factories folder, by file name.
pub fn load_all(dir: &Path) -> Vec<Found> {
    let mut out: Vec<Found> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let ext = path.extension()?.to_str()?;
            if ext != "yaml" && ext != "yml" {
                return None;
            }
            let id = path.file_stem()?.to_str()?.to_string();
            Some(load(&id, &path))
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

pub fn load(id: &str, path: &Path) -> Found {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string());
    let substrate = text.as_ref().is_ok_and(|t| t.lines().any(|l| l.strip_prefix("runs_on:").is_some_and(|v| v.trim().trim_matches(['"', '\'']).starts_with("substrate"))));
    let (factory, error) = match text.and_then(|t| parse(&t)) {
        Ok(f) => (Some(f), None),
        Err(e) => (None, Some(e)),
    };
    let layout = path
        .parent()
        .and_then(|d| std::fs::read_to_string(d.join(id).join("layout.json")).ok())
        .and_then(|t| serde_json::from_str(&t).ok());
    Found { id: id.to_string(), path: path.to_path_buf(), factory, error, substrate, modified: modified(path), layout }
}

/// When a file was last changed (ms).
fn modified(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64)
}

/// Save where you moved a factory's boxes and its lines' ends (the diagram's
/// layout, kept beside its runs; not in its file). Null forgets it.
pub fn set_layout(id: &str, layout: &serde_json::Value) -> Result<(), String> {
    let d = crate::paths::home().map(|h| dir(&h)).ok_or("Paw can't find its folder (~/.paw).")?;
    if !valid_id(id) || !["yaml", "yml"].iter().any(|e| d.join(format!("{id}.{e}")).is_file()) {
        return Err(format!("There's no factory “{id}”."));
    }
    let path = d.join(id).join("layout.json");
    if layout.is_null() {
        let _ = std::fs::remove_file(&path);
        return Ok(());
    }
    if !layout.is_object() {
        return Err("A layout is an object.".into());
    }
    let text = serde_json::to_string_pretty(layout).map_err(|e| e.to_string())?;
    if text.len() > 256 * 1024 {
        return Err("That layout is too big.".into());
    }
    std::fs::create_dir_all(d.join(id)).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

/// The file text with `parallel: n` set: the line changed (its comment kept),
/// added before `trigger`, `repeat` or `nodes`, or (n = 1, the default) taken out.
pub fn with_parallel(text: &str, n: u32) -> String {
    let re = regex::Regex::new(r"^parallel\s*:\s*[^#\s]*").unwrap();
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    match lines.iter().position(|l| re.is_match(l)) {
        Some(i) if n == 1 => {
            lines.remove(i);
        }
        Some(i) => lines[i] = re.replace(&lines[i], format!("parallel: {n}").as_str()).into_owned(),
        None if n == 1 => {}
        None => {
            let at = lines.iter().position(|l| ["trigger:", "repeat:", "nodes:"].iter().any(|k| l.starts_with(k))).unwrap_or(lines.len());
            lines.insert(at, format!("parallel: {n}"));
        }
    }
    let mut out = lines.join("\n");
    if text.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// A factory's file, by its id.
fn factory_path(id: &str) -> Result<PathBuf, String> {
    let d = crate::paths::home().map(|h| dir(&h)).ok_or("Paw can't find its folder (~/.paw).")?;
    valid_id(id)
        .then(|| ["yaml", "yml"].iter().map(|e| d.join(format!("{id}.{e}"))).find(|p| p.is_file()))
        .flatten()
        .ok_or(format!("There's no factory “{id}”."))
}

/// Set how many runs a factory's triggers may have going at once, in its file.
pub fn set_parallel(id: &str, n: u32) -> Result<(), String> {
    let n = n.clamp(1, PARALLEL_MAX);
    let path = factory_path(id)?;
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let new = with_parallel(&text, n);
    parse(&new).map_err(|e| format!("Paw couldn't change {id}.yaml safely: {e}"))?;
    std::fs::write(&path, new).map_err(|e| e.to_string())
}

/// Delete a factory: its file and its folder (runs, their files and the
/// queue) go to the Trash, so they can be put back. The caller stops its runs
/// and trigger first. Returns what was moved.
pub fn delete(id: &str) -> Result<Vec<PathBuf>, String> {
    if !valid_id(id) {
        return Err(format!("There's no factory “{id}”."));
    }
    let d = crate::paths::home().map(|h| dir(&h)).ok_or("Paw can't find its folder (~/.paw).")?;
    let files: Vec<PathBuf> = ["yaml", "yml"].iter().map(|e| d.join(format!("{id}.{e}"))).filter(|p| p.is_file()).collect();
    if files.is_empty() {
        return Err(format!("There's no factory “{id}”."));
    }
    let mut moved = vec![];
    for p in files.into_iter().chain(Some(d.join(id)).filter(|p| p.is_dir())) {
        to_trash(&p).map_err(|e| format!("Paw couldn't move {} to the Trash: {e}", p.display()))?;
        moved.push(p);
    }
    Ok(moved)
}

/// Move a file or folder to the Trash (Finder's Put Back works).
#[cfg(target_os = "macos")]
pub(crate) fn to_trash(p: &Path) -> Result<(), String> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let url = NSURL::fileURLWithPath(&NSString::from_str(&p.to_string_lossy()));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|e| e.localizedDescription().to_string())
}

/// The freedesktop Trash (the file manager's Restore works).
#[cfg(not(target_os = "macos"))]
pub(crate) fn to_trash(p: &Path) -> Result<(), String> {
    trash::delete(p).map_err(|e| e.to_string())
}

/// A factory by its id or its name (any case): its id and definition.
pub fn find(dir: &Path, which: &str) -> Result<(String, Factory), String> {
    let all = load_all(dir);
    let w = which.trim();
    let hit = all.iter().find(|f| f.id == w).or_else(|| all.iter().find(|f| f.factory.as_ref().is_some_and(|d| d.name.eq_ignore_ascii_case(w)) || f.id.eq_ignore_ascii_case(w)));
    match hit {
        Some(f) => match &f.factory {
            Some(d) => Ok((f.id.clone(), d.clone())),
            None => Err(format!("{}.yaml can't be read: {}", f.id, f.error.clone().unwrap_or_default())),
        },
        None => Err(format!(
            "There's no factory “{w}”. The factories: {}.",
            if all.is_empty() { "none yet".to_string() } else { all.iter().map(|f| f.id.as_str()).collect::<Vec<_>>().join(", ") }
        )),
    }
}

/// A new factory file from the template; its id (the file name).
pub fn create(name: &str, on: RunsOn) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the factory a name.".into());
    }
    let d = crate::paths::home().map(|h| dir(&h)).ok_or("Paw can't find its folder (~/.paw).")?;
    new_file(&d, name, "factory", &template(&name.replace('"', "'"), on))
}

/// A new file in a folder, named after `name` (`-2` when there's one already): its id.
fn new_file(d: &Path, name: &str, or: &str, text: &str) -> Result<String, String> {
    let mut base: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    base = base.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if base.is_empty() {
        base = or.into();
    }
    base.truncate(48);
    let base = base.trim_end_matches('-').to_string();
    std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    let mut id = base.clone();
    for n in 2.. {
        if !d.join(format!("{id}.yaml")).exists() && !d.join(format!("{id}.yml")).exists() {
            break;
        }
        id = format!("{base}-{n}");
    }
    std::fs::write(d.join(format!("{id}.yaml")), text).map_err(|e| e.to_string())?;
    Ok(id)
}

/// A copy of a factory that runs on Substrate: what's different in it, and
/// with `make`, its id (else it's only looked at).
pub fn to_substrate(id: &str, make: bool) -> Result<(to_substrate::Notes, Option<String>), String> {
    let path = factory_path(id)?;
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let name = format!("{} on Substrate", parse(&text)?.name.trim());
    let (new, notes) = to_substrate::copy(&text, &name)?;
    let made = if make { Some(new_file(path.parent().unwrap_or(Path::new(".")), &name, "factory", &new)?) } else { None };
    Ok((notes, made))
}

/// A new harness file: its name.
pub fn create_harness(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the harness a name.".into());
    }
    let d = harness::dir().ok_or("Paw can't find its folder (~/.paw).")?;
    // “basic” is Paw's own.
    let as_file = if name.eq_ignore_ascii_case(harness::BASIC) { "my-basic" } else { name };
    new_file(&d, as_file, "harness", &harness::template(name))
}

/// Move a harness's file to the Trash.
pub fn delete_harness(id: &str) -> Result<(), String> {
    let d = harness::dir().ok_or("Paw can't find its folder (~/.paw).")?;
    let f = harness::load_all(&d).into_iter().find(|h| h.id == id).ok_or(format!("There's no harness “{id}”."))?;
    to_trash(&f.path).map_err(|e| format!("Paw couldn't move {} to the Trash: {e}", f.path.display()))
}

/// The file a new factory starts from.
pub fn template(name: &str, on: RunsOn) -> String {
    let place = match on {
        RunsOn::Local => "folder: ~",
        RunsOn::Substrate => {
            "runs_on: substrate\nharness: basic   # its tools: basic, or a harness of your own (docs/harnesses.md)\n# project: { git: https://github.com/you/app.git }   # left out: it starts with an empty project"
        }
    };
    format!(
        r#"# A Paw factory: nodes that agents work through, in order or side by side.
# Docs: https://github.com/reevik/Paw/blob/main/docs/factories.md
name: {name}
description: What this factory does.
{place}
# model: anthropic/claude-sonnet-5-5   # the default for every node

nodes:
  - id: research
    title: Look into it
    description: Reads around and reports what it finds.
    prompt: Describe what this node should find out.
    edits: false

  - id: work
    title: Do the work
    needs: [research]
    prompt: Describe the change to make, using what research found.

  - id: review
    title: Review the change
    needs: [work]
    edits: false
    prompt: Check the change and list anything that's wrong.
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"
name: Error spike responder
folder: ~/proj
trigger:
  watch: "./check-errors.sh"
  every: 2m
nodes:
  - id: triage
    prompt: Classify the spike
    edits: false
    skills: [log-reading]
    mcp: [grafana]
  - id: hotfix
    needs: [triage]
    when: { from: triage, matches: "severity: (high|critical)" }
    prompt: Fix it
    tools: [read, edit, search, shell]
  - id: report
    needs: [triage]
    prompt: Write a note
  - id: notify
    needs: [hotfix, report]
    join: any
    prompt: Summarize
  - id: settle
    needs: [notify]
    wait: "curl -sf localhost:8080/health"
    every: 30s
    timeout: 10m
"#;

    #[test]
    fn a_good_factory_reads() {
        let f = parse(GOOD).unwrap();
        assert_eq!(f.nodes.len(), 5);
        assert!(!f.nodes[0].edits);
        assert!(f.nodes[1].edits, "edits defaults to true");
        assert_eq!(f.nodes[3].join, Join::Any);
        assert!(f.nodes[4].is_wait());
        assert_eq!(f.trigger.unwrap().every.as_deref(), Some("2m"));
    }

    #[test]
    fn mistakes_are_named() {
        let bad = |from: &str, to: &str| parse(&GOOD.replace(from, to)).unwrap_err();
        assert!(bad("needs: [triage]\n    when", "needs: [nope]\n    when").contains("“nope”"));
        assert!(bad("tools: [read, edit", "tools: [read, hack").contains("no built-in tool “hack”"));
        assert!(bad("every: 30s", "every: soon").contains("isn't a duration"));
        assert!(bad("matches: \"severity: (high|critical)\"", "matches: \"(\"").contains("valid pattern"));
        assert!(bad("  - id: report\n    needs: [triage]", "  - id: report\n    needs: [notify]").contains("circle"));
        assert!(bad("id: report", "id: hotfix").contains("Two nodes"));
        assert!(bad("    prompt: Summarize\n", "\n").contains("needs a prompt"));
        assert!(bad("edits: false\n    skills", "editz: false\n    skills").contains("editz"), "unknown keys are caught");
        assert!(bad("prompt: Write a note", "prompt: End with \"severity: low\" or so").contains("needs quotes"));
    }

    #[test]
    fn a_condition_must_read_an_earlier_node() {
        let text = GOOD.replace("when: { from: triage", "when: { from: report");
        assert!(parse(&text).unwrap_err().contains("has to need that node"));
    }

    #[test]
    fn conditions_and_durations() {
        let w = When { from: "t".into(), matches: Some("critical|high".into()), not_matches: Some("false alarm".into()) };
        assert!(when_holds(&w, "Severity: CRITICAL"));
        assert!(!when_holds(&w, "low"));
        assert!(!when_holds(&w, "critical, but a false alarm"));
        assert_eq!(parse_duration("1h30m"), Some(Duration::from_secs(5400)));
        assert_eq!(parse_duration("45"), Some(Duration::from_secs(45)));
        assert_eq!(parse_duration("2x"), None);
    }

    #[test]
    fn triggers_are_checked() {
        let with = |t: &str| parse(&format!("name: x\ntrigger:\n{t}\nnodes:\n  - {{ id: a, prompt: hi }}\n"));
        assert!(with("  every: 15m").is_ok());
        assert!(with("  at: \"09:00, 17:30\"").is_ok());
        assert!(with("  webhook: true").is_ok());
        assert!(with("  webhook: s3cret").is_ok());
        assert!(with("  file: ./inbox").is_ok());
        assert!(with("  topic: slack").is_ok());
        assert!(with("  topic: scraper/*\n  match: deploy|incident").is_ok());
        assert!(with("  topic: Not A Topic").unwrap_err().contains("topic"));
        assert!(with("  match: x").unwrap_err().contains("goes with topic"));
        assert!(with("  topic: slack\n  match: \"(\"").unwrap_err().contains("match"));
        assert!(with("  at: \"25:00\"").unwrap_err().contains("times of day"));
        assert!(with("  every: 1s").unwrap_err().contains("at least 5s"));
        assert!(with("  watch: ./x.sh").unwrap_err().contains("needs every"));
        assert!(with("  webhook: false").unwrap_err().contains("empty"));
        assert!(with("  watch: ./x.sh\n  every: 30s\n  fires: each").is_ok());
        assert!(with("  watch: ./x.sh\n  every: 30s\n  fires: always").unwrap_err().contains("each or change"));
        assert!(with("  every: 30s\n  fires: each").unwrap_err().contains("goes with watch"));
        assert_eq!(at_times("9:05,17:30"), Some(vec![(9, 5), (17, 30)]));
    }

    #[test]
    fn loops_are_checked_and_cover_the_path_back() {
        let base = |l: &str| format!("name: x\nnodes:\n  - {{ id: plan, prompt: p }}\n  - {{ id: fix, needs: [plan], prompt: f }}\n  - {{ id: test, needs: [fix], prompt: t }}\n  - {{ id: review, needs: [test, plan], prompt: r, {l} }}\n  - {{ id: ship, needs: [review], prompt: s }}\n");
        let f = parse(&base("loop: { back_to: fix, until: { matches: approved }, max: 4 }")).unwrap();
        let l = f.nodes[3].repeat_until.as_ref().unwrap();
        assert_eq!((l.max_rounds(), l.done("Verdict: APPROVED"), l.done("needs work")), (4, true, false));
        assert_eq!(loop_region(&f.nodes, "fix", "review"), ["fix", "test", "review"], "plan isn't on the way back");
        assert_eq!(loop_region(&f.nodes, "review", "review"), ["review"]);
        assert!(parse(&base("loop: { back_to: ship, until: { matches: x } }")).unwrap_err().contains("has to be this node or one it needs"));
        assert!(parse(&base("loop: { back_to: fix, until: {} }")).unwrap_err().contains("until needs matches"));
        assert!(parse(&base("loop: { back_to: fix }")).unwrap_err().contains("or approve: true"));
        let f = parse(&base("approve: true, loop: { back_to: fix }")).unwrap();
        assert!(f.nodes[3].repeat_until.as_ref().unwrap().done("anything"), "you decide each round");
        assert!(parse("name: x\nnodes:\n  - { id: w, wait: 'true', approve: true }\n").unwrap_err().contains("approve is for agent nodes"));
        assert!(parse(&base("loop: { back_to: fix, until: { matches: x }, max: 0 }")).unwrap_err().contains("1 to 20"));
        assert!(parse(&base("loop: { back_to: fix, until: { matches: x }, on_max: retry }")).unwrap_err().contains("fail or continue"));
    }

    #[test]
    fn a_harness_says_what_a_sandbox_on_a_cluster_has() {
        let with = |top: &str, node: &str| parse(&format!("name: x\n{top}nodes:\n  - {{ id: a, prompt: p{node} }}\n"));
        let of = |top: &str, node: &str| {
            let f = with(top, node).unwrap();
            f.harness_for(&f.nodes[0])
        };
        assert_eq!(of("", ""), Harness::default());
        // Key by key, the node's over the factory's; an empty list is none.
        let top = "harness: { packages: [github-cli, nodejs=22.1-r0], setup: npm ci, egress: [registry.npmjs.org], secrets: [github] }\n";
        let h = of(top, ", harness: { packages: [python3], secrets: [] }");
        assert_eq!((h.packages.unwrap(), h.setup.as_deref(), h.secrets.unwrap()), (vec!["python3".to_string()], Some("npm ci"), vec![]));
        assert_eq!(h.egress.unwrap(), ["registry.npmjs.org"]);
        // One without it stays without it when written.
        assert!(serde_json::to_value(with("", "").unwrap()).unwrap().get("harness").is_none());
        assert!(with("", ", harness: { agent: paw, egress: ['*.example.com'] }").is_ok());
        let wrong = |h: &str| with("", &format!(", harness: {h}")).unwrap_err();
        assert!(wrong("{ agent: claude-code }").contains("yet"));
        assert!(wrong("{ agent: x }").contains("Node “a”: its harness names"));
        assert!(wrong("{ packages: ['--allow-untrusted'] }").contains("name of a package"));
        assert!(wrong("{ packages: ['jq; ls'] }").contains("name of a package"));
        for h in ["https://example.com", "example.com/x", "localhost", "a..b", "'*'", "-x.com"] {
            assert!(wrong(&format!("{{ egress: [{h}] }}")).contains("a host's name"), "{h}");
        }
        assert!(wrong("{ secrets: ['ghp_ABC'] }").contains("never the secret itself"));
        // By name, for all of it or for one; a wait for a command has one too, other waits don't.
        assert_eq!(of("harness: node-tools\n", ", harness: { secrets: [github] }"), serde_yaml::from_str("{ use: node-tools, secrets: [github] }").unwrap());
        assert!(parse("name: x\nnodes:\n  - { id: w, wait: 'true', harness: basic }\n").is_ok());
        assert!(parse("name: x\nnodes:\n  - { id: w, wait: { approval: '' }, harness: basic }\n").unwrap_err().contains("run something"));
    }

    #[test]
    fn a_factory_on_substrate_has_a_harness_and_none_of_this_computers_files() {
        if crate::paw_agent::OWN_FOLDERS {
            return; // the app's rule; the operator's is another
        }
        let with = |top: &str| parse(&format!("name: x\n{top}nodes:\n  - {{ id: a, prompt: p }}\n  - {{ id: w, needs: [a], wait: 'gh pr checks' }}\n"));
        assert_eq!(with("").unwrap().runs_on, RunsOn::Local);
        assert_eq!(with("runs_on: substrate\nharness: basic\n").unwrap().runs_on, RunsOn::Substrate);
        let wrong = |top: &str| with(&format!("runs_on: substrate\n{top}")).unwrap_err();
        assert!(wrong("").contains("“a” needs a harness"));
        assert!(wrong("harness: basic\nfolder: ~/x\n").contains("instead of folder"));
        assert!(wrong("harness: basic\ntrigger: { file: ~/x }\n").contains("watches a file"));
        assert!(with("runs_on: mars\n").is_err());
        // Its project is a repository, without a sign-in in its address.
        let p = with("runs_on: substrate\nharness: basic\nproject: { git: 'https://github.com/a/b.git', branch: main }\n").unwrap().project.unwrap();
        assert_eq!((p.git.as_str(), p.branch.as_str(), p.push), ("https://github.com/a/b.git", "main", false));
        assert!(with("project: { git: 'https://github.com/a/b.git' }\n").unwrap_err().contains("it's folder"));
        assert!(wrong("harness: basic\nproject: { git: 'https://me:x@github.com/a/b.git' }\n").contains("sign-in in it"));
        assert!(wrong("harness: basic\nproject: { git: '--upload-pack=x/y' }\n").contains("isn't an address"));
        // Each node its own does too.
        assert!(parse("name: x\nruns_on: substrate\nnodes:\n  - { id: a, prompt: p, harness: basic }\n").is_ok());
    }

    #[test]
    fn a_node_may_have_its_own_sandbox() {
        let with = |top: &str, node: &str| parse(&format!("name: x\n{top}nodes:\n  - {{ id: a, prompt: p{node} }}\n"));
        let policy = |top: &str, node: &str, on: bool| {
            let f = with(top, node).unwrap();
            f.sandbox_for(&f.nodes[0], || Policy { enabled: on, ..Default::default() })
        };
        // A file without them, as before: Settings' as it is, or the factory's.
        assert!(with("", "").unwrap().nodes[0].sandbox.is_none());
        assert_eq!(policy("", "", true), None);
        let p = policy("sandbox: { run: [git] }\n", "", false).unwrap();
        assert!(p.enabled && !p.any_program && p.programs == ["git"]);
        // The node's over the factory's, over Settings'.
        assert!(!policy("", ", sandbox: { enabled: false }", true).unwrap().enabled);
        assert!(!policy("sandbox: { run: [git] }\n", ", sandbox: { enabled: false }", true).unwrap().enabled);
        assert!(policy("sandbox: { enabled: false }\n", ", sandbox: { enabled: true }", false).unwrap().enabled);
        let p = policy("sandbox: { run: [git], network: true }\n", ", sandbox: { network: false }", false).unwrap();
        assert_eq!((p.enabled, p.programs, p.network.as_str()), (true, vec!["git".to_string()], "off"), "the factory's programs, the node's network");
        // Mistakes name the node.
        assert!(with("", ", sandbox: { run: [/bin/ls] }").unwrap_err().contains("Node “a”: its sandbox's run list"));
        assert!(parse("name: x\nnodes:\n  - { id: w, wait: 'true', sandbox: { enabled: true } }\n").unwrap_err().contains("for agent nodes"));
        // Runs saved before it, and factories without it, don't mention it.
        assert!(!serde_json::to_string(&with("", "").unwrap().nodes[0]).unwrap().contains("sandbox"));
    }

    #[test]
    fn parallel_is_written_into_the_file() {
        let base = "# my factory\nname: x\ntrigger:\n  webhook: true\nnodes:\n  - { id: a, prompt: hi }\n";
        let two = with_parallel(base, 2);
        assert_eq!(two, "# my factory\nname: x\nparallel: 2\ntrigger:\n  webhook: true\nnodes:\n  - { id: a, prompt: hi }\n");
        assert_eq!(parse(&two).unwrap().parallel_runs(), 2);
        assert_eq!(with_parallel("name: x\nparallel: 3   # busy hours\nnodes: []\n", 5), "name: x\nparallel: 5   # busy hours\nnodes: []\n", "the comment stays");
        assert_eq!(with_parallel(&two, 1), base, "1 is the default: the line goes");
        assert_eq!(with_parallel(base, 1), base);
    }

    #[test]
    fn factories_are_found_by_id_or_name() {
        let d = std::env::temp_dir().join(format!("paw-find-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("create-release.yaml"), "name: Software Development Lifecycle\nnodes:\n  - { id: a, prompt: hi }\n").unwrap();
        std::fs::write(d.join("broken.yaml"), "name: [\n").unwrap();
        assert_eq!(find(&d, "create-release").unwrap().0, "create-release");
        assert_eq!(find(&d, "software development lifecycle").unwrap().0, "create-release");
        assert!(find(&d, "broken").unwrap_err().contains("can't be read"));
        assert!(find(&d, "nope").unwrap_err().contains("broken, create-release"));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn repeat_reads_both_ways() {
        let with = |r: &str| parse(&format!("name: x\n{r}\nnodes:\n  - {{ id: a, prompt: hi }}\n"));
        assert_eq!(repeat_of(&with("repeat: true").unwrap()), Some((MIN_REPEAT, false)));
        assert_eq!(repeat_of(&with("repeat: false").unwrap()), None);
        assert_eq!(repeat_of(&with("repeat: { after: 2m, on_failure: continue }").unwrap()), Some((Duration::from_secs(120), true)));
        assert_eq!(repeat_of(&with("repeat: { after: 1s }").unwrap()).unwrap().0, MIN_REPEAT, "at least 5s");
        assert!(with("repeat: { after: soon }").unwrap_err().contains("isn't a duration"));
        assert!(with("repeat: { on_failure: retry }").unwrap_err().contains("stop or continue"));
    }

    #[test]
    fn the_template_is_a_valid_factory() {
        assert_eq!(parse(&template("My factory", RunsOn::Substrate)).unwrap().runs_on, RunsOn::Substrate);
        let f = parse(&template("My factory", RunsOn::Local)).unwrap();
        assert_eq!(f.name, "My factory");
        assert_eq!(topo_order(&f.nodes).unwrap().len(), 3);
    }

    #[test]
    fn files_load_with_their_errors() {
        let d = std::env::temp_dir().join(format!("paw-factories-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("good.yaml"), GOOD).unwrap();
        std::fs::write(d.join("broken.yml"), "name: x\nnodes: []\n").unwrap();
        std::fs::write(d.join("notes.txt"), "not a factory").unwrap();
        let found = load_all(&d);
        std::fs::remove_dir_all(&d).ok();
        assert_eq!(found.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["broken", "good"]);
        assert!(found[0].error.as_deref().unwrap().contains("no nodes"));
        assert!(found[1].factory.is_some());
    }

    #[test]
    fn a_wait_is_a_command_or_one_event() {
        let f = parse(r#"
name: W
nodes:
  - { id: a, wait: "curl -sf localhost" }
  - { id: b, wait: { approval: "Go?" } }
  - { id: c, wait: { file: done.flag } }
  - { id: d, wait: { webhook: true } }
  - { id: e, wait: { webhook: tok } }
  - { id: f, wait: { at: "09:00, 17:30" } }
  - { id: g, wait: { command: "true" } }
"#)
        .unwrap();
        let kinds: Vec<WaitKind> = f.nodes.iter().map(|n| n.wait.as_ref().unwrap().kind().unwrap()).collect();
        assert_eq!(
            kinds,
            [
                WaitKind::Command("curl -sf localhost".into()),
                WaitKind::Approval("Go?".into()),
                WaitKind::File("done.flag".into()),
                WaitKind::Webhook(String::new()),
                WaitKind::Webhook("tok".into()),
                WaitKind::At(vec![(9, 0), (17, 30)]),
                WaitKind::Command("true".into()),
            ]
        );
        assert!(f.nodes.iter().all(Node::is_wait));
        for (bad, says) in [
            ("{ file: a, at: '09:00' }", "one thing"),
            ("{ at: 'noon' }", "isn't like 09:00"),
            ("{ webhook: false }", "true, or a secret"),
            ("{}", "what to wait for"),
        ] {
            let e = parse(&format!("name: x\nnodes:\n  - {{ id: w, wait: {bad} }}\n")).unwrap_err();
            assert!(e.contains(says), "{bad}: {e}");
        }
    }
}
