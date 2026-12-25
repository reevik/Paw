//! A run's project: a bare repository next to the run, with a ref for each
//! node's result (`refs/nodes/<node>`). It's how the nodes' work gets from one
//! sandbox to the next: a bundle in, a bundle out.

use crate::config::ClusterSpec;
use crate::factories::runner::Run;
use crate::factories::Node;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;

const BASE: &str = "refs/heads/base";

pub fn repo(run_dir: &Path) -> PathBuf {
    run_dir.join("project.git")
}

pub async fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = tokio::process::Command::new("git")
        // Objects from a sandbox are checked, and nothing asks for a password.
        .args(["-c", "transfer.fsckObjects=true", "-c", "user.name=Paw", "-c", "user.email=paw@localhost"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .current_dir(dir)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| format!("git: {e}"))?;
    let said = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() {
        Ok(said)
    } else {
        Err(format!("git {}: {}", args.first().unwrap_or(&""), [said, String::from_utf8_lossy(&out.stderr).trim().to_string()].join("\n").trim()))
    }
}

/// The run's repository, made with its first node: a copy of the project, or empty.
pub async fn prepare(run_dir: &Path, spec: &ClusterSpec) -> Result<PathBuf, String> {
    let r = repo(run_dir);
    if r.join("ready").exists() {
        return Ok(r);
    }
    let _ = std::fs::remove_dir_all(&r);
    std::fs::create_dir_all(run_dir).map_err(|e| e.to_string())?;
    let to = r.to_string_lossy().into_owned();
    match &spec.project {
        Some(p) => {
            if p.git.starts_with('-') || p.branch.starts_with('-') {
                return Err("The project's Git address isn't valid.".into());
            }
            let mut args = vec!["clone", "--quiet", "--bare", "--single-branch"];
            if !p.branch.is_empty() {
                args.extend(["--branch", p.branch.as_str()]);
            }
            args.extend(["--", p.git.as_str(), to.as_str()]);
            git(run_dir, &args).await.map_err(|e| format!("The project couldn't be fetched: {e}"))?;
            git(&r, &["update-ref", BASE, "HEAD"]).await?;
        }
        None => {
            git(run_dir, &["init", "--quiet", "--bare", &to]).await?;
            let tree = git(&r, &["hash-object", "-t", "tree", "-w", "/dev/null"]).await?;
            let c = git(&r, &["commit-tree", &tree, "-m", "An empty project"]).await?;
            git(&r, &["update-ref", BASE, &c]).await?;
        }
    }
    std::fs::write(r.join("ready"), "").map_err(|e| e.to_string())?;
    Ok(r)
}

fn node_ref(id: &str) -> String {
    format!("refs/nodes/{id}")
}

/// Everything a node needs, directly or not.
fn before<'a>(nodes: &'a [Node], id: &'a str) -> HashSet<&'a str> {
    let mut seen = HashSet::new();
    let mut next = vec![id];
    while let Some(n) = next.pop() {
        for p in nodes.iter().find(|x| x.id == n).into_iter().flat_map(|x| &x.needs) {
            if seen.insert(p.as_str()) {
                next.push(p);
            }
        }
    }
    seen
}

/// Is the node on a loop's way (it can run again in this run)?
pub fn in_loop(nodes: &[Node], id: &str) -> bool {
    nodes.iter().any(|end| {
        end.repeat_until.as_ref().is_some_and(|l| {
            let up = before(nodes, &end.id);
            (id == end.id || up.contains(id)) && (id == l.back_to || before(nodes, id).contains(l.back_to.as_str()))
        })
    })
}

/// The refs a node starts from: the results of the nodes it needs (of a node
/// without one, a wait or a skipped one, those before it), and on a later
/// round what the nodes after it made of its work. None yet: the project as it was.
pub async fn inputs(r: &Path, nodes: &[Node], id: &str) -> Result<Vec<String>, String> {
    let there: HashMap<String, String> = git(r, &["for-each-ref", "--format=%(refname) %(objectname)", "refs/nodes"])
        .await?
        .lines()
        .filter_map(|l| l.split_once(' ').map(|(a, b)| (a.to_string(), b.to_string())))
        .collect();
    let mut found: Vec<String> = vec![];
    let mut seen: HashSet<&str> = HashSet::new();
    let mut next: Vec<&str> = nodes.iter().find(|n| n.id == id).into_iter().flat_map(|n| n.needs.iter().rev().map(String::as_str)).collect();
    while let Some(n) = next.pop() {
        if !seen.insert(n) {
            continue;
        }
        if there.contains_key(&node_ref(n)) {
            found.push(node_ref(n));
        } else {
            next.extend(nodes.iter().find(|x| x.id == n).into_iter().flat_map(|x| x.needs.iter().rev().map(String::as_str)));
        }
    }
    if there.contains_key(&node_ref(id)) {
        found.push(node_ref(id));
        found.extend(nodes.iter().filter(|n| before(nodes, &n.id).contains(id)).map(|n| node_ref(&n.id)).filter(|n| there.contains_key(n)));
    }
    if found.is_empty() {
        return Ok(vec![BASE.into()]);
    }
    independent(r, &there, found).await
}

/// Without the refs whose commits another one already holds.
async fn independent(r: &Path, there: &HashMap<String, String>, refs: Vec<String>) -> Result<Vec<String>, String> {
    if refs.len() < 2 {
        return Ok(refs);
    }
    let shas: Vec<&str> = refs.iter().map(|x| there[x].as_str()).collect();
    let mut args = vec!["merge-base", "--independent"];
    args.extend(&shas);
    let mut keep: HashSet<String> = git(r, &args).await?.lines().map(str::to_string).collect();
    Ok(refs.into_iter().filter(|x| keep.remove(&there[x])).collect())
}

/// The refs as a bundle, for a sandbox.
pub async fn bundle(r: &Path, refs: &[String], node: &str) -> Result<Vec<u8>, String> {
    let out = r.join(format!("in-{node}.bundle"));
    let to = out.to_string_lossy().into_owned();
    let mut args = vec!["bundle", "create", "--quiet", to.as_str()];
    args.extend(refs.iter().map(String::as_str));
    git(r, &args).await?;
    let b = std::fs::read(&out).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&out);
    Ok(b)
}

/// Keep what a node made: its commit, and the bundle that brings it (empty:
/// it changed nothing, so its commit is one of those it was given).
pub async fn keep(r: &Path, node: &str, commit: &str, bundle: &[u8]) -> Result<(), String> {
    if !(40..=64).contains(&commit.len()) || !commit.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("The sandbox gave no valid commit.".into());
    }
    if !bundle.is_empty() {
        let f = r.join(format!("out-{node}.bundle"));
        std::fs::write(&f, bundle).map_err(|e| e.to_string())?;
        let got = git(r, &["fetch", "--quiet", "--force", "--no-tags", &f.to_string_lossy(), &format!("refs/heads/result:{}", node_ref(node))]).await;
        let _ = std::fs::remove_file(&f);
        got?;
    }
    git(r, &["update-ref", &node_ref(node), commit]).await.map(|_| ())
}

/// A finished run's result: its last nodes' work put together on the branch
/// `paw/<run>`, and pushed when the factory says so.
pub async fn finish(run: &Run, run_dir: &Path, spec: &ClusterSpec) -> Result<Value, String> {
    let r = repo(run_dir);
    let there: HashMap<String, String> = git(&r, &["for-each-ref", "--format=%(refname) %(objectname)", "refs/nodes"])
        .await?
        .lines()
        .filter_map(|l| l.split_once(' ').map(|(a, b)| (a.to_string(), b.to_string())))
        .collect();
    let refs: Vec<String> = run.def.nodes.iter().map(|n| node_ref(&n.id)).filter(|n| there.contains_key(n)).collect();
    let mut last = independent(&r, &there, refs).await?.into_iter();
    let Some(first) = last.next() else { return Ok(json!({ "note": "No node worked on the project." })) };
    let mut tip = there[&first].clone();
    let mut apart: Vec<String> = vec![];
    for x in last {
        let other = &there[&x];
        match git(&r, &["merge-tree", "--write-tree", &tip, other]).await {
            Ok(tree) => tip = git(&r, &["commit-tree", tree.lines().next().unwrap_or(""), "-p", &tip, "-p", other, "-m", "Put the last nodes' work together"]).await?,
            Err(_) => apart.push(x.trim_start_matches("refs/nodes/").to_string()),
        }
    }
    let branch = format!("paw/{}", &run.id[..8.min(run.id.len())]);
    git(&r, &["update-ref", &format!("refs/heads/{branch}"), &tip]).await?;
    let files: Vec<String> = git(&r, &["diff", "--name-status", BASE, &tip]).await?.lines().map(|l| l.replace('\t', " ")).collect();
    let mut out = json!({ "branch": branch, "commit": tip, "files": files });
    if !apart.is_empty() {
        out["note"] = json!(format!("These nodes' work conflicts with the rest and isn't in the branch: {}. End with a node that needs them all.", apart.join(", ")));
    }
    if spec.project.as_ref().is_some_and(|p| p.push) && !files.is_empty() {
        match git(&r, &["push", "--quiet", "origin", &format!("refs/heads/{branch}:refs/heads/{branch}")]).await {
            Ok(_) => out["pushed"] = json!(true),
            Err(e) => {
                out["pushed"] = json!(false);
                out["note"] = json!(format!("The branch couldn't be pushed: {e}"));
            }
        }
    }
    Ok(out)
}
