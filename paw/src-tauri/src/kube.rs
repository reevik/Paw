//! Any resource on a Kubernetes cluster, for plugins with the "kubernetes" and
//! "kubernetes-write" permissions (`paw.kube`): the kinds a cluster has, lists
//! as kubectl prints them, one resource's YAML, description and logs; and
//! applying, replacing, deleting, scaling and restarting.
//!
//! All of it goes through the user's kubectl, so it can do what they can. The
//! values of Secrets never leave here. A change is in two steps: `kube_plan`
//! says what it would do, by the cluster's own dry run; the window shows that
//! (plugins.js › kubeChange), and only a yes there calls `kube_change`.

use crate::clusters;
use serde_json::{json, Map, Value};
use std::time::Duration;
use tauri::AppHandle;

const READ: Duration = Duration::from_secs(40);
/// Applying a lot takes its time, and stopping halfway is worse than waiting.
const CHANGE: Duration = Duration::from_secs(180);
const MAX_ROWS: usize = 3000;
const MAX_TEXT: usize = 1024 * 1024;
const HIDDEN: &str = "<hidden by Paw>";
const HIDDEN_NEW: &str = "<hidden by Paw, another value>";
const LAST_APPLIED: &str = "kubectl.kubernetes.io/last-applied-configuration";

pub async fn route(app: &AppHandle, cmd: &str, a: &Value) -> Option<Result<Value, String>> {
    if !cmd.starts_with("kube_") {
        return None;
    }
    let context = match clusters::pick_context(app, a["context"].as_str().unwrap_or("")).await {
        Ok(c) => c,
        Err(e) => return Some(Err(e)),
    };
    let k = Kube { at: format!("--context={context}") };
    let got = match cmd {
        "kube_kinds" => k.kinds().await,
        "kube_list" => k.list(a).await,
        "kube_object" => k.object(a).await,
        "kube_describe" => k.describe(a).await,
        "kube_logs" => k.logs(a).await,
        "kube_plan" => k.plan(a).await,
        "kube_change" => k.change(a).await,
        _ => return None,
    };
    Some(got.map(|mut v| {
        v["context"] = json!(context);
        v
    }))
}

struct Kube {
    at: String,
}

// ---------- what a plugin names ----------

/// A kind as kubectl takes it: "pods", "deployments.v1.apps". One, no option.
fn kind_of(v: &Value) -> Result<String, String> {
    let s = v["kind"].as_str().unwrap_or("").trim();
    let ok = s.len() < 254 && s.starts_with(|c: char| c.is_ascii_alphanumeric()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    if ok { Ok(s.to_string()) } else { Err(format!("“{s}” isn't a kind of resource.")) }
}

fn word(s: &str, what: &str) -> Result<String, String> {
    let ok = !s.is_empty() && s.len() < 254 && !s.starts_with('-') && !s.chars().any(|c| c.is_whitespace() || c.is_control() || "/%,".contains(c));
    if ok { Ok(s.to_string()) } else { Err(format!("“{s}” isn't {what}.")) }
}

fn name_of(v: &Value) -> Result<String, String> {
    word(v["name"].as_str().unwrap_or(""), "a resource's name")
}

/// `--namespace=…`, or nothing for a resource that has none.
fn namespace_of(v: &Value) -> Result<Option<String>, String> {
    match v["namespace"].as_str().unwrap_or("") {
        "" => Ok(None),
        n => word(n, "a namespace").map(|n| Some(format!("--namespace={n}"))),
    }
}

// ---------- kubectl's answers ----------

/// kubectl's table: its columns, and each row cut where they start. Columns
/// are padded with spaces, and both titles ("LAST SEEN") and cells have single
/// ones inside.
fn table(text: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let Some(head) = lines.next() else { return (Vec::new(), Vec::new()) };
    let h: Vec<char> = head.chars().collect();
    let mut starts = Vec::new();
    for i in 0..h.len() {
        if h[i] != ' ' && (i == 0 || h[i - 1] == ' ' && (i == 1 || h[i - 2] == ' ')) {
            starts.push(i);
        }
    }
    let cut = |l: &str| {
        let c: Vec<char> = l.chars().collect();
        starts.iter().enumerate().map(|(i, &s)| {
            let end = starts.get(i + 1).copied().unwrap_or(c.len()).min(c.len());
            c.get(s.min(end)..end).unwrap_or(&[]).iter().collect::<String>().trim().to_string()
        }).collect::<Vec<_>>()
    };
    (cut(head), lines.map(cut).collect())
}

/// The error in words, without kubectl's wrapping; more than one line stays so.
fn plain(e: &str) -> String {
    let lines: Vec<&str> = e.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("Warning:") && !(l.starts_with('E') && l.contains("memcache.go"))).collect();
    if lines.iter().any(|l| ["connection refused", "no such host", "i/o timeout", "no route to host"].iter().any(|w| l.contains(w))) {
        return "The cluster can't be reached. Is it running?".into();
    }
    let said = lines.iter().take(12).map(|l| {
        let l = l.strip_prefix("Error from server").map_or(*l, |r| r.split_once(": ").map_or(r, |(_, m)| m));
        let l = l.strip_prefix("error: ").unwrap_or(l);
        // What it read is what you typed, not a file.
        ["error when replacing", "error when creating", "error validating", "error parsing", "error when applying patch"].iter().find_map(|w| l.strip_prefix(w)?.strip_prefix(" \"STDIN\": ")).unwrap_or(l)
    }).collect::<Vec<_>>().join("\n");
    if said.is_empty() { "kubectl failed without saying why.".into() } else { said.chars().take(1500).collect() }
}

/// Take out what a Secret holds. With `was` (the Secret before a change), the
/// values that are others now say so.
fn hide_secret(o: &mut Value, was: Option<&Value>) -> bool {
    if o["kind"] != "Secret" {
        return false;
    }
    if let Some(notes) = o.pointer_mut("/metadata/annotations").and_then(Value::as_object_mut) {
        notes.shift_remove(LAST_APPLIED);
    }
    for part in ["data", "stringData"] {
        for (k, v) in o[part].as_object_mut().into_iter().flatten() {
            let same = was.is_none_or(|w| w[part].get(k) == Some(&*v));
            *v = json!(if same { HIDDEN } else { HIDDEN_NEW });
        }
        if o[part].is_null() {
            o.as_object_mut().map(|m| m.shift_remove(part));
        }
    }
    true
}

/// Without what the cluster keeps for itself, for comparing two states.
/// shift_remove: remove would move the last field into the gap, which then shows
/// as a difference.
fn tidy(mut o: Value) -> Value {
    if let Some(m) = o["metadata"].as_object_mut() {
        for k in ["managedFields", "resourceVersion", "generation", "uid", "creationTimestamp", "selfLink"] {
            m.shift_remove(k);
        }
        if let Some(notes) = m.get_mut("annotations").and_then(Value::as_object_mut) {
            notes.shift_remove(LAST_APPLIED);
            if notes.is_empty() {
                m.shift_remove("annotations");
            }
        }
    }
    if let Some(m) = o.as_object_mut() {
        m.shift_remove("status");
    }
    o
}

fn yaml(o: &Value) -> String {
    serde_yaml::to_string(o).unwrap_or_default()
}

/// The objects in kubectl's JSON: one, or a list of them.
fn objects(text: &str) -> Result<Vec<Value>, String> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let v: Value = serde_json::from_str(text).map_err(|e| format!("kubectl's answer can't be read: {e}"))?;
    match v {
        Value::Object(mut m) if m.get("kind").is_some_and(|k| k == "List") => Ok(m.remove("items").and_then(|i| i.as_array().cloned()).unwrap_or_default()),
        v => Ok(vec![v]),
    }
}

fn same_object(a: &Value, b: &Value) -> bool {
    let group = |o: &Value| o["apiVersion"].as_str().unwrap_or("").rsplit_once('/').map(|(g, _)| g.to_string());
    a["kind"] == b["kind"] && group(a) == group(b) && a["metadata"]["name"] == b["metadata"]["name"] && a["metadata"]["namespace"].as_str().unwrap_or("") == b["metadata"]["namespace"].as_str().unwrap_or("")
}

/// What becomes of each object: new, changed or the same, and its YAML before and after.
fn compare(before: &[Value], after: Vec<Value>) -> Vec<Value> {
    after.into_iter().map(|new| {
        let old = before.iter().find(|b| same_object(b, &new)).cloned().map(tidy);
        let (kind, name, ns) = (new["kind"].clone(), new["metadata"]["name"].clone(), new["metadata"]["namespace"].clone());
        let mut new = tidy(new);
        let what = match &old { None => "new", Some(o) if *o == new => "same", _ => "changed" };
        let mut old_shown = old.clone();
        hide_secret(&mut new, old.as_ref());
        if let Some(o) = &mut old_shown {
            hide_secret(o, None);
        }
        json!({ "kind": kind, "name": name, "namespace": ns, "what": what, "before": old_shown.map(|o| yaml(&o)).unwrap_or_default(), "after": yaml(&new) })
    }).collect()
}

impl Kube {
    async fn ask(&self, args: &[String], input: Option<String>, limit: Duration) -> Result<(bool, String, String), String> {
        let mut all = vec![self.at.as_str()];
        all.extend(args.iter().map(String::as_str));
        clusters::kubectl_out(&all, input, limit).await
    }

    async fn get(&self, args: &[String], input: Option<String>) -> Result<String, String> {
        let (ok, out, err) = self.ask(args, input, READ).await?;
        if ok { Ok(out) } else { Err(plain(&err)) }
    }

    /// The kinds of resource that can be listed, custom ones too.
    async fn kinds(&self) -> Result<Value, String> {
        // One group that doesn't answer fails the command, not the rest of its answer.
        let (ok, out, err) = self.ask(&args(["api-resources", "--verbs=list", "-o", "wide"]), None, READ).await?;
        if !ok && out.trim().is_empty() {
            return Err(plain(&err));
        }
        let (cols, rows) = table(&out);
        let at = |r: &[String], c: &str| cols.iter().position(|x| x == c).map(|i| r[i].clone()).unwrap_or_default();
        let kinds: Vec<Value> = rows.iter().map(|r| {
            let (name, version) = (at(r, "NAME"), at(r, "APIVERSION"));
            let group = version.split_once('/').map(|(g, _)| g.to_string()).unwrap_or_default();
            json!({
                "id": if group.is_empty() { name.clone() } else { format!("{name}.{group}") }, "name": name, "kind": at(r, "KIND"), "group": group, "version": version,
                "short": at(r, "SHORTNAMES"), "namespaced": at(r, "NAMESPACED") == "true", "verbs": at(r, "VERBS").split(',').collect::<Vec<_>>(),
            })
        }).collect();
        Ok(json!({ "kinds": kinds }))
    }

    async fn list(&self, a: &Value) -> Result<Value, String> {
        let kind = kind_of(a)?;
        let mut c = args(["get", &kind, "-o", "wide"]);
        match namespace_of(a)? {
            Some(n) => c.push(n),
            None => c.push("--all-namespaces".into()),
        }
        if let Some(s) = a["selector"].as_str().filter(|s| !s.is_empty()) {
            c.push(format!("--selector={s}"));
        }
        if kind == "events" || kind.starts_with("events.") {
            c.push("--sort-by=.metadata.creationTimestamp".into());
        }
        let (cols, rows) = table(&self.get(&c, None).await?);
        let (ns, name) = (cols.iter().position(|c| c == "NAMESPACE"), cols.iter().position(|c| c == "NAME"));
        let given = a["namespace"].as_str().unwrap_or("");
        let total = rows.len();
        let rows: Vec<Value> = rows.into_iter().take(MAX_ROWS).map(|r| {
            json!({ "namespace": ns.map_or(given, |i| r[i].as_str()), "name": name.map_or("", |i| r[i].as_str()),
                "cells": r.iter().enumerate().filter(|(i, _)| Some(*i) != ns && Some(*i) != name).map(|(_, c)| c).collect::<Vec<_>>() })
        }).collect();
        let cols: Vec<_> = cols.iter().enumerate().filter(|(i, _)| Some(*i) != ns && Some(*i) != name).map(|(_, c)| c).collect();
        Ok(json!({ "columns": cols, "rows": rows, "total": total }))
    }

    fn one(&self, a: &Value) -> Result<Vec<String>, String> {
        let mut c = vec![kind_of(a)?, name_of(a)?];
        c.extend(namespace_of(a)?);
        Ok(c)
    }

    async fn object(&self, a: &Value) -> Result<Value, String> {
        let c = [args(["get"]), self.one(a)?, args(["-o", "yaml"])].concat();
        let text = self.get(&c, None).await?;
        let mut o: Value = serde_yaml::from_str(&text).map_err(|e| format!("Its YAML can't be read: {e}"))?;
        let hidden = hide_secret(&mut o, None);
        let spec = o.pointer("/spec/template/spec").or(o.pointer("/spec/jobTemplate/spec/template/spec")).unwrap_or(&o["spec"]);
        let names = |k: &str| spec[k].as_array().into_iter().flatten().filter_map(|c| c["name"].as_str()).collect::<Vec<_>>();
        let containers = [names("containers"), names("initContainers")].concat();
        let labels = o.pointer("/spec/selector/matchLabels").or_else(|| (o["kind"] == "Service").then(|| &o["spec"]["selector"])).and_then(Value::as_object);
        let selector = labels.filter(|m| !m.is_empty()).map(|m: &Map<String, Value>| m.iter().map(|(k, v)| format!("{k}={}", v.as_str().unwrap_or(""))).collect::<Vec<_>>().join(","));
        Ok(json!({
            "kind": o["kind"], "namespace": o["metadata"]["namespace"], "name": o["metadata"]["name"], "created": o["metadata"]["creationTimestamp"],
            "containers": containers, "replicas": o["spec"]["replicas"], "selector": selector,
            "owners": o["metadata"]["ownerReferences"].as_array().into_iter().flatten().map(|w| json!({ "kind": w["kind"], "name": w["name"], "version": w["apiVersion"] })).collect::<Vec<_>>(),
            "hidden": hidden, "yaml": if hidden { yaml(&o) } else { text },
        }))
    }

    async fn describe(&self, a: &Value) -> Result<Value, String> {
        let text = self.get(&[args(["describe"]), self.one(a)?].concat(), None).await?;
        Ok(json!({ "text": text }))
    }

    async fn logs(&self, a: &Value) -> Result<Value, String> {
        let mut c = args(["logs", &format!("{}/{}", kind_of(a)?, name_of(a)?)]);
        c.extend(namespace_of(a)?);
        if let Some(n) = a["container"].as_str().filter(|n| !n.is_empty()) {
            c.push(format!("--container={}", word(n, "a container")?));
        }
        if a["previous"] == true {
            c.push("--previous".into());
        }
        c.push(format!("--tail={}", a["lines"].as_u64().unwrap_or(500).clamp(1, 5000)));
        let text = self.get(&c, None).await?;
        let from = text.len().saturating_sub(MAX_TEXT);
        let from = (from..text.len()).find(|&i| text.is_char_boundary(i)).unwrap_or(0);
        Ok(json!({ "text": &text[from..] }))
    }

    // ---------- changes ----------

    /// What a change would do, asked of the cluster with a dry run. Only for
    /// the window: it holds what the user is to see.
    async fn plan(&self, a: &Value) -> Result<Value, String> {
        let op = a["op"].as_str().unwrap_or("");
        match op {
            "apply" | "replace" => {
                let text = manifest(a)?;
                let mut ns = namespace_of(a)?;
                let dry = |how: &str, ns: &Option<String>| [args([op, "-f", "-", how, "-o", "json"]), ns.iter().cloned().collect()].concat();
                let (mut ok, mut out, mut err) = self.ask(&dry("--dry-run=server", &ns), Some(text.clone()), READ).await?;
                if !ok && ns.is_some() && err.contains("does not match the namespace") {
                    // Some name another namespace: each goes where it says, the rest to kubectl's default.
                    ns = None;
                    (ok, out, err) = self.ask(&dry("--dry-run=server", &ns), Some(text.clone()), READ).await?;
                }
                let mut unchecked = Value::Null;
                if !ok {
                    // The cluster can't check what needs something from the same file (a new namespace, a new kind).
                    let why = plain(&err);
                    if op == "replace" || !(err.contains("NotFound") || err.contains("no matches for kind")) {
                        return Err(why);
                    }
                    (ok, out, _) = self.ask(&dry("--dry-run=client", &ns), Some(text.clone()), READ).await?;
                    if !ok {
                        return Err(why);
                    }
                    unchecked = json!(why);
                }
                let after = objects(&out)?;
                if after.is_empty() {
                    return Err("There's no resource in it.".into());
                }
                let before = [args(["get", "-f", "-", "-o", "json", "--ignore-not-found"]), ns.iter().cloned().collect()].concat();
                let before = match self.ask(&before, Some(text), READ).await? {
                    (true, out, _) => objects(&out)?,
                    (false, _, e) if unchecked.is_null() => return Err(plain(&e)),
                    _ => Vec::new(),
                };
                let ns = ns.map(|n| n["--namespace=".len()..].to_string());
                Ok(json!({ "op": op, "items": compare(&before, after), "namespace": ns, "unchecked": unchecked }))
            }
            "delete" => {
                let mut items = Vec::new();
                for (ns, c) in deletions(a)? {
                    // kubectl's names for them, whatever they were called here.
                    let out = self.get(&[c, args(["--dry-run=server", "-o", "name"])].concat(), None).await?;
                    items.extend(out.lines().filter_map(|l| l.trim().split_once('/')).map(|(k, n)| json!({ "kind": k, "name": n, "namespace": ns })));
                }
                Ok(json!({ "op": op, "items": items }))
            }
            "scale" | "restart" => {
                let o = self.object(a).await?;
                if op == "scale" {
                    replicas(a)?;
                    if !o["replicas"].is_number() {
                        return Err("This resource has no number of replicas.".into());
                    }
                }
                Ok(json!({ "op": op, "items": [{ "kind": o["kind"], "name": o["name"], "namespace": o["namespace"] }], "from": o["replicas"], "to": a["replicas"] }))
            }
            _ => Err(format!("Paw knows no change “{op}”.")),
        }
    }

    async fn change(&self, a: &Value) -> Result<Value, String> {
        let op = a["op"].as_str().unwrap_or("");
        let mut said = String::new();
        let mut input = None;
        let all = match op {
            "apply" | "replace" => {
                input = Some(manifest(a)?);
                vec![[args([op, "-f", "-"]), namespace_of(a)?.into_iter().collect()].concat()]
            }
            "delete" => deletions(a)?.into_iter().map(|(_, c)| c).collect(),
            "scale" => vec![[args(["scale"]), self.one(a)?, vec![format!("--replicas={}", replicas(a)?)]].concat()],
            "restart" => vec![[args(["rollout", "restart"]), self.one(a)?].concat()],
            _ => return Err(format!("Paw knows no change “{op}”.")),
        };
        for c in all {
            let (ok, out, err) = self.ask(&c, input.take(), CHANGE).await?;
            said.push_str(&out);
            if !ok {
                // What did happen is part of the answer.
                return Err(if said.trim().is_empty() { plain(&err) } else { format!("{}\n\nDone before that:\n{}", plain(&err), said.trim()) });
            }
        }
        Ok(json!({ "said": said.trim() }))
    }
}

fn args<const N: usize>(a: [&str; N]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

fn manifest(a: &Value) -> Result<String, String> {
    let text = a["yaml"].as_str().unwrap_or("");
    if text.trim().is_empty() {
        return Err("There's no resource in it.".into());
    }
    if text.len() > 3 * MAX_TEXT {
        return Err("That's more than 3 MB of YAML.".into());
    }
    // Paw's stand-in for a Secret's value would replace the value.
    if text.contains(HIDDEN) || text.contains(HIDDEN_NEW) {
        return Err("It has values Paw hid (“<hidden by Paw>”). Put the real ones in, or leave the Secret out.".into());
    }
    Ok(text.to_string())
}

fn replicas(a: &Value) -> Result<u64, String> {
    a["replicas"].as_u64().filter(|n| *n <= 10_000).ok_or_else(|| "How many replicas? A number from 0.".into())
}

/// kubectl's commands for deleting what's asked: one per kind and namespace.
fn deletions(a: &Value) -> Result<Vec<(String, Vec<String>)>, String> {
    let items = a["items"].as_array().filter(|i| !i.is_empty()).ok_or("Nothing to delete.")?;
    if items.len() > 500 {
        return Err("That's more than 500 at once.".into());
    }
    let mut out: Vec<(String, String, Vec<String>)> = Vec::new();
    for i in items {
        let (kind, name, ns) = (kind_of(i)?, name_of(i)?, namespace_of(i)?);
        let space = i["namespace"].as_str().unwrap_or("").to_string();
        match out.iter_mut().find(|(k, n, _)| *k == kind && *n == space) {
            Some((_, _, c)) => c.push(name),
            None => out.push((kind.clone(), space, [args(["delete", "--wait=false"]), ns.into_iter().collect(), vec![kind, name]].concat())),
        }
    }
    Ok(out.into_iter().map(|(_, ns, c)| (ns, c)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_that_goes_leaves_the_others_in_order() {
        let old = json!({ "kind": "ConfigMap", "metadata": { "annotations": { LAST_APPLIED: "{}" }, "creationTimestamp": "x", "managedFields": [], "name": "a", "namespace": "b", "resourceVersion": "1", "uid": "u" }, "status": {}, "zz": 1 });
        let new = json!({ "kind": "ConfigMap", "metadata": { "name": "a", "namespace": "b" }, "zz": 2 });
        let d = compare(&[old], vec![new]);
        assert_eq!(d[0]["before"].as_str().unwrap().replace("zz: 1", "zz: 2"), d[0]["after"].as_str().unwrap());
    }

    #[test]
    fn a_table_is_cut_where_its_columns_start() {
        let (cols, rows) = table("NAMESPACE   NAME     READY   RESTARTS      NOMINATED NODE\npaw         a-1      1/1     2 (14h ago)   <none>\nkube-é      b                0\n");
        assert_eq!(cols, ["NAMESPACE", "NAME", "READY", "RESTARTS", "NOMINATED NODE"]);
        assert_eq!(rows[0], ["paw", "a-1", "1/1", "2 (14h ago)", "<none>"]);
        assert_eq!(rows[1], ["kube-é", "b", "", "0", ""]);
        assert!(table("").0.is_empty());
    }

    #[test]
    fn names_cant_be_options_or_several() {
        for k in ["", "-A", "pods,secrets", "pods --all", "--raw=/x", "pods/x"] {
            assert!(kind_of(&json!({ "kind": k })).is_err(), "{k}");
        }
        assert_eq!(kind_of(&json!({ "kind": "deployments.v1.apps" })).unwrap(), "deployments.v1.apps");
        for n in ["", "--all", "a b", "a/b", "a,b", "a\nb"] {
            assert!(name_of(&json!({ "name": n })).is_err(), "{n}");
        }
        assert_eq!(name_of(&json!({ "name": "system:node" })).unwrap(), "system:node");
        assert!(namespace_of(&json!({ "namespace": "-x" })).is_err());
    }

    #[test]
    fn a_secrets_values_stay_here() {
        let secret = |v: &str| json!({ "apiVersion": "v1", "kind": "Secret", "metadata": { "name": "s", "annotations": { LAST_APPLIED: "{\"data\":\"aGk=\"}", "mine": "x" } }, "data": { "a": v, "b": "Yg==" } });
        let mut s = secret("aGk=");
        assert!(hide_secret(&mut s, None));
        let text = yaml(&s);
        assert!(!text.contains("aGk=") && !text.contains("Yg==") && !text.contains("stringData") && text.contains("mine: x"), "{text}");
        assert!(manifest(&json!({ "yaml": text })).is_err(), "never put back as the value");
        // A changed one shows as changed, without saying to what.
        let c = compare(&[secret("aGk=")], vec![secret("bmV3")]);
        assert_eq!(c[0]["what"], "changed");
        let shown = format!("{}{}", c[0]["before"], c[0]["after"]);
        assert!(shown.contains("another value") && !shown.contains("aGk=") && !shown.contains("bmV3"), "{shown}");
        assert!(!hide_secret(&mut json!({ "kind": "ConfigMap", "data": { "a": "b" } }), None));
    }

    #[test]
    fn what_a_change_does_to_each() {
        let o = |name: &str, n: u32, version: &str| json!({ "apiVersion": "apps/v1", "kind": "Deployment", "metadata": { "name": name, "namespace": "x", "resourceVersion": version }, "spec": { "replicas": n }, "status": { "at": version } });
        let c = compare(&[o("a", 1, "1"), o("b", 1, "2")], vec![o("a", 1, "3"), o("b", 2, "4"), o("c", 1, "5")]);
        assert_eq!(c.iter().map(|x| x["what"].as_str().unwrap()).collect::<Vec<_>>(), ["same", "changed", "new"]);
        assert!(c[1]["before"].as_str().unwrap().contains("replicas: 1") && c[1]["after"].as_str().unwrap().contains("replicas: 2"));
        assert_eq!(c[2]["before"], "");
    }

    #[test]
    fn deleting_goes_by_kind_and_namespace() {
        let i = |k: &str, ns: &str, n: &str| json!({ "kind": k, "namespace": ns, "name": n });
        let d = deletions(&json!({ "items": [i("pods", "x", "a"), i("pods", "x", "b"), i("pods", "y", "c"), i("nodes", "", "n")] })).unwrap();
        assert_eq!(d.iter().map(|(_, c)| c.join(" ")).collect::<Vec<_>>(), ["delete --wait=false --namespace=x pods a b", "delete --wait=false --namespace=y pods c", "delete --wait=false nodes n"]);
        assert!(deletions(&json!({ "items": [] })).is_err() && deletions(&json!({ "items": [i("pods", "x", "--all")] })).is_err());
    }

    #[test]
    fn errors_in_words() {
        assert_eq!(plain("Error from server (NotFound): pods \"x\" not found\n"), "pods \"x\" not found");
        assert_eq!(plain("Warning: old\nerror: no matches for kind \"X\""), "no matches for kind \"X\"");
        assert_eq!(plain("Error from server (Conflict): error when replacing \"STDIN\": it was modified"), "it was modified");
        assert!(plain("E1226 memcache.go:265] x\nThe connection to the server 127.0.0.1:1 was refused - dial: connection refused").starts_with("The cluster can't"));
    }
}
