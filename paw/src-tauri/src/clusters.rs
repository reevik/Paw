//! Kubernetes clusters, for plugins that look into them (`paw.kube`,
//! `paw.cluster`): through `kubectl`, so with your own access. Paw keeps no
//! credentials for a cluster.

use crate::{edition, kube, substrate};
use serde_json::{json, Value};
use std::process::Stdio;
use std::time::Duration;
use tauri::AppHandle;
use tokio::io::AsyncWriteExt;

const CALL: Duration = Duration::from_secs(40);

/// What plugins ask the background process (daemon.rs).
pub const COMMANDS: &[&str] = &["cluster_contexts", "cluster_substrate", "kube_kinds", "kube_list", "kube_object", "kube_describe", "kube_logs", "kube_plan", "kube_change"];

/// The answer to one of `COMMANDS`. None: it's another command.
pub async fn route(app: &AppHandle, cmd: &str, a: &Value) -> Option<Result<Value, String>> {
    match cmd {
        "cluster_contexts" => Some(contexts().await.map(|l| json!(l))),
        "cluster_substrate" => Some(substrate::ask(app, a).await),
        _ => kube::route(app, cmd, a).await,
    }
}

pub async fn kubectl(args: &[&str], input: Option<String>, limit: Duration) -> Result<String, String> {
    let path = tauri::async_runtime::spawn_blocking(|| crate::registry::which("kubectl")).await.ok().flatten();
    let path = path.ok_or("Paw needs kubectl to reach a cluster, and can't find it.")?;
    run(&path, args, input, limit).await.map_err(|e| plain_error(&e))
}

/// A program's output; its error is what it wrote about it.
pub async fn run(path: &str, args: &[&str], input: Option<String>, limit: Duration) -> Result<String, String> {
    let (ok, out, err) = output(path, args, input, limit).await?;
    if ok { Ok(out) } else { Err(err) }
}

/// kubectl's answer whole: did it work, what it wrote, and what it wrote about problems.
pub async fn kubectl_out(args: &[&str], input: Option<String>, limit: Duration) -> Result<(bool, String, String), String> {
    let path = tauri::async_runtime::spawn_blocking(|| crate::registry::which("kubectl")).await.ok().flatten();
    output(&path.ok_or("Paw needs kubectl to reach a cluster, and can't find it.")?, args, input, limit).await
}

async fn output(path: &str, args: &[&str], input: Option<String>, limit: Duration) -> Result<(bool, String, String), String> {
    let mut c = tokio::process::Command::new(path);
    // Sign-in helpers (cloud providers') are found by the shell's PATH.
    c.args(args).env("PATH", crate::registry::login_path()).kill_on_drop(true);
    c.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| format!("{path}: {e}"))?;
    if let (Some(mut stdin), Some(text)) = (child.stdin.take(), input) {
        let _ = stdin.write_all(text.as_bytes()).await;
    }
    let out = tokio::time::timeout(limit, child.wait_with_output()).await.map_err(|_| "The cluster didn't answer in time.")?.map_err(|e| e.to_string())?;
    Ok((out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned()))
}

/// kubectl's message without its wrapping.
fn plain_error(e: &str) -> String {
    let e = e.trim();
    let last = e.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("kubectl failed");
    let text = last.strip_prefix("Error from server").map(|r| r.split_once("): ").map_or(r, |(_, m)| m)).unwrap_or(last);
    text.trim_start_matches("error: ").trim_start_matches(": ").chars().take(400).collect()
}

pub async fn contexts() -> Result<Vec<String>, String> {
    Ok(kubectl(&["config", "get-contexts", "-o", "name"], None, CALL).await?.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
}

/// The context a plugin asks for: one kubectl has. None named: the connected
/// one, else kubectl's current.
pub async fn pick_context(app: &AppHandle, name: &str) -> Result<String, String> {
    match name.trim() {
        "" => match edition::current().cluster(app) {
            c if !c.is_empty() => Ok(c),
            _ => Ok(kubectl(&["config", "current-context"], None, CALL).await.map_err(|_| "kubectl has no current context: pick a cluster.")?.trim().to_string()),
        },
        c if contexts().await?.iter().any(|x| x == c) => Ok(c.to_string()),
        c => Err(format!("kubectl has no context “{c}”.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kubectls_errors_without_their_wrapping() {
        assert_eq!(plain_error("Error from server (BadRequest): No such run."), "No such run.");
        assert_eq!(plain_error("Error from server (NotFound): pods \"web\" not found"), "pods \"web\" not found");
        assert_eq!(plain_error("E1225 noise\nerror: context \"x\" does not exist\n"), "context \"x\" does not exist");
        assert_eq!(plain_error("The connection to the server 127.0.0.1:1 was refused - did you specify the right host or port?"), "The connection to the server 127.0.0.1:1 was refused - did you specify the right host or port?");
    }
}
