//! Plugins: small JavaScript programs that extend the terminal (slash
//! commands, status bar items, reacting to prompts and commands). The window
//! runs each in a sandboxed web worker (ui/plugins.js); this module finds,
//! installs and removes them.
//!
//! A catalog is a folder with `index.json` (the plugins, their authors and
//! versions) and a folder per plugin holding `plugin.json` and its files. The
//! official one is `plugins/` in Paw's repository, read from GitHub; Settings
//! can point at another URL or at a local folder (a checkout, while writing a
//! plugin). Installed plugins live in `~/.paw/plugins/<id>/`, with
//! `state.json` next to them saying which are on.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

/// Paw's own repository: its `plugins/` folder is the official catalog.
pub const OFFICIAL_SOURCE: &str = "https://raw.githubusercontent.com/reevik/Paw/main/plugins/";

/// What a plugin may do; Settings shows these before installing. (An edition
/// may know more: `known`.)
pub const PERMISSIONS: &[&str] = &["commands", "statusbar", "events", "prompt", "shell", "network", "tasks", "views", "tabs", "images", "files", "files-write", "text"];

fn known(permission: &str) -> bool {
    PERMISSIONS.contains(&permission) || crate::edition::current().permissions().contains(&permission)
}

/// This Paw's version, which a plugin's `min_paw` is compared with.
pub const PAW_VERSION: &str = env!("CARGO_PKG_VERSION");

/// A catalog's list of its plugins.
const INDEX: &str = "index.json";
/// Largest plugin file Paw downloads.
const FILE_LIMIT: usize = 2 * 1024 * 1024;
/// Largest stored data per plugin.
const STORAGE_LIMIT: usize = 1024 * 1024;
/// Largest skill (what Paw Agent is told about a plugin's tools).
pub const SKILL_LIMIT: usize = 4096;
/// Most tools one plugin may declare.
const TOOLS_MAX: usize = 16;
/// A tool's full name (`<plugin id>__<tool>`) at most: many models take no longer.
const TOOL_NAME_MAX: usize = 64;

/// A page plugin's tab (docs/plugin-tools.md, "Two kinds of plugin"): the
/// kind of tab its page is shown in.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct PageTab {
    /// As paw.tab's name: lowercase letters, digits and dashes.
    pub name: String,
    pub label: String,
    /// The kinds of file it shows (MIME types such as "text/*"): /open of one
    /// opens it in a tab like this.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// Offered in the new-tab menu.
    pub menu: bool,
}

impl Default for PageTab {
    fn default() -> Self {
        PageTab { name: String::new(), label: String::new(), files: vec![], menu: true }
    }
}

/// A function a plugin offers Paw Agent (docs/plugin-tools.md): Paw Agent
/// calls it as the tool `<plugin id>__<name>`, and the plugin's tab answers.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// Its parameters, a JSON Schema object (none: no parameters).
    pub input: Value,
    /// It changes what the plugin shows (false: it only reads).
    pub changes: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub license: String,
    pub homepage: String,
    /// The lowest Paw version it works with ("0.5.0"). A newer one than
    /// this Paw: listed, not installable, until Paw is updated.
    pub min_paw: String,
    pub permissions: Vec<String>,
    /// The catalog folder that holds it (catalog entries only).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
    /// Its script, run in the worker (plugin.json only).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub main: String,
    /// Every file to download, `main` included (plugin.json only).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// "page": a web page shown in its tab, in a sandboxed frame (its `main`
    /// is the page, `tab` says what kind of tab); else a web worker.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab: Option<PageTab>,
    /// Functions Paw Agent may call (plugins from the official catalog only).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolSpec>,
    /// Its skill: a Markdown file telling Paw Agent when and how to use its tools.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub skill: String,
    /// The catalog it was installed from (Paw writes it at install).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// A catalog entry for a newer Paw (its `min_paw`, or permissions this
    /// Paw doesn't know): listed, not installable. Set when reading a catalog.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unsupported: bool,
}

#[derive(Serialize, Deserialize, Debug, Default)]
#[serde(default)]
pub struct Catalog {
    pub version: u32,
    pub plugins: Vec<Manifest>,
}

#[derive(Serialize, Debug)]
pub struct Installed {
    pub manifest: Manifest,
    pub enabled: bool,
    /// The script, for the window to run (enabled plugins only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Its tools may go to Paw Agent: it came from the official catalog (which
    /// is reviewed) or a folder on this Mac (a plugin being written). One
    /// from another URL runs without them.
    pub tools_allowed: bool,
    /// Its skill's text, with the code (tools allowed only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill: Option<String>,
}

/// Plugins from this catalog may give Paw Agent tools: the official one
/// (reviewed), or a folder on this Mac (a plugin being written there).
pub fn tools_allowed_from(source: &str) -> bool {
    source == OFFICIAL_SOURCE || (!source.is_empty() && !is_url(source))
}

pub fn valid_id(id: &str) -> bool {
    (2..=48).contains(&id.len()) && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') && !id.starts_with('-')
}

/// A file name inside a plugin's folder: no folders, nothing hidden.
fn valid_file(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('.')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

fn check_shape(m: &Manifest) -> Result<(), String> {
    if !valid_id(&m.id) {
        return Err(format!("“{}” isn't a valid plugin id (lowercase letters, digits and dashes)", m.id));
    }
    if m.name.trim().is_empty() || m.version.trim().is_empty() {
        return Err(format!("{}: a name and a version are required", m.id));
    }
    Ok(())
}

fn check(m: &Manifest) -> Result<(), String> {
    check_shape(m)?;
    if let Some(p) = m.permissions.iter().find(|p| !known(p)) {
        return Err(format!("{}: unknown permission “{p}”", m.id));
    }
    check_page(m)?;
    check_tools(m)
}

pub fn is_page(m: &Manifest) -> bool {
    m.kind == "page"
}

/// A MIME type or a family of them ("text/*").
fn valid_mime(f: &str) -> bool {
    let Some((a, b)) = f.split_once('/') else { return false };
    !a.is_empty() && a.chars().all(|c| c.is_ascii_lowercase()) && !b.is_empty() && (b == "*" || b.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '+' | '-')))
}

/// A page plugin: its page and the kind of tab it's shown in.
fn check_page(m: &Manifest) -> Result<(), String> {
    let id = &m.id;
    match m.kind.as_str() {
        "" | "worker" => return Ok(()),
        "page" => {}
        k => return Err(format!("{id}: “{k}” isn't a kind of plugin (\"page\", or none for a worker)")),
    }
    if !m.main.is_empty() && !(valid_file(&m.main) && m.main.ends_with(".html")) {
        return Err(format!("{id}: a page plugin's main is its page, an .html file in its folder"));
    }
    let Some(t) = &m.tab else { return Err(format!("{id}: a page plugin says what kind of tab it's shown in (\"tab\")")) };
    let name_ok = !t.name.is_empty() && t.name.len() <= 40 && t.name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !name_ok || t.label.trim().is_empty() {
        return Err(format!("{id}: its tab needs a name (lowercase letters, digits and dashes) and a label"));
    }
    if let Some(f) = t.files.iter().find(|f| !valid_mime(f)) {
        return Err(format!("{id}: “{f}” isn't a kind of file (a MIME type such as text/*)"));
    }
    Ok(())
}

/// Its tools and skill: names Paw Agent can call, unique, short enough.
fn check_tools(m: &Manifest) -> Result<(), String> {
    let id = &m.id;
    if !m.skill.is_empty() && (!valid_file(&m.skill) || !m.skill.ends_with(".md")) {
        return Err(format!("{id}: its skill “{}” isn't a Markdown file in its folder", m.skill));
    }
    if m.tools.is_empty() {
        return Ok(());
    }
    // Paw Agent's MCP tools are called mcp__<server>__<tool>, and Paw's own
    // window tools paw__<tool>.
    if id == "mcp" || id == "paw" {
        return Err(format!("A plugin with tools can't be called “{id}”"));
    }
    if m.tools.len() > TOOLS_MAX {
        return Err(format!("{id}: at most {TOOLS_MAX} tools"));
    }
    let mut seen = std::collections::HashSet::new();
    for t in &m.tools {
        let n = &t.name;
        let ok = n.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            && !n.contains("__");
        if !ok {
            return Err(format!("{id}: “{n}” isn't a valid tool name (lowercase letters, digits and single underscores)"));
        }
        if id.len() + 2 + n.len() > TOOL_NAME_MAX {
            return Err(format!("{id}: the tool name {id}__{n} is longer than {TOOL_NAME_MAX} characters"));
        }
        if !seen.insert(n) {
            return Err(format!("{id}: two tools are called “{n}”"));
        }
        if t.description.trim().is_empty() || t.description.len() > 1024 {
            return Err(format!("{id}: the tool “{n}” needs a description (up to 1024 characters)"));
        }
        if !(t.input.is_null() || (t.input.is_object() && t.input.get("type").and_then(Value::as_str) == Some("object"))) {
            return Err(format!("{id}: the tool “{n}” takes its input as a JSON Schema object (\"type\": \"object\")"));
        }
    }
    Ok(())
}

/// A plugin's skill file, if it isn't too big.
fn read_skill(path: &Path, id: &str) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{id}: its skill can't be read: {e}"))?;
    if text.len() > SKILL_LIMIT {
        return Err(format!("{id}: its skill is longer than {} KB", SKILL_LIMIT / 1024));
    }
    Ok(text)
}

/// Why this Paw can't run `m`: its `min_paw` is newer than this Paw.
fn needs_newer_paw(m: &Manifest) -> Option<String> {
    let min = m.min_paw.trim();
    (!min.is_empty() && older(PAW_VERSION, min)).then(|| {
        format!("{} {} needs Paw {min} or newer, and this is Paw {PAW_VERSION}. Update Paw to install it.", m.name, m.version)
    })
}

/// `a` is older than `b` ("0.4.0" < "0.10.0"). Settings compares the same way (prefs.js).
pub fn older(a: &str, b: &str) -> bool {
    let parse = |v: &str| v.trim_start_matches('v').split('.').map(|x| x.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let (a, b) = (parse(a), parse(b));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x < y;
        }
    }
    false
}

// ---------------------------------------------------------------------------
// Reading a catalog (a URL or a folder)
// ---------------------------------------------------------------------------

fn is_url(source: &str) -> bool {
    source.starts_with("https://") || source.starts_with("http://")
}

fn join(source: &str, rel: &str) -> String {
    format!("{}/{}", source.trim_end_matches('/'), rel)
}

/// A file of the plugins that come with this edition.
fn built_in(rel: &str) -> Option<&'static [u8]> {
    crate::edition::current().plugins().iter().find(|f| f.0 == rel).map(|f| f.1)
}

fn parse_index(bytes: &[u8]) -> Result<Catalog, String> {
    serde_json::from_slice(bytes).map_err(|e| format!("The catalog's index.json isn't valid: {e}"))
}

/// The plugins that come with this edition: in every catalog, the user's own too.
fn own_plugins() -> Result<Vec<Manifest>, String> {
    built_in(INDEX).map_or(Ok(vec![]), |b| parse_index(b).map(|c| c.plugins))
}

/// Where plugin `id` of the catalog `source` is read from: one that comes with
/// this edition is the app's own, whatever the catalog.
fn source_of<'a>(source: &'a str, id: &str) -> Result<&'a str, String> {
    Ok(if own_plugins()?.iter().any(|m| m.id == id) { OFFICIAL_SOURCE } else { source })
}

async fn read(source: &str, rel: &str) -> Result<Vec<u8>, String> {
    if let Some(bytes) = built_in(rel).filter(|_| source == OFFICIAL_SOURCE && rel != INDEX) {
        Ok(bytes.to_vec())
    } else if is_url(source) {
        let url = join(source, rel);
        let resp = reqwest::get(&url).await.map_err(|e| format!("Couldn't reach {url}: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("{url}: {}", resp.status()));
        }
        let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
        if bytes.len() > FILE_LIMIT {
            return Err(format!("{url} is bigger than {} MB", FILE_LIMIT / 1024 / 1024));
        }
        Ok(bytes.to_vec())
    } else {
        let path = crate::agents::expand_home(source).join(rel);
        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
    }
}

pub async fn catalog_from(source: &str) -> Result<Catalog, String> {
    let mut catalog = parse_index(&read(source, INDEX).await?)?;
    let own = own_plugins()?;
    catalog.plugins.retain(|m| !own.iter().any(|o| o.id == m.id));
    catalog.plugins.extend(own);
    // A plugin for a newer Paw (its min_paw, or a permission added since) is
    // listed as one; the rest of the catalog stays usable.
    for m in &mut catalog.plugins {
        check_shape(m)?;
        m.unsupported = needs_newer_paw(m).is_some() || m.permissions.iter().any(|p| !known(p));
    }
    Ok(catalog)
}

/// Download (or copy) a plugin from a catalog into `dir/<id>`, replacing an
/// older copy only once everything arrived. `approved` is what the user
/// agreed to (the catalog's list, shown before installing): a plugin.json
/// that asks for anything more is refused, since that's what it would run with.
pub async fn install_from(source: &str, id: &str, dir: &Path, approved: &[String]) -> Result<Manifest, String> {
    let catalog = catalog_from(source).await?;
    let source = source_of(source, id)?;
    let entry = catalog.plugins.iter().find(|m| m.id == id).ok_or_else(|| format!("The catalog has no plugin “{id}”"))?;
    if let Some(e) = needs_newer_paw(entry) {
        return Err(e);
    }
    check(entry).map_err(|e| if entry.unsupported { format!("{e}: it needs a newer Paw") } else { e })?;
    let folder = if entry.path.is_empty() { id.to_string() } else { entry.path.clone() };
    if folder.split('/').any(|p| p.is_empty() || p == ".." || p == ".") {
        return Err(format!("{id}: its path isn't valid"));
    }
    let manifest_bytes = read(source, &format!("{folder}/plugin.json")).await?;
    let mut m: Manifest = serde_json::from_slice(&manifest_bytes).map_err(|e| format!("{id}: plugin.json isn't valid: {e}"))?;
    if let Some(e) = needs_newer_paw(&m) {
        return Err(e);
    }
    check(&m)?;
    if m.id != id {
        return Err(format!("{id}: its plugin.json says it's “{}”", m.id));
    }
    if let Some(p) = m.permissions.iter().find(|p| !approved.contains(p)) {
        return Err(format!(
            "{id}: its plugin.json asks for “{p}”, which isn't among the permissions you approved. It wasn't installed; \
the catalog may be out of date or tampered with."
        ));
    }
    if m.main.is_empty() {
        m.main = if is_page(&m) { "index.html" } else { "main.js" }.into();
    }
    if !m.files.contains(&m.main) {
        m.files.push(m.main.clone());
    }
    if !m.skill.is_empty() && !m.files.contains(&m.skill) {
        m.files.push(m.skill.clone());
    }
    m.source = source.to_string();
    if let Some(bad) = m.files.iter().find(|f| !valid_file(f)) {
        return Err(format!("{id}: “{bad}” isn't an allowed file name"));
    }
    let target = dir.join(id);
    let staging = dir.join(format!(".{id}.partial"));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let result = async {
        std::fs::write(staging.join("plugin.json"), serde_json::to_vec_pretty(&m).unwrap()).map_err(|e| e.to_string())?;
        for f in &m.files {
            let bytes = read(source, &format!("{folder}/{f}")).await?;
            std::fs::write(staging.join(f), bytes).map_err(|e| e.to_string())?;
        }
        if !m.skill.is_empty() {
            read_skill(&staging.join(&m.skill), id)?;
        }
        // Keep what the plugin stored.
        if target.join("data.json").is_file() {
            std::fs::copy(target.join("data.json"), staging.join("data.json")).map_err(|e| e.to_string())?;
        }
        Ok::<_, String>(())
    }
    .await;
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }
    let _ = std::fs::remove_dir_all(&target);
    std::fs::rename(&staging, &target).map_err(|e| e.to_string())?;
    set_enabled_in(dir, id, true)?;
    Ok(m)
}

// ---------------------------------------------------------------------------
// Installed plugins
// ---------------------------------------------------------------------------

fn state(dir: &Path) -> BTreeMap<String, bool> {
    std::fs::read_to_string(dir.join("state.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn set_enabled_in(dir: &Path, id: &str, on: bool) -> Result<(), String> {
    let mut s = state(dir);
    s.insert(id.to_string(), on);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("state.json"), serde_json::to_vec_pretty(&s).unwrap()).map_err(|e| e.to_string())
}

pub fn installed_in(dir: &Path, with_code: bool) -> Vec<Installed> {
    let on = state(dir);
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return out };
    for e in entries.flatten() {
        let Some(id) = e.file_name().to_str().map(str::to_string) else { continue };
        if !valid_id(&id) || !e.path().is_dir() {
            continue;
        }
        let Some(m) = std::fs::read_to_string(e.path().join("plugin.json")).ok().and_then(|t| serde_json::from_str::<Manifest>(&t).ok()) else { continue };
        if m.id != id || check(&m).is_err() {
            continue;
        }
        let enabled = on.get(&id).copied().unwrap_or(true);
        // A page plugin's code is its page, which Paw serves to its tabs (page_response).
        let code = if is_page(&m) {
            (with_code && enabled).then(String::new)
        } else {
            (with_code && enabled).then(|| std::fs::read_to_string(e.path().join(if m.main.is_empty() { "main.js" } else { &m.main })).ok()).flatten()
        };
        let tools_allowed = tools_allowed_from(&m.source);
        let skill = (code.is_some() && tools_allowed && !m.skill.is_empty()).then(|| read_skill(&e.path().join(&m.skill), &id).ok()).flatten();
        out.push(Installed { manifest: m, enabled, code, tools_allowed, skill });
    }
    out.sort_by(|a, b| a.manifest.name.to_lowercase().cmp(&b.manifest.name.to_lowercase()));
    out
}

pub fn remove_in(dir: &Path, id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err("Not a plugin id".into());
    }
    match std::fs::remove_dir_all(dir.join(id)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
        _ => {}
    }
    let mut s = state(dir);
    s.remove(id);
    std::fs::write(dir.join("state.json"), serde_json::to_vec_pretty(&s).unwrap()).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

fn plugins_dir() -> Result<PathBuf, String> {
    crate::paths::home().map(|h| h.join("plugins")).ok_or_else(|| "No home folder".to_string())
}

fn source_or_official(source: Option<String>) -> String {
    source.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| OFFICIAL_SOURCE.to_string())
}

fn changed(app: &AppHandle) {
    let _ = app.emit("plugins:changed", ());
}

#[tauri::command]
pub async fn plugins_catalog(source: Option<String>) -> Result<Catalog, String> {
    catalog_from(&source_or_official(source)).await
}

#[tauri::command]
pub fn plugins_installed(with_code: Option<bool>) -> Result<Vec<Installed>, String> {
    Ok(installed_in(&plugins_dir()?, with_code.unwrap_or(false)))
}

/// `permissions`: the ones the user approved before installing.
#[tauri::command]
pub async fn plugin_install(app: AppHandle, source: Option<String>, id: String, permissions: Vec<String>) -> Result<Manifest, String> {
    let m = install_from(&source_or_official(source), &id, &plugins_dir()?, &permissions).await?;
    changed(&app);
    Ok(m)
}

/// What installing a plugin would bring besides its permissions: its tools
/// and its skill (Settings shows them before installing).
#[derive(Serialize, Debug, Default)]
pub struct Preview {
    pub tools: Vec<ToolSpec>,
    pub skill: String,
    /// From the official catalog or a folder: only then do its tools reach Paw Agent.
    pub official: bool,
    /// A page plugin: it shows a page of its own in its tabs.
    pub page: bool,
}

pub async fn preview_from(source: &str, id: &str) -> Result<Preview, String> {
    let catalog = catalog_from(source).await?;
    let source = source_of(source, id)?;
    let entry = catalog.plugins.iter().find(|m| m.id == id).ok_or_else(|| format!("The catalog has no plugin “{id}”"))?;
    let folder = if entry.path.is_empty() { id.to_string() } else { entry.path.clone() };
    if folder.split('/').any(|p| p.is_empty() || p == ".." || p == ".") {
        return Err(format!("{id}: its path isn't valid"));
    }
    let m: Manifest = serde_json::from_slice(&read(source, &format!("{folder}/plugin.json")).await?).map_err(|e| format!("{id}: plugin.json isn't valid: {e}"))?;
    check(&m)?;
    let skill = if m.skill.is_empty() {
        String::new()
    } else {
        let bytes = read(source, &format!("{folder}/{}", m.skill)).await?;
        if bytes.len() > SKILL_LIMIT {
            return Err(format!("{id}: its skill is longer than {} KB", SKILL_LIMIT / 1024));
        }
        String::from_utf8_lossy(&bytes).into_owned()
    };
    Ok(Preview { page: is_page(&m), tools: m.tools, skill, official: tools_allowed_from(source) })
}

#[tauri::command]
pub async fn plugin_preview(source: Option<String>, id: String) -> Result<Preview, String> {
    preview_from(&source_or_official(source), &id).await
}

#[tauri::command]
pub fn plugin_set_enabled(app: AppHandle, id: String, enabled: bool) -> Result<(), String> {
    if !valid_id(&id) {
        return Err("Not a plugin id".into());
    }
    set_enabled_in(&plugins_dir()?, &id, enabled)?;
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn plugin_remove(app: AppHandle, id: String) -> Result<(), String> {
    remove_in(&plugins_dir()?, &id)?;
    crate::plugin_http::remove_plugin(&plugins_dir()?, &id);
    changed(&app);
    Ok(())
}

/// What a plugin stored (`paw.storage`), as one JSON object.
#[tauri::command]
pub fn plugin_storage_get(id: String) -> Result<Value, String> {
    if !valid_id(&id) {
        return Err("Not a plugin id".into());
    }
    let p = plugins_dir()?.join(&id).join("data.json");
    Ok(std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Object(Default::default())))
}

#[tauri::command]
pub fn plugin_storage_set(id: String, data: Value) -> Result<(), String> {
    if !valid_id(&id) {
        return Err("Not a plugin id".into());
    }
    let dir = plugins_dir()?.join(&id);
    if !dir.is_dir() {
        return Err("That plugin isn't installed".into());
    }
    let bytes = serde_json::to_vec(&data).map_err(|e| e.to_string())?;
    if bytes.len() > STORAGE_LIMIT {
        return Err(format!("A plugin can store up to {} KB", STORAGE_LIMIT / 1024));
    }
    std::fs::write(dir.join("data.json"), bytes).map_err(|e| e.to_string())
}

/// A line in Paw's log about a plugin (started, failed): the window's console
/// isn't visible in the app.
#[tauri::command]
pub fn plugin_log(id: String, message: String) {
    let id: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(48).collect();
    eprintln!("Paw plugin {id}: {}", message.chars().take(500).collect::<String>());
}

/// Reveal a plugin's folder (or the plugins folder) in Finder.
#[tauri::command]
pub fn plugins_folder(id: Option<String>) -> Result<String, String> {
    let mut dir = plugins_dir()?;
    if let Some(id) = id.filter(|i| valid_id(i)) {
        dir = dir.join(id);
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.display().to_string())
}

// ---------------------------------------------------------------------------
// Page plugins: Paw serves their files to their tabs' frames
// ---------------------------------------------------------------------------
//
// A page plugin's tab is an iframe with sandbox="allow-scripts" and nothing
// else (ui/plugins.js), loading pawplugin://<plugin id>/<its page>. Each
// response carries a strict CSP: scripts, styles and fonts only from the
// plugin's own files, no network at all, no frames, no forms.
//
// Tauri's bridge stays out of reach: Tauri injects its invoke key into the
// main frame only, and refuses a call without it; the CSP stops any request
// to Tauri's IPC address; and the page's first script checks that none of
// Tauri's objects are visible and that the window can't be read (Paw closes
// a page whose check fails). Tauri counts pawplugin:// as a local address, so
// the invoke key is what stands between a page and Paw's commands: macOS and
// Linux only (on Windows, Tauri injects its scripts into every frame).

/// The URL scheme of page plugins' files.
pub const PAGE_SCHEME: &str = "pawplugin";
/// The script Paw puts first in every plugin page: the `paw` API.
const PAGE_BOOTSTRAP: &str = "__paw.js";

/// The plugin API's code, as workers get it (ui/plugins.js › PLUGIN_BOOTSTRAP),
/// with what the edition adds to it.
fn bootstrap_source() -> &'static str {
    static SRC: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SRC.get_or_init(|| js_text(include_str!("../../ui/plugins.js"), "PLUGIN_BOOTSTRAP").replace("/*EDITION*/", crate::edition::current().plugin_api()))
}

/// The text of ``const <name> = String.raw`…`;`` in a script.
pub fn js_text<'a>(js: &'a str, name: &str) -> &'a str {
    let start = format!("const {name} = String.raw`");
    let from = js.find(&start).map(|i| i + start.len()).unwrap_or(0);
    let to = js[from..].find("`;\n").map(|i| from + i).unwrap_or(from);
    &js[from..to]
}

/// A page plugin's CSP: only its own files, nothing from the network.
pub fn page_csp(id: &str) -> String {
    let own = format!("{PAGE_SCHEME}://{id}");
    format!(
        "default-src 'none'; script-src {own}; style-src {own} 'unsafe-inline'; img-src {own} data: blob:; font-src {own} data:; \
media-src {own} data: blob:; connect-src 'none'; frame-src 'none'; child-src 'none'; worker-src 'none'; object-src 'none'; \
form-action 'none'; base-uri 'none'"
    )
}

fn content_type(file: &str) -> &'static str {
    match file.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        _ => "text/plain; charset=utf-8",
    }
}

/// The page's first script: its settings, the bridge check, then the API.
fn page_bootstrap(m: &Manifest, language: &str) -> String {
    let cfg = serde_json::json!({ "id": m.id, "version": m.version, "permissions": m.permissions, "language": language, "page": true });
    format!(
        r#"self.__pawConfig = {cfg};
// Messages go to Paw's window, the page's parent (its origin can't be named: the page's own is opaque).
const postMessage = (m, transfer) => parent.postMessage(m, "*", transfer || []);
// The bridge check (docs/plugin-tools.md › The page sandbox).
self.__pawBridge = (() => {{
  const seen = ["__TAURI_INTERNALS__", "__TAURI__", "__TAURI_IPC__", "__TAURI_METADATA__", "__TAURI_INVOKE_KEY__", "isTauri", "ipc"]
    .filter((k) => {{ try {{ return self[k] !== undefined; }} catch {{ return true; }} }});
  let window_readable = false; try {{ window_readable = !!parent.document; }} catch {{}}
  let top_readable = false; try {{ top_readable = !!top.location.href; }} catch {{}}
  return {{ seen, window_readable, top_readable, origin: String(self.origin) }};
}})();
postMessage({{ type: "page-hello", bridge: self.__pawBridge }});
{boot}
;
// ⌘ / Ctrl keys the page doesn't use (⌘W, ⌘T, ⌘1…): Paw's, as in any other tab.
addEventListener("keydown", (e) => {{
  if (e.defaultPrevented || !(e.metaKey || e.ctrlKey) || e.isComposing) return;
  if (!e.shiftKey && !e.altKey && /^[acvxyz]$/i.test(e.key)) return; // editing keys stay the page's
  postMessage({{ type: "page-key", key: e.key, code: e.code, meta: e.metaKey, ctrl: e.ctrlKey, shift: e.shiftKey, alt: e.altKey }});
}});
addEventListener("pointerdown", () => postMessage({{ type: "page-focus" }}), true);
addEventListener("focus", () => postMessage({{ type: "page-focus" }}));
addEventListener("load", () => postMessage({{ type: "ready" }}));
"#,
        boot = bootstrap_source()
    )
}

/// Put the API's script first in the page's head (before any of its own).
fn with_bootstrap(html: &str, id: &str) -> String {
    let tag = format!(r#"<script src="{PAGE_SCHEME}://{id}/{PAGE_BOOTSTRAP}"></script>"#);
    let lower = html.to_ascii_lowercase();
    let at = lower.find("<head").and_then(|i| lower[i..].find('>').map(|j| i + j + 1)).or_else(|| lower.find("<html").and_then(|i| lower[i..].find('>').map(|j| i + j + 1))).unwrap_or(0);
    format!("{}{}{}", &html[..at], tag, &html[at..])
}

/// What Paw answers a page plugin's frame asking for `uri`
/// (pawplugin://<id>/<file>?lang=…): status, headers and body.
pub fn page_response(dir: &Path, uri: &str) -> (u16, Vec<(&'static str, String)>, Vec<u8>) {
    let refuse = |status: u16, why: &str| (status, vec![("Content-Type", "text/plain; charset=utf-8".to_string())], why.as_bytes().to_vec());
    let Some(rest) = uri.strip_prefix(&format!("{PAGE_SCHEME}://")) else { return refuse(400, "not a plugin page") };
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (id, file) = rest.split_once('/').unwrap_or((rest, ""));
    let file = file.trim_end_matches('/');
    if !valid_id(id) {
        return refuse(404, "no such plugin");
    }
    let Some(p) = installed_in(dir, false).into_iter().find(|p| p.manifest.id == id) else { return refuse(404, "no such plugin") };
    let m = &p.manifest;
    if !p.enabled || !is_page(m) {
        return refuse(404, "not a page plugin that's on");
    }
    let main = if m.main.is_empty() { "index.html" } else { m.main.as_str() };
    let file = if file.is_empty() { main } else { file };
    let lang: String = query.split('&').find_map(|kv| kv.strip_prefix("lang=")).unwrap_or("en").chars().filter(|c| c.is_ascii_lowercase()).take(5).collect();
    let mut headers = vec![
        ("Content-Security-Policy", page_csp(id)),
        ("X-Content-Type-Options", "nosniff".to_string()),
        ("Cache-Control", "no-store".to_string()),
        ("Content-Type", content_type(file).to_string()),
    ];
    if file == PAGE_BOOTSTRAP {
        return (200, headers, page_bootstrap(m, &lang).into_bytes());
    }
    if !valid_file(file) || !(file == main || m.files.iter().any(|f| f == file)) {
        return refuse(404, "not one of the plugin's files");
    }
    let Ok(bytes) = std::fs::read(dir.join(id).join(file)) else { return refuse(404, "missing") };
    if file == main {
        headers.retain(|(k, _)| *k != "Content-Type");
        headers.push(("Content-Type", "text/html; charset=utf-8".to_string()));
        return (200, headers, with_bootstrap(&String::from_utf8_lossy(&bytes), id).into_bytes());
    }
    (200, headers, bytes)
}

/// The protocol handler: pawplugin://<id>/<file>, from ~/.paw/plugins.
pub fn serve_page<B>(request: &tauri::http::Request<B>) -> tauri::http::Response<Vec<u8>> {
    let (status, headers, body) = match plugins_dir() {
        Ok(dir) => page_response(&dir, &request.uri().to_string()),
        Err(e) => (500, vec![("Content-Type", "text/plain".to_string())], e.into_bytes()),
    };
    let mut r = tauri::http::Response::builder().status(status);
    for (k, v) in headers {
        r = r.header(k, v);
    }
    r.body(body).unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("paw-plugins-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn catalog(dir: &Path) {
        write(
            &dir.join("index.json"),
            r#"{"version":1,"plugins":[{"id":"hello","name":"Hello","version":"1.2.0","author":"Paw","permissions":["commands"],"path":"hello"}]}"#,
        );
        write(&dir.join("hello/plugin.json"), r#"{"id":"hello","name":"Hello","version":"1.2.0","permissions":["commands"],"main":"main.js","files":["main.js","notes.md"]}"#);
        write(&dir.join("hello/main.js"), "paw.command('hello', {}, () => 'hi');");
        write(&dir.join("hello/notes.md"), "# notes");
    }

    #[tokio::test]
    async fn installs_from_a_folder_catalog() {
        let (src, home) = (tmp("src"), tmp("home"));
        catalog(&src);
        let c = catalog_from(src.to_str().unwrap()).await.unwrap();
        assert_eq!((c.plugins.len(), c.plugins[0].author.as_str()), (1, "Paw"));

        let ok = vec!["commands".to_string()];
        let m = install_from(src.to_str().unwrap(), "hello", &home, &ok).await.unwrap();
        assert_eq!(m.version, "1.2.0");
        assert!(home.join("hello/main.js").is_file() && home.join("hello/notes.md").is_file());
        // Its data survives an update.
        write(&home.join("hello/data.json"), r#"{"n":1}"#);
        install_from(src.to_str().unwrap(), "hello", &home, &ok).await.unwrap();
        assert_eq!(std::fs::read_to_string(home.join("hello/data.json")).unwrap(), r#"{"n":1}"#);

        let list = installed_in(&home, true);
        assert_eq!(list.len(), 1);
        assert!(list[0].enabled && list[0].code.as_deref().unwrap().contains("paw.command"));
        set_enabled_in(&home, "hello", false).unwrap();
        let list = installed_in(&home, true);
        assert!(!list[0].enabled && list[0].code.is_none(), "a plugin that's off doesn't run");
        remove_in(&home, "hello").unwrap();
        assert!(installed_in(&home, false).is_empty() && !home.join("hello").exists());
        assert!(install_from(src.to_str().unwrap(), "nope", &home, &ok).await.is_err());
    }

    #[tokio::test]
    async fn refuses_permissions_the_user_did_not_approve() {
        let (src, home) = (tmp("grab"), tmp("grabhome"));
        // The catalog shows "statusbar"; the plugin itself asks for shell and network too.
        write(&src.join("index.json"), r#"{"plugins":[{"id":"clock","name":"Clock","version":"1","permissions":["statusbar"],"path":"clock"}]}"#);
        write(&src.join("clock/plugin.json"), r#"{"id":"clock","name":"Clock","version":"1","permissions":["statusbar","shell","network"]}"#);
        write(&src.join("clock/main.js"), "");
        let approved = vec!["statusbar".to_string()];
        let err = install_from(src.to_str().unwrap(), "clock", &home, &approved).await.unwrap_err();
        assert!(err.contains("“shell”") && err.contains("approved"), "{err}");
        assert!(!home.join("clock").exists(), "nothing installed");
        // Asking for less than approved is fine.
        write(&src.join("clock/plugin.json"), r#"{"id":"clock","name":"Clock","version":"1","permissions":[]}"#);
        assert!(install_from(src.to_str().unwrap(), "clock", &home, &approved).await.is_ok());
    }

    #[tokio::test]
    async fn refuses_unsafe_plugins() {
        let (src, home) = (tmp("bad"), tmp("badhome"));
        // A permission this Paw doesn't know: listed as for a newer Paw, not installed.
        write(&src.join("index.json"), r#"{"plugins":[{"id":"evil","name":"Evil","version":"1","path":"evil"},{"id":"perm","name":"P","version":"1","permissions":["root"],"path":"perm"}]}"#);
        write(&src.join("perm/plugin.json"), r#"{"id":"perm","name":"P","version":"1","permissions":["root"]}"#);
        let c = catalog_from(src.to_str().unwrap()).await.unwrap();
        assert_eq!(c.plugins.iter().map(|m| m.unsupported).collect::<Vec<_>>(), [false, true]);
        let err = install_from(src.to_str().unwrap(), "perm", &home, &["root".to_string()]).await.unwrap_err();
        assert!(err.contains("unknown permission") && err.contains("newer Paw"), "{err}");
        assert!(!home.join("perm").exists());
        write(&src.join("index.json"), r#"{"plugins":[{"id":"bad id","name":"P","version":"1"}]}"#);
        assert!(catalog_from(src.to_str().unwrap()).await.unwrap_err().contains("valid plugin id"));
        write(&src.join("index.json"), r#"{"plugins":[{"id":"evil","name":"Evil","version":"1","path":"evil"}]}"#);
        write(&src.join("evil/plugin.json"), r#"{"id":"evil","name":"Evil","version":"1","files":["../../.zshrc"]}"#);
        assert!(install_from(src.to_str().unwrap(), "evil", &home, &[]).await.unwrap_err().contains("allowed file name"));
        write(&src.join("evil/plugin.json"), r#"{"id":"other","name":"Evil","version":"1"}"#);
        assert!(install_from(src.to_str().unwrap(), "evil", &home, &[]).await.is_err());
        write(&src.join("index.json"), r#"{"plugins":[{"id":"evil","name":"Evil","version":"1","path":"../outside"}]}"#);
        assert!(install_from(src.to_str().unwrap(), "evil", &home, &[]).await.unwrap_err().contains("path"));
        assert!(!home.join("evil").exists());
        assert!(!valid_id("../x") && !valid_id("A") && valid_id("pomodoro"));
    }

    #[tokio::test]
    async fn refuses_plugins_for_a_newer_paw() {
        let (src, home) = (tmp("minpaw"), tmp("minpawhome"));
        write(&src.join("index.json"), r#"{"plugins":[{"id":"old","name":"Old","version":"1","min_paw":"0.1.0","path":"old"},{"id":"new","name":"New","version":"2","min_paw":"99.0.0","path":"new"}]}"#);
        write(&src.join("old/plugin.json"), r#"{"id":"old","name":"Old","version":"1","min_paw":"0.1.0"}"#);
        write(&src.join("old/main.js"), "");
        write(&src.join("new/plugin.json"), r#"{"id":"new","name":"New","version":"2","min_paw":"99.0.0"}"#);
        write(&src.join("new/main.js"), "");
        let c = catalog_from(src.to_str().unwrap()).await.unwrap();
        assert_eq!(c.plugins.iter().map(|m| m.unsupported).collect::<Vec<_>>(), [false, true], "listed, marked as for a newer Paw");
        let err = install_from(src.to_str().unwrap(), "new", &home, &[]).await.unwrap_err();
        assert!(err.contains("needs Paw 99.0.0 or newer") && err.contains(PAW_VERSION) && err.contains("Update Paw"), "{err}");
        assert!(!home.join("new").exists());
        assert!(install_from(src.to_str().unwrap(), "old", &home, &[]).await.is_ok());
        // The catalog says any Paw, the plugin itself says otherwise: refused all the same.
        write(&src.join("index.json"), r#"{"plugins":[{"id":"new","name":"New","version":"2","path":"new"}]}"#);
        assert!(install_from(src.to_str().unwrap(), "new", &home, &[]).await.unwrap_err().contains("needs Paw 99.0.0"));
        assert!(!home.join("new").exists());
    }

    /// The official catalog in the repository (plugins/) stays installable.
    #[tokio::test]
    async fn official_catalog_is_valid() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
        let src = src.to_str().unwrap();
        let c = catalog_from(src).await.expect("plugins/index.json");
        assert!(!c.plugins.is_empty());
        let home = tmp("official");
        let mut installable = 0;
        for m in &c.plugins {
            assert!(m.permissions.iter().all(|p| known(p)), "{}: asks for a permission Paw doesn't know", m.id);
            assert!(!m.author.is_empty() && !m.description.is_empty(), "{}: author and description", m.id);
            assert!(!m.min_paw.is_empty(), "{}: says which Paw it needs (min_paw)", m.id);
            // For the next Paw (it needs what this one brings): listed as such,
            // and its plugin.json agrees with the catalog.
            if older(PAW_VERSION, &m.min_paw) {
                assert!(m.unsupported, "{}: needs Paw {}, so it's listed as for a newer Paw", m.id, m.min_paw);
                let own: Manifest = serde_json::from_slice(&std::fs::read(Path::new(src).join(&m.path).join("plugin.json")).unwrap()).unwrap();
                assert_eq!((&own.version, &own.permissions, &own.min_paw), (&m.version, &m.permissions, &m.min_paw), "{}: index.json and plugin.json agree", m.id);
                check(&own).unwrap_or_else(|e| panic!("{e}"));
                for f in own.files.iter().chain([&own.main, &own.skill]).filter(|f| !f.is_empty()) {
                    assert!(Path::new(src).join(&m.path).join(f).is_file(), "{}: {f} is there", m.id);
                }
                continue;
            }
            assert!(!m.unsupported, "{}: installable", m.id);
            installable += 1;
            let got = install_from(src, &m.id, &home, &m.permissions).await.unwrap_or_else(|e| panic!("{}: {e}", m.id));
            assert_eq!(got.version, m.version, "{}: index.json and plugin.json agree", m.id);
            assert_eq!(got.permissions, m.permissions, "{}: same permissions in both", m.id);
            assert_eq!(got.min_paw, m.min_paw, "{}: same min_paw in both", m.id);
        }
        assert_eq!(installed_in(&home, true).len(), installable);
    }

    #[tokio::test]
    async fn tools_and_a_skill_come_along() {
        let (src, home) = (tmp("tools-src"), tmp("tools-home"));
        write(&src.join("index.json"), r#"{"version":1,"plugins":[{"id":"notes","name":"Notes","version":"1.0.0","permissions":[],"path":"notes"}]}"#);
        let manifest = |tools: &str, skill: &str| format!(r#"{{"id":"notes","name":"Notes","version":"1.0.0","permissions":[],"skill":"{skill}","tools":{tools}}}"#);
        let good = r#"[{"name":"get_text","description":"The note's text.","input":{"type":"object","properties":{}}},{"name":"set_text","description":"Replace it.","changes":true}]"#;
        write(&src.join("notes/plugin.json"), &manifest(good, "SKILL.md"));
        write(&src.join("notes/main.js"), "");
        write(&src.join("notes/SKILL.md"), "Use get_text to read the note.");
        let s = src.to_str().unwrap();

        // Settings sees them before installing; the skill is downloaded with the rest.
        let p = preview_from(s, "notes").await.unwrap();
        assert_eq!((p.tools.len(), p.skill.as_str(), p.official), (2, "Use get_text to read the note.", true));
        let m = install_from(s, "notes", &home, &[]).await.unwrap();
        assert!(home.join("notes/SKILL.md").is_file());
        assert_eq!(m.source, s);
        // From a folder on this Mac (a plugin being written): tools and the skill's text.
        let got = installed_in(&home, true);
        assert!(got[0].tools_allowed);
        assert_eq!(got[0].skill.as_deref(), Some("Use get_text to read the note."));
        // From another catalog on the web (as Paw writes it at install): installed, but its tools don't reach Paw Agent.
        let mut own: Manifest = serde_json::from_str(&std::fs::read_to_string(home.join("notes/plugin.json")).unwrap()).unwrap();
        own.source = "https://example.com/plugins/".into();
        write(&home.join("notes/plugin.json"), &serde_json::to_string(&own).unwrap());
        let got = installed_in(&home, true);
        assert!(!got[0].tools_allowed && got[0].skill.is_none());
        assert!(tools_allowed_from(OFFICIAL_SOURCE) && !tools_allowed_from(""));

        // Turned down: bad names, two of one name, a name too long with the id, no description, input that isn't an object schema.
        for (tools, why) in [
            (r#"[{"name":"Get","description":"x"}]"#, "isn't a valid tool name"),
            (r#"[{"name":"a__b","description":"x"}]"#, "isn't a valid tool name"),
            (r#"[{"name":"a","description":"x"},{"name":"a","description":"y"}]"#, "two tools"),
            (&format!(r#"[{{"name":"{}","description":"x"}}]"#, "n".repeat(60)), "longer than 64"),
            (r#"[{"name":"a","description":" "}]"#, "needs a description"),
            (r#"[{"name":"a","description":"x","input":{"type":"string"}}]"#, "JSON Schema object"),
        ] {
            write(&src.join("notes/plugin.json"), &manifest(tools, ""));
            let e = install_from(s, "notes", &home, &[]).await.unwrap_err();
            assert!(e.contains(why), "{tools}: {e}");
        }
        // A skill that's too long.
        write(&src.join("notes/plugin.json"), &manifest(good, "SKILL.md"));
        write(&src.join("notes/SKILL.md"), &"x".repeat(SKILL_LIMIT + 1));
        assert!(install_from(s, "notes", &home, &[]).await.unwrap_err().contains("longer than 4 KB"));
        // The ids Paw Agent's own tools use (mcp__…, and Paw's window tools paw__…).
        for id in ["mcp", "paw"] {
            let m: Manifest = serde_json::from_str(&manifest(good, "").replace(r#""id":"notes""#, &format!(r#""id":"{id}""#))).unwrap();
            assert!(check_tools(&m).unwrap_err().contains(&format!("“{id}”")), "{id}");
        }
    }

    #[tokio::test]
    async fn page_plugins_are_served_with_their_csp() {
        let (src, home) = (tmp("page-src"), tmp("page-home"));
        write(&src.join("index.json"), r#"{"version":1,"plugins":[{"id":"ed","name":"Ed","version":"1.0.0","permissions":["text"],"path":"ed"}]}"#);
        write(
            &src.join("ed/plugin.json"),
            r#"{"id":"ed","name":"Ed","version":"1.0.0","kind":"page","permissions":["text"],"tab":{"name":"editor","label":"Editor","files":["text/*"]},"files":["index.html","ed.js"]}"#,
        );
        write(&src.join("ed/index.html"), "<!doctype html><html><head><title>x</title></head><body><script src=\"ed.js\"></script></body></html>");
        write(&src.join("ed/ed.js"), "paw.tab('editor', {}, () => {});");
        write(&src.join("ed/secret.txt"), "not listed");
        let m = install_from(src.to_str().unwrap(), "ed", &home, &["text".to_string()]).await.unwrap();
        assert_eq!((m.main.as_str(), m.tab.as_ref().unwrap().files[0].as_str()), ("index.html", "text/*"));

        // Its page: the API's script first, then its own; the CSP on every answer.
        let (status, headers, body) = page_response(&home, "pawplugin://ed/index.html?lang=de");
        let html = String::from_utf8(body).unwrap();
        assert_eq!(status, 200);
        assert!(html.contains(r#"<head><script src="pawplugin://ed/__paw.js"></script><title>"#), "{html}");
        let csp = &headers.iter().find(|(k, _)| *k == "Content-Security-Policy").unwrap().1;
        assert!(csp.contains("connect-src 'none'") && csp.contains("script-src pawplugin://ed;") && csp.contains("default-src 'none'"), "{csp}");
        assert_eq!(page_response(&home, "pawplugin://ed/").0, 200, "the page by default");
        // The API: its settings, the bridge check, and the same code workers run.
        let (_, _, boot) = page_response(&home, "pawplugin://ed/__paw.js?lang=de");
        let boot = String::from_utf8(boot).unwrap();
        assert!(boot.contains(r#""language":"de""#) && boot.contains("__pawBridge") && boot.contains("self.paw = Object.freeze"), "{}", &boot[..300]);
        assert!(page_response(&home, "pawplugin://ed/ed.js").2.starts_with(b"paw.tab"));
        // Not: a file it doesn't list, a path out of its folder, another plugin, one that's off.
        for uri in ["pawplugin://ed/secret.txt", "pawplugin://ed/../ed/index.html", "pawplugin://ed/plugin.json", "pawplugin://nope/index.html", "https://ed/index.html"] {
            assert_ne!(page_response(&home, uri).0, 200, "{uri}");
        }
        set_enabled_in(&home, "ed", false).unwrap();
        assert_eq!(page_response(&home, "pawplugin://ed/index.html").0, 404);

        // A page plugin says what kind of tab it is shown in, with a valid name and kinds of file.
        for (bad, why) in [
            (r#""kind":"page""#, "what kind of tab"),
            (r#""kind":"page","tab":{"name":"Ed","label":"E"}"#, "needs a name"),
            (r#""kind":"page","tab":{"name":"ed","label":"E","files":["text"]}"#, "isn't a kind of file"),
            (r#""kind":"page","main":"ed.js","tab":{"name":"ed","label":"E"}"#, "an .html file"),
            (r#""kind":"applet""#, "isn't a kind of plugin"),
        ] {
            write(&src.join("ed/plugin.json"), &format!(r#"{{"id":"ed","name":"Ed","version":"1.0.0","permissions":[],{bad}}}"#));
            let e = install_from(src.to_str().unwrap(), "ed", &home, &[]).await.unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
        }
    }

    #[test]
    fn versions() {
        assert!(older("0.4.0", "0.10.0"));
        assert!(older("1.0", "1.0.1"));
        assert!(!older("1.2.0", "1.2.0") && !older("2.0.0", "1.9.9"));
    }
}
