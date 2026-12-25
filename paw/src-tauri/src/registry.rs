//! Agent registry: which agent CLIs Paw knows about, whether they're installed,
//! which models they offer, and how to turn (prompt, model) into a command line.
//!
//! - `AgentConfig` is user-editable and persisted to `settings.json` in the app
//!   config dir.
//! - `Detection` is computed at runtime (PATH lookup, `--version`, model discovery)
//!   and cached in memory.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

// ---------------------------------------------------------------------------
// Data model
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AgentConfig {
    pub id: String,
    pub name: String,
    /// Executable name looked up on the login-shell PATH (or an absolute path).
    pub binary: String,
    /// Command template. Placeholders: {bin} {prompt} {model} {permission}.
    /// `[[ ... ]]` marks an optional segment, dropped when a placeholder in it is empty.
    pub template: String,
    /// "claude-stream-json": prompt + follow-ups go to stdin as stream-json.
    /// "text": prompt is substituted into the command; stdin is raw text.
    pub io: String,
    pub enabled: bool,
    pub builtin: bool,
    #[serde(default)]
    pub default_model: Option<String>,
    /// Models the user added by hand (merged with discovered ones).
    #[serde(default)]
    pub custom_models: Vec<String>,
    /// How a tab keeps its conversation across prompts and restarts:
    /// "session" — the agent's own sessions: `{session}` in the template and
    ///             `session_pattern` to find the id in the agent's output;
    /// "replay"  — Paw keeps the turns and sends them along with each prompt;
    /// "none"    — every prompt stands alone.
    #[serde(default)]
    pub continuity: String,
    /// Regex with one capture group that finds the session id in the output.
    #[serde(default)]
    pub session_pattern: String,
    /// Paw's approval levels (ask, edits, auto, plan, full) → this agent's value for
    /// `{permission}`. A missing level is one the agent can't express.
    #[serde(default)]
    pub approvals: std::collections::BTreeMap<String, String>,
    /// How to allow one specific action at launch, `{rule}` being the action
    /// (e.g. `--allowedTools {rule}`). Empty: the agent has no per-action allow.
    #[serde(default)]
    pub allow_template: String,
    /// How the agent loads skills from a folder Paw prepares, `{skills}` being
    /// that folder (e.g. `--plugin-dir {skills}`). Empty: Paw tells the agent
    /// about external skills in the conversation instead (`skills_delivery`).
    /// None only in settings saved before this existed.
    #[serde(default)]
    pub skills_template: Option<String>,
    /// For agents without `skills_template`: "index" — a list of skills with
    /// the path of each SKILL.md (agents that can read files); "inline" — the
    /// skills' text itself (agents that can't open files).
    #[serde(default)]
    pub skills_delivery: String,
    /// Paw Agent, before providers: "ollama", "anthropic" or "copilot". Moved
    /// to `Settings.providers` on load and cleared (`move_paw_provider`).
    #[serde(default)]
    pub provider: String,
    /// Paw Agent, before providers: the provider's address (moved, as above).
    #[serde(default)]
    pub base_url: String,
    /// Paw Agent, before providers: where the Anthropic key came from (moved, as above).
    #[serde(default)]
    pub key_source: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct General {
    pub default_cwd: String,
    pub only_installed: bool,
    /// Agent opened by ⌘T. Falls back to the first installed, enabled agent.
    pub default_agent: Option<String>,
    /// How many shell commands to remember (0 disables history).
    pub history_size: usize,
    /// Where typed lines go in new tabs: "auto", "shell" or "agent".
    pub input_mode: String,
    /// Approval level for new tabs: "ask", "edits", "auto", "plan" or "full".
    pub approval: String,
    /// Send shell commands run in a tab (and their output) along with the next prompt.
    pub share_shell: bool,
    /// Closed sessions kept in ~/.paw/session (the oldest go first); 0 keeps all.
    pub max_sessions: usize,
    /// Agents working at the same time, across tabs and task steps; more
    /// prompts wait their turn. 0: no limit.
    pub max_agents: usize,
    /// Factory runs that may wait for their turn, per factory (a trigger that
    /// fires while its runs are going); more are turned away. 0: no limit.
    #[serde(default = "default_max_waiting")]
    pub max_waiting: usize,
    /// Where Settings › Plugins finds plugins: a URL or a folder; empty: the official catalog.
    pub plugin_source: String,
    /// The language Paw speaks, and Paw Agent answers in: "en" (default), "de" or "tr".
    #[serde(default = "default_language")]
    pub language: String,
    /// Look for a newer Paw on GitHub now and then, and say when there is one.
    #[serde(default = "default_true")]
    pub check_updates: bool,
    /// A release you chose to skip ("0.12.0"): not offered again, newer ones are.
    #[serde(default)]
    pub skip_version: String,
    /// The shell new tabs run: a path to zsh or bash, or `zsh` / `bash`;
    /// empty: your login shell ($SHELL).
    #[serde(default)]
    pub shell: String,
    /// Learn from past sessions on its own (like /learn) this often:
    /// "1h", "6h", "1d" or "7d"; empty: only when you ask.
    #[serde(default)]
    pub learn_every: String,
}

fn default_true() -> bool {
    true
}

fn default_language() -> String {
    "en".into()
}

fn default_max_waiting() -> usize {
    20
}

impl Default for General {
    fn default() -> Self {
        Self {
            default_cwd: "~".into(),
            only_installed: true,
            default_agent: Some("paw".into()),
            history_size: 1000,
            input_mode: "auto".into(),
            approval: "edits".into(),
            share_shell: true,
            max_sessions: 50,
            max_agents: 3,
            max_waiting: default_max_waiting(),
            plugin_source: String::new(),
            language: default_language(),
            check_updates: true,
            skip_version: String::new(),
            shell: String::new(),
            learn_every: String::new(),
        }
    }
}

/// Terminal themes: one for light mode and one for dark mode (Paw follows the
/// system appearance). Theme definitions live in the UI; custom and imported
/// ones are stored here as opaque JSON.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Appearance {
    pub light: String,
    pub dark: String,
    /// Paint program output colors (ANSI) with the theme's 16-color palette.
    pub light_extended: bool,
    pub dark_extended: bool,
    pub custom: Vec<serde_json::Value>,
    /// "system", "light" or "dark" — forces the appearance of Paw's windows.
    pub mode: String,
    /// Window background opacity, 0.3 … 1.0: lower lets the desktop show
    /// through, frosted just below the default and clear from 60% down
    /// ([`window_blur`]).
    pub opacity: f64,
    /// Font for the transcript, prompt and terminal view; empty: the system's monospace.
    pub font_family: String,
    /// Its size in px (⌘+ / ⌘− / ⌘0 change it).
    pub font_size: f64,
    /// Line spacing of the transcript, as a multiple of the size.
    pub line_height: f64,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            light: "paw-light".into(),
            dark: "paw-dark".into(),
            light_extended: true,
            dark_extended: true,
            custom: vec![],
            mode: "system".into(),
            opacity: 0.94,
            font_family: String::new(),
            font_size: 12.5,
            line_height: 1.6,
        }
    }
}

/// An action the user chose to always allow for one agent in one folder.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AllowRule {
    pub agent: String,
    pub folder: String,
    /// The agent's own rule text, e.g. `Bash(npm test)`.
    pub rule: String,
    /// What the user saw, e.g. `$ npm test`.
    pub label: String,
}

/// What Paw Agent needs to reach one provider.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct ProviderConfig {
    /// The provider's address; empty: its default (Copilot, ChatGPT and OpenRouter don't use it).
    pub base_url: String,
    /// Where the Anthropic key comes from; empty: automatic (Anthropic only).
    pub key_source: String,
    /// Models the user added by hand, plain ids (no provider prefix).
    pub custom_models: Vec<String>,
}

/// A provider the user added: a server speaking OpenAI's Chat Completions
/// API at `base_url`. Its API key, if any, is in the Keychain under `id`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct CustomProvider {
    /// A slug of the name, never a built-in provider's id; models are `<id>/<model>`.
    pub id: String,
    pub name: String,
    pub base_url: String,
    /// Models the user added by hand, plain ids (no provider prefix).
    pub custom_models: Vec<String>,
}

/// The providers Paw Agent can use; a model is written `provider/model`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Providers {
    pub anthropic: ProviderConfig,
    pub copilot: ProviderConfig,
    pub chatgpt: ProviderConfig,
    pub openrouter: ProviderConfig,
    pub ollama: ProviderConfig,
    /// Added by the user, in the order added.
    pub custom: Vec<CustomProvider>,
}

impl Providers {
    fn get_mut(&mut self, id: &str) -> Option<&mut ProviderConfig> {
        match id {
            "anthropic" => Some(&mut self.anthropic),
            "copilot" => Some(&mut self.copilot),
            "ollama" => Some(&mut self.ollama),
            _ => None,
        }
    }

    /// The providers Paw keeps an API key for: Anthropic, OpenRouter and the added ones.
    pub fn key_ids(&self) -> Vec<String> {
        ["anthropic", crate::paw_agent::openrouter::PROVIDER].into_iter().map(String::from).chain(self.custom.iter().map(|c| c.id.clone())).collect()
    }
}

/// Which models new tabs use and which the menus leave out (`provider/model` ids).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct ModelPrefs {
    /// Used by new tabs; None: the first listed model.
    pub default: Option<String>,
    /// Hidden from menus, /model and task steps.
    pub hidden: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Settings {
    #[serde(default)]
    pub general: General,
    #[serde(default)]
    pub agents: Vec<AgentConfig>,
    #[serde(default)]
    pub appearance: Appearance,
    #[serde(default)]
    pub allow_rules: Vec<AllowRule>,
    #[serde(default)]
    pub providers: Providers,
    #[serde(default)]
    pub models: ModelPrefs,
    /// Paw Agent's sandbox for new tabs and factories (Settings › Sandbox).
    #[serde(default)]
    pub sandbox: crate::paw_agent::sandbox::Policy,
    /// Shortcuts you changed (Settings › Keys): action id -> keys like
    /// "Cmd+Shift+D" (ui/keys.js lists the actions and their defaults).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub keys: std::collections::BTreeMap<String, Vec<String>>,
}

/// One of Paw Agent's providers, as the scan found it.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct ProviderView {
    pub id: String,
    pub name: String,
    /// "anthropic", "copilot", "chatgpt", "openrouter", "ollama", or "compatible" (added by the user).
    pub kind: String,
    pub connected: bool,
    /// One line for Settings, e.g. "signed in as octocat · the account's chat models". Never a secret.
    pub status: String,
    /// Plain ids (no provider prefix), the user's own included, no duplicates.
    pub models: Vec<String>,
    /// Only providers the user added can be removed.
    pub removable: bool,
    /// When the provider offers more than `LISTING_LIMIT` models: all of them,
    /// for Settings to search and add from (`models` then holds the added ones only).
    pub available: Vec<String>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Detection {
    pub installed: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    /// Paw Agent: every connected provider's models, as `provider/model`.
    pub models: Vec<String>,
    /// Human-readable description of where `models` came from.
    pub models_source: String,
    /// The model the CLI itself is configured to use, if we could read it.
    pub configured_model: Option<String>,
    /// Paw Agent only: Anthropic, GitHub Copilot, ChatGPT, OpenRouter, Ollama, then the added providers.
    #[serde(default)]
    pub providers: Vec<ProviderView>,
}

#[derive(Default)]
pub struct Registry {
    settings: Mutex<Option<Settings>>,
    detections: Mutex<HashMap<String, Detection>>,
    scanning: Mutex<bool>,
}

// ---------------------------------------------------------------------------
// Built-in catalog
// ---------------------------------------------------------------------------

fn builtin(id: &str, name: &str, binary: &str, template: &str, io: &str) -> AgentConfig {
    builtin_with(id, name, binary, template, io, "replay", "")
}

fn builtin_with(id: &str, name: &str, binary: &str, template: &str, io: &str, continuity: &str, pattern: &str) -> AgentConfig {
    AgentConfig {
        id: id.into(),
        name: name.into(),
        binary: binary.into(),
        template: template.into(),
        io: io.into(),
        enabled: true,
        builtin: true,
        default_model: None,
        custom_models: vec![],
        continuity: continuity.into(),
        session_pattern: pattern.into(),
        approvals: Default::default(),
        allow_template: String::new(),
        skills_template: Some(String::new()),
        skills_delivery: "index".into(),
        provider: String::new(),
        base_url: String::new(),
        key_source: String::new(),
    }
}

/// Init event Paw Agent (and Claude Code) print first; group 1 is the session id.
const INIT_SESSION_PATTERN: &str = r#"^\{"type":"system","subtype":"init".*?"session_id":"([0-9a-fA-F-]{8,})""#;

/// Paw's own agent: runs inside Paw (io "paw"), no binary or template. Its
/// providers and models are in `Settings.providers` / `Settings.models`.
fn paw_agent() -> AgentConfig {
    builtin_with("paw", "Paw Agent", "", "", "paw", "session", INIT_SESSION_PATTERN)
        .with_approvals(&[("ask", "ask"), ("edits", "edits"), ("auto", "auto"), ("plan", "plan"), ("full", "full")])
}

impl AgentConfig {
    fn with_approvals(mut self, levels: &[(&str, &str)]) -> Self {
        self.approvals = levels.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        self
    }

    fn with_allow(mut self, template: &str) -> Self {
        self.allow_template = template.into();
        self
    }

    fn with_skills(mut self, template: &str) -> Self {
        self.skills_template = Some(template.into());
        self
    }

    /// The agent can't open files: send skills' text, not their paths.
    fn skills_inline(mut self) -> Self {
        self.skills_delivery = "inline".into();
        self
    }
}

pub fn catalog() -> Vec<AgentConfig> {
    vec![
        builtin_with(
            "claude",
            "Claude Code",
            "claude",
            "{bin} -p --input-format stream-json --output-format stream-json --verbose [[--permission-mode {permission}]] [[--model {model}]] [[--resume {session}]]",
            "claude-stream-json",
            "session",
            INIT_SESSION_PATTERN,
        )
        // Claude Code's --permission-mode choices for Paw's approval levels.
        .with_approvals(&[("ask", "manual"), ("edits", "acceptEdits"), ("auto", "auto"), ("plan", "plan"), ("full", "bypassPermissions")])
        .with_allow("--allowedTools {rule}")
        // External skills: a plugin folder Paw keeps (skills/ links to each one).
        .with_skills("--plugin-dir {skills}"),
        // Codex prints "session id: <uuid>" (stderr) and resumes with `exec resume <id>`.
        builtin_with(
            "codex",
            "Codex CLI",
            "codex",
            "{bin} exec --skip-git-repo-check [[-m {model}]] [[resume {session}]] {prompt}",
            "text",
            "session",
            r"session id:\s*([0-9a-fA-F-]{36})",
        ),
        builtin("gemini", "Gemini CLI", "gemini", "{bin} [[-m {model}]] -p {prompt}", "text"),
        builtin("opencode", "opencode", "opencode", "{bin} run [[-m {model}]] {prompt}", "text"),
        builtin(
            "aider",
            "Aider",
            "aider",
            "{bin} --no-pretty --yes-always --no-check-update [[--model {model}]] --message {prompt}",
            "text",
        )
        .skills_inline(),
        builtin("cursor-agent", "Cursor Agent", "cursor-agent", "{bin} -p [[--model {model}]] {prompt}", "text"),
        builtin("qwen", "Qwen Code", "qwen", "{bin} [[-m {model}]] -p {prompt}", "text"),
        builtin("goose", "Goose", "goose", "{bin} run -t {prompt}", "text"),
        // GitHub Copilot CLI, on the user's Copilot subscription. `-p` runs one
        // prompt and ends with a `copilot --resume=SESSION-ID` hint.
        // Without a permission flag, actions that need approval are declined
        // (Paw's "ask"); deny rules beat allows, so plan mode holds.
        builtin_with(
            "copilot",
            "GitHub Copilot CLI",
            "copilot",
            "{bin} -p {prompt} --no-color --no-auto-update [[--model {model}]] [[{permission}]] [[--resume={session}]]",
            "text",
            "session",
            r"copilot --resume=([0-9a-fA-F-]{8,})",
        )
        .with_approvals(&[("edits", "--allow-tool=write"), ("plan", "--deny-tool=shell,write"), ("full", "--allow-all-tools")])
        // Skills' text goes in the prompt: reading files outside the folder needs approval.
        .skills_inline(),
        paw_agent(),
    ]
}

/// Deprecated: CLI agents (feature "cli-agents").
/// Models we suggest when a CLI has no way to list them. Users can add more.
fn suggested_models(id: &str) -> &'static [&'static str] {
    match id {
        "claude" => &[
            "opus",
            "sonnet",
            "haiku",
            "fable",
            "claude-opus-5-5",
            "claude-sonnet-5-5",
            "claude-haiku-5-5",
            "claude-fable-5-2",
        ],
        "codex" => &["gpt-5-codex", "gpt-5"],
        // From GitHub's docs; `auto` lets Copilot choose. `copilot` lists more in /model.
        "copilot" => &["auto", "claude-haiku-4.5", "gpt-5.3-codex"],
        "gemini" | "qwen" => &[],
        "aider" => &["sonnet", "opus", "gpt-5"],
        _ => &[],
    }
}

// ---------------------------------------------------------------------------
// Persistence
// ---------------------------------------------------------------------------

fn settings_path(app: &AppHandle) -> Option<PathBuf> {
    crate::paths::config_dir(&app).map(|d| d.join("settings.json"))
}

/// Templates earlier versions of Paw shipped. A saved built-in agent whose
/// template is still one of these gets the current default; edited ones are kept.
const OLD_TEMPLATES: &[(&str, &str)] = &[
    ("claude", "{bin} -p --input-format stream-json --output-format stream-json --verbose [[--permission-mode {permission}]] [[--model {model}]]"),
    ("codex", "{bin} exec [[-m {model}]] {prompt}"),
    ("gemini", "{bin} [[-m {model}]] -p {prompt}"),
    ("opencode", "{bin} run [[-m {model}]] {prompt}"),
    ("aider", "{bin} --no-pretty --yes-always --no-check-update [[--model {model}]] --message {prompt}"),
    ("cursor-agent", "{bin} -p [[--model {model}]] {prompt}"),
    ("qwen", "{bin} [[-m {model}]] -p {prompt}"),
    ("goose", "{bin} run -t {prompt}"),
];

/// Levels added to the catalog after an agent was saved (auto). They are
/// added only while the agent's other levels are still the catalog's, so a
/// mapping the user wrote stays as it is.
fn add_new_levels(a: &mut AgentConfig, def: &AgentConfig) {
    const NEW: &[&str] = &["auto"];
    let untouched = a.approvals.iter().all(|(k, v)| def.approvals.get(k) == Some(v));
    if !untouched {
        return;
    }
    for l in NEW {
        if let (false, Some(v)) = (a.approvals.contains_key(*l), def.approvals.get(*l)) {
            a.approvals.insert(l.to_string(), v.clone());
        }
    }
}

/// Bring saved built-in agents up to the current catalog without losing edits.
fn migrate_agents(agents: &mut [AgentConfig]) {
    let cat = catalog();
    for a in agents.iter_mut().filter(|a| a.builtin) {
        let Some(def) = cat.iter().find(|b| b.id == a.id) else { continue };
        let pristine = a.template == def.template || OLD_TEMPLATES.iter().any(|(id, t)| *id == a.id && *t == a.template);
        if pristine {
            a.template = def.template.clone();
            a.io = def.io.clone();
            a.continuity = def.continuity.clone();
            a.session_pattern = def.session_pattern.clone();
        }
        if a.approvals.is_empty() {
            a.approvals = def.approvals.clone();
        }
        add_new_levels(a, def);
        if a.allow_template.is_empty() {
            a.allow_template = def.allow_template.clone();
        }
        if a.skills_template.is_none() {
            a.skills_template = def.skills_template.clone();
        }
        if a.skills_delivery.is_empty() {
            a.skills_delivery = def.skills_delivery.clone();
        }
        if a.io == "paw" {
            a.continuity = def.continuity.clone();
            a.session_pattern = def.session_pattern.clone();
            continue;
        }
        if !pristine && a.continuity.is_empty() {
            // Edited template: keep it, and fall back to Paw's own history.
            a.continuity = if a.template.contains("{session}") { def.continuity.clone() } else { "replay".into() };
            if a.session_pattern.is_empty() {
                a.session_pattern = def.session_pattern.clone();
            }
        }
    }
    for a in agents.iter_mut().filter(|a| !a.builtin && a.continuity.is_empty()) {
        a.continuity = "replay".into();
    }
    for a in agents.iter_mut().filter(|a| !a.builtin) {
        a.skills_template.get_or_insert_with(String::new);
        if a.skills_delivery.is_empty() {
            a.skills_delivery = "index".into();
        }
    }
}

/// Settings saved before the app was renamed (Hive → Paw): its built-in
/// themes and its own agent had "hive" in their ids.
fn rename_from_hive(s: &mut Settings) {
    for id in [&mut s.appearance.light, &mut s.appearance.dark] {
        if let Some(rest) = id.strip_prefix("hive-") {
            *id = format!("paw-{rest}");
        }
    }
    for a in s.agents.iter_mut().filter(|a| a.builtin && a.id == "hive") {
        a.id = "paw".into();
        a.io = "paw".into();
        if a.name == "Hive Agent" {
            a.name = "Paw Agent".into();
        }
        if a.key_source == "hive" {
            a.key_source = "paw".into();
        }
    }
    if s.general.default_agent.as_deref() == Some("hive") {
        s.general.default_agent = Some("paw".into());
    }
}

/// Built-in agents Paw no longer ships. Ollama runs inside Paw Agent now, so
/// the old `ollama run` agent goes, and Paw Agent takes over as the default.
const RETIRED: &[&str] = &["ollama"];
fn drop_retired_agents(s: &mut Settings) {
    s.agents.retain(|a| !(a.builtin && RETIRED.contains(&a.id.as_str())));
    if s.general.default_agent.as_deref().is_some_and(|d| RETIRED.contains(&d)) {
        s.general.default_agent = Some("paw".into());
    }
}

/// Settings saved before Paw Agent had providers: its one provider's
/// address, key source, own models and default model sat on the agent. They
/// move to `providers` / `models` and are cleared on the agent, so this runs
/// once. A default model already chosen in `models` is kept.
fn move_paw_provider(s: &mut Settings) {
    let Some(a) = s.agents.iter_mut().find(|a| a.io == "paw" && !a.provider.is_empty()) else { return };
    let provider = std::mem::take(&mut a.provider);
    let base_url = std::mem::take(&mut a.base_url);
    let key_source = std::mem::take(&mut a.key_source);
    let custom_models = std::mem::take(&mut a.custom_models);
    let default_model = a.default_model.take();
    // Paw Agent had these three; unknown providers ran as Ollama.
    let p = match provider.as_str() {
        "anthropic" | "copilot" => provider.as_str(),
        _ => "ollama",
    };
    if !key_source.is_empty() {
        s.providers.anthropic.key_source = key_source;
    }
    let Some(cfg) = s.providers.get_mut(p) else { return };
    if !base_url.trim().is_empty() && p != crate::paw_agent::copilot::PROVIDER {
        cfg.base_url = base_url;
    }
    for m in custom_models {
        if !m.trim().is_empty() && !cfg.custom_models.contains(&m) {
            cfg.custom_models.push(m);
        }
    }
    if let Some(d) = default_model.filter(|d| !d.trim().is_empty()) {
        let (p, m) = crate::paw_agent::split_provider(p, &d);
        s.models.default.get_or_insert_with(|| format!("{p}/{m}"));
    }
}

fn load(app: &AppHandle) -> Settings {
    let mut s: Settings = settings_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    rename_from_hive(&mut s);
    drop_retired_agents(&mut s);
    move_paw_provider(&mut s);
    migrate_agents(&mut s.agents);
    // Add built-ins that are missing (new catalog entries, or a fresh install).
    for b in catalog() {
        if !s.agents.iter().any(|a| a.id == b.id) {
            s.agents.push(b);
        }
    }
    s
}

fn persist(app: &AppHandle, s: &Settings) -> Result<(), String> {
    let p = settings_path(app).ok_or("No config directory")?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(&p, json).map_err(|e| e.to_string())
}

impl Registry {
    /// Read settings.json again next time (the window may have changed it).
    pub fn forget(&self) {
        *self.settings.lock().unwrap() = None;
    }

    pub fn settings(&self, app: &AppHandle) -> Settings {
        let mut guard = self.settings.lock().unwrap();
        guard.get_or_insert_with(|| load(app)).clone()
    }
}

// ---------------------------------------------------------------------------
// Detection
// ---------------------------------------------------------------------------

/// PATH as seen by the user's login shell (GUI apps get a minimal one).
static LOGIN_PATH: OnceLock<String> = OnceLock::new();

pub fn login_path() -> &'static str {
    LOGIN_PATH.get_or_init(|| {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        run_timeout(&shell, &["-lc", "printf %s \"$PATH\""], Duration::from_secs(8))
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| std::env::var("PATH").unwrap_or_default())
    })
}

/// Run a program with a timeout; returns stdout (falls back to stderr) on exit.
fn run_timeout(program: &str, args: &[&str], timeout: Duration) -> Option<String> {
    let mut child = Command::new(program)
        .args(args)
        // Children (e.g. node-based CLIs) need the login-shell PATH to find their
        // interpreters. While computing login_path itself, inherit our own PATH.
        .env("PATH", LOGIN_PATH.get().cloned().unwrap_or_else(|| std::env::var("PATH").unwrap_or_default()))
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let mut err = child.stderr.take()?;
    let t_out = thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let t_err = thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => thread::sleep(Duration::from_millis(40)),
            Err(_) => return None,
        }
    }
    let o = t_out.join().unwrap_or_default();
    let e = t_err.join().unwrap_or_default();
    Some(if o.trim().is_empty() { e } else { o })
}

/// Run a program found on the login PATH with extra environment variables.
pub fn run_with_env(binary: &str, args: &[&str], env: &[(&str, &str)], timeout: Duration) -> Option<String> {
    let path = which(binary)?;
    let mut cmd = Command::new(&path);
    cmd.args(args)
        .env("PATH", login_path())
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        if !v.is_empty() {
            cmd.env(k, v);
        }
    }
    let mut child = cmd.spawn().ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => thread::sleep(Duration::from_millis(30)),
            Err(_) => return None,
        }
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    Some(out)
}

/// A provider offering more models than this lists none by itself: the user
/// picks the ones to show from `available`.
const LISTING_LIMIT: usize = 25;

fn dedup(models: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut list: Vec<String> = vec![];
    for m in models {
        if !m.trim().is_empty() && !list.contains(&m) {
            list.push(m);
        }
    }
    list
}

/// A provider's view. Up to `LISTING_LIMIT` offered (`listed`) models: they
/// are its models, then the user's own. More: the user's own only, and the
/// offered ones are `available`.
fn provider_view(id: &str, name: &str, kind: &str, connected: bool, mut status: String, listed: Vec<String>, custom: &[String]) -> ProviderView {
    let (models, available) = if listed.len() <= LISTING_LIMIT {
        (dedup(listed.into_iter().chain(custom.iter().cloned())), vec![])
    } else {
        let available = dedup(listed);
        let more = format!("{} models available — add the ones you want", available.len());
        status = if status.is_empty() { more } else { format!("{status} · {more}") };
        (dedup(custom.iter().cloned()), available)
    };
    ProviderView { id: id.into(), name: name.into(), kind: kind.into(), connected, status, models, removable: kind == "compatible", available }
}

/// Anthropic: connected with any usable API key or Claude sign-in.
fn detect_anthropic(cfg: &ProviderConfig) -> ProviderView {
    let sources = crate::paw_agent::keys::list(&crate::paw_agent::keys::System);
    let chosen = sources
        .iter()
        .find(|s| s.usable && s.id == cfg.key_source)
        .or_else(|| sources.iter().find(|s| s.usable));
    let status = match chosen {
        Some(s) => s.name(),
        None => "no usable API key or Claude sign-in found yet".into(),
    };
    let models = crate::paw_agent::ANTHROPIC_MODELS.iter().map(|m| m.to_string()).collect();
    provider_view("anthropic", "Anthropic", "anthropic", chosen.is_some(), status, models, &cfg.custom_models)
}

/// GitHub Copilot: connected with Paw's sign-in or Copilot CLI's. The
/// account's models need Paw's own sign-in; otherwise the suggested ones.
fn detect_copilot(cfg: &ProviderConfig) -> ProviderView {
    use crate::paw_agent::copilot;
    let mut st = copilot::status(&copilot::user_home());
    // Trying a first start: not Copilot CLI's sign-in, only this Paw's.
    if crate::paths::outside_hidden() {
        st.cli = None;
    }
    // Detection runs on its own thread, outside the async runtime.
    let listed = if st.signed_in { tauri::async_runtime::block_on(copilot::list_models()) } else { None };
    let who = match &st.cli {
        _ if st.signed_in => format!("signed in as {}", st.login.as_deref().filter(|l| !l.is_empty()).unwrap_or("you")),
        Some(cli) => format!("Copilot CLI's sign-in ({cli})"),
        None => "not signed in yet".into(),
    };
    let connected = st.signed_in || st.cli.is_some();
    let status = match (&listed, connected) {
        (Some(_), _) => format!("{who} · the account's chat models"),
        (None, true) if st.signed_in => format!("{who} · suggested models (couldn't list the account's)"),
        (None, true) => format!("{who} · suggested models (sign in with GitHub to list the account's)"),
        (None, false) => who,
    };
    let models = listed.unwrap_or_else(|| copilot::MODELS.iter().map(|m| m.to_string()).collect());
    provider_view(copilot::PROVIDER, "GitHub Copilot", "copilot", connected, status, models, &cfg.custom_models)
}

/// ChatGPT: connected with Paw's sign-in. Its models are the plan's in Rig's catalog.
fn detect_chatgpt(cfg: &ProviderConfig) -> ProviderView {
    use crate::paw_agent::chatgpt;
    let st = chatgpt::status();
    let status = match (st.signed_in, st.login) {
        (true, Some(login)) => format!("signed in as {login}"),
        (true, None) => "signed in".into(),
        (false, _) => "not signed in yet".into(),
    };
    let listed = if st.signed_in { chatgpt::list_models() } else { vec![] };
    provider_view(chatgpt::PROVIDER, "ChatGPT", "chatgpt", st.signed_in, status, listed, &cfg.custom_models)
}

/// OpenRouter: connected with a key (signed in or pasted). Its models are
/// the ones that can call tools.
fn detect_openrouter(cfg: &ProviderConfig) -> ProviderView {
    use crate::paw_agent::openrouter;
    let connected = crate::paw_agent::keychain::has(openrouter::PROVIDER); // without reading the key: no prompt
    if !connected {
        return provider_view(openrouter::PROVIDER, "OpenRouter", "openrouter", false, "not connected yet".into(), vec![], &cfg.custom_models);
    }
    // Detection runs on its own thread, outside the async runtime.
    let listed = tauri::async_runtime::block_on(openrouter::list_models());
    provider_view(openrouter::PROVIDER, "OpenRouter", "openrouter", true, "key saved".into(), listed, &cfg.custom_models)
}

/// A provider the user added: connected when `<base_url>/models` answers
/// with a model list (asked with its key, if it has one).
fn detect_custom(c: &CustomProvider) -> ProviderView {
    let base = c.base_url.trim();
    let view = |connected, status: String, listed| provider_view(&c.id, &c.name, "compatible", connected, status, listed, &c.custom_models);
    if base.is_empty() {
        return view(false, "no address yet".into(), vec![]);
    }
    let key = crate::paw_agent::keychain::get(&c.id);
    match tauri::async_runtime::block_on(crate::paw_agent::compatible::list_models(base, key.as_deref())) {
        Ok(listed) if listed.len() <= LISTING_LIMIT => view(true, format!("{} models", listed.len()), listed),
        Ok(listed) => view(true, String::new(), listed),
        Err(e) => view(false, format!("couldn't reach {base}: {e}"), vec![]),
    }
}

/// Ollama: connected when `ollama list` answers from its address. Only the
/// models that can call tools are listed.
fn detect_ollama(cfg: &ProviderConfig) -> ProviderView {
    // Trying a first start: Ollama on this Mac counts as not there.
    if crate::paths::outside_hidden() {
        return provider_view("ollama", "Ollama", "ollama", false, "not running (hidden: PAW_HIDE_PROVIDERS)".into(), vec![], &cfg.custom_models);
    }
    let host = if cfg.base_url.trim().is_empty() { crate::paw_agent::DEFAULT_OLLAMA_URL } else { cfg.base_url.trim() };
    // Its table starts with a NAME header; when the server can't be reached
    // only an error comes, on stderr.
    let list = run_with_env("ollama", &["list"], &[("OLLAMA_HOST", host)], Duration::from_secs(15))
        .filter(|out| out.lines().next().is_some_and(|l| l.starts_with("NAME")));
    let Some(list) = list else {
        let status = if which("ollama").is_some() { format!("not running at {host}") } else { "Ollama not found — install it".into() };
        return provider_view("ollama", "Ollama", "ollama", false, status, vec![], &cfg.custom_models);
    };
    let checks: Vec<_> = list
        .lines()
        .skip(1)
        .filter_map(|l| l.split_whitespace().next())
        .map(|m| {
            let (host, m) = (host.to_string(), m.to_string());
            thread::spawn(move || {
                let tools = crate::paw_agent::ollama_supports_tools(&host, &m);
                (m, tools)
            })
        })
        .collect();
    let (mut with, mut without) = (vec![], vec![]);
    for h in checks {
        if let Ok((m, tools)) = h.join() {
            if tools == Some(false) { without.push(m) } else { with.push(m) }
        }
    }
    let status = if without.is_empty() {
        format!("running at {host} · models with tool support")
    } else {
        format!("running at {host} · models with tool support; left out: {}", without.join(", "))
    };
    provider_view("ollama", "Ollama", "ollama", true, status, with, &cfg.custom_models)
}

/// A provider's detection, and its view when the check itself fails.
type Check<'a> = (ProviderView, Box<dyn FnOnce() -> ProviderView + Send + 'a>);

/// Paw Agent: built in, so always available. It reports each provider, and
/// its models are the connected providers' as `provider/model`.
fn detect_paw(providers: &Providers) -> Detection {
    let failed = |id: &str, name: &str, kind: &str, custom: &[String]| provider_view(id, name, kind, false, "couldn't check".into(), vec![], custom);
    let p = providers;
    let mut checks: Vec<Check> = vec![
        (failed("anthropic", "Anthropic", "anthropic", &p.anthropic.custom_models), Box::new(|| detect_anthropic(&p.anthropic))),
        (failed("copilot", "GitHub Copilot", "copilot", &p.copilot.custom_models), Box::new(|| detect_copilot(&p.copilot))),
        (failed("chatgpt", "ChatGPT", "chatgpt", &p.chatgpt.custom_models), Box::new(|| detect_chatgpt(&p.chatgpt))),
        (failed("openrouter", "OpenRouter", "openrouter", &p.openrouter.custom_models), Box::new(|| detect_openrouter(&p.openrouter))),
        (failed("ollama", "Ollama", "ollama", &p.ollama.custom_models), Box::new(|| detect_ollama(&p.ollama))),
    ];
    for c in &p.custom {
        checks.push((failed(&c.id, &c.name, "compatible", &c.custom_models), Box::new(move || detect_custom(c))));
    }
    let views: Vec<ProviderView> = thread::scope(|s| {
        let running: Vec<_> = checks.into_iter().map(|(fallback, check)| (fallback, s.spawn(check))).collect();
        running.into_iter().map(|(fallback, h)| h.join().unwrap_or(fallback)).collect()
    });
    let connected: Vec<&ProviderView> = views.iter().filter(|v| v.connected).collect();
    let models = connected.iter().flat_map(|v| v.models.iter().map(|m| format!("{}/{m}", v.id))).collect();
    let models_source = if connected.is_empty() {
        "No provider connected yet".into()
    } else {
        connected.iter().map(|v| v.name.as_str()).collect::<Vec<_>>().join(" · ")
    };
    Detection {
        installed: true,
        version: Some("built-in".into()),
        models,
        models_source,
        providers: views,
        ..Default::default()
    }
}

pub(crate) fn which(binary: &str) -> Option<String> {
    if binary.contains('/') {
        let p = expand_home(binary);
        return p.is_file().then(|| p.display().to_string());
    }
    for dir in login_path().split(':') {
        let p = PathBuf::from(dir).join(binary);
        if let Ok(meta) = std::fs::metadata(&p) {
            use std::os::unix::fs::PermissionsExt;
            if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
                return Some(p.display().to_string());
            }
        }
    }
    None
}

fn expand_home(p: &str) -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    match p.strip_prefix("~/") {
        Some(rest) => PathBuf::from(home).join(rest),
        None if p == "~" => PathBuf::from(home),
        None => PathBuf::from(p),
    }
}

fn read_home(rel: &str) -> Option<String> {
    std::fs::read_to_string(expand_home(&format!("~/{rel}"))).ok()
}

/// `model = "..."` from a simple TOML file (top-level key only).
fn toml_model(text: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            break; // stop at first table; only top-level keys matter
        }
        if let Some(rest) = line.strip_prefix("model") {
            let rest = rest.trim_start();
            if let Some(v) = rest.strip_prefix('=') {
                return Some(v.trim().trim_matches('"').to_string()).filter(|s| !s.is_empty());
            }
        }
    }
    None
}

fn json_model(text: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    match v.get("model")? {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Object(o) => o.get("name").and_then(|n| n.as_str()).map(String::from),
        _ => None,
    }
}

/// Deprecated: CLI agents (feature "cli-agents").
fn discover_models(id: &str, path: &str) -> (Vec<String>, String, Option<String>) {
    let long = Duration::from_secs(15);
    let lines = |s: String| -> Vec<String> {
        s.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
    };
    match id {
        "opencode" => {
            if let Some(out) = run_timeout(path, &["models"], long) {
                let models: Vec<String> = lines(out).into_iter().filter(|l| l.contains('/')).collect();
                if !models.is_empty() {
                    return (models, "opencode models".into(), None);
                }
            }
            (vec![], "opencode models (failed)".into(), None)
        }
        _ => {
            let configured = match id {
                "claude" => read_home(".claude/settings.json").and_then(|t| json_model(&t)),
                "codex" => read_home(".codex/config.toml").and_then(|t| toml_model(&t)),
                "gemini" => read_home(".gemini/settings.json").and_then(|t| json_model(&t)),
                "qwen" => read_home(".qwen/settings.json").and_then(|t| json_model(&t)),
                "copilot" => read_home(".copilot/settings.json").and_then(|t| json_model(&t)),
                "aider" => read_home(".aider.conf.yml").and_then(|t| {
                    t.lines()
                        .find_map(|l| l.trim().strip_prefix("model:").map(|v| v.trim().trim_matches('"').to_string()))
                }),
                _ => None,
            };
            let mut models: Vec<String> = suggested_models(id).iter().map(|s| s.to_string()).collect();
            if let Some(c) = &configured {
                if !models.contains(c) {
                    models.insert(0, c.clone());
                }
            }
            let src = if models.is_empty() {
                "no model list available — add models by hand".into()
            } else {
                "built-in suggestions".into()
            };
            (models, src, configured)
        }
    }
}

/// Paw Agent's detection, or (deprecated: CLI agents, feature "cli-agents")
/// a CLI's: found on PATH, its version and models.
fn detect_one(cfg: &AgentConfig, providers: &Providers) -> Detection {
    if cfg.io == "paw" {
        return detect_paw(providers);
    }
    let Some(path) = which(&cfg.binary) else {
        return Detection { models_source: "not installed".into(), ..Default::default() };
    };
    let version = run_timeout(&path, &["--version"], Duration::from_secs(8))
        .and_then(|s| s.lines().map(str::trim).find(|l| !l.is_empty()).map(String::from));
    let (models, models_source, configured_model) = discover_models(&cfg.id, &path);
    Detection { installed: true, path: Some(path), version, models, models_source, configured_model, providers: vec![] }
}

/// Detect every agent. Without the "cli-agents" feature only Paw Agent is
/// looked at; CLI agents get no entry.
fn scan(agents: &[AgentConfig], providers: &Providers) -> HashMap<String, Detection> {
    login_path(); // resolve once before fanning out
    let handles: Vec<_> = agents
        .iter()
        .filter(|a| a.io == "paw" || cfg!(feature = "cli-agents"))
        .cloned()
        .map(|a| {
            let providers = providers.clone();
            thread::spawn(move || (a.id.clone(), detect_one(&a, &providers)))
        })
        .collect();
    handles.into_iter().filter_map(|h| h.join().ok()).collect()
}

/// Kick off a background scan; emits `agents:detected` with the result map.
pub fn start_scan(app: AppHandle) {
    let reg = app.state::<Registry>();
    {
        let mut s = reg.scanning.lock().unwrap();
        if *s {
            return;
        }
        *s = true;
    }
    let Settings { agents, providers, .. } = reg.settings(&app);
    thread::spawn(move || {
        let result = scan(&agents, &providers);
        let reg = app.state::<Registry>();
        *reg.detections.lock().unwrap() = result.clone();
        *reg.scanning.lock().unwrap() = false;
        let _ = app.emit("agents:detected", result);
    });
}

impl Providers {
    /// A provider's address and (Anthropic's) key source as Settings keep
    /// them: for a caller that names only the provider (another app over
    /// the daemon's socket).
    pub fn defaults(&self, provider: &str) -> (String, String) {
        let cfg = match provider {
            "anthropic" => Some(&self.anthropic),
            "copilot" => Some(&self.copilot),
            "chatgpt" => Some(&self.chatgpt),
            "openrouter" => Some(&self.openrouter),
            "ollama" => Some(&self.ollama),
            _ => None,
        };
        match cfg {
            Some(c) => (c.base_url.clone(), if provider == "anthropic" { c.key_source.clone() } else { String::new() }),
            None => (self.custom.iter().find(|c| c.id == provider).map(|c| c.base_url.clone()).unwrap_or_default(), String::new()),
        }
    }
}

/// What another app shows to pick a Paw Agent model from: each provider,
/// whether it's connected, and its models (minus the ones hidden in
/// Settings), and the default model. Checks the providers again when asked
/// to (`rescan`) or when nothing was checked yet; else answers what the
/// last check found.
pub async fn paw_models(app: AppHandle, rescan: bool) -> Result<serde_json::Value, String> {
    let reg = app.state::<Registry>();
    // The window may have changed them since.
    reg.forget();
    let settings = reg.settings(&app);
    let cached = reg.detections.lock().unwrap().get("paw").cloned();
    let detection = match cached {
        Some(d) if !rescan => d,
        _ => {
            let providers = settings.providers.clone();
            let (tx, rx) = tokio::sync::oneshot::channel();
            // Detection blocks (`ollama list`, model lists): its own thread.
            thread::spawn(move || {
                let _ = tx.send(detect_paw(&providers));
            });
            let d = rx.await.map_err(|_| "Paw couldn't check its providers.".to_string())?;
            reg.detections.lock().unwrap().insert("paw".into(), d.clone());
            d
        }
    };
    let hidden = &settings.models.hidden;
    let providers: Vec<serde_json::Value> = detection
        .providers
        .iter()
        .map(|p| {
            let models: Vec<&String> = p.models.iter().filter(|m| !hidden.contains(&format!("{}/{m}", p.id))).collect();
            serde_json::json!({ "id": p.id, "name": p.name, "kind": p.kind, "connected": p.connected, "status": p.status, "models": models })
        })
        .collect();
    Ok(serde_json::json!({ "providers": providers, "default": settings.models.default }))
}

// ---------------------------------------------------------------------------
// Command templates
// ---------------------------------------------------------------------------

pub fn shell_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:=@+,".contains(c)) {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Expand placeholders in `seg`. Errs with the key name if a placeholder was empty.
fn expand(seg: &str, vals: &HashMap<&str, String>) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = seg;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let Some(j) = after.find('}') else {
            out.push_str(&rest[i..]);
            return Ok(out);
        };
        let key = &after[..j];
        match vals.get(key) {
            Some(v) if !v.is_empty() => out.push_str(&shell_quote(v)),
            Some(_) => return Err(key.to_string()),
            None => {
                // Unknown placeholder: keep literally.
                out.push('{');
                out.push_str(key);
                out.push('}');
            }
        }
        rest = &after[j + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Deprecated: CLI agents (feature "cli-agents").
/// A CLI agent's command line from its template.
pub fn render(template: &str, vals: &HashMap<&str, String>) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find("[[") {
        out.push_str(&expand(&rest[..i], vals).map_err(missing)?);
        let after = &rest[i + 2..];
        let j = after.find("]]").ok_or("Unclosed [[ in template")?;
        if let Ok(s) = expand(&after[..j], vals) {
            out.push_str(&s);
        }
        rest = &after[j + 2..];
    }
    out.push_str(&expand(rest, vals).map_err(missing)?);
    Ok(collapse_spaces_outside_quotes(&out))
}

/// Tidy runs of whitespace left by dropped `[[ … ]]` segments — but only
/// outside single quotes, so multi-line prompts keep their line breaks.
fn collapse_spaces_outside_quotes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut quoted = false;
    let mut pending_space = false;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if quoted {
            out.push(c);
            if c == '\'' {
                quoted = false;
            }
            continue;
        }
        if c.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(c);
        if c == '\\' {
            // `\'` (how a quote is written inside '…'): the next char is literal.
            if let Some(n) = chars.next() {
                out.push(n);
            }
        } else if c == '\'' {
            quoted = true;
        }
    }
    out
}

fn missing(key: String) -> String {
    match key.as_str() {
        "model" => "This agent needs a model — pick one.".into(),
        "prompt" => "Describe the task first.".into(),
        k => format!("Missing value for {{{k}}}"),
    }
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn get_settings(app: AppHandle, reg: State<'_, Registry>) -> Settings {
    reg.settings(&app)
}

#[tauri::command]
pub fn save_settings(app: AppHandle, reg: State<'_, Registry>, settings: Settings) -> Result<(), String> {
    persist(&app, &settings)?;
    *reg.settings.lock().unwrap() = Some(settings.clone());
    apply_window_theme(&app, &settings.appearance.mode);
    apply_window_blur(&app, settings.appearance.opacity);
    let _ = app.emit("settings:changed", settings);
    Ok(())
}

/// How much of the frosted blur behind the main window shows at an opacity:
/// all of it at the default (94%) and above, none at 60% and below, so a
/// lower opacity makes the window see-through instead of only more frosted.
/// app.js › windowBlur matches it for the page's own blurs.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn window_blur(opacity: f64) -> f64 {
    ((opacity - 0.6) / 0.34).clamp(0.0, 1.0)
}

/// The tag window-vibrancy (Tauri's window effects) gives its blur view.
#[cfg(target_os = "macos")]
const BLUR_VIEW_TAG: isize = 91376254;

/// Fade the blur of the main window and of tabs in windows of their own
/// (their `Effect::Sidebar` view) to match the opacity.
pub fn apply_window_blur(app: &AppHandle, opacity: f64) {
    #[cfg(target_os = "macos")]
    for w in app.webview_windows().into_values().filter(|w| w.label() == "main" || w.label().starts_with(crate::tab_windows::PREFIX)) {
        let alpha = window_blur(opacity);
        let win = w.clone();
        let _ = w.run_on_main_thread(move || {
            let Ok(ptr) = win.ns_window() else { return };
            // SAFETY: the pointer is this live window's NSWindow, used on the main thread.
            let window = unsafe { &*(ptr as *const objc2_app_kit::NSWindow) };
            if let Some(blur) = window.contentView().and_then(|v| v.viewWithTag(BLUR_VIEW_TAG)) {
                blur.setAlphaValue(alpha);
            }
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, opacity);
}

/// The macOS appearance for a mode: None follows the system.
pub fn window_theme(mode: &str) -> Option<tauri::Theme> {
    match mode {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    }
}

/// Force (or release) light/dark on every Paw window. The webviews' CSS
/// `prefers-color-scheme` and the vibrancy material follow it.
pub fn apply_window_theme(app: &AppHandle, mode: &str) {
    for w in app.webview_windows().values() {
        let _ = w.set_theme(window_theme(mode));
    }
}

/// Return cached detections (and start a scan if none yet / `rescan`).
#[tauri::command]
pub fn get_detections(app: AppHandle, reg: State<'_, Registry>, rescan: Option<bool>) -> HashMap<String, Detection> {
    let cached = reg.detections.lock().unwrap().clone();
    if rescan.unwrap_or(false) || cached.is_empty() {
        start_scan(app);
    }
    cached
}

#[tauri::command]
pub fn is_scanning(reg: State<'_, Registry>) -> bool {
    *reg.scanning.lock().unwrap()
}

/// Deprecated: CLI agents (feature "cli-agents").
/// Build the command line for an agent definition.
#[tauri::command]
pub fn render_command(
    reg: State<'_, Registry>,
    agent: AgentConfig,
    prompt: Option<String>,
    model: Option<String>,
    permission: Option<String>,
    session: Option<String>,
) -> Result<String, String> {
    if !cfg!(feature = "cli-agents") {
        return Err(crate::agents::CLI_AGENTS_OFF.into());
    }
    let bin = reg
        .detections
        .lock()
        .unwrap()
        .get(&agent.id)
        .and_then(|d| d.path.clone())
        .unwrap_or_else(|| agent.binary.clone());
    let mut vals = HashMap::new();
    vals.insert("bin", bin);
    vals.insert("prompt", prompt.unwrap_or_default());
    vals.insert("model", model.unwrap_or_default());
    vals.insert("permission", permission.unwrap_or_default());
    vals.insert("session", session.unwrap_or_default());
    render(&agent.template, &vals)
}

/// Deprecated: CLI agents (feature "cli-agents").
/// A built-in agent as the catalog has it. None without the feature (as for
/// an id the catalog doesn't know).
#[tauri::command]
pub fn reset_agent(id: String) -> Option<AgentConfig> {
    if !cfg!(feature = "cli-agents") {
        return None;
    }
    catalog().into_iter().find(|a| a.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blur_fades_from_the_default_opacity_to_clear_at_60_percent() {
        assert_eq!(window_blur(1.0), 1.0);
        assert!((window_blur(0.94) - 1.0).abs() < 1e-9);
        assert!((window_blur(0.77) - 0.5).abs() < 1e-9);
        assert_eq!(window_blur(0.6), 0.0);
        assert_eq!(window_blur(0.3), 0.0);
    }

    #[test]
    fn provider_defaults_come_from_settings() {
        let mut p = Providers::default();
        p.anthropic.key_source = "claude-code-keychain".into();
        p.anthropic.base_url = "https://gw.example".into();
        p.ollama.base_url = "http://box:11434".into();
        p.ollama.key_source = "ignored".into();
        p.custom.push(CustomProvider { id: "lab".into(), name: "Lab".into(), base_url: "http://lab:8000/v1".into(), custom_models: vec![] });
        assert_eq!(p.defaults("anthropic"), ("https://gw.example".to_string(), "claude-code-keychain".to_string()));
        assert_eq!(p.defaults("ollama"), ("http://box:11434".to_string(), String::new()));
        assert_eq!(p.defaults("lab"), ("http://lab:8000/v1".to_string(), String::new()));
        assert_eq!(p.defaults("nope"), (String::new(), String::new()));
    }

    fn vals(p: &str, m: &str) -> HashMap<&'static str, String> {
        HashMap::from([
            ("bin", "/usr/bin/codex".to_string()),
            ("prompt", p.to_string()),
            ("model", m.to_string()),
            ("permission", String::new()),
            ("session", String::new()),
        ])
    }

    #[test]
    fn optional_segments() {
        let t = "{bin} exec [[-m {model}]] {prompt}";
        assert_eq!(render(t, &vals("fix it", "")).unwrap(), "/usr/bin/codex exec 'fix it'");
        assert_eq!(render(t, &vals("fix it", "gpt-5")).unwrap(), "/usr/bin/codex exec -m gpt-5 'fix it'");
        assert_eq!(render(t, &vals("it's", "")).unwrap(), r"/usr/bin/codex exec 'it'\''s'");
    }

    #[test]
    fn session_segment() {
        let mut v = vals("hi", "");
        let t = "{bin} exec [[resume {session}]] {prompt}";
        assert_eq!(render(t, &v).unwrap(), "/usr/bin/codex exec hi");
        v.insert("session", "0199a-b".into());
        assert_eq!(render(t, &v).unwrap(), "/usr/bin/codex exec resume 0199a-b hi");
    }

    #[test]
    fn workspace_tabs_live_in_session_folders() {
        let home = std::env::temp_dir().join(format!("paw-ws-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let id = "5b0c1d2e-aaaa-bbbb-cccc-0123456789ab";
        let ws = serde_json::json!({ "version": 1, "active": 0, "tabs": [
            { "id": id, "agent": "claude", "lines": [{ "stream": "stdin", "text": "hi" }] },
            { "agent": "paw", "cwd": "~" },
        ]});
        save_workspace_in(&home, ws.clone()).unwrap();
        let saved = read_json(&home.join("workspace.json")).unwrap();
        assert_eq!(saved["tabs"][0], serde_json::json!({ "id": id }), "only a reference in workspace.json");
        assert_eq!(read_json(&home.join("session").join(id).join("session.json")).unwrap()["agent"], "claude");
        assert_eq!(load_workspace_in(&home), ws, "loads back the same");
        // A tab whose folder is gone is dropped.
        std::fs::remove_dir_all(home.join("session")).unwrap();
        assert_eq!(load_workspace_in(&home)["tabs"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn auto_level_reaches_saved_agents() {
        let cat = catalog();
        let claude = cat.iter().find(|a| a.id == "claude").unwrap();
        assert_eq!(claude.approvals.get("auto").map(String::as_str), Some("auto"));
        // Saved before auto existed: it's added.
        let mut old = claude.clone();
        old.approvals.remove("auto");
        // Edited by the user: left alone.
        let mut edited = claude.clone();
        edited.approvals.remove("auto");
        edited.approvals.insert("edits".into(), "--my-edits".into());
        let mut agents = vec![old, edited];
        migrate_agents(&mut agents);
        assert_eq!(agents[0].approvals.get("auto").map(String::as_str), Some("auto"));
        assert!(!agents[1].approvals.contains_key("auto"));
        assert!(paw_agent().approvals.contains_key("auto"));
    }

    #[test]
    fn migrates_pristine_templates_only() {
        let mut old = catalog();
        for a in old.iter_mut() {
            if let Some((_, t)) = OLD_TEMPLATES.iter().find(|(id, _)| *id == a.id) {
                a.template = t.to_string();
            }
            a.continuity.clear();
            a.session_pattern.clear();
        }
        old[1].template = "{bin} exec --my-flag {prompt}".into(); // user-edited codex
        migrate_agents(&mut old);
        let cat = catalog();
        assert_eq!(old[0].template, cat[0].template);
        assert_eq!(old[0].continuity, "session");
        assert_eq!(old[1].template, "{bin} exec --my-flag {prompt}");
        assert_eq!(old[1].continuity, "replay");
        assert_eq!(old[0].approvals.get("edits").map(String::as_str), Some("acceptEdits"));
        assert!(old[1].approvals.is_empty());
        assert_eq!(old[0].allow_template, "--allowedTools {rule}");
    }

    #[test]
    fn keeps_newlines_inside_quotes() {
        let t = "{bin}   exec [[-m {model}]]   {prompt}";
        assert_eq!(render(t, &vals("line one\nline  two", "")).unwrap(), "/usr/bin/codex exec 'line one\nline  two'");
        assert_eq!(render(t, &vals("it's\nok", "")).unwrap(), "/usr/bin/codex exec 'it'\\''s\nok'");
    }

    #[test]
    fn paw_agent_in_catalog_and_migrated() {
        let h = catalog().into_iter().find(|a| a.id == "paw").expect("Paw Agent in the catalog");
        assert_eq!((h.io.as_str(), h.continuity.as_str(), h.provider.as_str()), ("paw", "session", ""));
        assert_eq!(h.approvals.get("edits").map(String::as_str), Some("edits"));
        // Settings saved by this version, read back; and a damaged entry gets its defaults again.
        let json = serde_json::to_string(&h).unwrap();
        let mut saved: AgentConfig = serde_json::from_str(&json).unwrap();
        saved.continuity.clear();
        let mut v = vec![saved];
        migrate_agents(&mut v);
        assert_eq!((v[0].continuity.as_str(), v[0].provider.as_str()), ("session", ""), "no provider on the agent any more");
        assert!(v[0].session_pattern.contains("session_id"));
        // Settings from before Paw Agent existed still load (no provider/base_url fields).
        let old = r#"{"id":"x","name":"X","binary":"x","template":"{bin} {prompt}","io":"text","enabled":true,"builtin":false}"#;
        let a: AgentConfig = serde_json::from_str(old).unwrap();
        assert_eq!((a.provider.as_str(), a.base_url.as_str()), ("", ""));
    }

    #[test]
    fn settings_from_hive_carry_over() {
        let mut h = catalog().into_iter().find(|a| a.id == "paw").unwrap();
        (h.id, h.io, h.name, h.key_source) = ("hive".into(), "hive".into(), "Hive Agent".into(), "hive".into());
        let mut s = Settings::default();
        s.agents = vec![h];
        s.appearance.light = "hive-light".into();
        s.appearance.dark = "dracula".into();
        s.general.default_agent = Some("hive".into());
        rename_from_hive(&mut s);
    drop_retired_agents(&mut s);
        let a = &s.agents[0];
        assert_eq!((a.id.as_str(), a.io.as_str(), a.name.as_str(), a.key_source.as_str()), ("paw", "paw", "Paw Agent", "paw"));
        assert_eq!((s.appearance.light.as_str(), s.appearance.dark.as_str()), ("paw-light", "dracula"));
        assert_eq!(s.general.default_agent.as_deref(), Some("paw"));
    }

    #[test]
    fn ollama_agent_is_retired() {
        assert!(!catalog().iter().any(|a| a.id == "ollama"));
        let mut s = Settings::default();
        let mut builtin = catalog().into_iter().find(|a| a.id == "claude").unwrap();
        builtin.id = "ollama".into();
        let mut mine = builtin.clone();
        (mine.id, mine.builtin) = ("my-ollama".into(), false);
        s.agents = vec![builtin, mine];
        s.general.default_agent = Some("ollama".into());
        drop_retired_agents(&mut s);
        assert_eq!(s.agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["my-ollama"], "an agent you made yourself stays");
        assert_eq!(s.general.default_agent.as_deref(), Some("paw"));
    }

    #[test]
    fn copilot_cli_commands() {
        let c = catalog().into_iter().find(|a| a.id == "copilot").expect("Copilot CLI in the catalog");
        assert_eq!((c.io.as_str(), c.continuity.as_str(), c.skills_delivery.as_str()), ("text", "session", "inline"));
        let mut v = HashMap::from([
            ("bin", "/opt/homebrew/bin/copilot".to_string()),
            ("prompt", "fix the tests".to_string()),
            ("model", String::new()),
            ("permission", String::new()),
            ("session", String::new()),
        ]);
        // A first prompt at "ask": no permission flag, so approvals are declined.
        assert_eq!(render(&c.template, &v).unwrap(), "/opt/homebrew/bin/copilot -p 'fix the tests' --no-color --no-auto-update");
        // A follow-up at "plan", with a model, continuing the session.
        v.insert("model", "gpt-5.3-codex".into());
        v.insert("permission", c.approvals["plan"].clone());
        v.insert("session", "8f301db2-a3ad-41fe-8280-e01ae850076a".into());
        assert_eq!(
            render(&c.template, &v).unwrap(),
            "/opt/homebrew/bin/copilot -p 'fix the tests' --no-color --no-auto-update --model gpt-5.3-codex \
--deny-tool=shell,write --resume=8f301db2-a3ad-41fe-8280-e01ae850076a"
        );
        v.insert("permission", c.approvals["edits"].clone());
        assert!(render(&c.template, &v).unwrap().contains(" --allow-tool=write "));
        assert!(!c.approvals.contains_key("ask"));
        // The session id comes from the exit summary's resume hint.
        let line = "Resume this session with: copilot --resume=8f301db2-a3ad-41fe-8280-e01ae850076a";
        let id = line.split("copilot --resume=").nth(1).unwrap();
        assert!(c.session_pattern.contains("copilot --resume=") && id.len() == 36);
    }

    #[test]
    fn required_model() {
        assert!(render("{bin} run {model} {prompt}", &vals("hi", "")).is_err());
    }

    #[test]
    fn toml_parse() {
        assert_eq!(toml_model("model = \"o3\"\n[x]\nmodel=\"no\"").as_deref(), Some("o3"));
        assert_eq!(toml_model("model_provider = \"x\""), None);
    }

    /// Settings from before providers: Paw Agent on Ollama at another address.
    fn old_paw_settings() -> Settings {
        let mut paw = paw_agent();
        paw.provider = "ollama".into();
        paw.base_url = "http://box:11434".into();
        paw.key_source = "claude-code-keychain".into();
        paw.custom_models = vec!["qwen3:8b".into(), "mine".into()];
        paw.default_model = Some("qwen3:8b".into());
        let json = serde_json::json!({ "general": { "default_agent": "paw" }, "agents": [paw] });
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn paw_provider_moves_to_providers_once() {
        let mut s = old_paw_settings();
        s.providers.ollama.custom_models = vec!["mine".into()];
        move_paw_provider(&mut s);
        let o = &s.providers.ollama;
        assert_eq!(o.base_url, "http://box:11434");
        assert_eq!(o.custom_models, ["mine", "qwen3:8b"], "added after the ones there, no duplicates");
        assert_eq!(s.providers.anthropic.key_source, "claude-code-keychain");
        assert_eq!((s.providers.anthropic.base_url.as_str(), s.providers.copilot.base_url.as_str()), ("", ""));
        assert_eq!(s.models.default.as_deref(), Some("ollama/qwen3:8b"));
        let a = s.agents.iter().find(|a| a.id == "paw").unwrap();
        assert_eq!((a.provider.as_str(), a.base_url.as_str(), a.key_source.as_str()), ("", "", ""));
        assert!(a.custom_models.is_empty() && a.default_model.is_none());
        // Cleared, so a second load changes nothing, even after the user edits providers.
        s.providers.ollama.base_url = "http://other:11434".into();
        let before = (s.providers.clone(), s.models.clone());
        move_paw_provider(&mut s);
        assert_eq!((s.providers, s.models), before);
    }

    #[test]
    fn paw_provider_move_keeps_a_chosen_default() {
        // Copilot has no address to keep; a default already chosen stays.
        let mut s = old_paw_settings();
        s.agents[0].provider = "copilot".into();
        s.agents[0].default_model = Some("gpt-5.5".into());
        s.models.default = Some("anthropic/claude-sonnet-5-5".into());
        move_paw_provider(&mut s);
        assert_eq!(s.providers.copilot, ProviderConfig { custom_models: vec!["qwen3:8b".into(), "mine".into()], ..Default::default() });
        assert_eq!(s.providers.ollama, ProviderConfig::default());
        assert_eq!(s.models.default.as_deref(), Some("anthropic/claude-sonnet-5-5"));
        // A default model written with its provider keeps it.
        let mut s = old_paw_settings();
        s.agents[0].provider = "anthropic".into();
        s.agents[0].default_model = Some("copilot/gpt-5.5".into());
        move_paw_provider(&mut s);
        assert_eq!(s.models.default.as_deref(), Some("copilot/gpt-5.5"));
        assert_eq!(s.providers.anthropic.base_url, "http://box:11434");
    }

    #[test]
    fn settings_without_providers_load_with_defaults() {
        let s: Settings = serde_json::from_str(r#"{"general":{"default_cwd":"~/src"},"agents":[]}"#).unwrap();
        assert_eq!(s.providers, Providers::default());
        assert_eq!(s.models, ModelPrefs::default());
        assert_eq!(s.general.default_agent.as_deref(), Some("paw"));
        assert_eq!(General::default().default_agent.as_deref(), Some("paw"));
        // Partly written keys fill in the rest.
        let s: Settings = serde_json::from_str(r#"{"providers":{"ollama":{"base_url":"http://box"}},"models":{"hidden":["ollama/x"]}}"#).unwrap();
        assert_eq!(s.providers.ollama.base_url, "http://box");
        assert!(s.providers.ollama.custom_models.is_empty() && s.models.default.is_none());
        assert_eq!(s.models.hidden, ["ollama/x"]);
        // Settings from before ChatGPT, OpenRouter and added providers.
        let s: Settings = serde_json::from_str(r#"{"providers":{"anthropic":{},"copilot":{},"ollama":{}}}"#).unwrap();
        assert_eq!((&s.providers.chatgpt, &s.providers.openrouter), (&ProviderConfig::default(), &ProviderConfig::default()));
        assert!(s.providers.custom.is_empty());
        let s: Settings = serde_json::from_str(r#"{"providers":{"custom":[{"id":"groq","base_url":"https://api.groq.com/openai/v1"}]}}"#).unwrap();
        assert_eq!(s.providers.custom, [CustomProvider { id: "groq".into(), base_url: "https://api.groq.com/openai/v1".into(), ..Default::default() }]);
        assert_eq!(s.providers.key_ids(), ["anthropic", "openrouter", "groq"]);
        // And they're written out in full.
        let v = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(v["providers"]["copilot"], serde_json::json!({ "base_url": "", "key_source": "", "custom_models": [] }));
        assert_eq!(v["providers"]["openrouter"], serde_json::json!({ "base_url": "", "key_source": "", "custom_models": [] }));
        assert_eq!(v["providers"]["custom"], serde_json::json!([]));
        assert_eq!(v["models"], serde_json::json!({ "default": null, "hidden": [] }));
    }

    #[test]
    fn many_models_are_offered_not_listed() {
        let ids = |n: usize| (0..n).map(|i| format!("m{i}")).collect::<Vec<_>>();
        // Up to 25: the provider's models, then the user's own.
        let v = provider_view("openrouter", "OpenRouter", "openrouter", true, "key saved".into(), ids(25), &["mine".into(), "m0".into()]);
        assert_eq!(v.models.len(), 26);
        assert_eq!(v.models.last().map(String::as_str), Some("mine"));
        assert!(v.available.is_empty());
        assert_eq!(v.status, "key saved");
        // More: only the user's own, the rest to pick from.
        let v = provider_view("openrouter", "OpenRouter", "openrouter", true, "key saved".into(), ids(312), &["m7".into(), "".into()]);
        assert_eq!(v.models, ["m7"]);
        assert_eq!(v.available.len(), 312);
        assert_eq!(v.status, "key saved · 312 models available — add the ones you want");
        let v = provider_view("groq", "Groq", "compatible", true, String::new(), ids(30), &[]);
        assert!(v.models.is_empty() && v.removable);
        assert_eq!(v.status, "30 models available — add the ones you want");
    }

    #[test]
    fn detection_serializes_providers() {
        let view = provider_view("copilot", "GitHub Copilot", "copilot", true, "signed in as octocat".into(), vec!["gpt-5.5".into(), "mine".into()], &["mine".into(), "".into()]);
        let d = Detection { installed: true, models: vec!["copilot/gpt-5.5".into()], models_source: "GitHub Copilot".into(), providers: vec![view], ..Default::default() };
        let v = serde_json::to_value(&d).unwrap();
        assert_eq!(
            v["providers"][0],
            serde_json::json!({ "id": "copilot", "name": "GitHub Copilot", "kind": "copilot", "connected": true, "status": "signed in as octocat",
                "models": ["gpt-5.5", "mine"], "removable": false, "available": [] })
        );
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, ["installed", "path", "version", "models", "models_source", "configured_model", "providers"]);
        // CLI agents' detections carry an empty list.
        assert_eq!(serde_json::to_value(Detection::default()).unwrap()["providers"], serde_json::json!([]));
    }

    #[test]
    fn added_providers_without_an_answer_arent_connected() {
        let c = CustomProvider { id: "box".into(), name: "Box".into(), base_url: " ".into(), custom_models: vec!["m".into()] };
        let v = detect_custom(&c);
        assert_eq!((v.id.as_str(), v.name.as_str(), v.kind.as_str()), ("box", "Box", "compatible"));
        assert_eq!((v.connected, v.removable, v.status.as_str()), (false, true, "no address yet"));
        assert_eq!(v.models, ["m"], "the user's own models still show");
        let c = CustomProvider { id: "paw-test-down".into(), name: "Down".into(), base_url: "http://127.0.0.1:9/v1".into(), custom_models: vec![] };
        let v = detect_custom(&c);
        assert!(!v.connected && v.status.starts_with("couldn't reach http://127.0.0.1:9/v1: "), "{}", v.status);
    }

    #[test]
    fn cli_agents_follow_the_feature() {
        let on = cfg!(feature = "cli-agents");
        assert_eq!(reset_agent("claude".into()).is_some(), on);
        // Without the feature the scan doesn't look at CLIs at all.
        let clis: Vec<AgentConfig> = catalog().into_iter().filter(|a| a.io != "paw" && a.binary == "goose").collect();
        assert_eq!(scan(&clis, &Providers::default()).contains_key("goose"), on);
    }
}

#[cfg(test)]
mod scan_tests {
    /// Real detection against this machine: `cargo test -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn scan_this_machine() {
        let mut r: Vec<_> = super::scan(&super::catalog(), &Default::default()).into_iter().collect();
        r.sort_by(|a, b| a.0.cmp(&b.0));
        for (id, d) in r {
            println!("{id:13} installed={} version={:?} models={} via {:?} cfg={:?}",
                d.installed, d.version, d.models.len(), d.models_source, d.configured_model);
            if !d.models.is_empty() { println!("              {:?}", &d.models[..d.models.len().min(6)]); }
            for p in &d.providers {
                println!("              {} ({}) connected={} {:?} models={:?} available={}", p.id, p.kind, p.connected, p.status, p.models, p.available.len());
            }
        }
    }

    /// Paw Agent's providers on this Mac, with an added provider that isn't
    /// there: `cargo test providers_on_this_mac -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn providers_on_this_mac() {
        let mut p = super::Providers::default();
        p.custom.push(super::CustomProvider { id: "nowhere".into(), name: "Nowhere".into(), base_url: "http://127.0.0.1:9/v1".into(), custom_models: vec![] });
        let d = super::detect_paw(&p);
        let ids: Vec<&str> = d.providers.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids, ["anthropic", "copilot", "chatgpt", "openrouter", "ollama", "nowhere"]);
        for v in &d.providers {
            println!("{:10} ({}) connected={} {:?} models={:?} available={}", v.id, v.kind, v.connected, v.status, v.models, v.available.len());
        }
        println!("models: {:?}\nfrom: {}", d.models, d.models_source);
    }
}

// ---------------------------------------------------------------------------
// Workspace: the open tabs, restored on the next launch
// ---------------------------------------------------------------------------


// workspace.json lists the tabs by id; each tab's state (agent, folder,
// transcript, task…) is in its session folder, `session/<id>/session.json`.
// Tabs saved before session folders had their state inline; they still load.

#[tauri::command]
pub fn load_workspace(app: AppHandle) -> serde_json::Value {
    crate::paths::config_dir(&app).map(|h| load_workspace_in(&h)).unwrap_or(serde_json::Value::Null)
}

#[tauri::command]
pub fn save_workspace(app: AppHandle, workspace: serde_json::Value) -> Result<(), String> {
    let home = crate::paths::config_dir(&app).ok_or("No config directory")?;
    save_workspace_in(&home, workspace)
}

fn read_json(p: &Path) -> Option<serde_json::Value> {
    std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str(&t).ok())
}

/// Write-then-rename so a crash mid-save never leaves a truncated file.
fn write_json(p: &Path, v: &serde_json::Value) -> Result<(), String> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, p).map_err(|e| e.to_string())
}

/// A tab in workspace.json that only names its session folder.
fn tab_ref(t: &serde_json::Value) -> Option<&str> {
    let o = t.as_object()?;
    (o.len() == 1).then(|| o.get("id")?.as_str()).flatten()
}

pub fn load_workspace_in(home: &Path) -> serde_json::Value {
    let mut ws = read_json(&home.join("workspace.json")).unwrap_or(serde_json::Value::Null);
    if let Some(tabs) = ws.get_mut("tabs").and_then(|t| t.as_array_mut()) {
        let loaded: Vec<serde_json::Value> = tabs
            .iter()
            .filter_map(|t| match tab_ref(t) {
                Some(id) => crate::paths::session_dir_in(home, id).and_then(|d| read_json(&d.join("session.json"))),
                None => Some(t.clone()),
            })
            .collect();
        *tabs = loaded;
    }
    ws
}

pub fn save_workspace_in(home: &Path, mut workspace: serde_json::Value) -> Result<(), String> {
    if let Some(tabs) = workspace.get_mut("tabs").and_then(|t| t.as_array_mut()) {
        for t in tabs.iter_mut() {
            let Some(id) = t.get("id").and_then(|v| v.as_str()).map(str::to_string) else { continue };
            let Some(dir) = crate::paths::session_dir_in(home, &id) else { continue };
            write_json(&dir.join("session.json"), t)?;
            *t = serde_json::json!({ "id": id });
        }
    }
    write_json(&home.join("workspace.json"), &workspace)
}
