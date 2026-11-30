//! Exporting and importing factories and the sandbox settings, as files you
//! can keep or give to someone else.
//!
//! - Factories: a `.pawfactories` file (JSON) holds one or more factories,
//!   each with its file as written and its diagram's layout. A factory's own
//!   `.yaml` file can be imported too.
//! - Sandbox: a `.pawsandbox` file (JSON) holds Settings › Sandbox.
//!
//! Picking and saving go through the native dialogs; the window decides
//! what to import (it shows what's in the file and asks first).

use crate::factories;
use crate::paw_agent::sandbox::Policy;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tauri::AppHandle;

const FACTORIES_KIND: &str = "paw-factories";
const SANDBOX_KIND: &str = "paw-sandbox";
/// Bigger than any real factory bundle or sandbox file.
const MAX_FILE: u64 = 8 * 1024 * 1024;

fn factories_dir() -> Result<PathBuf, String> {
    crate::paths::home().map(|h| factories::dir(&h)).ok_or_else(|| "Paw can't find its folder (~/.paw).".into())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// A factory's file (`.yaml` or `.yml`), if there is one.
fn factory_file(dir: &Path, id: &str) -> Option<PathBuf> {
    if !factories::valid_id(id) {
        return None;
    }
    ["yaml", "yml"].iter().map(|e| dir.join(format!("{id}.{e}"))).find(|p| p.is_file())
}

/// The bundle for these factories (their files as written, and layouts).
fn bundle(dir: &Path, ids: &[String]) -> Result<Value, String> {
    let mut out = vec![];
    for id in ids {
        let path = factory_file(dir, id).ok_or_else(|| format!("There's no factory “{id}”."))?;
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let layout = std::fs::read_to_string(dir.join(id).join("layout.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
        let mut f = json!({ "id": id, "file": text });
        if let Some(l) = layout {
            f["layout"] = l;
        }
        out.push(f);
    }
    Ok(json!({ "kind": FACTORIES_KIND, "version": 1, "exported_at": now_ms(), "factories": out }))
}

async fn save_dialog(app: AppHandle, title: &str, name: String, filter: (&'static str, &'static [&'static str])) -> Result<Option<PathBuf>, String> {
    use tauri_plugin_dialog::DialogExt;
    let title = title.to_string();
    let picked = tauri::async_runtime::spawn_blocking(move || app.dialog().file().set_title(title).set_file_name(name).add_filter(filter.0, filter.1).blocking_save_file())
        .await
        .map_err(|e| e.to_string())?;
    picked.map(|f| f.into_path().map_err(|e| e.to_string())).transpose()
}

async fn open_dialog(app: AppHandle, title: &str, filters: Vec<(&'static str, &'static [&'static str])>) -> Result<Option<(PathBuf, String)>, String> {
    use tauri_plugin_dialog::DialogExt;
    let title = title.to_string();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut d = app.dialog().file().set_title(title);
        for (n, exts) in filters {
            d = d.add_filter(n, exts);
        }
        d.blocking_pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(file) = picked else { return Ok(None) };
    let path = file.into_path().map_err(|e| e.to_string())?;
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_FILE {
        return Err("That file is too big.".into());
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Paw couldn't read that file: {e}"))?;
    Ok(Some((path, text)))
}

/// Save these factories to a file you pick. Returns where (None: cancelled).
#[tauri::command]
pub async fn factories_export(app: AppHandle, ids: Vec<String>) -> Result<Option<String>, String> {
    if ids.is_empty() {
        return Err("There are no factories to export.".into());
    }
    let dir = factories_dir()?;
    let b = bundle(&dir, &ids)?;
    let name = if ids.len() == 1 { format!("{}.pawfactories", ids[0]) } else { "factories.pawfactories".into() };
    let Some(path) = save_dialog(app, "Export Factories", name, ("Paw factories", &["pawfactories"])).await? else { return Ok(None) };
    std::fs::write(&path, serde_json::to_string_pretty(&b).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(Some(path.display().to_string()))
}

/// One factory in a file being imported, as the window shows it before you say yes.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Incoming {
    pub id: String,
    /// The factory's file, as written.
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<Value>,
    /// Filled in here: its name, what's wrong with it, whether one with this id
    /// is there already, and what starts it on its own.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub exists: bool,
    #[serde(default)]
    pub starts: Vec<String>,
}

/// What starts a factory on its own ("every 15m", "watch ./check.sh"…).
fn starts_of(f: &factories::Factory) -> Vec<String> {
    let mut out = vec![];
    if let Some(t) = &f.trigger {
        if let Some(v) = &t.every { out.push(format!("every {v}")); }
        if let Some(v) = &t.at { out.push(format!("at {v}")); }
        if let Some(v) = &t.watch { out.push(format!("watch {v}")); }
        if t.webhook.is_some() { out.push("webhook".into()); }
        if let Some(v) = &t.file { out.push(format!("file {v}")); }
    }
    if f.repeat.is_some() {
        out.push("repeat".into());
    }
    out
}

/// The factories in a file's text: a `.pawfactories` bundle, or one factory's
/// YAML (its id from the file name).
fn read_incoming(dir: &Path, file_name: &str, text: &str) -> Result<Vec<Incoming>, String> {
    let mut items: Vec<Incoming> = match serde_json::from_str::<Value>(text) {
        Ok(v) if v.get("kind").and_then(Value::as_str) == Some(FACTORIES_KIND) => {
            if v.get("version").and_then(Value::as_u64).unwrap_or(1) > 1 {
                return Err("That file comes from a newer Paw. Update Paw to import it.".into());
            }
            serde_json::from_value(v.get("factories").cloned().unwrap_or(Value::Null)).map_err(|e| format!("That file isn't a Paw factories file: {e}"))?
        }
        Ok(_) => return Err("That file isn't a Paw factories file.".into()),
        Err(_) => {
            // A factory's own YAML file.
            let stem = Path::new(file_name).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
            let mut id: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
            id = id.trim_matches('-').chars().take(48).collect();
            if id.is_empty() {
                id = "factory".into();
            }
            vec![Incoming { id, file: text.to_string(), layout: None, name: String::new(), error: None, exists: false, starts: vec![] }]
        }
    };
    if items.is_empty() {
        return Err("There are no factories in that file.".into());
    }
    for it in &mut items {
        if !factories::valid_id(&it.id) {
            it.error = Some(format!("“{}” isn't a factory id Paw can use.", it.id));
            continue;
        }
        match factories::parse(&it.file) {
            Ok(f) => {
                it.name = f.name.clone();
                it.starts = starts_of(&f);
            }
            Err(e) => it.error = Some(e),
        }
        it.exists = factory_file(dir, &it.id).is_some();
    }
    Ok(items)
}

/// Pick a file to import factories from: what's in it (None: cancelled).
/// Nothing is written until the window says which to take.
#[tauri::command]
pub async fn factories_import_pick(app: AppHandle) -> Result<Option<Vec<Incoming>>, String> {
    let Some((path, text)) = open_dialog(app, "Import Factories", vec![("Paw factories", &["pawfactories", "yaml", "yml"]), ("All files", &["*"])]).await? else {
        return Ok(None);
    };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    read_incoming(&factories_dir()?, &name, &text).map(Some)
}

/// `id`, or `id-2`, `id-3`… when that's taken.
fn free_id(dir: &Path, id: &str) -> String {
    if factory_file(dir, id).is_none() && !dir.join(id).exists() {
        return id.to_string();
    }
    (2..).map(|n| format!("{}-{n}", id.chars().take(60).collect::<String>())).find(|c| factory_file(dir, c).is_none() && !dir.join(c).exists()).unwrap()
}

/// What to do with one factory being imported.
#[derive(Deserialize, Debug)]
pub struct Take {
    pub id: String,
    pub file: String,
    #[serde(default)]
    pub layout: Option<Value>,
    /// Over the one with this id ("replace"), else beside it under a free id.
    #[serde(default)]
    pub replace: bool,
}

fn write_incoming(dir: &Path, takes: &[Take]) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut ids = vec![];
    for t in takes {
        if !factories::valid_id(&t.id) {
            return Err(format!("“{}” isn't a factory id Paw can use.", t.id));
        }
        factories::parse(&t.file).map_err(|e| format!("{}: {e}", t.id))?;
        let id = if t.replace { t.id.clone() } else { free_id(dir, &t.id) };
        // Replacing a .yml: the new file takes its place, as .yaml.
        if t.replace {
            let _ = std::fs::remove_file(dir.join(format!("{id}.yml")));
        }
        std::fs::write(dir.join(format!("{id}.yaml")), &t.file).map_err(|e| e.to_string())?;
        let layout = dir.join(&id).join("layout.json");
        match t.layout.as_ref().filter(|l| l.is_object()) {
            Some(l) => {
                std::fs::create_dir_all(dir.join(&id)).map_err(|e| e.to_string())?;
                std::fs::write(&layout, serde_json::to_string_pretty(l).unwrap_or_default()).map_err(|e| e.to_string())?;
            }
            None if t.replace => {
                let _ = std::fs::remove_file(&layout);
            }
            None => {}
        }
        ids.push(id);
    }
    Ok(ids)
}

/// Write the factories the window chose; returns the ids they got.
#[tauri::command]
pub fn factories_import(takes: Vec<Take>) -> Result<Vec<String>, String> {
    write_incoming(&factories_dir()?, &takes)
}

/// Save Settings › Sandbox to a file you pick (None: cancelled).
#[tauri::command]
pub async fn sandbox_export(app: AppHandle, sandbox: Policy) -> Result<Option<String>, String> {
    let b = json!({ "kind": SANDBOX_KIND, "version": 1, "exported_at": now_ms(), "sandbox": sandbox });
    let Some(path) = save_dialog(app, "Export Sandbox Settings", "sandbox.pawsandbox".into(), ("Paw sandbox settings", &["pawsandbox"])).await? else {
        return Ok(None);
    };
    std::fs::write(&path, serde_json::to_string_pretty(&b).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(Some(path.display().to_string()))
}

/// The sandbox settings in a file's text.
fn read_sandbox(text: &str) -> Result<Policy, String> {
    let v: Value = serde_json::from_str(text).map_err(|_| "That file isn't a Paw sandbox file.".to_string())?;
    if v.get("kind").and_then(Value::as_str) != Some(SANDBOX_KIND) {
        return Err("That file isn't a Paw sandbox file.".into());
    }
    if v.get("version").and_then(Value::as_u64).unwrap_or(1) > 1 {
        return Err("That file comes from a newer Paw. Update Paw to import it.".into());
    }
    let mut p: Policy = serde_json::from_value(v.get("sandbox").cloned().unwrap_or(Value::Null)).map_err(|e| format!("That file's sandbox settings can't be read: {e}"))?;
    if !["on", "off", "listed"].contains(&p.network.as_str()) {
        return Err(format!("That file's network setting (“{}”) isn't one Paw knows.", p.network));
    }
    let clean = |l: &mut Vec<String>| {
        l.retain(|s| !s.trim().is_empty());
        l.iter_mut().for_each(|s| *s = s.trim().to_string());
        l.dedup();
    };
    clean(&mut p.write);
    clean(&mut p.programs);
    clean(&mut p.network_programs);
    Ok(p)
}

/// Pick a sandbox file: the settings in it (None: cancelled). Settings asks
/// before it puts them in place.
#[tauri::command]
pub async fn sandbox_import_pick(app: AppHandle) -> Result<Option<Policy>, String> {
    let Some((_, text)) = open_dialog(app, "Import Sandbox Settings", vec![("Paw sandbox settings", &["pawsandbox", "json"]), ("All files", &["*"])]).await? else {
        return Ok(None);
    };
    read_sandbox(&text).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: &str = "name: Nightly\nnodes:\n  - id: a\n    prompt: Do it.\n";

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("paw-transfer-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn factories_go_out_and_come_back() {
        let d = scratch("roundtrip");
        std::fs::write(d.join("nightly.yaml"), F).unwrap();
        std::fs::create_dir_all(d.join("nightly")).unwrap();
        std::fs::write(d.join("nightly/layout.json"), r#"{"v":1,"nodes":{"a":{"x":10,"y":20}}}"#).unwrap();
        let b = bundle(&d, &["nightly".into()]).unwrap();
        let items = read_incoming(&d, "x.pawfactories", &b.to_string()).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "Nightly");
        assert!(items[0].exists, "it's there already");
        assert!(items[0].layout.is_some());
        // Kept beside it: a free id, with its layout.
        let ids = write_incoming(&d, &[Take { id: "nightly".into(), file: items[0].file.clone(), layout: items[0].layout.clone(), replace: false }]).unwrap();
        assert_eq!(ids, vec!["nightly-2".to_string()]);
        assert_eq!(std::fs::read_to_string(d.join("nightly-2.yaml")).unwrap(), F);
        assert!(d.join("nightly-2/layout.json").is_file());
        // Over it: same id, and a layout it no longer has goes.
        let ids = write_incoming(&d, &[Take { id: "nightly".into(), file: F.replace("Nightly", "Nightly 2"), layout: None, replace: true }]).unwrap();
        assert_eq!(ids, vec!["nightly".to_string()]);
        assert!(std::fs::read_to_string(d.join("nightly.yaml")).unwrap().contains("Nightly 2"));
        assert!(!d.join("nightly/layout.json").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_yaml_file_imports_and_bad_ones_say_why() {
        let d = scratch("yaml");
        let items = read_incoming(&d, "My Release.yaml", "name: R\ntrigger:\n  every: 1h\nnodes:\n  - id: a\n    prompt: x\n").unwrap();
        assert_eq!(items[0].id, "my-release");
        assert_eq!(items[0].starts, vec!["every 1h".to_string()]);
        let bad = read_incoming(&d, "b.yaml", "name: B\nnodes: []\n").unwrap();
        assert!(bad[0].error.is_some(), "a factory without nodes can't be imported");
        assert!(read_incoming(&d, "x.pawfactories", r#"{"kind":"something-else"}"#).is_err());
        assert!(read_incoming(&d, "x.pawfactories", r#"{"kind":"paw-factories","version":9,"factories":[]}"#).unwrap_err().contains("newer"));
        // Ids that would reach outside the folder are refused.
        assert!(write_incoming(&d, &[Take { id: "../x".into(), file: F.into(), layout: None, replace: true }]).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sandbox_files_are_checked() {
        let p = read_sandbox(r#"{"kind":"paw-sandbox","version":1,"sandbox":{"enabled":true,"network":"listed","network_programs":["git"," git ",""],"programs":["git"]}}"#).unwrap();
        assert!(p.enabled);
        assert_eq!(p.network_programs, vec!["git".to_string()]);
        assert!(read_sandbox(r#"{"kind":"paw-sandbox","sandbox":{"network":"sometimes"}}"#).is_err());
        assert!(read_sandbox(r#"{"enabled":true}"#).is_err(), "not a sandbox file");
    }
}
