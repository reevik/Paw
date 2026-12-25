//! What the operator is set up with (`/etc/paw/config.json`, from the
//! ConfigMap `paw-config`), and what a Factory resource says besides the factory.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The Substrate atespace the sandboxes live in.
    pub atespace: String,
    /// The image a node's sandbox starts from (with its digest).
    pub node_image: String,
    /// The labels of the worker pool that runs them.
    pub workers: BTreeMap<String, String>,
    /// Models by provider: `ollama: { url }`, `anthropic: { secret: "<namespace>/<name>/<key>" }`.
    #[serde(default)]
    pub models: BTreeMap<String, Model>,
    /// The model for nodes that name none ("provider/model").
    #[serde(default)]
    pub default_model: String,
    #[serde(default = "ten")]
    pub max_agents: u32,
    #[serde(default)]
    pub sandbox: Size,
    /// Sign-ins a factory's harness may name (`secrets: [github]`).
    #[serde(default)]
    pub secrets: BTreeMap<String, SignIn>,
    /// Where the harness's packages come from.
    #[serde(default = "alpine")]
    pub package_hosts: Vec<String>,
}

fn alpine() -> Vec<String> {
    vec!["dl-cdn.alpinelinux.org".into()]
}

fn ten() -> u32 {
    10
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct Model {
    /// Its address, when it isn't the provider's own.
    #[serde(default)]
    pub url: String,
    /// The Kubernetes Secret with its key, as `<namespace>/<name>/<key>`. The
    /// egress gateway reads it; neither the sandbox nor this program does.
    #[serde(default)]
    pub secret: String,
}

/// A sign-in for the nodes that ask for it: the gateway puts it into their
/// requests. What the sandbox has instead is in `env`.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct SignIn {
    pub requests: Vec<SignedRequest>,
    /// Variables for the sandbox, so programs send the header at all
    /// (`GH_TOKEN`: a placeholder).
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct SignedRequest {
    pub hosts: Vec<String>,
    #[serde(default = "authorization")]
    pub header: String,
    /// What comes before the secret in the header (`Bearer `).
    #[serde(default)]
    pub prefix: String,
    /// The Kubernetes Secret, as `<namespace>/<name>/<key>`.
    pub secret: String,
    /// Git talks to these hosts too: it sends the header with every request.
    #[serde(default)]
    pub git: bool,
}

fn authorization() -> String {
    "Authorization".into()
}

/// The variables a node's sandbox gets for its sign-ins.
pub fn sign_in_env(c: &Config, names: &[String]) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    let mut git = 0;
    for s in names.iter().filter_map(|n| c.secrets.get(n)) {
        env.extend(s.env.clone());
        for r in s.requests.iter().filter(|r| r.git) {
            for h in &r.hosts {
                env.insert(format!("GIT_CONFIG_KEY_{git}"), format!("http.https://{h}/.extraHeader"));
                env.insert(format!("GIT_CONFIG_VALUE_{git}"), format!("{}: set-by-the-gateway", r.header));
                git += 1;
            }
        }
    }
    if git > 0 {
        env.insert("GIT_CONFIG_COUNT".into(), git.to_string());
    }
    env
}

/// How big a sandbox is.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Size {
    /// CPUs, in thousandths (1000: one).
    #[serde(default)]
    pub cpu: Option<u32>,
    /// Memory, in MiB.
    #[serde(default)]
    pub memory: Option<u32>,
}

/// A Factory resource's `spec`, without `factory` itself.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClusterSpec {
    /// The project the nodes work on; unset: each run starts with an empty one.
    #[serde(default)]
    pub project: Option<Project>,
    /// Hosts the nodes may reach over HTTPS, besides their model's.
    #[serde(default)]
    pub egress: Vec<String>,
    /// Every node's sandbox, and single nodes' (by id) over it.
    #[serde(default)]
    pub sandbox: SandboxSpec,
    #[serde(default)]
    pub nodes: BTreeMap<String, SandboxSpec>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Project {
    /// A Git address the operator can read.
    pub git: String,
    /// Default: the repository's own.
    #[serde(default)]
    pub branch: String,
    /// Push a finished run's result as `paw/<run>`.
    #[serde(default)]
    pub push: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SandboxSpec {
    /// Another image, built from the node image (with more tools in it).
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub cpu: Option<u32>,
    #[serde(default)]
    pub memory: Option<u32>,
}

impl ClusterSpec {
    /// A node's image, CPU and memory: its own, else the factory's, else the operator's.
    pub fn sandbox_of(&self, node: &str, c: &Config) -> (String, u32, u32) {
        let own = self.nodes.get(node).cloned().unwrap_or_default();
        (
            own.image.or_else(|| self.sandbox.image.clone()).unwrap_or_else(|| c.node_image.clone()),
            own.cpu.or(self.sandbox.cpu).or(c.sandbox.cpu).unwrap_or(1000),
            own.memory.or(self.sandbox.memory).or(c.sandbox.memory).unwrap_or(512),
        )
    }
}

static CONFIG: OnceLock<Config> = OnceLock::new();

pub fn get() -> &'static Config {
    CONFIG.get().expect("the configuration is loaded first")
}

pub fn load() -> Result<(), String> {
    let path = std::env::var("PAW_CLUSTER_CONFIG").unwrap_or_else(|_| "/etc/paw/config.json".into());
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    let c: Config = serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
    let _ = CONFIG.set(c);
    Ok(())
}

fn spec_path(factory: &str) -> Option<PathBuf> {
    crate::factories::runner::factories_dir().map(|d| d.join(factory).join("cluster.json"))
}

pub fn spec(factory: &str) -> ClusterSpec {
    spec_path(factory).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_spec(factory: &str, s: &ClusterSpec) -> Result<(), String> {
    let p = spec_path(factory).ok_or("no factories folder")?;
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&p, serde_json::to_string_pretty(s).unwrap_or_default()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_in_gives_the_sandbox_placeholders_only() {
        let c: Config = serde_json::from_str(
            r#"{ "atespace": "paw", "node_image": "i", "workers": {}, "secrets": { "github": {
                "env": { "GH_TOKEN": "set-by-the-gateway" },
                "requests": [
                    { "hosts": ["api.github.com"], "prefix": "Bearer ", "secret": "paw-keys/github/token" },
                    { "hosts": ["github.com"], "prefix": "Basic ", "secret": "paw-keys/github/basic", "git": true } ] } } }"#,
        )
        .unwrap();
        let env = sign_in_env(&c, &["github".into(), "nothing".into()]);
        assert_eq!(env["GH_TOKEN"], "set-by-the-gateway");
        assert_eq!(env["GIT_CONFIG_COUNT"], "1");
        assert_eq!(env["GIT_CONFIG_KEY_0"], "http.https://github.com/.extraHeader");
        assert_eq!(env["GIT_CONFIG_VALUE_0"], "Authorization: set-by-the-gateway");
        assert!(sign_in_env(&c, &[]).is_empty());
        assert_eq!(c.package_hosts, ["dl-cdn.alpinelinux.org"]);
    }
}
