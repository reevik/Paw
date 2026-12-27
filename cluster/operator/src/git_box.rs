//! Git with a sign-in. The operator has none: the egress gateway adds it to a
//! sandbox's requests. So a project that needs one is fetched, and a result
//! pushed, in a small sandbox of its own, which is deleted right after.

use crate::factories::{Factory, Project};
use crate::substrate::{self, Make};
use crate::{config, paw_agent};
use reqwest::Method;
use serde_json::json;
use std::sync::Mutex;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(900);
const CLONE: &str = "/tmp/project.git";

/// The ones at work: `sweep` leaves them alone.
static LIVE: Mutex<Vec<String>> = Mutex::new(vec![]);

pub fn live() -> Vec<String> {
    LIVE.lock().unwrap().clone()
}

/// The sign-in for the project's host among those the factory's nodes have.
pub fn sign_in(def: &Factory, p: &Project) -> Option<String> {
    let host = reqwest::Url::parse(&p.git).ok().filter(|u| u.scheme() == "https")?.host_str()?.to_string();
    let c = config::get();
    def.nodes
        .iter()
        .filter(|n| n.works())
        .flat_map(|n| def.harness_for(n).secrets.unwrap_or_default())
        .find(|s| c.secrets.get(s).is_some_and(|s| s.requests.iter().any(|r| r.git && r.hosts.contains(&host))))
}

async fn with<T>(run: &str, secret: &str, work: impl AsyncFnOnce(&str) -> Result<T, String>) -> Result<T, String> {
    let actor = paw_agent::actor_name(run, "git").replacen("n-", "g-", 1);
    LIVE.lock().unwrap().push(actor.clone());
    let c = config::get();
    let make = Make { image: Some(c.basic_image.clone()), cpu: c.sandbox.cpu.unwrap_or(1000), memory: c.sandbox.memory.unwrap_or(512), secrets: vec![secret.to_string()], ..Make::default() };
    let end = match substrate::create(&actor, &make, |_| ()).await {
        Ok(()) => work(&actor).await,
        Err(e) => Err(e),
    };
    if let Err(e) = substrate::delete(&actor).await {
        eprintln!("{actor}: {e}");
    }
    LIVE.lock().unwrap().retain(|a| *a != actor);
    end
}

async fn script(actor: &str, dir: &str, secret: &str, vars: &[(&str, &str)], run: &str) -> Result<(), String> {
    let mut env = config::sign_in_env(config::get(), &[secret.to_string()]);
    env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
    env.extend(vars.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    substrate::job(actor, "/setup", json!({ "dir": dir, "env": env, "run": run }).to_string().into_bytes(), LIMIT, || false).await
}

/// The project as a bundle (`refs/heads/base`), and its branch's name.
pub async fn clone(run: &str, p: &Project, secret: &str) -> Result<(Vec<u8>, String), String> {
    with(run, secret, async |actor| {
        let vars = [("PAW_GIT", p.git.as_str()), ("PAW_BRANCH", p.branch.as_str()), ("PAW_TO", CLONE)];
        script(actor, "/tmp", secret, &vars, r#"git clone --quiet --bare --single-branch ${PAW_BRANCH:+--branch "$PAW_BRANCH"} -- "$PAW_GIT" "$PAW_TO""#).await?;
        let r = substrate::call(actor, Method::GET, "/bundle", &[("dir", CLONE)], None, Duration::from_secs(280)).await.map_err(|e| e.text())?;
        Ok((r.body, r.branch.unwrap_or_default()))
    })
    .await
}

/// Push what `bundle` brings (its ref `from`) as the branch `to`.
pub async fn push(run: &str, p: &Project, secret: &str, bundle: Vec<u8>, from: &str, to: &str) -> Result<(), String> {
    with(run, secret, async |actor| {
        let query = [("dir", "/tmp/project"), ("inputs", from), ("origin", p.git.as_str())];
        substrate::call(actor, Method::PUT, "/project", &query, Some(bundle), Duration::from_secs(280)).await.map_err(|e| e.text())?;
        script(actor, "/tmp/project", secret, &[("PAW_BRANCH", to)], r#"git push --quiet origin "HEAD:refs/heads/$PAW_BRANCH""#).await
    })
    .await
}
