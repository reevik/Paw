//! `Factory` resources: read from the cluster every few seconds, written as
//! the factory files Paw's runner reads, and their status written back.

use crate::config::{self, ClusterSpec};
use crate::factories::{self, runner::Runner, WaitKind};
use reqwest::{Certificate, Client, Method};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

const SA: &str = "/var/run/secrets/kubernetes.io/serviceaccount";
const HOST: &str = "https://kubernetes.default.svc";

fn namespace() -> String {
    std::env::var("PAW_NAMESPACE").unwrap_or_else(|_| "paw".into())
}

pub struct Kube {
    client: Client,
    /// The status last written, by factory.
    told: HashMap<String, Value>,
    /// The spec last taken over, by factory: its text and what's wrong with it.
    seen: HashMap<String, (String, Option<String>)>,
}

impl Kube {
    pub fn new() -> Result<Kube, String> {
        let ca = std::fs::read(format!("{SA}/ca.crt")).map_err(|e| format!("{SA}/ca.crt: {e}"))?;
        let client = Client::builder()
            .tls_certs_only(Certificate::from_pem_bundle(&ca).map_err(|e| e.to_string())?)
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Kube { client, told: HashMap::new(), seen: HashMap::new() })
    }

    async fn ask(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let token = std::fs::read_to_string(format!("{SA}/token")).map_err(|e| e.to_string())?;
        let mut r = self.client.request(method, format!("{HOST}/apis/paw.dev/v1alpha1/namespaces/{}/factories{path}", namespace())).bearer_auth(token.trim());
        if let Some(b) = body {
            r = r.header("content-type", "application/merge-patch+json").body(b.to_string());
        }
        let res = r.send().await.map_err(|e| e.to_string())?;
        let (status, text) = (res.status(), res.text().await.map_err(|e| e.to_string())?);
        if !status.is_success() {
            return Err(format!("Kubernetes: {status} {text}"));
        }
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }

    /// Take over what changed, and write each factory's status.
    pub async fn sync(&mut self, runner: &Arc<Runner>) -> Result<(), String> {
        let list = self.ask(Method::GET, "", None).await?;
        let items = list["items"].as_array().cloned().ok_or("Kubernetes gave no list of factories.")?;
        let dir = factories::runner::factories_dir().ok_or("no factories folder")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut names = vec![];
        for it in &items {
            let Some(name) = it["metadata"]["name"].as_str().filter(|n| factories::valid_id(n)) else { continue };
            names.push(name.to_string());
            let text = it["spec"].to_string();
            if self.seen.get(name).is_none_or(|(t, _)| *t != text) {
                let problem = take_over(&dir, name, &it["spec"]).err();
                println!("factory {name}: {}", problem.as_deref().unwrap_or("taken over"));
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
                self.ask(Method::PATCH, &format!("/{name}/status"), Some(&json!({ "status": status }))).await?;
                self.told.insert(name, status);
            }
        }
        Ok(())
    }
}

/// Check a Factory's spec and write it where the runner finds it. One with a
/// problem isn't written: an earlier version that worked stays in use.
fn take_over(dir: &std::path::Path, name: &str, spec: &Value) -> Result<(), String> {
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
    for n in &def.nodes {
        match n.wait.as_ref().map(|w| w.kind()) {
            Some(Ok(WaitKind::Command(_))) => return Err(format!("“{}” waits for a command. On a cluster a node can wait for your approval, a time or a webhook.", n.id)),
            Some(Ok(WaitKind::File(_))) => return Err(format!("“{}” waits for a file. On a cluster a node can wait for your approval, a time or a webhook.", n.id)),
            _ => {}
        }
    }
    if let Some(t) = &def.trigger {
        if t.watch.is_some() || t.file.is_some() {
            return Err("Its trigger watches a command or a file. On a cluster a factory starts on a schedule, a webhook or a topic.".into());
        }
    }
    // Where the project is in every sandbox; here it stays empty.
    def.folder = format!("/work/{name}");
    std::fs::create_dir_all(&def.folder).map_err(|e| format!("{}: {e}", def.folder))?;
    config::save_spec(name, &cluster)?;
    let text = serde_yaml::to_string(&def).map_err(|e| e.to_string())?;
    factories::parse(&text)?;
    std::fs::write(dir.join(format!("{name}.yaml")), text).map_err(|e| e.to_string())
}
