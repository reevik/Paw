//! Memory: what Paw Agent knows from earlier sessions and should know in the
//! next one (how a project is built, deployed and run, its infrastructure,
//! the user's preferences). Every session's prompt starts with it.
//!
//! A memory is a small Markdown file with a name and a one-line description,
//! kept by Paw in `~/.paw/memory/`: `global/` for what holds everywhere, and
//! `projects/<name>-<hash>/` for one project (the repository the folder is
//! in, else the folder). The agent saves and deletes memories with the
//! `memory` tool as it works; `/learn` goes through past sessions and keeps
//! what's worth knowing from them (see [`LEARN`]).

use rig_core::message::Message;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The memory tool's name.
pub const TOOL: &str = "memory";

/// Memories in a prompt, at most (characters); beyond it, only their names
/// and descriptions go in, and the agent reads the rest with the tool.
pub const PROMPT_BUDGET: usize = 16_000;
/// A memory's text, at most.
pub const BODY_MAX: usize = 4_000;
/// A description, at most.
const DESCRIPTION_MAX: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Project,
    Global,
}

impl Scope {
    pub fn parse(s: &str) -> Option<Scope> {
        match s.trim().to_ascii_lowercase().as_str() {
            "project" | "" => Some(Scope::Project),
            "global" => Some(Scope::Global),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Project => "project",
            Scope::Global => "global",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Memory {
    pub name: String,
    pub description: String,
    pub body: String,
    pub scope: Scope,
}

/// The memories of one place: `~/.paw/memory` (or one under a test folder).
#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: PathBuf) -> Store {
        Store { root }
    }

    /// `~/.paw/memory` (`PAW_CONFIG_DIR/memory` in development).
    pub fn default() -> Option<Store> {
        paw_home().map(|h| Store::new(h.join("memory")))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The folder of a scope: None for a project scope outside any project
    /// (the home folder, the file system's root).
    pub fn dir(&self, scope: Scope, cwd: &Path) -> Option<PathBuf> {
        match scope {
            Scope::Global => Some(self.root.join("global")),
            Scope::Project => project_of(cwd).map(|p| self.root.join("projects").join(project_key(&p))),
        }
    }

    /// The memories of a scope, by name.
    pub fn list(&self, scope: Scope, cwd: &Path) -> Vec<Memory> {
        let Some(dir) = self.dir(scope, cwd) else { return vec![] };
        let mut out: Vec<Memory> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
            .filter_map(|e| parse(&std::fs::read_to_string(e.path()).ok()?, scope))
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    /// A folder's memories: its project's, then the global ones.
    pub fn all(&self, cwd: &Path) -> Vec<Memory> {
        let mut out = self.list(Scope::Project, cwd);
        out.extend(self.list(Scope::Global, cwd));
        out
    }

    pub fn get(&self, scope: Scope, cwd: &Path, name: &str) -> Option<Memory> {
        let path = self.dir(scope, cwd)?.join(format!("{}.md", slug(name)?));
        parse(&std::fs::read_to_string(path).ok()?, scope)
    }

    /// Save (or replace) a memory. Returns its name as saved.
    pub fn save(&self, cwd: &Path, scope: Scope, name: &str, description: &str, body: &str) -> Result<String, String> {
        let name = slug(name).ok_or("Give the memory a short name (letters, digits and dashes, like `deploy-steps`).")?;
        let description = one_line(description);
        if description.is_empty() {
            return Err("Give the memory a one-line description: what it's about, so it's found when it matters.".into());
        }
        let body = body.trim();
        if body.is_empty() {
            return Err("The memory has no text.".into());
        }
        if body.chars().count() > BODY_MAX {
            return Err(format!("A memory holds {BODY_MAX} characters at most: keep what matters, or split it in two."));
        }
        if let Some(what) = secret_in(&format!("{description}\n{body}")) {
            return Err(format!(
                "Not saved: it looks like it holds a secret ({what}). Memories are plain files that go into every prompt; \
                 keep where a secret lives (an env var, the Keychain, a vault path), never the secret itself."
            ));
        }
        let dir = self
            .dir(scope, cwd)
            .ok_or("This folder isn't in a project (it's the home folder), so there are no project memories here: save it as global, if it holds everywhere.")?;
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        if scope == Scope::Project {
            if let Some(p) = project_of(cwd) {
                let _ = std::fs::write(dir.join(FOLDER_FILE), p.display().to_string());
            }
        }
        let text = format!("---\nname: {name}\ndescription: {description}\n---\n\n{body}\n");
        let path = dir.join(format!("{name}.md"));
        let tmp = dir.join(format!(".{name}.md.tmp"));
        std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(name)
    }

    /// Delete a memory. Whether there was one.
    pub fn delete(&self, cwd: &Path, scope: Scope, name: &str) -> bool {
        let Some(dir) = self.dir(scope, cwd) else { return false };
        let Some(name) = slug(name) else { return false };
        std::fs::remove_file(dir.join(format!("{name}.md"))).is_ok()
    }
}

/// `~/.paw` (`PAW_CONFIG_DIR`); in tests, a folder of the test run's own,
/// so they never read or change the user's memories and sessions.
pub fn paw_home() -> Option<PathBuf> {
    if cfg!(test) {
        return Some(std::env::temp_dir().join(format!("paw-test-home-{}", std::process::id())));
    }
    crate::paths::home()
}

/// The file in a project's memory folder that names the project's folder.
const FOLDER_FILE: &str = "folder.txt";

/// The project a folder belongs to: its repository's root, else the folder
/// itself; None for the home folder and above it.
pub fn project_of(cwd: &Path) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let outside = |d: &Path| d.parent().is_none() || home.as_deref().is_some_and(|h| h.starts_with(d));
    if outside(cwd) {
        return None;
    }
    let mut d = Some(cwd);
    while let Some(dir) = d {
        if outside(dir) {
            break;
        }
        if dir.join(".git").exists() {
            return Some(dir.to_path_buf());
        }
        d = dir.parent();
    }
    Some(cwd.to_path_buf())
}

/// A project's folder name in the store: readable, and apart from another
/// project of the same name (a short hash of the whole path).
fn project_key(project: &Path) -> String {
    // FNV-1a: stable across Rust versions, unlike DefaultHasher.
    let mut h: u64 = 0xcbf29ce484222325;
    for b in project.as_os_str().as_encoded_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    let base = project.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    format!("{}-{:08x}", slug(&base).unwrap_or_else(|| "project".into()), h as u32)
}

/// A name as a file name: lowercase letters, digits and dashes.
pub fn slug(name: &str) -> Option<String> {
    let mut out = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(60).collect();
    let out = out.trim_end_matches('-').to_string();
    (!out.is_empty()).then_some(out)
}

fn one_line(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.chars().take(DESCRIPTION_MAX).collect()
}

/// A memory file back: its front matter and text.
fn parse(text: &str, scope: Scope) -> Option<Memory> {
    let rest = text.strip_prefix("---\n")?;
    let end = rest.find("\n---")?;
    let (head, body) = (&rest[..end], &rest[end + 4..]);
    let field = |k: &str| head.lines().find_map(|l| l.strip_prefix(k).and_then(|v| v.strip_prefix(':')).map(|v| v.trim().to_string()));
    Some(Memory { name: field("name")?, description: field("description").unwrap_or_default(), body: body.trim().to_string(), scope })
}

/// What in this text looks like a secret, if anything.
pub fn secret_in(text: &str) -> Option<&'static str> {
    use regex::Regex;
    use std::sync::OnceLock;
    static PATTERNS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        [
            (r"-----BEGIN [A-Z ]*PRIVATE KEY-----", "a private key"),
            (r"\bsk-(ant-|proj-|or-)?[A-Za-z0-9_\-]{20,}", "an API key"),
            (r"\b(ghp|gho|ghu|ghs|github_pat)_[A-Za-z0-9_]{20,}", "a GitHub token"),
            (r"\b(AKIA|ASIA)[0-9A-Z]{16}\b", "an AWS access key"),
            (r"\bxox[abpr]-[A-Za-z0-9-]{10,}", "a Slack token"),
            (r"\bAIza[0-9A-Za-z_\-]{35}\b", "a Google API key"),
            (r"\beyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}", "a JWT"),
            (r"(?i)(password|passwd|secret|token|api[_-]?key)\w*\s*[:=]\s*[^\s$<{]\S{7,}", "a password or key assigned"),
            (r"(?i)://[^/\s:@]+:[^/\s@]{4,}@", "credentials in a URL"),
        ]
        .into_iter()
        .map(|(p, what)| (Regex::new(p).expect("a pattern"), what))
        .collect()
    });
    patterns.iter().find(|(re, _)| re.is_match(text)).map(|(_, what)| *what)
}

/// The memories as they go into a prompt: whole while they fit the budget,
/// then only their names and descriptions. Empty when there are none.
pub fn prompt_block(memories: &[Memory], cwd: &Path, tool: bool) -> String {
    if memories.is_empty() {
        return if tool { format!("\n{}\n", how_to(cwd)) } else { String::new() };
    }
    let mut out = String::from("\n<memory>\nWhat you remembered from earlier sessions (Paw keeps it for you). It was true when it was saved: \
when it matters, check it against the files before relying on it, and fix or delete a memory that turns out wrong.\n");
    let mut used = 0usize;
    let mut short = vec![];
    for scope in [Scope::Project, Scope::Global] {
        let mine: Vec<&Memory> = memories.iter().filter(|m| m.scope == scope).collect();
        if mine.is_empty() {
            continue;
        }
        let head = match scope {
            Scope::Project => format!("\n## This project ({})\n", project_of(cwd).map(|p| p.display().to_string()).unwrap_or_default()),
            Scope::Global => "\n## Everywhere\n".to_string(),
        };
        out.push_str(&head);
        for m in mine {
            let whole = format!("\n### {} — {}\n{}\n", m.name, m.description, m.body);
            if used + whole.len() <= PROMPT_BUDGET {
                used += whole.len();
                out.push_str(&whole);
            } else {
                short.push(format!("- {} ({}) — {}", m.name, m.scope.as_str(), m.description));
            }
        }
    }
    if !short.is_empty() {
        out.push_str(&format!(
            "\nMore memories (read one with the {TOOL} tool, action `read`, when it's relevant):\n{}\n",
            short.join("\n")
        ));
    }
    out.push_str("</memory>\n");
    if tool {
        out.push_str(&format!("\n{}\n", how_to(cwd)));
    }
    out
}

/// What the agent is told about keeping memories.
fn how_to(cwd: &Path) -> String {
    let project = if project_of(cwd).is_some() {
        "`project` for this project, `global` for what holds in every project (the user's preferences, their machine, their accounts and services)"
    } else {
        "`global` (this folder isn't in a project)"
    };
    format!(
        "Memory: the {TOOL} tool keeps what you learn for later sessions; they start knowing only what's in their memory and the project's files. \
Save a memory when you learn something durable that the next session would otherwise have to find out again or ask for: how the project is \
built, tested, released and deployed; its infrastructure (servers, environments, cloud accounts and regions, domains, CI, databases) and how \
to reach it; commands and steps that worked, and pitfalls that cost time; decisions and the user's preferences and corrections. Don't save \
what the repository already says (code, README, AGENTS.md, git history), what only mattered to this task, or secrets (passwords, keys, \
tokens): keep where a secret lives, never its value. One topic per memory; update one (save it again by name) rather than adding a \
duplicate, and delete one that turned out wrong. Scopes: {project}. Save quietly as you work; there's no need to ask first."
    )
}

// ---------- learning from past sessions ----------

/// A past conversation to learn from.
#[derive(Clone, Debug)]
pub struct Past {
    /// Its file (`~/.paw/session/<id>/conversations/<id>.json`).
    pub path: PathBuf,
    /// Its tab's title, when it has one.
    pub title: String,
    pub cwd: PathBuf,
    /// The conversation as text (what compaction summarized included).
    pub transcript: String,
    /// When and how big the file was: it's learned again once it changed.
    pub stamp: String,
}

#[derive(Deserialize)]
struct Saved {
    cwd: String,
    messages: Vec<Message>,
    #[serde(default)]
    earlier: Vec<Message>,
}

/// The ledger of conversations already learned from: path → stamp.
fn ledger_path(store: &Store) -> PathBuf {
    store.root.join("learned.json")
}

pub fn learned(store: &Store) -> BTreeMap<String, String> {
    std::fs::read_to_string(ledger_path(store)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn mark_learned(store: &Store, past: &Past) {
    let mut l = learned(store);
    l.insert(past.path.display().to_string(), past.stamp.clone());
    let _ = std::fs::create_dir_all(&store.root);
    let _ = std::fs::write(ledger_path(store), serde_json::to_string_pretty(&l).unwrap_or_default());
}

/// Past conversations not learned from yet (or changed since), oldest
/// first, leaving out `skip` (the conversation asking). `home`: `~/.paw`.
pub fn unlearned(store: &Store, home: &Path, skip: Option<&Path>) -> Vec<Past> {
    let done = learned(store);
    let mut out: Vec<(std::time::SystemTime, Past)> = vec![];
    for session in std::fs::read_dir(home.join("session")).into_iter().flatten().flatten() {
        let title = std::fs::read_to_string(session.path().join("session.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| ["title", "summary"].iter().find_map(|k| v.get(*k).and_then(|t| t.as_str()).filter(|t| !t.trim().is_empty()).map(str::to_string)))
            .unwrap_or_default();
        for f in std::fs::read_dir(session.path().join("conversations")).into_iter().flatten().flatten() {
            let path = f.path();
            if path.extension().is_none_or(|x| x != "json") || skip.is_some_and(|s| s == path) {
                continue;
            }
            let Ok(meta) = f.metadata() else { continue };
            let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            let stamp = format!("{}:{}", modified.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0), meta.len());
            if done.get(&path.display().to_string()) == Some(&stamp) {
                continue;
            }
            let Some(saved) = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<Saved>(&t).ok()) else { continue };
            let all: Vec<Message> = saved.earlier.into_iter().chain(saved.messages).collect();
            let transcript = super::compact::transcript(&all);
            // A conversation with no prompt in it yet has nothing to learn.
            if !transcript.contains("[User]") {
                continue;
            }
            out.push((modified, Past { path, title: title.clone(), cwd: PathBuf::from(saved.cwd), transcript, stamp }));
        }
    }
    out.sort_by_key(|(m, _)| *m);
    out.into_iter().map(|(_, p)| p).collect()
}

/// A transcript in parts of about `size` characters, cut between entries.
pub fn parts(transcript: &str, size: usize) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    for entry in transcript.split_inclusive("\n\n") {
        if !cur.is_empty() && cur.len() + entry.len() > size {
            out.push(std::mem::take(&mut cur));
        }
        if entry.len() > size {
            // One huge entry: cut it at character boundaries.
            let mut rest = entry;
            while rest.len() > size {
                let mut at = size;
                while !rest.is_char_boundary(at) {
                    at -= 1;
                }
                out.push(rest[..at].to_string());
                rest = &rest[at..];
            }
            cur.push_str(rest);
        } else {
            cur.push_str(entry);
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

/// How big a part of a past conversation one learning call reads.
pub const PART_SIZE: usize = 60_000;

/// One learning at a time (a /learn, or the scheduled one): two would read
/// the same conversations and keep the same memories twice.
static LEARNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Held while learning; dropping it lets the next one start.
pub struct Learning(());

impl Learning {
    pub fn take() -> Option<Learning> {
        (!LEARNING.swap(true, std::sync::atomic::Ordering::SeqCst)).then_some(Learning(()))
    }
}

impl Drop for Learning {
    fn drop(&mut self) {
        LEARNING.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

/// How often Settings says to learn on its own ("1h", "6h", "1d", "7d"); None: never.
pub fn every(setting: &str) -> Option<std::time::Duration> {
    let s = setting.trim();
    let (n, unit) = s.split_at(s.find(|c: char| !c.is_ascii_digit())?);
    let n: u64 = n.parse().ok().filter(|n| *n > 0)?;
    let secs = match unit {
        "h" => 3600,
        "d" => 86_400,
        _ => return None,
    };
    Some(std::time::Duration::from_secs(n * secs))
}

/// The last scheduled learning: when it started and how it went.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct LastLearn {
    /// When it started (ms since the epoch).
    pub at: u64,
    #[serde(default)]
    pub sessions: usize,
    #[serde(default)]
    pub saved: usize,
    #[serde(default)]
    pub deleted: usize,
    #[serde(default)]
    pub failed: usize,
    /// Why it couldn't learn (no model, a model that won't start…).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
}

fn schedule_path(store: &Store) -> PathBuf {
    store.root.join("schedule.json")
}

pub fn last_learn(store: &Store) -> LastLearn {
    std::fs::read_to_string(schedule_path(store)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn set_last_learn(store: &Store, last: &LastLearn) {
    let _ = std::fs::create_dir_all(&store.root);
    let _ = std::fs::write(schedule_path(store), serde_json::to_string_pretty(last).unwrap_or_default());
}

/// Whether the scheduled learning is due: never learned yet, or `every`
/// has passed since the last one.
pub fn due(last: &LastLearn, every: std::time::Duration, now_ms: u64) -> bool {
    last.at == 0 || now_ms.saturating_sub(last.at) >= every.as_millis() as u64
}

/// How a learning went.
#[derive(Default, Clone, Copy, Debug)]
pub struct Outcome {
    pub sessions: usize,
    pub saved: usize,
    pub deleted: usize,
    pub failed: usize,
}

/// The learner's system prompt.
pub const LEARNER: &str = "You keep the long-term memory of Paw Agent, a coding agent. You read transcripts of its past sessions and keep \
what a future session should know. You answer with the changes to the memory only, in the format asked for.";

/// What a learning call asks, after the memories and the transcript.
pub const LEARN: &str = "Above are the memories kept so far and part of a past session's transcript (tool calls and their output are \
shortened). Keep what a future session in this project (or anywhere) should know and would otherwise have to find out again or ask the \
user: how the project is built, tested, released and deployed; its infrastructure (servers, hosts, environments, cloud accounts and regions, \
domains, CI/CD, databases, queues) and how to reach and operate it; commands and steps that worked, and pitfalls and their fixes; \
decisions, conventions, and the user's preferences and corrections. Leave out what only mattered to that task, what anyone can read in the \
repository (the code, README, AGENTS.md), guesses, and anything secret (passwords, keys, tokens; name where a secret is kept instead).\n\n\
Answer with a JSON array inside <memories></memories> tags, and nothing else of note. Each element is one change:\n\
{\"op\": \"save\", \"scope\": \"project\" or \"global\", \"name\": \"kebab-case-name\", \"description\": \"one line: what it's about\", \"body\": \"the memory, concise Markdown\"}\n\
{\"op\": \"delete\", \"scope\": \"project\" or \"global\", \"name\": \"...\"}\n\
Use `global` only for what holds in every project (the user's machine, accounts, preferences). One topic per memory. To add to or \
correct a memory, save it again under its name with the whole new text (merge, don't drop what still holds); delete one the transcript \
shows is wrong. Prefer a few complete memories over many small ones. When there's nothing worth keeping, answer <memories>[]</memories>.";

/// The question for one part of a past conversation.
pub fn learn_question(memories: &[Memory], past: &Past, part: &str, index: usize, total: usize, project: bool) -> String {
    let mut q = String::from("<memories>\n");
    for m in memories {
        q.push_str(&format!("<memory scope=\"{}\" name=\"{}\" description=\"{}\">\n{}\n</memory>\n", m.scope.as_str(), m.name, m.description, m.body));
    }
    q.push_str("</memories>\n\n");
    let title = if past.title.is_empty() { String::new() } else { format!(" title=\"{}\"", past.title.replace('"', "'")) };
    q.push_str(&format!(
        "<transcript folder=\"{}\"{title} part=\"{} of {total}\">\n{part}</transcript>\n\n",
        past.cwd.display(),
        index + 1
    ));
    q.push_str(LEARN);
    if !project {
        q.push_str("\n\nThis session's folder isn't in a project, so use `global` scope only.");
    }
    q
}

/// A change the learner asked for.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Change {
    pub op: String,
    #[serde(default)]
    pub scope: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub body: String,
}

/// The changes out of the learner's reply; None when it has none readable.
pub fn changes_of(reply: &str) -> Option<Vec<Change>> {
    let inner = match (reply.find("<memories>"), reply.rfind("</memories>")) {
        (Some(a), Some(b)) if b > a => &reply[a + "<memories>".len()..b],
        _ => reply,
    };
    let inner = inner.trim().trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
    let start = inner.find('[')?;
    let end = inner.rfind(']')?;
    serde_json::from_str(&inner[start..=end]).ok()
}

/// What applying the changes did, for the tab.
#[derive(Debug, Default, Serialize)]
pub struct Applied {
    pub saved: Vec<String>,
    pub deleted: Vec<String>,
    pub refused: Vec<String>,
}

/// Apply the learner's changes for a conversation in `cwd`.
pub fn apply(store: &Store, cwd: &Path, changes: &[Change]) -> Applied {
    let mut out = Applied::default();
    let in_project = project_of(cwd).is_some();
    for c in changes {
        let scope = match Scope::parse(&c.scope) {
            Some(Scope::Project) if !in_project => Scope::Global,
            Some(s) => s,
            None => continue,
        };
        match c.op.as_str() {
            "save" => match store.save(cwd, scope, &c.name, &c.description, &c.body) {
                Ok(name) => out.saved.push(format!("{}:{name}", scope.as_str())),
                Err(e) => out.refused.push(format!("{}: {e}", c.name)),
            },
            "delete" => {
                if store.delete(cwd, scope, &c.name) {
                    out.deleted.push(format!("{}:{}", scope.as_str(), c.name));
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("paw-memory-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn memories_are_saved_read_back_replaced_and_deleted() {
        let root = tmp("store");
        let project = root.join("work/app");
        std::fs::create_dir_all(project.join(".git")).unwrap();
        std::fs::create_dir_all(project.join("src")).unwrap();
        let store = Store::new(root.join("memory"));
        let name = store.save(&project.join("src"), Scope::Project, "Deploy Steps!", "How the app is deployed", "Push a tag `v*`; CI builds it.").unwrap();
        assert_eq!(name, "deploy-steps");
        store.save(&project, Scope::Global, "editor", "The user's editor", "Zed.").unwrap();
        // The same project from its root and from a subfolder.
        let all = store.all(&project);
        assert_eq!(all.iter().map(|m| (m.scope, m.name.as_str())).collect::<Vec<_>>(), [(Scope::Project, "deploy-steps"), (Scope::Global, "editor")]);
        assert_eq!(all[0].body, "Push a tag `v*`; CI builds it.");
        assert!(store.dir(Scope::Project, &project).unwrap().join(FOLDER_FILE).is_file());
        store.save(&project, Scope::Project, "deploy-steps", "How the app is deployed", "Push a tag; then approve the deploy job.").unwrap();
        assert_eq!(store.get(Scope::Project, &project, "deploy-steps").unwrap().body, "Push a tag; then approve the deploy job.");
        assert!(store.delete(&project, Scope::Project, "deploy-steps"));
        assert!(!store.delete(&project, Scope::Project, "deploy-steps"));
        assert_eq!(store.list(Scope::Project, &project), vec![]);
        // Another project doesn't see this one's memories.
        store.save(&project, Scope::Project, "db", "Its database", "Postgres 16 on db.internal.").unwrap();
        let other = root.join("work/other");
        std::fs::create_dir_all(&other).unwrap();
        assert!(store.list(Scope::Project, &other).is_empty());
        assert_eq!(store.list(Scope::Global, &other).len(), 1);
    }

    #[test]
    fn secrets_and_bad_memories_are_refused() {
        let root = tmp("refuse");
        let store = Store::new(root.join("memory"));
        let dir = root.join("proj");
        std::fs::create_dir_all(&dir).unwrap();
        for body in [
            "The key is sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123",
            "token: ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "DB_PASSWORD=hunter2hunter2",
            "postgres://admin:s3cretpw@db.example.com/app",
        ] {
            let e = store.save(&dir, Scope::Project, "creds", "Credentials", body).unwrap_err();
            assert!(e.contains("secret"), "{body}: {e}");
        }
        // Where a secret lives is fine.
        store.save(&dir, Scope::Project, "creds", "Where the deploy key lives", "In the Keychain item `deploy-key`; CI reads DEPLOY_KEY.").unwrap();
        assert!(store.save(&dir, Scope::Project, "!!", "x", "y").is_err());
        assert!(store.save(&dir, Scope::Project, "x", " ", "y").is_err());
        assert!(store.save(&dir, Scope::Project, "x", "y", &"z".repeat(BODY_MAX + 1)).is_err());
    }

    #[test]
    fn the_prompt_holds_memories_whole_until_the_budget_then_their_names() {
        let dir = PathBuf::from("/nowhere/proj");
        let m = |name: &str, scope, body: String| Memory { name: name.into(), description: format!("about {name}"), body, scope };
        let mems = vec![m("small", Scope::Project, "kept whole".into()), m("big", Scope::Global, "x".repeat(PROMPT_BUDGET))];
        let p = prompt_block(&mems, &dir, true);
        assert!(p.contains("### small — about small\nkept whole"));
        assert!(p.contains("- big (global) — about big"));
        assert!(!p.contains(&"x".repeat(100)));
        assert!(p.contains("the memory tool keeps"));
        assert_eq!(prompt_block(&[], &dir, false), "");
    }

    #[test]
    fn the_learners_changes_are_read_and_applied() {
        let reply = "Here you go.\n<memories>\n```json\n[{\"op\":\"save\",\"scope\":\"project\",\"name\":\"release\",\"description\":\"How releases go\",\"body\":\"Tag vX.Y.Z-beta.\"},\
{\"op\":\"delete\",\"scope\":\"global\",\"name\":\"old\"},{\"op\":\"save\",\"scope\":\"global\",\"name\":\"k\",\"description\":\"key\",\"body\":\"AKIAABCDEFGHIJKLMNOP\"}]\n```\n</memories>";
        let changes = changes_of(reply).unwrap();
        assert_eq!(changes.len(), 3);
        assert_eq!(changes_of("<memories>[]</memories>"), Some(vec![]));
        assert_eq!(changes_of("nothing here"), None);

        let root = tmp("apply");
        let store = Store::new(root.join("memory"));
        let home = root.join("home-like");
        std::fs::create_dir_all(&home).unwrap();
        store.save(&home, Scope::Global, "old", "Old", "Wrong.").unwrap();
        let applied = apply(&store, &home, &changes);
        assert_eq!(applied.saved, ["project:release"]);
        assert_eq!(applied.deleted, ["global:old"]);
        assert_eq!(applied.refused.len(), 1);
    }

    #[test]
    fn the_schedule_reads_its_setting_and_knows_when_it_is_due() {
        assert_eq!(every(""), None);
        assert_eq!(every("off"), None);
        assert_eq!(every("0h"), None);
        assert_eq!(every("6h"), Some(std::time::Duration::from_secs(6 * 3600)));
        assert_eq!(every("1d"), Some(std::time::Duration::from_secs(86_400)));
        assert_eq!(every("7d"), Some(std::time::Duration::from_secs(7 * 86_400)));
        let hour = every("1h").unwrap();
        // Never learned: due right away.
        assert!(due(&LastLearn::default(), hour, 1_000));
        let last = LastLearn { at: 10_000_000, ..Default::default() };
        assert!(!due(&last, hour, 10_000_000 + 3_599_999));
        assert!(due(&last, hour, 10_000_000 + 3_600_000));

        let store = Store::new(tmp("schedule"));
        assert_eq!(last_learn(&store), LastLearn::default());
        let l = LastLearn { at: 5, sessions: 2, saved: 3, deleted: 1, failed: 0, error: String::new() };
        set_last_learn(&store, &l);
        assert_eq!(last_learn(&store), l);
    }

    #[test]
    fn one_learning_at_a_time() {
        let first = Learning::take().expect("nothing is learning yet");
        assert!(Learning::take().is_none());
        drop(first);
        assert!(Learning::take().is_some());
    }

    #[test]
    fn a_folder_outside_projects_has_no_project_scope() {
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        assert_eq!(project_of(&home), None);
        assert_eq!(project_of(Path::new("/")), None);
        let store = Store::new(PathBuf::from("/tmp/x"));
        assert!(store.dir(Scope::Project, &home).is_none());
        assert!(store.save(&home, Scope::Project, "a", "b", "c").unwrap_err().contains("global"));
    }

    #[test]
    fn transcripts_are_cut_between_entries() {
        let t = "[User]\naaa\n\n[Assistant]\nbbbb\n\n[User]\ncc\n\n";
        assert_eq!(parts(t, 20), ["[User]\naaa\n\n", "[Assistant]\nbbbb\n\n", "[User]\ncc\n\n"]);
        assert_eq!(parts(t, 1000), [t]);
        let huge = format!("{}\n\n", "é".repeat(30));
        assert!(parts(&huge, 25).iter().all(|p| p.len() <= 25));
    }
}
