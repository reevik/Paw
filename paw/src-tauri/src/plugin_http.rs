//! `paw.http`: HTTP requests for plugins with the "network" permission, made
//! here rather than with the worker's `fetch`: the window's CSP doesn't let a
//! worker reach http:// or localhost, and most APIs (Grafana's, say) don't
//! answer a browser's cross-origin requests.
//!
//! What keeps it in hand:
//! - **Origins the user approved.** A plugin reaches only the origins
//!   (scheme://host:port) the user said yes to, for that plugin (the window
//!   asks the first time). They're kept in `~/.paw/plugins/http.json`;
//!   Settings shows them and can take them back. Redirects stay on the same
//!   origin.
//! - **Secrets the plugin never sees.** An access token is typed into Paw's
//!   own field (`paw.http.askSecret`), not the plugin's, and goes straight to
//!   the Keychain, bound to one origin. The plugin writes `{{secret:name}}`
//!   in a header; Paw fills it in here, and only in requests to that origin.
//!   The plugin can ask whether a secret is saved, never what it is.
//! - **Limits.** 60 s per request, 20 MB per response, 4 MB per request body.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

const RESPONSE_LIMIT: usize = 20 * 1024 * 1024;
const BODY_LIMIT: usize = 4 * 1024 * 1024;
const NOT_APPROVED: &str = "PAW_HTTP_NOT_APPROVED";

#[derive(Serialize, Deserialize, Debug, Default, Clone, PartialEq)]
#[serde(default)]
pub struct PluginNet {
    /// The origins the user approved.
    pub origins: Vec<String>,
    /// A secret's name → the origin it may be sent to.
    pub secrets: BTreeMap<String, String>,
}

fn file(dir: &Path) -> PathBuf {
    dir.join("http.json")
}

pub fn load(dir: &Path) -> BTreeMap<String, PluginNet> {
    std::fs::read_to_string(file(dir)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn store(dir: &Path, all: &BTreeMap<String, PluginNet>) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(file(dir), serde_json::to_vec_pretty(all).unwrap()).map_err(|e| e.to_string())
}

/// "https://grafana.example.com:3000/x" → "https://grafana.example.com:3000"
/// (the port only when it isn't the scheme's own).
pub fn origin_of(url: &str) -> Result<String, String> {
    let u = reqwest::Url::parse(url.trim()).map_err(|e| format!("“{url}” isn't a valid URL: {e}"))?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err("Only http and https URLs can be reached".into());
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err("A URL with a user name or password in it isn't allowed: use a secret".into());
    }
    let host = u.host_str().ok_or("The URL has no host")?;
    Ok(match u.port() {
        Some(p) => format!("{}://{}:{p}", u.scheme(), host.to_lowercase()),
        None => format!("{}://{}", u.scheme(), host.to_lowercase()),
    })
}

fn valid_secret_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 40 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn account(id: &str, name: &str) -> String {
    format!("plugin-{id}-{name}")
}

/// `{{secret:name}}` in `text`, filled in with secrets bound to `origin`.
/// One bound elsewhere, or not saved, is refused.
pub fn fill_secrets(text: &str, origin: &str, net: &PluginNet, get: &dyn Fn(&str) -> Result<String, String>) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("{{secret:") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 9..];
        let j = after.find("}}").ok_or("A {{secret:…}} isn't closed")?;
        let name = &after[..j];
        match net.secrets.get(name) {
            Some(o) if o == origin => {}
            Some(o) => return Err(format!("The secret “{name}” may only be sent to {o}")),
            None => return Err(format!("No secret “{name}” is saved")),
        }
        out.push_str(&get(name)?);
        rest = &after[j + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

#[derive(Serialize, Debug)]
pub struct Response {
    pub status: u16,
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub text: String,
}

/// Headers a plugin may not set (Paw sets them, or they'd smuggle things).
fn forbidden_header(name: &str) -> bool {
    matches!(name.to_ascii_lowercase().as_str(), "host" | "content-length" | "transfer-encoding" | "connection" | "upgrade" | "te" | "trailer" | "proxy-authorization" | "cookie")
}

pub async fn request(dir: &Path, id: &str, method: &str, url: &str, headers: &BTreeMap<String, String>, body: Option<String>) -> Result<Response, String> {
    let origin = origin_of(url)?;
    let all = load(dir);
    let net = all.get(id).cloned().unwrap_or_default();
    if !net.origins.contains(&origin) {
        return Err(format!("{NOT_APPROVED} {origin}"));
    }
    let method = reqwest::Method::from_bytes(method.to_ascii_uppercase().as_bytes()).map_err(|_| format!("“{method}” isn't an HTTP method"))?;
    if body.as_ref().is_some_and(|b| b.len() > BODY_LIMIT) {
        return Err(format!("A request body can be up to {} MB", BODY_LIMIT / 1024 / 1024));
    }
    let get = |name: &str| {
        let acct = account(id, name);
        crate::paw_agent::keychain::item(&acct).ok_or_else(|| {
            if crate::paw_agent::keychain::has_item(&acct) {
                format!("The secret “{name}” is in the Keychain but this Paw may not read it (saved by another build?): run setup again")
            } else {
                format!("No secret “{name}” is saved")
            }
        })
    };
    let mut hm = reqwest::header::HeaderMap::new();
    for (k, v) in headers.iter().take(40) {
        if forbidden_header(k) {
            return Err(format!("A plugin can't set the header “{k}”"));
        }
        let v = fill_secrets(v, &origin, &net, &get)?;
        let name = reqwest::header::HeaderName::from_bytes(k.as_bytes()).map_err(|_| format!("“{k}” isn't a header name"))?;
        let value = reqwest::header::HeaderValue::from_str(&v).map_err(|_| format!("The header “{k}” has a value that isn't allowed"))?;
        hm.insert(name, value);
    }
    let same = origin.clone();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .connect_timeout(Duration::from_secs(15))
        // Secrets stay with their origin: no redirect elsewhere.
        .redirect(reqwest::redirect::Policy::custom(move |a| {
            if a.previous().len() >= 8 || origin_of(a.url().as_str()).ok().as_deref() != Some(same.as_str()) {
                a.stop()
            } else {
                a.follow()
            }
        }))
        .user_agent(concat!("Paw/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client.request(method, url.trim()).headers(hm);
    if let Some(b) = body {
        req = req.body(b);
    }
    let mut resp = req.send().await.map_err(|e| format!("Couldn't reach {origin}: {e}"))?;
    let status = resp.status().as_u16();
    let final_url = resp.url().to_string();
    let headers = resp
        .headers()
        .iter()
        .filter(|(k, _)| !matches!(k.as_str(), "set-cookie"))
        .filter_map(|(k, v)| Some((k.as_str().to_string(), v.to_str().ok()?.to_string())))
        .collect();
    if resp.content_length().is_some_and(|n| n as usize > RESPONSE_LIMIT) {
        return Err(format!("The answer from {origin} is bigger than {} MB", RESPONSE_LIMIT / 1024 / 1024));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        buf.extend_from_slice(&chunk);
        if buf.len() > RESPONSE_LIMIT {
            return Err(format!("The answer from {origin} is bigger than {} MB", RESPONSE_LIMIT / 1024 / 1024));
        }
    }
    Ok(Response { status, url: final_url, headers, text: String::from_utf8_lossy(&buf).into_owned() })
}

fn modify(dir: &Path, id: &str, f: impl FnOnce(&mut PluginNet)) -> Result<(), String> {
    let mut all = load(dir);
    let net = all.entry(id.to_string()).or_default();
    f(net);
    if *net == PluginNet::default() {
        all.remove(id);
    }
    store(dir, &all)
}

pub fn allow_in(dir: &Path, id: &str, url: &str) -> Result<String, String> {
    let origin = origin_of(url)?;
    let o = origin.clone();
    modify(dir, id, |n| {
        if !n.origins.contains(&o) {
            n.origins.push(o);
        }
    })?;
    Ok(origin)
}

/// Take an origin back: its secrets go too.
pub fn forget_in(dir: &Path, id: &str, origin: &str) -> Result<(), String> {
    let mut gone = vec![];
    modify(dir, id, |n| {
        n.origins.retain(|o| o != origin);
        n.secrets.retain(|name, o| {
            let keep = o != origin;
            if !keep {
                gone.push(name.clone());
            }
            keep
        });
    })?;
    for name in gone {
        let _ = crate::paw_agent::keychain::delete_item(&account(id, &name));
    }
    Ok(())
}

/// Everything of a plugin's: its origins and secrets (when it's removed).
pub fn remove_plugin(dir: &Path, id: &str) {
    let all = load(dir);
    if let Some(n) = all.get(id) {
        for name in n.secrets.keys() {
            let _ = crate::paw_agent::keychain::delete_item(&account(id, name));
        }
        let mut all = all;
        all.remove(id);
        let _ = store(dir, &all);
    }
}

// ---------------------------------------------------------------------------
// Commands (the window calls them for a plugin, after checking its permission)
// ---------------------------------------------------------------------------

fn dir_for(id: &str) -> Result<PathBuf, String> {
    if !crate::plugins::valid_id(id) {
        return Err("Not a plugin id".into());
    }
    let dir = crate::paths::home().map(|h| h.join("plugins")).ok_or("No home folder")?;
    // Only an installed plugin with "network".
    let m: crate::plugins::Manifest = std::fs::read_to_string(dir.join(id).join("plugin.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or("That plugin isn't installed")?;
    if !m.permissions.iter().any(|p| p == "network") {
        return Err("This plugin doesn't have the “network” permission.".into());
    }
    Ok(dir)
}

#[tauri::command]
pub async fn plugin_http_request(id: String, method: String, url: String, headers: BTreeMap<String, String>, body: Option<String>) -> Result<Response, String> {
    let dir = dir_for(&id)?;
    request(&dir, &id, &method, &url, &headers, body).await
}

#[tauri::command]
pub fn plugin_http_allow(id: String, url: String) -> Result<String, String> {
    allow_in(&dir_for(&id)?, &id, &url)
}

#[tauri::command]
pub fn plugin_http_forget(id: String, origin: String) -> Result<(), String> {
    let dir = crate::paths::home().map(|h| h.join("plugins")).ok_or("No home folder")?;
    forget_in(&dir, &id, &origin)
}

/// Every plugin's origins and secret names (Settings).
#[tauri::command]
pub fn plugin_http_list() -> BTreeMap<String, PluginNet> {
    crate::paths::home().map(|h| load(&h.join("plugins"))).unwrap_or_default()
}

/// Save a secret the user typed into Paw's field, bound to `url`'s origin
/// (approved with it).
#[tauri::command]
pub fn plugin_secret_set(id: String, name: String, url: String, value: String) -> Result<(), String> {
    let dir = dir_for(&id)?;
    if !valid_secret_name(&name) {
        return Err("A secret's name is letters, digits, - and _ (up to 40)".into());
    }
    if value.trim().is_empty() || value.len() > 16 * 1024 {
        return Err("That secret is empty or too long".into());
    }
    let origin = allow_in(&dir, &id, &url)?;
    crate::paw_agent::keychain::set_item(&account(&id, &name), value.trim())?;
    modify(&dir, &id, |n| {
        n.secrets.insert(name, origin);
    })
}

#[tauri::command]
pub fn plugin_secret_has(id: String, name: String) -> Result<Option<String>, String> {
    let dir = dir_for(&id)?;
    Ok(load(&dir).get(&id).and_then(|n| n.secrets.get(&name).cloned()).filter(|_| crate::paw_agent::keychain::has_item(&account(&id, &name))))
}

#[tauri::command]
pub fn plugin_secret_delete(id: String, name: String) -> Result<(), String> {
    let dir = dir_for(&id)?;
    let _ = crate::paw_agent::keychain::delete_item(&account(&id, &name));
    modify(&dir, &id, |n| {
        n.secrets.remove(&name);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins() {
        assert_eq!(origin_of("https://Grafana.Example.com/d/abc?x=1").unwrap(), "https://grafana.example.com");
        assert_eq!(origin_of("http://localhost:3000/api").unwrap(), "http://localhost:3000");
        assert_eq!(origin_of("https://x.com:443/").unwrap(), "https://x.com");
        assert!(origin_of("file:///etc/passwd").is_err());
        assert!(origin_of("https://u:p@x.com/").is_err());
    }

    #[test]
    fn secrets_stay_with_their_origin() {
        let mut net = PluginNet::default();
        net.secrets.insert("token".into(), "https://g.example.com".into());
        let get = |_: &str| Ok("s3cr3t".to_string());
        assert_eq!(fill_secrets("Bearer {{secret:token}}", "https://g.example.com", &net, &get).unwrap(), "Bearer s3cr3t");
        assert!(fill_secrets("Bearer {{secret:token}}", "https://evil.example.com", &net, &get).is_err());
        assert!(fill_secrets("{{secret:other}}", "https://g.example.com", &net, &get).is_err());
        assert!(fill_secrets("{{secret:token", "https://g.example.com", &net, &get).is_err());
        assert_eq!(fill_secrets("plain", "https://g.example.com", &net, &get).unwrap(), "plain");
    }

    #[test]
    fn allow_and_forget() {
        let dir = std::env::temp_dir().join(format!("paw-http-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(allow_in(&dir, "grafana", "http://localhost:3000/x").unwrap(), "http://localhost:3000");
        allow_in(&dir, "grafana", "http://localhost:3000/y").unwrap();
        assert_eq!(load(&dir)["grafana"].origins, vec!["http://localhost:3000"]);
        forget_in(&dir, "grafana", "http://localhost:3000").unwrap();
        assert!(!load(&dir).contains_key("grafana"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn refuses_unapproved_origins() {
        let dir = std::env::temp_dir().join(format!("paw-http-r-{}", std::process::id()));
        let e = request(&dir, "grafana", "GET", "https://example.com/", &BTreeMap::new(), None).await.unwrap_err();
        assert!(e.starts_with(NOT_APPROVED));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
