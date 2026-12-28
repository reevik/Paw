//! The first start of an edition with a folder of its own (`edition.rs`): it
//! begins with a copy of Paw's, so your settings, tabs, factories, plugins and
//! memory are there. From then on the two have nothing to do with each other,
//! and can run at the same time. Paw's folder is only read.
//!
//! Not everything comes along as it is:
//! - Factories that start by themselves are paused in the copy. Paw still has
//!   them, and with both open every trigger would start two runs.
//! - A webhook port set for Paw stays Paw's: only one of them can listen on it.
//! - Runs that are going (or waiting for something) stay Paw's, and so do
//!   runs waiting for their turn.
//! - Sign-ins are made again: a sign-in is renewed by the app that has it,
//!   which ends the other's. API keys are taken from Paw's Keychain items
//!   when they're first needed (paw_agent.rs › keychain).

use std::path::Path;

/// What of Paw's keys isn't taken: in the edition's folder, made by the copy.
pub const KEYS_FILE: &str = "from-paw.json";

/// In the window, before anything reads the folder.
pub fn from_paw() {
    let (Some(paw), Some(home)) = (crate::paths::paws_home(), crate::paths::home()) else { return };
    if let Err(e) = copy(&paw, &home) {
        eprintln!("Paw: couldn't copy {} to {}: {e}", paw.display(), home.display());
    }
}

/// Whether it was copied: only when `home` isn't there yet.
fn copy(paw: &Path, home: &Path) -> std::io::Result<bool> {
    crate::paths::copy_app_folder_with(paw, home, &|p| stays(paw, p), &|copy| {
        pause_factories(&copy.join("factories"))?;
        own_port(&copy.join("settings.json"))?;
        std::fs::write(copy.join(KEYS_FILE), "{}")
    })
}

fn stays(paw: &Path, p: &Path) -> bool {
    let Ok(rel) = p.strip_prefix(paw) else { return false };
    let parts: Vec<_> = rel.iter().map(|x| x.to_string_lossy()).collect();
    match parts.iter().map(|x| x.as_ref()).collect::<Vec<&str>>()[..] {
        ["daemon.sock" | "daemon.log" | "signins.json"] => true,
        ["factories", _, ".waiting.json"] => true,
        ["factories", _, _] => read(&p.join("run.json")).is_some_and(|r| r["state"] == "running"),
        _ => false,
    }
}

fn read(p: &Path) -> Option<serde_json::Value> {
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
}

/// A webhook port set for Paw is Paw's: the copy goes by its edition's.
fn own_port(settings: &Path) -> std::io::Result<()> {
    let Some(mut v) = read(settings) else { return Ok(()) };
    match v.get_mut("factories").and_then(|f| f.as_object_mut()).and_then(|f| f.remove("webhook_port")) {
        Some(_) => std::fs::write(settings, serde_json::to_string_pretty(&v)?),
        None => Ok(()),
    }
}

/// Pause the factories in `dir` that start by themselves on this computer.
fn pause_factories(dir: &Path) -> std::io::Result<()> {
    let Ok(files) = std::fs::read_dir(dir) else { return Ok(()) };
    let list = dir.join(".paused.json");
    let mut paused: std::collections::BTreeSet<String> = read(&list).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    for p in files.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "yaml" || x == "yml")) {
        let text = std::fs::read_to_string(&p)?;
        // One that can't be read as it is may be mended later.
        let starts = serde_yaml::from_str::<serde_yaml::Value>(&text).map_or(true, |f| {
            f["runs_on"].as_str() != Some("substrate") && (!f["trigger"].is_null() || !f["repeat"].is_null())
        });
        if let Some(id) = p.file_stem().filter(|_| starts) {
            paused.insert(id.to_string_lossy().into_owned());
        }
    }
    if paused.is_empty() {
        return Ok(());
    }
    std::fs::write(list, serde_json::to_string(&paused)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edition_starts_with_a_copy_of_paws_folder() {
        let base = std::env::temp_dir().join(format!("paw-edition-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (paw, home) = (base.join(".paw"), base.join(".paw-x"));
        let put = |p: &str, text: &str| {
            let p = paw.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        put("settings.json", &format!(r#"{{"x":"{}/plugins","factories":{{"webhook_port":5000}}}}"#, paw.display()));
        put("signins.json", "{}");
        put("daemon.log", "");
        put("session/0f1e2d3c/session.json", "{}");
        put("factories/hooked.yaml", "name: Hooked\ntrigger: { webhook: true }\nnodes: []\n");
        put("factories/again.yaml", "name: Again\nrepeat: { every: 1h }\nnodes: []\n");
        put("factories/manual.yaml", "name: Manual\nnodes: []\n");
        put("factories/there.yaml", "name: There\nruns_on: substrate\ntrigger: { every: 1h }\nnodes: []\n");
        put("factories/.paused.json", r#"["old"]"#);
        put("factories/hooked/.waiting.json", "[]");
        put("factories/hooked/r1/run.json", r#"{"state":"done"}"#);
        put("factories/hooked/r2/run.json", r#"{"state":"running"}"#);
        // Paw is running, and the session is an old one.
        let _socket = std::os::unix::net::UnixListener::bind(paw.join("daemon.sock")).unwrap();
        let then = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        std::fs::File::open(paw.join("session/0f1e2d3c/session.json")).unwrap().set_modified(then).unwrap();

        assert!(copy(&paw, &home).unwrap());
        assert_eq!(read(&home.join("settings.json")).unwrap(), serde_json::json!({ "x": home.join("plugins"), "factories": {} }));
        for gone in ["signins.json", "daemon.log", "daemon.sock", "factories/hooked/.waiting.json", "factories/hooked/r2"] {
            assert!(!home.join(gone).exists(), "{gone}");
        }
        assert!(home.join("factories/hooked/r1/run.json").is_file() && home.join(KEYS_FILE).is_file());
        assert_eq!(std::fs::metadata(home.join("session/0f1e2d3c/session.json")).unwrap().modified().unwrap(), then);
        assert_eq!(read(&home.join("factories/.paused.json")).unwrap(), serde_json::json!(["again", "hooked", "old"]));

        // Paw's own is as it was, and a second start copies nothing.
        assert_eq!(std::fs::read_to_string(paw.join("factories/.paused.json")).unwrap(), r#"["old"]"#);
        assert!(paw.join("signins.json").is_file() && !paw.join(KEYS_FILE).exists());
        std::fs::write(home.join("settings.json"), "{}").unwrap();
        assert!(!copy(&paw, &home).unwrap());
        assert_eq!(std::fs::read_to_string(home.join("settings.json")).unwrap(), "{}");
        let _ = std::fs::remove_dir_all(&base);
    }
}
