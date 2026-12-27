//! Changing one setting of one node in a factory's file (the node menu in the
//! factory view), leaving the rest of the file as you wrote it: comments,
//! order and layout stay.
//!
//! The text is edited by hand (serde_yaml can't keep comments), so every edit
//! is checked: the new text must read back as the same factory with only that
//! setting changed. A file written in a way this doesn't follow is left alone,
//! with a message to edit it yourself.

use super::{check, factory_path, parse, Node};
use crate::paw_agent::sandbox::{NetworkSpec, Spec};
use serde_json::Value;

/// One setting of a node, and what it becomes (None: the default, its line goes).
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    Model(Option<String>),
    Approval(Option<String>),
    Sandbox(Option<Spec>),
    /// false: only reads.
    Edits(bool),
    /// true: the run waits for you to approve its answer.
    Approve(bool),
}

impl Setting {
    /// From the window: the key as in the file, and its value (null: the default).
    pub fn read(key: &str, value: Value) -> Result<Setting, String> {
        let bad = |e: serde_json::Error| format!("{key}: {e}");
        let text = |v: Value| serde_json::from_value::<Option<String>>(v).map(|s| s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
        Ok(match key {
            "model" => {
                let m = text(value).map_err(bad)?;
                if let Some(m) = m.as_deref().filter(|m| !m.contains('/')) {
                    return Err(format!("Name the model with its provider, like anthropic/{m}."));
                }
                Setting::Model(m)
            }
            "approval" => Setting::Approval(text(value).map_err(bad)?),
            "sandbox" => Setting::Sandbox(serde_json::from_value(value).map_err(bad)?),
            "edits" => Setting::Edits(serde_json::from_value::<Option<bool>>(value).map_err(bad)?.unwrap_or(true)),
            "approve" => Setting::Approve(serde_json::from_value::<Option<bool>>(value).map_err(bad)?.unwrap_or(false)),
            _ => return Err(format!("“{key}” isn't a node setting Paw can change here.")),
        })
    }

    fn key(&self) -> &'static str {
        match self {
            Setting::Model(_) => "model",
            Setting::Approval(_) => "approval",
            Setting::Sandbox(_) => "sandbox",
            Setting::Edits(_) => "edits",
            Setting::Approve(_) => "approve",
        }
    }

    /// Its value as written in the file, on one line (None: not written).
    fn yaml(&self) -> Option<String> {
        match self {
            Setting::Model(v) | Setting::Approval(v) => v.as_deref().map(scalar),
            Setting::Sandbox(v) => v.as_ref().map(spec_yaml),
            Setting::Edits(v) => (!v).then(|| "false".into()),
            Setting::Approve(v) => v.then(|| "true".into()),
        }
    }

    fn apply(&self, n: &mut Node) {
        match self.clone() {
            Setting::Model(v) => n.model = v.unwrap_or_default(),
            Setting::Approval(v) => n.approval = v.unwrap_or_default(),
            Setting::Sandbox(v) => n.sandbox = v,
            Setting::Edits(v) => n.edits = v,
            Setting::Approve(v) => n.approve = v,
        }
    }
}

/// A string as a YAML value: plain when that's safe, else quoted.
pub fn scalar(s: &str) -> String {
    let plain = s.starts_with(|c: char| c.is_ascii_alphabetic())
        && !s.ends_with(':')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:@+".contains(c))
        && !["true", "false", "null", "yes", "no", "on", "off", "y", "n"].contains(&s.to_ascii_lowercase().as_str());
    // A JSON string is a YAML double-quoted one.
    if plain { s.to_string() } else { Value::from(s).to_string() }
}

pub fn list(v: &[String]) -> String {
    format!("[{}]", v.iter().map(|x| scalar(x)).collect::<Vec<_>>().join(", "))
}

fn spec_yaml(s: &Spec) -> String {
    let mut parts = vec![];
    if let Some(e) = s.enabled {
        parts.push(format!("enabled: {e}"));
    }
    if let Some(w) = &s.write {
        parts.push(format!("write: {}", list(w)));
    }
    if let Some(r) = &s.run {
        parts.push(format!("run: {}", list(r)));
    }
    match &s.network {
        Some(NetworkSpec::On(on)) => parts.push(format!("network: {on}")),
        Some(NetworkSpec::Only(v)) => parts.push(format!("network: {}", list(v))),
        None => {}
    }
    if parts.is_empty() { "{}".into() } else { format!("{{ {} }}", parts.join(", ")) }
}

/// Set a node's setting in its factory's file.
pub fn set_node(id: &str, node: &str, setting: &Setting) -> Result<(), String> {
    change_file(id, |text| with_setting(text, node, setting))
}

/// Change a factory's file (`change`: its text to the new one).
pub fn change_file(id: &str, change: impl FnOnce(&str) -> Result<String, String>) -> Result<(), String> {
    let path = factory_path(id)?;
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let new = change(&text).map_err(|e| format!("{id}.yaml: {e}"))?;
    if new == text {
        return Ok(());
    }
    std::fs::write(&path, new).map_err(|e| e.to_string())
}

/// The file's text with a node's setting changed, checked (see the module's notes).
pub fn with_setting(text: &str, node: &str, setting: &Setting) -> Result<String, String> {
    with_change(text, node, |n| !n.is_wait(), |n| setting.apply(n), |text, i| vec![edit(text, i, setting.key(), setting.yaml().as_deref())])
}

/// The file's text with something of a node changed. `has`: may this node
/// have it; `apply`: the change, to the node as read; `ways`: the new text,
/// one or more ways to write it (its node by number), the best one first.
pub fn with_change(
    text: &str,
    node: &str,
    has: impl Fn(&Node) -> bool,
    apply: impl Fn(&mut Node),
    ways: impl Fn(&str, usize) -> Vec<Option<String>>,
) -> Result<String, String> {
    let old = parse(text)?;
    let i = old.nodes.iter().position(|n| n.id == node).ok_or(format!("There's no node “{node}” in the file any more."))?;
    if !has(&old.nodes[i]) {
        return Err(format!("“{node}” is a wait node: it runs no agent, so it has no such settings."));
    }
    let mut want = old.clone();
    apply(&mut want.nodes[i]);
    if want == old {
        return Ok(text.to_string());
    }
    // Not a factory any more (approve taken from a loop that needs it): say why.
    check(&want)?;
    ways(text, i).into_iter().flatten().find(|new| parse(new).is_ok_and(|f| f == want)).ok_or_else(|| {
        format!("Paw can't change “{node}” safely, the way this file is written. Edit the file, or ask Paw Agent to.")
    })
}

pub fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// Nothing on this line but white space or a comment.
pub fn blank(line: &str) -> bool {
    let t = line.trim_start();
    t.is_empty() || t.starts_with('#')
}

fn is_dash(rest: &str) -> bool {
    rest == "-" || rest.starts_with("- ")
}

/// Set a key of item `i` of the top-level `nodes:` list. None: not written in a way this follows.
pub fn edit(text: &str, i: usize, key: &str, value: Option<&str>) -> Option<String> {
    edit_item(text, i, |lines, from, to, col, flow| {
        if flow {
            let item = edit_flow(&lines[from..to].join("\n"), col, key, value)?;
            lines.splice(from..to, item.split('\n').map(String::from));
            Some(())
        } else {
            edit_block(lines, from, to, col, key, value)
        }
    })
}

/// Find item `i` of `nodes:` and change its lines (`from..to`), its first key
/// (or its brace: `flow`) at column `col`.
pub fn edit_item(text: &str, i: usize, change: impl FnOnce(&mut Vec<String>, usize, usize, usize, bool) -> Option<()>) -> Option<String> {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let top = lines.iter().position(|l| l.strip_prefix("nodes").is_some_and(|r| r.trim_start().starts_with(':')))?;
    let first = (top + 1..lines.len()).find(|&n| !blank(&lines[n]))?;
    let at = indent(&lines[first]);
    // The list ends at the next key of the file.
    let end = (first..lines.len()).find(|&n| !blank(&lines[n]) && (indent(&lines[n]) < at || (indent(&lines[n]) == at && !is_dash(&lines[n][at..])))).unwrap_or(lines.len());
    let starts: Vec<usize> = (first..end).filter(|&n| !blank(&lines[n]) && indent(&lines[n]) == at && is_dash(&lines[n][at..])).collect();
    let from = *starts.get(i)?;
    let to = starts.get(i + 1).copied().unwrap_or(end);

    let after = &lines[from][at + 1..];
    let col = at + 1 + indent(after);
    let flow = after.trim_start().starts_with('{');
    change(&mut lines, from, to, col, flow)?;
    let mut out = lines.join(eol);
    if text.ends_with('\n') {
        out.push_str(eol);
    }
    Some(out)
}

/// The keys at column `col`, the first one on line `from`: (name, first line,
/// line after its value).
pub fn keys_of(lines: &[String], from: usize, to: usize, col: usize) -> Option<Vec<(String, usize, usize)>> {
    if lines[from].len() <= col {
        return None; // "-" on a line of its own
    }
    let mut keys: Vec<(String, usize, usize)> = vec![];
    for n in from..to {
        let l = &lines[n];
        if n != from && (blank(l) || indent(l) != col) {
            continue;
        }
        let Some((k, _)) = l.get(col..)?.split_once(':') else { continue };
        if !k.trim_end().chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        if let Some(last) = keys.last_mut() {
            last.2 = n;
        }
        keys.push((k.trim_end().to_string(), n, to));
    }
    // Comments and empty lines after a value belong to what follows (but a
    // `#` line inside a block of text is the text's).
    for k in &mut keys {
        let head = &lines[k.1][col..];
        let text = head[..head.len() - comment_of(head).len()].trim_end().rsplit(' ').next().is_some_and(|w| w.starts_with(['|', '>']) && w.len() <= 3);
        while k.2 > k.1 + 1 && blank(&lines[k.2 - 1]) && !(text && !lines[k.2 - 1].trim().is_empty() && indent(&lines[k.2 - 1]) > col) {
            k.2 -= 1;
        }
    }
    Some(keys)
}

/// Where a new key goes: after its title, or its id.
pub fn anchor(keys: &[(String, usize, usize)]) -> Option<usize> {
    Some(keys.iter().find(|k| k.0 == "title").or_else(|| keys.iter().find(|k| k.0 == "id"))?.2)
}

/// A node written over lines: `- id: a`, then its keys under `id`.
fn edit_block(lines: &mut Vec<String>, from: usize, to: usize, col: usize, key: &str, value: Option<&str>) -> Option<()> {
    let keys = keys_of(lines, from, to, col)?;
    let hit = keys.iter().find(|k| k.0 == key).cloned();
    match (hit, value) {
        (Some((_, a, b)), Some(v)) => {
            let comment = comment_of(&lines[a]).to_string();
            let line = format!("{}{key}: {v}{comment}", &lines[a][..col]);
            lines.splice(a..b, [line]);
        }
        (Some((_, a, b)), None) => {
            // The dash is on its line: the next key takes it over.
            if a == from {
                let next = keys.iter().find(|k| k.1 > a)?.1;
                lines[next] = format!("{}{}", &lines[a][..col], &lines[next][col..]);
            }
            lines.drain(a..b);
        }
        (None, Some(v)) => {
            lines.insert(anchor(&keys)?, format!("{}{key}: {v}", " ".repeat(col)));
        }
        (None, None) => {}
    }
    Some(())
}

/// The comment at the end of a line, with the space before it ("" if none).
pub fn comment_of(line: &str) -> &str {
    let (mut quote, mut prev) = (None, ' ');
    for (i, c) in line.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if (c == '"' || c == '\'') && " [{,".contains(prev) => quote = Some(c),
            None if c == '#' && prev == ' ' => return &line[line[..i].trim_end().len()..],
            None => {}
        }
        prev = c;
    }
    ""
}

/// A node written as `{ id: a, prompt: … }` (over one line or several), whose
/// brace is at byte `open`.
fn edit_flow(item: &str, open: usize, key: &str, value: Option<&str>) -> Option<String> {
    // Its entries, as byte ranges between the commas, and the closing brace.
    let mut entries: Vec<(usize, usize)> = vec![];
    let (mut depth, mut start, mut close) = (0, open + 1, None);
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut comment = false;
    let mut before = ' '; // the last character that isn't white space
    let mut prev = ' ';
    for (i, c) in item.char_indices().skip_while(|(i, _)| *i < open) {
        if comment {
            comment = c != '\n';
        } else if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if q == '"' && c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None; // ('' in single quotes closes and opens again)
                before = ' ';
            }
        } else {
            match c {
                '"' | '\'' if "{[,: ".contains(before) && (before != ' ' || prev == c) => quote = Some(c),
                '#' if prev.is_whitespace() => comment = true,
                '{' | '[' => depth += 1,
                '}' | ']' => {
                    depth -= 1;
                    if depth == 0 {
                        entries.push((start, i));
                        close = Some(i);
                        break;
                    }
                }
                ',' if depth == 1 => {
                    entries.push((start, i));
                    start = i + 1;
                }
                _ => {}
            }
            if !c.is_whitespace() && quote.is_none() && !comment {
                before = c;
            }
        }
        prev = c;
    }
    let close = close?;
    let name = |&(a, b): &(usize, usize)| item[a..b].split_once(':').map(|(k, _)| k.trim());
    let hit = entries.iter().position(|e| name(e) == Some(key));
    let mut out = item.to_string();
    match (hit, value) {
        (Some(n), Some(v)) => {
            let (a, b) = entries[n];
            let body = &item[a..b];
            let lead = body.len() - body.trim_start().len();
            let tail = body.trim_end().len();
            out.replace_range(a + lead..a + tail, &format!("{key}: {v}"));
        }
        (Some(n), None) => {
            let (a, b) = entries[n];
            // With the comma before it, or (the first one) the one after.
            if n > 0 {
                let keep = item[a..b].len() - item[a..b].trim_end().len();
                out.replace_range(a - 1..b - keep, "");
            } else {
                out.replace_range(a..(b + 1).min(close), "");
            }
        }
        (None, Some(v)) => {
            let n = entries.iter().position(|e| name(e) == Some("title")).or_else(|| entries.iter().position(|e| name(e) == Some("id")))?;
            let (a, b) = entries[n];
            out.insert_str(a + item[a..b].trim_end().len(), &format!(", {key}: {v}"));
        }
        (None, None) => {}
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn set(text: &str, node: &str, key: &str, value: Value) -> Result<String, String> {
        with_setting(text, node, &Setting::read(key, value)?)
    }

    const FILE: &str = r#"# My factory
name: Ship it
model: anthropic/claude-sonnet-5-5   # for all

nodes:
  # looks first
  - id: look
    title: Look: around
    prompt: >
      Read the logs. Say
      model: none of your business
    edits: false      # only reads

  - model: ollama/qwen3:8b   # local
    id: fix
    needs:
    - look
    sandbox:
      run: [git, "npm"]
      network: false
    prompt: Fix it.
    # the end of fix

  - { id: sum, needs: [look, fix], prompt: "Sum up, {all} of it: don't stop", edits: false }
  - id: gate
    wait: { approval: "Go?" }
repeat: false
"#;

    // FILE's title has ": " in it, which YAML doesn't take unquoted.
    fn file() -> String {
        FILE.replace("Look: around", "\"Look: around\"")
    }

    #[test]
    fn a_setting_is_added_changed_and_taken_out_in_place() {
        let f = file();
        let a = set(&f, "look", "model", json!("openrouter/z-ai/glm-5:free")).unwrap();
        assert_eq!(a, f.replace("around\"\n", "around\"\n    model: openrouter/z-ai/glm-5:free\n"), "after the title, and nothing else");
        assert_eq!(set(&a, "look", "model", Value::Null).unwrap(), f, "back to the default: the line goes");
        let b = set(&f, "fix", "model", json!("anthropic/claude-opus-5-5")).unwrap();
        assert_eq!(b, f.replace("ollama/qwen3:8b", "anthropic/claude-opus-5-5"), "its comment stays");
        let c = set(&f, "fix", "model", Value::Null).unwrap();
        assert_eq!(c, f.replace("  - model: ollama/qwen3:8b   # local\n    id: fix\n", "  - id: fix\n"), "the next key takes the dash");
        assert_eq!(set(&f, "look", "edits", json!(true)).unwrap(), f.replace("    edits: false      # only reads\n", ""));
        assert_eq!(set(&f, "look", "edits", json!(false)).unwrap(), f, "as it is: the file stays");
    }

    #[test]
    fn a_nodes_sandbox_is_written_on_one_line() {
        let f = file();
        let off = set(&f, "fix", "sandbox", json!({ "enabled": false })).unwrap();
        assert_eq!(off, f.replace("    sandbox:\n      run: [git, \"npm\"]\n      network: false\n", "    sandbox: { enabled: false }\n"));
        let gone = set(&f, "fix", "sandbox", Value::Null).unwrap();
        assert!(parse(&gone).unwrap().nodes[1].sandbox.is_none());
        let full = json!({ "enabled": true, "write": ["~/.cargo", "/My Files"], "run": ["git"], "network": ["git", "gh"] });
        let all = set(&f, "look", "sandbox", full).unwrap();
        assert!(all.contains("    sandbox: { enabled: true, write: [\"~/.cargo\", \"/My Files\"], run: [git], network: [git, gh] }\n"), "{all}");
        assert!(set(&f, "look", "sandbox", json!({ "run": ["/bin/ls"] })).unwrap_err().contains("name programs"));
        assert!(set(&f, "look", "sandbox", json!({ "enable": true })).is_err(), "an unknown key");
    }

    #[test]
    fn nodes_in_braces_are_changed_too() {
        let f = file();
        let a = set(&f, "sum", "approval", json!("ask")).unwrap();
        assert_eq!(a, f.replace("{ id: sum,", "{ id: sum, approval: ask,"));
        assert_eq!(set(&a, "sum", "approval", Value::Null).unwrap(), f);
        assert_eq!(set(&f, "sum", "edits", json!(true)).unwrap(), f.replace("stop\", edits: false }", "stop\" }"), "the last one");
        let first = "name: x\nnodes:\n  - { model: a/b, id: n, prompt: it's fine, really: yes }\n".replace(", really: yes", "");
        assert_eq!(set(&first, "n", "model", Value::Null).unwrap(), first.replace(" model: a/b,", ""));
        let over = "name: x\nnodes:\n  - { id: n,  # a, comment }\n      prompt: 'it''s, so',\n      approve: true }\n  - { id: m, prompt: p }\n";
        assert_eq!(set(over, "n", "approve", json!(false)).unwrap(), over.replace(",\n      approve: true }", " }"));
        assert_eq!(set(over, "m", "model", json!("a/b")).unwrap(), over.replace("id: m,", "id: m, model: a/b,"));
    }

    #[test]
    fn what_it_cant_change_safely_stays_as_it_is() {
        let f = file();
        assert!(set(&f, "gone", "model", json!("a/b")).unwrap_err().contains("no node"));
        assert!(set(&f, "gate", "model", json!("a/b")).unwrap_err().contains("wait node"));
        assert!(set(&f, "look", "model", json!("sonnet")).unwrap_err().contains("anthropic/sonnet"));
        assert!(set(&f, "look", "approval", json!("maybe")).unwrap_err().contains("isn't one of"));
        assert!(set(&f, "look", "prompt", json!("x")).is_err());
        assert!(set("name: x\nnodes: [{ id: a, prompt: p }]\n", "a", "model", json!("a/b")).unwrap_err().contains("Edit the file"));
        let l = "name: x\nnodes:\n  - id: a\n    prompt: p\n    approve: true\n    loop: { back_to: a }\n";
        assert!(set(l, "a", "approve", json!(false)).unwrap_err().contains("or approve: true"), "a loop you decide needs it");
    }

    #[test]
    fn other_ways_to_write_a_list() {
        let flush = "name: x\r\nnodes:\r\n- id: a\r\n  prompt: p\r\n-   id: b\r\n    prompt: p\r\ntrigger:\r\n  webhook: true\r\n";
        let a = set(flush, "b", "model", json!("a/b")).unwrap();
        assert_eq!(a, flush.replace("-   id: b\r\n", "-   id: b\r\n    model: a/b\r\n"), "no indent, and Windows line ends stay");
        let t = super::super::template("T", super::super::HERE);
        for key in ["research", "work", "review"] {
            let m = set(&t, key, "model", json!("a/b")).unwrap();
            assert_eq!(set(&m, key, "model", Value::Null).unwrap(), t);
        }
    }
}
