//! `Factory` and `Harness` resources: read from the cluster every few seconds,
//! the factories written as the files Paw's runner reads, and the status of
//! both written back.

use crate::config::{self, ClusterSpec};
use crate::factories::{self, runner::Runner};
use crate::factories::harness::Harness;
use reqwest::{Certificate, Client, Method};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const SA: &str = "/var/run/secrets/kubernetes.io/serviceaccount";
const HOST: &str = "https://kubernetes.default.svc";

fn namespace() -> String {
    std::env::var("PAW_NAMESPACE").unwrap_or_else(|_| "paw".into())
}

fn client() -> Result<&'static Client, String> {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    if let Some(c) = CLIENT.get() {
        return Ok(c);
    }
    let ca = std::fs::read(format!("{SA}/ca.crt")).map_err(|e| format!("{SA}/ca.crt: {e}"))?;
    let c = Client::builder()
        .tls_certs_only(Certificate::from_pem_bundle(&ca).map_err(|e| e.to_string())?)
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    Ok(CLIENT.get_or_init(|| c))
}

async fn send(method: Method, path: &str, body: Option<&Value>) -> Result<String, String> {
    let token = std::fs::read_to_string(format!("{SA}/token")).map_err(|e| e.to_string())?;
    let kind = if method == Method::PATCH { "application/merge-patch+json" } else { "application/json" };
    let mut r = client()?.request(method, format!("{HOST}{path}")).bearer_auth(token.trim());
    if let Some(b) = body {
        r = r.header("content-type", kind).body(b.to_string());
    }
    let res = r.send().await.map_err(|e| e.to_string())?;
    let (status, text) = (res.status(), res.text().await.map_err(|e| e.to_string())?);
    if status.is_success() { Ok(text) } else { Err(format!("Kubernetes: {status} {text}")) }
}

/// A call to the Kubernetes API, as the operator's service account.
pub async fn api(method: Method, path: &str, body: Option<&Value>) -> Result<Value, String> {
    serde_json::from_str(&send(method, path, body).await?).map_err(|e| e.to_string())
}

/// The same for what isn't JSON (a pod's log).
pub async fn text(path: &str) -> Result<String, String> {
    send(Method::GET, path, None).await
}

fn resources(kind: &str) -> String {
    format!("/apis/paw.dev/v1alpha1/namespaces/{}/{kind}", namespace())
}

/// A `Harness` resource, as last read.
#[derive(Clone)]
struct Named {
    /// What it says, and when it was last asked to be built again.
    said: String,
    harness: Result<Harness, String>,
    spec: Value,
    /// `building`, `ready` or `failed`, its image and what's wrong with it.
    status: Value,
}

static HARNESSES: Mutex<BTreeMap<String, Named>> = Mutex::new(BTreeMap::new());

/// A harness of the cluster, by its name.
pub fn harness(name: &str) -> Option<Harness> {
    HARNESSES.lock().unwrap().get(name).and_then(|n| n.harness.clone().ok())
}

/// All of them, for Paw's window.
pub fn harnesses() -> Value {
    let all = HARNESSES.lock().unwrap();
    json!(all.iter().map(|(id, n)| json!({ "id": id, "spec": n.spec, "status": n.status })).collect::<Vec<_>>())
}

/// Why the operator can't use a factory as its resource is now, by name.
static PROBLEMS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

pub fn problems() -> BTreeMap<String, String> {
    PROBLEMS.lock().unwrap().clone()
}

/// Get its image ready before a run needs it, and note how that went.
fn prepare(name: String, said: String, h: Harness) {
    tauri::async_runtime::spawn(async move {
        let end = crate::images::image_of(&h, |_| ()).await;
        println!("harness {name}: {}", end.as_deref().map_or_else(|e| e.to_string(), |i| format!("ready, {i}")));
        let mut all = HARNESSES.lock().unwrap();
        if let Some(n) = all.get_mut(&name).filter(|n| n.said == said) {
            n.status = match end {
                Ok(image) => json!({ "state": "ready", "image": image, "message": null }),
                Err(e) => json!({ "state": "failed", "image": null, "message": e }),
            };
        }
    });
}

#[derive(Default)]
pub struct Kube {
    /// The status last written, by factory (or `harness/<name>`).
    told: HashMap<String, Value>,
    /// The spec last taken over, by factory: its text and what's wrong with it.
    seen: HashMap<String, (String, Option<String>)>,
}

impl Kube {
    /// Read the harnesses, and see to those that are new or different.
    async fn sync_harnesses(&mut self) -> Result<(), String> {
        let list = api(Method::GET, &resources("harnesses"), None).await?;
        let items = list["items"].as_array().cloned().ok_or("Kubernetes gave no list of harnesses.")?;
        let mut names = vec![];
        for it in &items {
            let Some(name) = it["metadata"]["name"].as_str() else { continue };
            names.push(name.to_string());
            let again = it.pointer("/metadata/annotations/paw.dev~1build-again").cloned().unwrap_or(Value::Null);
            let said = json!([it["spec"], again]).to_string();
            let was = HARNESSES.lock().unwrap().get(name).cloned();
            if was.as_ref().is_some_and(|w| w.said == said) {
                continue;
            }
            let got = serde_json::from_value::<factories::harness::Named>(it["spec"].clone()).map_err(|e| format!("spec: {e}")).and_then(|n| n.check().map(|_| n.harness()));
            // Asked for again: not the image it had. After a start of ours we
            // don't know what was asked before; its status does.
            let asked = !again.is_null() && it["status"]["builtAgain"] != again;
            let status = match &got {
                Ok(_) => json!({ "state": "building", "image": null, "message": null }),
                Err(e) => json!({ "state": "failed", "image": null, "message": e }),
            };
            HARNESSES.lock().unwrap().insert(name.to_string(), Named { said: said.clone(), harness: got.clone(), spec: it["spec"].clone(), status });
            if let Ok(h) = got {
                if asked {
                    crate::images::forget(&h);
                }
                prepare(name.to_string(), said, h);
            }
            self.told.remove(&format!("harness/{name}"));
        }
        HARNESSES.lock().unwrap().retain(|n, _| names.contains(n));
        for it in &items {
            let Some(name) = it["metadata"]["name"].as_str() else { continue };
            let Some(mut status) = HARNESSES.lock().unwrap().get(name).map(|n| n.status.clone()) else { continue };
            status["builtAgain"] = it.pointer("/metadata/annotations/paw.dev~1build-again").cloned().unwrap_or(Value::Null);
            let key = format!("harness/{name}");
            if self.told.get(&key) != Some(&status) {
                api(Method::PATCH, &format!("{}/{name}/status", resources("harnesses")), Some(&json!({ "status": status }))).await?;
                self.told.insert(key, status);
            }
        }
        Ok(())
    }

    /// Take over what changed, and write each factory's status.
    pub async fn sync(&mut self, runner: &Arc<Runner>) -> Result<(), String> {
        self.sync_harnesses().await?;
        let list = api(Method::GET, &resources("factories"), None).await?;
        let items = list["items"].as_array().cloned().ok_or("Kubernetes gave no list of factories.")?;
        let dir = factories::runner::factories_dir().ok_or("no factories folder")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut names = vec![];
        for it in &items {
            let Some(name) = it["metadata"]["name"].as_str().filter(|n| factories::valid_id(n)) else { continue };
            names.push(name.to_string());
            let text = it["spec"].to_string();
            // One with a problem is looked at again: its harness may have come meanwhile.
            let was = self.seen.get(name).filter(|(t, _)| *t == text).map(|(_, p)| p.clone());
            if was.as_ref().is_none_or(Option::is_some) {
                let problem = take_over(&dir, name, &it["spec"]).err();
                if was.as_ref() != Some(&problem) {
                    println!("factory {name}: {}", problem.as_deref().unwrap_or("taken over"));
                }
                {
                    let mut all = PROBLEMS.lock().unwrap();
                    match &problem {
                        Some(p) => all.insert(name.to_string(), p.clone()),
                        None => all.remove(name),
                    };
                }
                self.seen.insert(name.to_string(), (text, problem));
            }
        }
        // Gone from the cluster: its runs stop, its file goes.
        for id in std::fs::read_dir(&dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.strip_suffix(".yaml").map(str::to_string)) {
            if !names.contains(&id) {
                println!("factory {id}: deleted");
                runner.forget(&id);
                let _ = std::fs::remove_file(dir.join(format!("{id}.yaml")));
                let _ = std::fs::remove_dir_all(dir.join(&id));
                self.seen.remove(&id);
                PROBLEMS.lock().unwrap().remove(&id);
                self.told.remove(&id);
            }
        }
        let runs = runner.list()["runs"].as_array().cloned().unwrap_or_default();
        for name in names {
            let problem = self.seen.get(&name).and_then(|s| s.1.clone());
            // The newest first.
            let mine: Vec<&Value> = runs.iter().filter(|r| r["factory"] == name.as_str()).collect();
            let going: Vec<&&Value> = mine.iter().filter(|r| r["state"] == "running").collect();
            let asks = going.iter().flat_map(|r| r["nodes"].as_array().into_iter().flatten()).filter(|n| n["state"] == "needs" || n["gate"] == true).count();
            let last = mine.first();
            let status = json!({
                "ready": problem.is_none(),
                "message": problem,
                "running": going.len(),
                "waitingForYou": asks,
                "lastRun": last.map(|r| json!({ "id": r["id"], "state": r["state"], "note": r["note"] })),
            });
            if self.told.get(&name) != Some(&status) {
                api(Method::PATCH, &format!("{}/{name}/status", resources("factories")), Some(&json!({ "status": status }))).await?;
                self.told.insert(name, status);
            }
        }
        Ok(())
    }
}

/// Check a Factory's spec and write it where the runner finds it. One with a
/// problem isn't written: an earlier version that worked stays in use.
fn take_over(dir: &std::path::Path, name: &str, spec: &Value) -> Result<(), String> {
    // Where the project is in every sandbox; here it stays empty.
    let folder = format!("/work/{name}");
    std::fs::create_dir_all(&folder).map_err(|e| format!("{folder}: {e}"))?;
    let mut rest = spec.clone();
    let factory = rest.as_object_mut().and_then(|m| m.remove("factory")).ok_or("spec.factory is missing: the factory's YAML goes there.")?;
    let cluster: ClusterSpec = serde_json::from_value(rest).map_err(|e| format!("spec: {e}"))?;
    let mut def = match factory {
        // The factory's file as it is.
        Value::String(text) => factories::parse(&text)?,
        v => {
            let d: factories::Factory = serde_json::from_value(v).map_err(|e| format!("spec.factory: {e}"))?;
            factories::check(&d)?;
            d
        }
    };
    if let Some(n) = cluster.nodes.keys().find(|n| !def.nodes.iter().any(|d| d.id == **n)) {
        return Err(format!("spec.nodes names “{n}”, which the factory doesn't have."));
    }
    factories::check_for_cluster(&def)?;
    for n in def.nodes.iter().filter(|n| n.works()) {
        def.harness_for(n).filled(harness).map_err(|e| format!("“{}”: {e} Put it in the cluster too.", n.id))?;
        if let Some(s) = def.harness_for(n).secrets.iter().flatten().find(|s| !config::get().secrets.contains_key(*s)) {
            return Err(format!("“{}” uses the secret “{s}”, which isn't set up on this cluster (ConfigMap paw-config, secrets).", n.id));
        }
    }
    if def.project.is_none() {
        def.project = cluster.project.clone();
    }
    // Everything here runs on Substrate, whatever the file says.
    def.runs_on = factories::RunsOn::Substrate;
    let project = def.project.clone();
    def.folder = folder;
    config::save_spec(name, &ClusterSpec { project, ..cluster })?;
    let text = serde_yaml::to_string(&def).map_err(|e| e.to_string())?;
    factories::parse(&text)?;
    std::fs::write(dir.join(format!("{name}.yaml")), text).map_err(|e| e.to_string())
}
