//! A copy of a factory of this computer that runs on Substrate: the same
//! nodes, without what only this computer has. The text is edited by hand, so
//! your comments and layout stay, and checked: the new text has to read back
//! as the factory it's meant to be.

use super::{check, parse, Factory, RunsOn, WaitKind};
use serde::Serialize;

/// What's different in the copy, to show before it's made.
#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct Notes {
    /// Left out: `folder`, `file` (its trigger watches one), `watch` (a command).
    pub dropped: Vec<&'static str>,
    /// Nothing starts it by itself any more.
    pub no_trigger: bool,
    /// Programs its prompts and commands name that the basic harness doesn't have.
    pub programs: Vec<String>,
    /// Ones only a Mac has.
    pub mac: Vec<String>,
}

const PROGRAMS: &[&str] = &[
    "gh", "node", "npm", "npx", "pnpm", "yarn", "bun", "deno", "cargo", "rustc", "docker", "kubectl", "helm", "terraform", "mvn", "gradle", "javac", "pip", "uv", "ruby", "bundle", "php", "composer", "dotnet",
];
const MAC: &[&str] = &["osascript", "xcodebuild", "xcrun", "swift", "codesign", "notarytool", "pbcopy", "pbpaste", "launchctl", "brew"];

/// Named as a program: at the start of a command, or in code quotes. A plain
/// word of a sentence (“bundle”, “say”) isn't one.
fn names(text: &str, program: &str) -> bool {
    text.match_indices(program).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + program.len()..].chars().next();
        let command = matches!(before, Some('`' | '(' | '|' | ';' | '&')) || text[..i].trim_end_matches(' ').ends_with(['|', ';', '&', '\n']) || text[..i].trim().is_empty();
        command && after.is_none_or(|c| c == ' ' || c == '`' || c == '\n')
    })
}

fn mentioned(f: &Factory, programs: &[&str]) -> Vec<String> {
    let commands = f.nodes.iter().filter_map(|n| match n.wait.as_ref()?.kind() {
        Ok(WaitKind::Command(c)) => Some(c),
        _ => None,
    });
    let texts: Vec<String> = f.nodes.iter().map(|n| n.prompt.clone()).chain(commands).collect();
    programs.iter().filter(|p| texts.iter().any(|t| names(t, p))).map(|p| p.to_string()).collect()
}

/// The lines of a key of the file itself: from its own to before the next
/// key's (with the comments above that one).
fn top_key(lines: &[String], key: &str) -> Option<(usize, usize)> {
    let is_key = |l: &str| l.starts_with(|c: char| c.is_ascii_alphabetic()) && l.contains(':');
    let a = lines.iter().position(|l| l.split_once(':').is_some_and(|(k, _)| k.trim_end() == key && is_key(l)))?;
    let mut b = (a + 1..lines.len()).find(|&n| is_key(&lines[n])).unwrap_or(lines.len());
    while b > a + 1 && (lines[b - 1].trim().is_empty() || lines[b - 1].starts_with('#')) {
        b -= 1;
    }
    Some((a, b))
}

/// The copy's text, called `name`, and what's different in it.
pub fn copy(text: &str, name: &str) -> Result<(String, Notes), String> {
    let was = parse(text)?;
    if was.runs_on == RunsOn::Substrate {
        return Err("It runs on Substrate already.".into());
    }
    let mut want = was.clone();
    want.name = name.to_string();
    want.runs_on = RunsOn::Substrate;
    if want.harness.is_none() {
        want.harness = Some(super::Harness { uses: Some(super::harness::BASIC.into()), ..Default::default() });
    }
    let mut notes = Notes { programs: mentioned(&was, PROGRAMS), mac: mentioned(&was, MAC), ..Notes::default() };
    if !want.folder.trim().is_empty() {
        notes.dropped.push("folder");
    }
    want.folder = String::new();
    // What a trigger there can't be; a command's `every` and `fires` go with it.
    let mut gone: Vec<&str> = vec![];
    if let Some(t) = &mut want.trigger {
        if t.file.take().is_some() {
            notes.dropped.push("file");
            gone.push("file");
        }
        if t.watch.take().is_some() {
            notes.dropped.push("watch");
            (t.every, t.fires) = (None, None);
            gone.extend(["watch", "every", "fires"]);
        }
        if t.every.is_none() && t.at.is_none() && t.topic.is_none() && super::webhook_secret(t).is_none() {
            want.trigger = None;
        }
    }
    notes.no_trigger = was.trigger.is_some() && want.trigger.is_none();
    check(&want)?;

    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    if !gone.is_empty() {
        let (a, b) = top_key(&lines, "trigger").ok_or("its trigger isn't where Paw looks for it")?;
        if want.trigger.is_none() {
            lines.drain(a..b);
        } else {
            let col = lines[a + 1..b].iter().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#')).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
            let mut skip = false;
            let mut kept = vec![];
            for l in lines.drain(a..b).collect::<Vec<_>>() {
                let deep = l.len() - l.trim_start().len();
                if deep == col && col > 0 && !l.trim_start().starts_with('#') {
                    skip = l.trim_start().split_once(':').is_some_and(|(k, _)| gone.contains(&k.trim_end()));
                }
                if !skip || l.trim().is_empty() {
                    kept.push(l);
                }
            }
            lines.splice(a..a, kept);
        }
    }
    let mut new = vec!["runs_on: substrate".to_string()];
    if was.harness.is_none() {
        new.push(format!("harness: {}", super::harness::BASIC));
    }
    match top_key(&lines, "folder") {
        Some((a, b)) => drop(lines.splice(a..b, new)),
        None => {
            let (_, b) = top_key(&lines, "description").or_else(|| top_key(&lines, "name")).ok_or("it has no name")?;
            lines.splice(b..b, new);
        }
    }
    let (a, b) = top_key(&lines, "name").ok_or("it has no name")?;
    lines.splice(a..b, [format!("name: {}", serde_json::Value::from(name))]);
    let out = lines.join("\n") + "\n";
    if parse(&out).ok().as_ref() != Some(&want) {
        return Err("Paw can't make the copy safely, the way this file is written. Make a factory with runs_on: substrate, or ask Paw Agent to.".into());
    }
    Ok((out, notes))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCAL: &str = "# Ships things.\nname: Ship it\ndescription: Ships.\nfolder: ~/code   # mine\nparallel: 3\n\ntrigger:\n  # the inbox\n  file: ~/in.md\n  webhook: true\n\n# the nodes\nnodes:\n  - id: a\n    prompt: |\n      Say hello. Run `gh pr create`, then:\n      osascript -e 'beep'\n  - id: w   # checks\n    needs: [a]\n    wait: gh pr checks\n";

    #[test]
    fn a_copy_without_what_only_this_computer_has() {
        let (t, n) = copy(LOCAL, "Ship it on Substrate").unwrap();
        assert_eq!(n, Notes { dropped: vec!["folder", "file"], no_trigger: false, programs: vec!["gh".into()], mac: vec!["osascript".into()] });
        assert!(t.starts_with("# Ships things.\nname: \"Ship it on Substrate\"\ndescription: Ships.\nruns_on: substrate\nharness: basic\nparallel: 3\n"), "{t}");
        assert!(t.contains("trigger:\n  # the inbox\n  webhook: true\n\n# the nodes\nnodes:"), "{t}");
        assert!(copy(&t, "again").unwrap_err().contains("already"));
        // Only a file started it: nothing does now.
        let (t, n) = copy(&LOCAL.replace("  webhook: true\n", ""), "X").unwrap();
        assert!(n.no_trigger && !t.contains("trigger"), "{t}");
        // A harness it had stays; a command's own `every` goes with it.
        let (t, _) = copy("name: x\nharness: { packages: [jq] }\ntrigger: { watch: 'true', every: 1m }\nnodes:\n- { id: a, prompt: p }\n", "y").unwrap();
        assert_eq!(t, "name: \"y\"\nruns_on: substrate\nharness: { packages: [jq] }\nnodes:\n- { id: a, prompt: p }\n");
        let (t, _) = copy("name: x\ntrigger:\n    watch: |\n      a: b\n    every: 1m\n    at: '09:00'\nnodes:\n- { id: a, prompt: p }\n", "y").unwrap();
        assert!(t.contains("trigger:\n    at: '09:00'\nnodes:"), "{t}");
    }

    #[test]
    fn what_cant_be_there_is_said() {
        if crate::paw_agent::OWN_FOLDERS {
            return; // the app's rule; the operator's is another
        }
        let e = copy("name: x\nnodes:\n- { id: a, wait: { file: ~/x } }\n", "y").unwrap_err();
        assert!(e.contains("“a” waits for a file"), "{e}");
    }

    #[test]
    fn a_program_is_told_from_a_word() {
        for yes in ["gh pr view", "Use `gh`.", "cd x && gh pr", "a | gh", "first\ngh x"] {
            assert!(names(yes, "gh"), "{yes}");
        }
        for no in ["the gh tool", "ghost", "`ghx`", "high"] {
            assert!(!names(no, "gh"), "{no}");
        }
    }
}
