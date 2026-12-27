//! A harness's image: found in its registry, or built in the cluster.
//!
//! Substrate wants an image with its digest and no tag, so a tag is looked up
//! here. What has to be built is built by a Job (BuildKit, without root) in
//! the namespace `paw-builds` and pushed to the cluster's own registry. An
//! image whose registry wants a sign-in goes that way too: the build has the
//! Secret for it (`paw-builds/paw-registry`), this program never sees it.

use crate::config;
use crate::factories::harness::Harness;
use crate::kube::api;
use reqwest::{header, Method, StatusCode};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const NAMESPACE: &str = "paw-builds";
/// How long a build may take.
const LIMIT: Duration = Duration::from_secs(1800);
/// A tag's digest is asked for again after this.
const TAG_KEPT: Duration = Duration::from_secs(300);

/// An image's name taken apart.
#[derive(Debug, Clone, PartialEq)]
struct Image {
    host: String,
    repo: String,
    tag: String,
    digest: Option<String>,
}

fn read(name: &str) -> Image {
    let (rest, digest) = name.split_once('@').map_or((name, None), |(n, d)| (n, Some(d.to_string())));
    let (path, tag) = rest.rfind(':').filter(|i| !rest[*i..].contains('/')).map_or((rest, "latest"), |i| (&rest[..i], &rest[i + 1..]));
    // The first part is a host when it looks like one, as Docker has it.
    let (host, repo) = match path.split_once('/') {
        Some((h, r)) if h.contains(['.', ':']) || h == "localhost" => (h.to_string(), r.to_string()),
        Some(_) => ("docker.io".into(), path.to_string()),
        None => ("docker.io".into(), format!("library/{path}")),
    };
    Image { host, repo, tag: tag.to_string(), digest }
}

impl Image {
    fn pinned(&self, digest: &str) -> String {
        format!("{}/{}@{digest}", self.host, self.repo)
    }
}

#[derive(Debug)]
enum Failure {
    /// The registry wants a sign-in (or won't say there's no such image).
    SignIn,
    Missing,
    Other(String),
}

/// Where this program reaches a registry. The cluster's own may have one name
/// for pulls (`localhost:5001`) and another inside.
fn reach(host: &str) -> String {
    let b = &config::get().builds;
    if host == b.pull || host == b.push {
        format!("{}://{}", if b.insecure { "http" } else { "https" }, b.push)
    } else if host == "docker.io" {
        "https://registry-1.docker.io".into()
    } else {
        format!("https://{host}")
    }
}

/// The digest an image's tag has now, asked without a sign-in.
async fn lookup(i: &Image) -> Result<String, Failure> {
    let other = |e: reqwest::Error| Failure::Other(format!("The registry {} can't be reached: {e}", i.host));
    let c = reqwest::Client::builder().timeout(Duration::from_secs(20)).build().map_err(other)?;
    let url = format!("{}/v2/{}/manifests/{}", reach(&i.host), i.repo, i.digest.as_deref().unwrap_or(&i.tag));
    let kinds = "application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json";
    let ask = |token: Option<&str>| {
        let r = c.head(&url).header(header::ACCEPT, kinds);
        match token {
            Some(t) => r.bearer_auth(t),
            None => r,
        }
        .send()
    };
    let mut res = ask(None).await.map_err(other)?;
    if res.status() == StatusCode::UNAUTHORIZED {
        // Public images are often behind a token anyone gets.
        let how = res.headers().get(header::WWW_AUTHENTICATE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let Some(token) = token(&c, &how, &i.repo).await else { return Err(Failure::SignIn) };
        res = ask(Some(&token)).await.map_err(other)?;
    }
    match res.status() {
        s if s.is_success() => res.headers().get("docker-content-digest").and_then(|v| v.to_str().ok()).map(str::to_string).ok_or(Failure::Other(format!("The registry {} gave no digest.", i.host))),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(Failure::SignIn),
        StatusCode::NOT_FOUND => Err(Failure::Missing),
        s => Err(Failure::Other(format!("The registry {} answered {s}.", i.host))),
    }
}

/// `Bearer realm="https://…",service="…"`: a token for reading, for nobody in particular.
async fn token(c: &reqwest::Client, how: &str, repo: &str) -> Option<String> {
    let part = |k: &str| how.split_once(&format!("{k}=\"")).and_then(|(_, r)| r.split_once('"')).map(|(v, _)| v.to_string());
    if !how.starts_with("Bearer ") {
        return None;
    }
    let mut url = reqwest::Url::parse(&part("realm")?).ok().filter(|u| u.scheme() == "https")?;
    url.query_pairs_mut().append_pair("scope", &format!("repository:{repo}:pull"));
    if let Some(s) = part("service") {
        url.query_pairs_mut().append_pair("service", &s);
    }
    let v: Value = c.get(url).send().await.ok()?.error_for_status().ok()?.json().await.ok()?;
    v["token"].as_str().or(v["access_token"].as_str()).map(str::to_string)
}

// ---------- what's built ----------

fn kept_path() -> Option<PathBuf> {
    crate::paths::home().map(|h| h.join("harness-images.json"))
}

/// The images built so far: what they're built from → the image, with its digest.
fn kept() -> HashMap<String, String> {
    kept_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn change_kept(f: impl FnOnce(&mut HashMap<String, String>)) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    let mut all = kept();
    f(&mut all);
    if let Some(p) = kept_path() {
        let _ = std::fs::write(p, json!(all).to_string());
    }
}

/// One lock for each image, so nodes that start together build it once.
fn one_at_a_time(key: &str) -> Arc<tokio::sync::Mutex<()>> {
    static LOCKS: Mutex<Option<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = Mutex::new(None);
    LOCKS.lock().unwrap().get_or_insert_default().entry(key.to_string()).or_default().clone()
}

static TAGS: Mutex<Option<HashMap<String, (Instant, String)>>> = Mutex::new(None);

/// The Dockerfile of a harness that has to be built; None: it's pulled.
fn dockerfile(h: &Harness) -> Option<String> {
    h.to_build().map(|b| b.dockerfile(&inside(&config::get().basic_image)))
}

/// The cluster's own registry as a build reaches it.
fn inside(image: &str) -> String {
    let b = &config::get().builds;
    image.strip_prefix(&format!("{}/", b.pull)).map_or(image.to_string(), |r| format!("{}/{r}", b.push))
}

fn key(dockerfile: &str) -> String {
    crate::substrate::short_hash(dockerfile)
}

/// Its image for Substrate, with a digest. `note` hears when that takes long.
pub async fn image_of(h: &Harness, note: impl Fn(&str)) -> Result<String, String> {
    if let Some(d) = dockerfile(h) {
        return built(&d, note).await;
    }
    let Some(name) = &h.image else { return Ok(config::get().basic_image.clone()) };
    let i = read(name);
    if let Some((t, image)) = TAGS.lock().unwrap().get_or_insert_default().get(name) {
        if t.elapsed() < TAG_KEPT {
            return Ok(image.clone());
        }
    }
    match lookup(&i).await {
        Ok(digest) => {
            let image = i.pinned(&digest);
            TAGS.lock().unwrap().get_or_insert_default().insert(name.clone(), (Instant::now(), image.clone()));
            Ok(image)
        }
        Err(Failure::Missing) => Err(format!("There's no image {name} in its registry.")),
        Err(Failure::SignIn) => built(&format!("FROM {}\n", inside(name)), note).await,
        // One it had before is better than none.
        Err(Failure::Other(e)) => TAGS.lock().unwrap().get_or_insert_default().get(name).map(|x| x.1.clone()).ok_or(e),
    }
}

/// With what to do about it, when a registry wants a sign-in.
fn explained(e: String) -> String {
    if !["401", "403 ", "nauthorized", "insufficient_scope", "authorization failed", "denied"].iter().any(|w| e.contains(w)) {
        return e;
    }
    let secret = &config::get().builds.secret;
    format!("{e}\nIts registry wants a sign-in, or another one (or it has no such image). To give the cluster one: kubectl -n {NAMESPACE} create secret docker-registry {secret} --docker-server=… --docker-username=… --docker-password=…")
}

/// Forget what's built or looked up for a harness, so it's done anew.
pub fn forget(h: &Harness) {
    let name = h.image.clone().unwrap_or_default();
    TAGS.lock().unwrap().get_or_insert_default().remove(&name);
    let mut keys = vec![key(&format!("FROM {}\n", inside(&name)))];
    keys.extend(dockerfile(h).map(|d| key(&d)));
    change_kept(|all| all.retain(|k, _| !keys.contains(k)));
}

async fn built(dockerfile: &str, note: impl Fn(&str)) -> Result<String, String> {
    let key = key(dockerfile);
    let lock = one_at_a_time(&key);
    let _one = lock.lock().await;
    if let Some(image) = kept().get(&key) {
        // The registry may have been emptied meanwhile.
        if !matches!(lookup(&read(image)).await, Err(Failure::Missing)) {
            return Ok(image.clone());
        }
    }
    note("Building its harness. Later runs start with it.");
    println!("build-{key}: starts");
    let since = Instant::now();
    let digest = run(&key, dockerfile).await.map_err(explained)?;
    println!("build-{key}: done in {}s", since.elapsed().as_secs());
    let b = &config::get().builds;
    let image = format!("{}/{}@{digest}", b.pull, b.repository);
    change_kept(|all| drop(all.insert(key, image.clone())));
    Ok(image)
}

/// The Job that builds and pushes it. Its last word is the image's digest.
fn job(key: &str, dockerfile: &str) -> Value {
    let b = &config::get().builds;
    let script = r#"
set -u
mkdir -p /tmp/w "$HOME/.config/buildkit"
printf '%s' "$DOCKERFILE" > /tmp/w/Dockerfile
printf '%s' "$REGISTRIES" > "$HOME/.config/buildkit/buildkitd.toml"
if [ -f /sign-in/.dockerconfigjson ]; then mkdir -p /tmp/d && cp /sign-in/.dockerconfigjson /tmp/d/config.json && export DOCKER_CONFIG=/tmp/d; fi
buildctl-daemonless.sh build --progress=plain --frontend dockerfile.v0 --local context=/tmp/w --local dockerfile=/tmp/w \
  --output "type=image,name=$IMAGE,push=true" --metadata-file /tmp/w/made.json || exit 1
sed -n 's/.*"containerimage.digest": *"\([^"]*\)".*/\1/p' /tmp/w/made.json | head -n 1 > /dev/termination-log
"#;
    let registries = if b.insecure { format!("[registry.\"{}\"]\n  http = true\n  insecure = true\n", b.push) } else { String::new() };
    json!({
        "apiVersion": "batch/v1", "kind": "Job",
        "metadata": { "name": format!("build-{key}"), "namespace": NAMESPACE, "labels": { "app": "paw-build" } },
        "spec": {
            "backoffLimit": 0,
            "activeDeadlineSeconds": LIMIT.as_secs(),
            "ttlSecondsAfterFinished": 600,
            "template": {
                "metadata": { "labels": { "app": "paw-build" } },
                "spec": {
                    "restartPolicy": "Never",
                    "automountServiceAccountToken": false,
                    // Not root; BuildKit makes its own user namespace, which these two would forbid.
                    "securityContext": { "runAsUser": 1000, "runAsGroup": 1000, "fsGroup": 1000, "seccompProfile": { "type": "Unconfined" }, "appArmorProfile": { "type": "Unconfined" } },
                    "containers": [{
                        "name": "build",
                        "image": b.image,
                        "command": ["sh", "-c", script],
                        "env": [
                            { "name": "BUILDKITD_FLAGS", "value": "--oci-worker-no-process-sandbox" },
                            { "name": "DOCKERFILE", "value": dockerfile },
                            { "name": "REGISTRIES", "value": registries },
                            { "name": "IMAGE", "value": format!("{}/{}:{key}", b.push, b.repository) },
                        ],
                        "resources": { "requests": { "cpu": "100m", "memory": "256Mi" }, "limits": { "memory": "3Gi" } },
                        "volumeMounts": [{ "name": "sign-in", "mountPath": "/sign-in", "readOnly": true }],
                    }],
                    "volumes": [{ "name": "sign-in", "secret": { "secretName": b.secret, "optional": true } }],
                },
            },
        },
    })
}

async fn run(key: &str, dockerfile: &str) -> Result<String, String> {
    let jobs = format!("/apis/batch/v1/namespaces/{NAMESPACE}/jobs");
    let mine = format!("{jobs}/build-{key}");
    // One an operator that stopped left behind: it may be an old try.
    let _ = api(Method::DELETE, &format!("{mine}?propagationPolicy=Background"), None).await;
    let mut tries = 0;
    while let Err(e) = api(Method::POST, &jobs, Some(&job(key, dockerfile))).await {
        tries += 1;
        if !e.contains("409") || tries > 20 {
            return Err(format!("The build couldn't start: {e}"));
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let since = Instant::now();
    let end = loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let s = api(Method::GET, &mine, None).await?["status"].take();
        if s["succeeded"].as_u64().unwrap_or(0) > 0 {
            break true;
        }
        if s["failed"].as_u64().unwrap_or(0) > 0 || s["conditions"].as_array().into_iter().flatten().any(|c| c["type"] == "Failed" && c["status"] == "True") {
            break false;
        }
        if since.elapsed() > LIMIT + Duration::from_secs(60) {
            break false;
        }
    };
    let pods = api(Method::GET, &format!("/api/v1/namespaces/{NAMESPACE}/pods?labelSelector=job-name%3Dbuild-{key}"), None).await?;
    let pod = &pods["items"][0];
    let out = if end {
        let said = pod.pointer("/status/containerStatuses/0/state/terminated/message").and_then(Value::as_str).unwrap_or("").trim().to_string();
        if said.starts_with("sha256:") { Ok(said) } else { Err("The build gave no image.".to_string()) }
    } else {
        let name = pod["metadata"]["name"].as_str().unwrap_or("");
        let log = crate::kube::text(&format!("/api/v1/namespaces/{NAMESPACE}/pods/{name}/log?tailLines=80")).await.unwrap_or_default();
        Err(format!("Its harness couldn't be built:\n{}", why(&log)))
    };
    let _ = api(Method::DELETE, &format!("{mine}?propagationPolicy=Background"), None).await;
    out
}

/// The part of BuildKit's log that says what went wrong.
fn why(log: &str) -> String {
    let lines: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty() && !l.starts_with("time=")).collect();
    // The failed step's last lines are between the two rulers.
    if let Some(a) = lines.iter().position(|l| l.starts_with("------")) {
        let b = lines[a + 1..].iter().position(|l| l.starts_with("------")).map_or(lines.len(), |b| a + 1 + b);
        if b > a + 2 {
            let text = lines[a + 1..b].iter().map(|l| l.split_once(' ').filter(|(n, _)| n.parse::<f64>().is_ok()).map_or(*l, |(_, r)| r)).collect::<Vec<_>>();
            // The step itself can be long (Paw's own line for packages): enough to know it by.
            let text: Vec<String> = text.iter().map(|l| if l.starts_with(" > ") && l.chars().count() > 160 { l.chars().take(160).chain(['…']).collect() } else { l.to_string() }).collect();
            return tail(&text.join("\n"), 1500);
        }
    }
    match lines.iter().rev().find(|l| l.starts_with("error:") || l.contains("ERROR")) {
        Some(l) => l.trim_start_matches("error: ").to_string(),
        None if lines.is_empty() => "It wrote nothing (did it get its place on a machine?).".into(),
        None => tail(&lines.join("\n"), 800),
    }
}

fn tail(s: &str, max: usize) -> String {
    let from = s.len().saturating_sub(max);
    s[(from..=s.len()).find(|i| s.is_char_boundary(*i)).unwrap_or(s.len())..].to_string()
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_images_name_taken_apart() {
        let i = |s: &str| {
            let i = read(s);
            (i.host, i.repo, i.tag, i.digest.is_some())
        };
        assert_eq!(i("node"), ("docker.io".into(), "library/node".into(), "latest".into(), false));
        assert_eq!(i("moby/buildkit:rootless"), ("docker.io".into(), "moby/buildkit".into(), "rootless".into(), false));
        assert_eq!(i("localhost:5001/paw-node"), ("localhost:5001".into(), "paw-node".into(), "latest".into(), false));
        assert_eq!(i("a.example.com/t/x:1.4@sha256:00"), ("a.example.com".into(), "t/x".into(), "1.4".into(), true));
        assert_eq!(read("node:22").pinned("sha256:0"), "docker.io/library/node@sha256:0");
    }

    #[test]
    fn why_a_build_failed() {
        let log = "time=\"x\" level=info\n#5 [2/3] RUN apk add nope\n#5 ERROR: process\n------\n > [2/3] RUN apk add nope:\n0.396 ERROR: unable to select packages:\n0.397   nope (no such package):\n------\nDockerfile:4\nerror: failed to solve: process\n";
        assert_eq!(why(log), " > [2/3] RUN apk add nope:\nERROR: unable to select packages:\n  nope (no such package):");
        assert_eq!(why("#2 ERROR: x\nerror: failed to solve: a.b/c: not found\n"), "failed to solve: a.b/c: not found");
        assert!(why("").contains("wrote nothing"));
    }
}
