//! Agent Substrate: a sandbox (an "actor") made, called, put to sleep and
//! deleted. Its API through `kubectl-ate`, the sandbox itself through
//! Substrate's router, which wakes a sleeping one for a request.

use crate::config;
use crate::factories::harness::Harness;
use reqwest::{Certificate, Client, Identity, Method};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};
use tokio::io::AsyncWriteExt;

const API: &str = "api.ate-system.svc:443";
const ROUTER: &str = "https://atenet-router.ate-system.svc";
/// The operator's token for the API, its certificate for the router, and who to trust.
const IDENTITY: &str = "/var/run/ate";
/// Where a sandbox finds the certificates to trust: the gateway's and the public ones.
const TRUST_DIR: &str = "/run/ate/trust";
/// Where a sandbox finds Paw's program, whatever its image is.
const PAW_DIR: &str = "/opt/paw";

/// Run `kubectl-ate` with `args`; `input` goes to its stdin.
async fn ate(args: &[&str], input: Option<&Value>) -> Result<String, String> {
    let mut c = tokio::process::Command::new("kubectl-ate")
        .args(["--endpoint", API, "--token-file", &format!("{IDENTITY}/token")])
        .args(args)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("kubectl-ate: {e}"))?;
    if let (Some(v), Some(mut stdin)) = (input, c.stdin.take()) {
        stdin.write_all(v.to_string().as_bytes()).await.map_err(|e| e.to_string())?;
    }
    let out = tokio::time::timeout(Duration::from_secs(120), c.wait_with_output())
        .await
        .map_err(|_| format!("Substrate didn't answer within 2 minutes ({} {}).", args[0], args.get(1).unwrap_or(&"")))?
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("Substrate, {} {}: {}", args[0], args.get(1).unwrap_or(&""), String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// What a sandbox is made with.
#[derive(Debug, Clone, Default)]
pub struct Make {
    /// The image, when the resource names one; else the harness's.
    pub image: Option<String>,
    pub harness: Harness,
    pub cpu: u32,
    pub memory: u32,
    /// Whose model it uses; None: it has no agent.
    pub provider: Option<String>,
    /// Hosts it may reach besides.
    pub hosts: Vec<String>,
    /// Sign-ins the gateway puts into its requests.
    pub secrets: Vec<String>,
}

pub fn short_hash(text: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, text.as_bytes());
    digest.as_ref()[..6].iter().map(|b| format!("{b:02x}")).collect()
}

/// The template a sandbox starts from. Templates can't change, so each image
/// and size has its own, named after what's in it.
fn template_of(image: &str, cpu: u32, memory: u32) -> (String, Value) {
    let c = config::get();
    let keys: Vec<&str> = c.models.iter().filter(|(_, m)| !m.secret.is_empty()).map(|(p, _)| p.as_str()).collect();
    let trust = format!("{TRUST_DIR}/bundle.pem");
    let mut env = vec![
        json!({ "name": "PAW_GATEWAY_KEYS", "value": keys.join(",") }),
        json!({ "name": "PAW_CONFIG_DIR", "value": "/var/lib/paw" }),
        json!({ "name": "PORT", "value": "80" }),
        json!({ "name": "SSL_CERT_FILE", "value": trust }),
        json!({ "name": "GIT_SSL_CAINFO", "value": trust }),
        json!({ "name": "REQUESTS_CA_BUNDLE", "value": trust }),
        json!({ "name": "NODE_EXTRA_CA_CERTS", "value": trust }),
        json!({ "name": "CURL_CA_BUNDLE", "value": trust }),
        json!({ "name": "CARGO_HTTP_CAINFO", "value": trust }),
        json!({ "name": "PIP_CERT", "value": trust }),
    ];
    if keys.contains(&"anthropic") {
        env.push(json!({ "name": "ANTHROPIC_API_KEY", "value": "set-by-the-gateway" }));
    }
    let mut t = json!({
        "metadata": { "atespace": c.atespace },
        "workerSelector": { "matchLabels": c.workers },
        "containers": [{
            "name": "node",
            "image": image,
            "command": [format!("{PAW_DIR}/paw-node")],
            // The sandbox is its machine: root there is nobody outside it.
            "securityContext": { "runAsUser": 0, "runAsGroup": 0 },
            "env": env,
            "wakeupProbe": { "httpGet": { "path": "/healthz", "port": 80 } },
            "volumeMounts": [{ "name": "trust", "mountPath": TRUST_DIR }, { "name": "paw", "mountPath": PAW_DIR }],
        }],
        "volumes": [{
            "name": "trust",
            "systemInfo": { "dataSources": [{ "trustBundle": { "names": ["egress-mitm.ate.dev", "system-roots.ate.dev"], "path": "bundle.pem" } }] },
        }, {
            "name": "paw",
            "image": { "reference": c.paw_image },
        }],
        "resources": { "limits": { "cpuMillicores": cpu, "memoryBytes": memory as u64 * 1024 * 1024 } },
        // Its memory too: an agent sleeps in the middle of its turn and goes on from there.
        "snapshotConfig": { "preferredFidelity": "SNAPSHOT_FIDELITY_MEMORY" },
    });
    let name = format!("node-{}", short_hash(&t.to_string()));
    t["metadata"]["name"] = json!(name);
    (name, t)
}

async fn template(image: &str, cpu: u32, memory: u32) -> Result<String, String> {
    static MADE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let (name, t) = template_of(image, cpu, memory);
    let made = MADE.get_or_init(Default::default);
    if made.lock().unwrap().contains(&name) {
        return Ok(name);
    }
    match ate(&["create", "actor-template", "-f", "-"], Some(&t)).await {
        Err(e) if !e.contains("AlreadyExists") && !e.contains("already exists") => return Err(e),
        _ => {}
    }
    made.lock().unwrap().insert(name.clone());
    Ok(name)
}

/// What a sandbox may reach: its model, with the key put in by the gateway,
/// the hosts of its sign-ins, with those put in too, and the factory's own list.
fn egress(provider: Option<&str>, hosts: &[String], secrets: &[String]) -> Result<Value, String> {
    // For one host one rule decides, and an exact name goes before a wildcard:
    // a sign-in's host is only in the rule that signs in.
    let (mut rules, mut taken) = (vec![], vec![]);
    if let Some(p) = provider {
        let (rule, host) = model_rule(p)?;
        rules.push(rule);
        taken.push(host);
    }
    for name in secrets {
        let s = config::get().secrets.get(name).ok_or_else(|| format!("The secret “{name}” isn't set up on this cluster (ConfigMap paw-config, secrets)."))?;
        for r in &s.requests {
            if let Some(h) = r.hosts.iter().find(|h| taken.contains(h)) {
                return Err(format!("The secret “{name}” is for {h}, which already has another sign-in. A node can use only one of them."));
            }
            taken.extend(r.hosts.clone());
            let put = json!({ "header": r.header, "prefix": r.prefix, "credentialUri": format!("ate-secret://k8s.io/default/{}", r.secret) });
            rules.push(json!({ "https": { "hostnames": r.hosts, "effects": { "replaceHeaders": [put] } } }));
        }
    }
    let mut more: Vec<&String> = hosts.iter().filter(|h| !taken.contains(h)).collect();
    more.sort();
    more.dedup();
    if !more.is_empty() {
        rules.push(json!({ "https": { "hostnames": more } }));
    }
    Ok(json!({ "rules": rules }))
}

/// The rule for a node's model, and its host.
fn model_rule(provider: &str) -> Result<(Value, String), String> {
    let m = config::get().models.get(provider).ok_or_else(|| format!("The model provider “{provider}” isn't set up on this cluster (ConfigMap paw-config, models)."))?;
    let own = match provider {
        "anthropic" => "https://api.anthropic.com",
        "openrouter" => "https://openrouter.ai",
        _ => "",
    };
    let url = if m.url.is_empty() { own } else { m.url.as_str() };
    let u = reqwest::Url::parse(url).map_err(|_| format!("The model provider “{provider}” has no address (ConfigMap paw-config, models)."))?;
    let host = u.host_str().unwrap_or_default().to_string();
    let port = u.port_or_known_default().unwrap_or(443);
    let mut rule = json!({ "hostnames": [host], "ports": { "numbers": [port] } });
    if !m.secret.is_empty() {
        let (header, prefix) = if provider == "anthropic" { ("x-api-key", "") } else { ("Authorization", "Bearer ") };
        let mut put = json!({ "header": header, "credentialUri": format!("ate-secret://k8s.io/default/{}", m.secret) });
        if !prefix.is_empty() {
            put["prefix"] = json!(prefix);
        }
        rule["effects"] = json!({ "replaceHeaders": [put] });
    }
    Ok((if u.scheme() == "http" { json!({ "http": rule }) } else { json!({ "https": rule }) }, host))
}

/// Make a sandbox (it starts with the first request). `note` hears what takes long.
pub async fn create(actor: &str, m: &Make, note: impl Fn(&str)) -> Result<(), String> {
    let policy = egress(m.provider.as_deref(), &m.hosts, &m.secrets)?;
    let image = match &m.image {
        Some(i) => i.clone(),
        None => crate::images::image_of(&m.harness, note).await?,
    };
    let template = template(&image, m.cpu, m.memory).await?;
    new_actor(actor, &template, &policy).await
}

async fn new_actor(actor: &str, template: &str, policy: &Value) -> Result<(), String> {
    let space = config::get().atespace.as_str();
    let args = ["create", "actor", actor, "-a", space, "--template", template];
    // A new template takes a moment to be ready.
    let mut tries = 0;
    loop {
        match ate(&args, None).await {
            Ok(_) => break,
            Err(e) if tries < 60 && (e.contains("FailedPrecondition") || e.contains("not ready")) => {
                tries += 1;
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            Err(e) => return Err(e),
        }
    }
    if let Err(e) = ate(&["create", "egress-policy", actor, "-a", space, "-f", "-"], Some(policy)).await {
        let _ = delete(actor).await;
        return Err(e);
    }
    Ok(())
}

/// Something longer in a sandbox (`path` starts it), to its end.
pub async fn job(actor: &str, path: &str, body: Vec<u8>, limit: Duration, stopped: impl Fn() -> bool) -> Result<(), String> {
    let since = std::time::Instant::now();
    let mut start = Some(body);
    let mut tries = 0;
    loop {
        if stopped() {
            return Err("Stopped.".into());
        }
        if since.elapsed() > limit {
            return Err(format!("it took longer than {} minutes.", limit.as_secs() / 60));
        }
        let r = match &start {
            Some(b) => call(actor, Method::POST, path, &[], Some(b.clone()), Duration::from_secs(60)).await,
            None => call(actor, Method::GET, "/job", &[("wait", "10")], None, Duration::from_secs(60)).await,
        };
        match r {
            Ok(_) if start.is_some() => start = None,
            Ok(r) => {
                let v = r.json()?;
                if v["done"] == true {
                    return v["error"].as_str().map_or(Ok(()), |e| Err(e.to_string()));
                }
            }
            Err(Failure::Away(_)) if tries < 8 => {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(500 * tries)).await;
            }
            Err(e) => return Err(e.text()),
        }
    }
}

pub async fn suspend(actor: &str) -> Result<(), String> {
    ate(&["suspend", "actor", actor, "-a", &config::get().atespace], None).await.map(|_| ())
}

pub async fn delete(actor: &str) -> Result<(), String> {
    match ate(&["delete", "actor", actor, "-a", &config::get().atespace], None).await {
        Err(e) if !e.contains("NotFound") && !e.contains("not found") => Err(e),
        _ => Ok(()),
    }
}

/// Every sandbox there is: name → state (`RUNNING`, `SUSPENDED`…).
pub async fn list() -> Result<Vec<(String, String)>, String> {
    let text = ate(&["get", "actors", "-a", &config::get().atespace, "-o", "json"], None).await?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("Substrate's list of actors: {e}"))?;
    let items = v.as_array().or_else(|| v["items"].as_array()).or_else(|| v["actors"].as_array()).cloned().unwrap_or_default();
    Ok(items
        .iter()
        .filter_map(|a| {
            let name = a["metadata"]["name"].as_str()?.to_string();
            let state = a["status"]["state"].as_str().or(a["state"].as_str()).unwrap_or("").trim_start_matches("ACTOR_STATE_").to_string();
            Some((name, state))
        })
        .collect())
}

/// The client for the router. The kubelet renews the certificate, so it's
/// read again when the file changes.
fn client() -> Result<Client, String> {
    static CLIENT: Mutex<Option<(SystemTime, Client)>> = Mutex::new(None);
    let file = |n: &str| PathBuf::from(IDENTITY).join(n);
    let read = |n: &str| std::fs::read(file(n)).map_err(|e| format!("{}: {e}", file(n).display()));
    let when = std::fs::metadata(file("client.pem")).and_then(|m| m.modified()).map_err(|e| format!("The operator's certificate: {e}"))?;
    let mut kept = CLIENT.lock().unwrap();
    if let Some((_, c)) = kept.as_ref().filter(|(t, _)| *t == when) {
        return Ok(c.clone());
    }
    let c = Client::builder()
        .tls_certs_only(Certificate::from_pem_bundle(&read("ca.crt")?).map_err(|e| e.to_string())?)
        .identity(Identity::from_pem(&read("client.pem")?).map_err(|e| e.to_string())?)
        // A sandbox that slept has none of its old connections.
        .pool_max_idle_per_host(0)
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    *kept = Some((when, c.clone()));
    Ok(c)
}

pub struct Reply {
    pub commit: Option<String>,
    pub branch: Option<String>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> Result<Value, String> {
        serde_json::from_slice(&self.body).map_err(|e| format!("The sandbox's answer: {e}"))
    }
}

/// Why a call to a sandbox failed: what the node itself said (`Said`), or it
/// couldn't be reached (`Away`: worth another try), or it's lost with its
/// machine or its memory (`Crashed`).
#[derive(Debug)]
pub enum Failure {
    Said(String),
    Away(String),
    Crashed,
}

impl Failure {
    pub fn text(self) -> String {
        match self {
            Failure::Said(s) | Failure::Away(s) => s,
            Failure::Crashed => "Its sandbox crashed.".into(),
        }
    }
}

/// One request to a sandbox; a sleeping one wakes for it.
pub async fn call(actor: &str, method: Method, path: &str, query: &[(&str, &str)], body: Option<Vec<u8>>, limit: Duration) -> Result<Reply, Failure> {
    let away = |e: String| Failure::Away(format!("The sandbox {actor} can't be reached: {e}"));
    let mut url = reqwest::Url::parse(&format!("{ROUTER}{path}")).map_err(|e| away(e.to_string()))?;
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    let mut r = client().map_err(away)?.request(method, url).header("ate-target-actor", format!("{}/{actor}", config::get().atespace)).timeout(limit);
    if let Some(b) = body {
        let kind = if b.first() == Some(&b'{') { "application/json" } else { "application/octet-stream" };
        r = r.header("content-type", kind).body(b);
    }
    let res = r.send().await.map_err(|e| away(chain(&e)))?;
    let status = res.status();
    let said = |h: &str| res.headers().get(h).and_then(|v| v.to_str().ok()).map(str::to_string);
    let (commit, branch) = (said("x-paw-commit"), said("x-paw-branch"));
    let bytes = res.bytes().await.map_err(|e| away(chain(&e)))?.to_vec();
    if status.is_success() {
        return Ok(Reply { commit, branch, body: bytes });
    }
    // The node's own errors are JSON with `error`; anything else is the router's.
    match serde_json::from_slice::<Value>(&bytes).ok().and_then(|v| v["error"].as_str().map(str::to_string)) {
        Some(e) => Err(Failure::Said(e)),
        None => {
            let said = String::from_utf8_lossy(&bytes).trim().to_string();
            Err(if said.contains("ACTOR_STATE_CRASHED") { Failure::Crashed } else { away(format!("{status} {said}")) })
        }
    }
}

/// An error with what caused it.
fn chain(e: &dyn std::error::Error) -> String {
    let mut out = e.to_string();
    let mut next = e.source();
    while let Some(s) = next {
        out = format!("{out}: {s}");
        next = s.source();
    }
    out
}
