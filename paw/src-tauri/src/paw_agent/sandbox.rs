//! Paw Agent's sandbox: what its commands and file changes may touch.
//!
//! A policy says where it may write (the project folder, always, plus the
//! folders listed), which programs its commands may start (any, or only the
//! ones listed) and whether they reach the network (always, never, or only
//! the listed programs). Settings › Sandbox holds the default; a tab can turn
//! it off or allow more programs, a factory can bring its own (`sandbox:` in
//! its file), and a project can make it stricter (`.paw/sandbox.yaml`).
//!
//! Commands run under macOS's sandbox (`sandbox-exec` with a profile Paw
//! writes before each command, so the network can be allowed per command);
//! file changes by Paw Agent's own tools are checked against the same folders.
//!
//! On Linux they run under bubblewrap instead (see `linux`): the system
//! read-only but for the same folders, a network namespace of their own when
//! the network is off, and Landlock's execute rules for "only these programs".
//! Before a command runs, Paw checks the programs it names, so a blocked one
//! is reported plainly (and can be allowed) instead of failing obscurely.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// A first list of programs for "only these programs": common development
/// tools and the small shell utilities scripts use.
pub const STARTER: &[&str] = &[
    "git", "gh", "npm", "npx", "node", "pnpm", "yarn", "bun", "deno", "cargo", "rustc", "rustup", "make", "cmake", "python3", "python",
    "pip3", "pip", "uv", "go", "swift", "swiftc", "xcodebuild", "xcrun", "java", "javac", "mvn", "gradle", "ls", "cat", "head", "tail",
    "grep", "rg", "sed", "awk", "find", "wc", "sort", "uniq", "cut", "tr", "diff", "mkdir", "cp", "mv", "rm", "rmdir", "touch", "ln", "chmod",
    "echo", "printf", "pwd", "which", "env", "dirname", "basename", "realpath", "date", "tee", "xargs", "test", "true", "false", "sleep",
    "tar", "gzip", "gunzip", "unzip", "zip", "jq", "file", "stat", "du", "df",
];

/// Shells and helpers a command always needs to start at all.
const ALWAYS: &[&str] = if cfg!(target_os = "macos") {
    &["sh", "bash", "zsh", "dash", "env", "xcrun", "xcode-select", "sandbox-exec"]
} else {
    &["sh", "bash", "zsh", "dash", "env"]
};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Policy {
    /// Sandbox on.
    pub enabled: bool,
    /// Folders it may write besides the project folder (and its session's
    /// scripts, a factory run's files and temp, which it always may).
    pub write: Vec<String>,
    /// Any program may run; else only `programs`.
    pub any_program: bool,
    pub programs: Vec<String>,
    /// "on", "off", or "listed" (only `network_programs`).
    pub network: String,
    pub network_programs: Vec<String>,
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            enabled: false,
            write: vec![],
            any_program: true,
            programs: STARTER.iter().map(|s| s.to_string()).collect(),
            network: "on".into(),
            network_programs: ["git", "gh", "npm", "npx", "pnpm", "yarn", "cargo", "pip3", "pip", "uv", "go"].iter().map(|s| s.to_string()).collect(),
        }
    }
}

/// A sandbox section in a factory's file or a project's `.paw/sandbox.yaml`:
/// only what it says (a factory's turns the sandbox on unless `enabled: false`).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub write: Option<Vec<String>>,
    /// Only these programs.
    #[serde(default)]
    pub run: Option<Vec<String>>,
    /// `true`, `false`, or a list of programs that may use it.
    #[serde(default)]
    pub network: Option<NetworkSpec>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum NetworkSpec {
    On(bool),
    Only(Vec<String>),
}

impl Spec {
    /// The check for a factory's file.
    pub fn check(&self) -> Result<(), String> {
        let bad = |v: &[String]| v.iter().find(|p| p.trim().is_empty() || p.contains('/') || p.contains(char::is_whitespace)).cloned();
        if let Some(p) = self.run.as_deref().and_then(bad) {
            return Err(format!("its sandbox's run list has “{p}”: name programs (git, npm), not paths or commands."));
        }
        if let Some(NetworkSpec::Only(v)) = &self.network {
            if let Some(p) = bad(v) {
                return Err(format!("its sandbox's network list has “{p}”: name programs (git, npm)."));
            }
        }
        Ok(())
    }

    /// A factory's sandbox: Settings' policy with this applied (on, unless it says otherwise).
    pub fn over(&self, base: &Policy) -> Policy {
        let mut p = base.clone();
        p.enabled = self.enabled.unwrap_or(true);
        if let Some(w) = &self.write {
            p.write = w.clone();
        }
        if let Some(r) = &self.run {
            p.any_program = false;
            p.programs = r.clone();
        }
        match &self.network {
            Some(NetworkSpec::On(on)) => p.network = if *on { "on" } else { "off" }.into(),
            Some(NetworkSpec::Only(v)) => {
                p.network = "listed".into();
                p.network_programs = v.clone();
            }
            None => {}
        }
        p
    }
}

fn level(network: &str) -> u8 {
    match network {
        "off" => 0,
        "listed" => 1,
        _ => 2,
    }
}

/// A project's rules on top of a policy: whichever is stricter wins.
pub fn tighten(p: &Policy, project: &Spec) -> Policy {
    let mut out = p.clone();
    if project.enabled != Some(false) {
        out.enabled = true;
    }
    if let Some(w) = &project.write {
        out.write.retain(|x| w.contains(x));
    }
    if let Some(r) = &project.run {
        out.programs = if out.any_program { r.clone() } else { out.programs.iter().filter(|x| r.contains(x)).cloned().collect() };
        out.any_program = false;
    }
    if let Some(n) = &project.network {
        let (theirs, list) = match n {
            NetworkSpec::On(true) => ("on", None),
            NetworkSpec::On(false) => ("off", None),
            NetworkSpec::Only(v) => ("listed", Some(v)),
        };
        if level(theirs) < level(&out.network) {
            out.network = theirs.into();
            if let Some(v) = list {
                out.network_programs = v.clone();
            }
        } else if theirs == "listed" && out.network == "listed" {
            let v = list.unwrap();
            out.network_programs.retain(|x| v.contains(x));
        }
    }
    out
}

/// A project's own rules, if it has `.paw/sandbox.yaml`.
pub fn project_spec(folder: &Path) -> Option<Spec> {
    let text = std::fs::read_to_string(folder.join(".paw").join("sandbox.yaml")).ok()?;
    serde_yaml::from_str(&text).ok()
}

/// Settings' policy (Settings › Sandbox).
pub fn from_settings() -> Policy {
    crate::paths::home()
        .and_then(|h| std::fs::read_to_string(h.join("settings.json")).ok())
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("sandbox").cloned())
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

/// The policy a session in `folder` gets: `asked` (a tab's or a factory's,
/// else Settings'), made stricter by the project's file. None: no sandbox.
pub fn effective(asked: Option<Policy>, folder: &Path) -> Option<Policy> {
    let base = asked.unwrap_or_else(from_settings);
    let p = match project_spec(folder) {
        Some(spec) => tighten(&base, &spec),
        None => base,
    };
    p.enabled.then_some(p)
}

/// The programs a shell line starts, by name: the first word of each
/// command (after variable assignments, and through `env`, `command`,
/// `exec`, `nohup`, `time`, `xargs`, `sudo`). Shell keywords and builtins
/// that start nothing are left out. A rough reading: the sandbox's profile
/// stops what it misses.
pub fn programs_in(line: &str) -> Vec<String> {
    // Keywords before a command: the command comes after them.
    const BEFORE: &[&str] = &["if", "then", "else", "elif", "do", "while", "until", "!", "{"];
    const SKIP: &[&str] = &[
        "fi", "for", "in", "done", "case", "esac", "function", "}", "[[", "]]",
        "cd", "export", "set", "unset", "read", "exit", "return", "source", ".", "alias", "local", "shift", "trap", "wait", "eval", "[", ":",
        "pushd", "popd", "type", "hash", "ulimit", "umask", "declare", "typeset",
    ];
    const THROUGH: &[&str] = &["env", "command", "exec", "nohup", "time", "xargs", "sudo", "nice"];
    let mut out: Vec<String> = vec![];
    let mut s = line.replace("$(", "\n").replace('`', "\n").replace("<(", "\n");
    for sep in ["||", "&&", "|", ";", "&", "(", ")"] {
        s = s.replace(sep, "\n");
    }
    for seg in s.lines() {
        let mut words = seg.split_whitespace().map(|w| w.trim_matches(|c| c == '"' || c == '\''));
        while let Some(w) = words.next() {
            if w.is_empty() || (w.contains('=') && !w.starts_with('=') && !w.contains('/')) {
                continue; // VAR=value
            }
            if w.starts_with('>') || w.starts_with('<') || w.chars().next().is_some_and(|c| c.is_ascii_digit()) && w.contains('>') {
                break;
            }
            let name = w.rsplit('/').next().unwrap_or(w).to_string();
            if BEFORE.contains(&name.as_str()) {
                continue;
            }
            if SKIP.contains(&name.as_str()) {
                break;
            }
            if !out.contains(&name) {
                out.push(name.clone());
            }
            if THROUGH.contains(&name.as_str()) {
                // The next word that isn't an option is the program it starts.
                for n in words.by_ref() {
                    if n.starts_with('-') || n.contains('=') {
                        continue;
                    }
                    let n = n.rsplit('/').next().unwrap_or(n).to_string();
                    if !out.contains(&n) {
                        out.push(n);
                    }
                    break;
                }
            }
            break;
        }
    }
    out
}

/// What the sandbox says about a command: a program that may not run, or
/// whether the command may use the network.
#[derive(Debug, PartialEq)]
pub enum Verdict {
    Run { network: bool },
    Blocked { program: String },
}

pub fn check(p: &Policy, line: &str) -> Verdict {
    let progs = programs_in(line);
    if !p.any_program {
        if let Some(prog) = progs.iter().find(|x| !ALWAYS.contains(&x.as_str()) && !p.programs.contains(x)) {
            return Verdict::Blocked { program: prog.clone() };
        }
    }
    let network = match p.network.as_str() {
        "off" => false,
        "listed" => {
            // Every program it names is allowed the network (a bare shell line names none: no network).
            let named: Vec<&String> = progs.iter().filter(|x| !ALWAYS.contains(&x.as_str())).collect();
            !named.is_empty() && named.iter().all(|x| p.network_programs.contains(x))
        }
        _ => true,
    };
    Verdict::Run { network }
}

/// The folders it may write: the project folder, the extra ones, and those
/// Paw always gives it (its scripts, a run's shared files, temp).
pub fn roots(p: &Policy, folder: &Path, also: &[PathBuf]) -> Vec<PathBuf> {
    let mut r = vec![folder.to_path_buf()];
    r.extend(p.write.iter().filter(|w| !w.trim().is_empty()).map(|w| crate::agents::expand_home(w.trim())));
    r.extend(also.iter().cloned());
    let temp: &[&str] = if cfg!(target_os = "macos") { &["/private/tmp", "/private/var/folders", "/tmp"] } else { &["/tmp", "/var/tmp"] };
    for t in temp {
        r.push(PathBuf::from(t));
    }
    if let Ok(t) = std::env::var("TMPDIR") {
        r.push(PathBuf::from(t));
    }
    r.iter().map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone())).collect()
}

/// May a file tool change `path`? (The path need not exist yet.)
pub fn may_write(roots: &[PathBuf], path: &Path) -> bool {
    // Resolve what exists of the path, so `..` and symlinks can't step out.
    let mut probe = path.to_path_buf();
    let mut rest = vec![];
    let real = loop {
        if let Ok(r) = std::fs::canonicalize(&probe) {
            break rest.iter().rev().fold(r, |acc: PathBuf, part: &std::ffi::OsString| acc.join(part));
        }
        match (probe.file_name().map(|f| f.to_os_string()), probe.parent().map(Path::to_path_buf)) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                probe = parent;
            }
            _ => break path.to_path_buf(),
        }
    };
    roots.iter().any(|r| real.starts_with(r))
}

fn quote(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"")
}

/// The macOS sandbox profile for one command.
pub fn profile(p: &Policy, roots: &[PathBuf], network: bool) -> String {
    let mut s = String::from("(version 1)\n(allow default)\n(deny file-write*)\n(allow file-write*\n");
    for r in roots {
        s.push_str(&format!("  (subpath \"{}\")\n", quote(r)));
    }
    s.push_str("  (literal \"/dev/null\") (literal \"/dev/zero\") (regex #\"^/dev/(tty|fd/|ptmx|ttys)\"))\n");
    if !network {
        s.push_str("(deny network*)\n(allow network* (local unix-socket) (remote unix-socket) (remote ip \"localhost:*\"))\n");
    }
    if !p.any_program {
        let names: Vec<String> = p.programs.iter().map(String::as_str).chain(ALWAYS.iter().copied()).filter(|n| !n.is_empty()).map(regex::escape).collect();
        // The program by its name anywhere (Homebrew, Xcode's tools, shims), and its helpers (git-remote-https).
        // (macOS's sandbox reads [^/] but not every bracket range.)
        s.push_str(&format!("(deny process-exec)\n(allow process-exec (regex #\"/({})(-[^/]+)?$\"))\n", names.join("|").replace('"', "")));
    }
    s
}

/// Where a session's profile is written before each command.
pub fn profile_path(session_dir: Option<&Path>, id: u32) -> PathBuf {
    let name = if cfg!(target_os = "macos") { "sandbox.sb" } else { "sandbox.json" };
    match session_dir {
        Some(d) => d.join(name),
        None => std::env::temp_dir().join(format!("paw-sandbox-{id}-{name}")),
    }
}

/// Write the sandbox's rules for the next command: macOS's profile, or the
/// settings Paw's bubblewrap helper reads on Linux.
pub fn write_profile(path: &Path, p: &Policy, roots: &[PathBuf], network: bool) -> std::io::Result<()> {
    if cfg!(target_os = "macos") {
        std::fs::write(path, profile(p, roots, network))
    } else {
        let rules = Rules { write: roots.to_vec(), network, programs: (!p.any_program).then(|| p.programs.clone()) };
        std::fs::write(path, serde_json::to_vec(&rules).unwrap_or_default())
    }
}

/// What every command is started through: `sandbox-exec -f <profile>`, or on
/// Linux Paw itself as the helper that starts bubblewrap.
pub fn wrapper(path: &Path) -> Vec<std::ffi::OsString> {
    #[cfg(target_os = "linux")]
    {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("paw"));
        vec![exe.into(), linux::HELPER.into(), path.into()]
    }
    #[cfg(not(target_os = "linux"))]
    {
        vec!["/usr/bin/sandbox-exec".into(), "-f".into(), path.into()]
    }
}

/// Can the sandbox run commands here? Err says plainly why not (bubblewrap
/// missing, user namespaces not allowed, no Landlock for "only these programs").
pub fn ready(p: &Policy) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return linux::ready(!p.any_program);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = p;
        Ok(())
    }
}

/// One command's rules for the Linux helper.
#[derive(Serialize, Deserialize, Debug, Default, PartialEq)]
pub struct Rules {
    /// Folders it may write.
    pub write: Vec<PathBuf>,
    pub network: bool,
    /// Only these programs (by name); None: any.
    pub programs: Option<Vec<String>>,
}

/// What Paw Agent is told about its sandbox.
pub fn describe(p: &Policy, roots: &[PathBuf]) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let show = |r: &PathBuf| {
        let s = r.to_string_lossy().to_string();
        if !home.is_empty() && s.starts_with(&home) { format!("~{}", &s[home.len()..]) } else { s }
    };
    let places: Vec<String> = roots.iter().filter(|r| !r.starts_with("/private/var/folders") && !r.starts_with("/private/tmp") && !r.starts_with("/tmp")).map(show).collect();
    let programs = if p.any_program { "any program".to_string() } else { format!("only these programs: {}", p.programs.join(", ")) };
    let network = match p.network.as_str() {
        "off" => "no network access".to_string(),
        "listed" => format!("network access only for {}", p.network_programs.join(", ")),
        _ => "network access".to_string(),
    };
    format!(
        "You work in a sandbox. Your commands and file changes may only change files in: {} (and temp). Your commands may run {programs}, with {network}. \
         If the sandbox blocks something you need, don't try to get around it: tell the user what was blocked and why it's needed, so they can allow it.",
        places.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn only(programs: &[&str], network: &str, net_programs: &[&str]) -> Policy {
        Policy {
            enabled: true,
            any_program: false,
            programs: programs.iter().map(|s| s.to_string()).collect(),
            network: network.into(),
            network_programs: net_programs.iter().map(|s| s.to_string()).collect(),
            ..Policy::default()
        }
    }

    #[test]
    fn the_programs_of_a_shell_line() {
        assert_eq!(programs_in("git status -sb | head -5"), ["git", "head"]);
        assert_eq!(programs_in("cd sub && FOO=1 npm test; echo done"), ["npm", "echo"]);
        assert_eq!(programs_in("env NODE_ENV=x node build.js"), ["env", "node"]);
        assert_eq!(programs_in("echo $(curl -s x) > out.txt"), ["echo", "curl"]);
        assert_eq!(programs_in("/opt/homebrew/bin/rg foo src"), ["rg"]);
        assert_eq!(programs_in("find . -name '*.rs' | xargs -n1 wc -l"), ["find", "xargs", "wc"]);
        assert_eq!(programs_in("if test -f a; then cat a; fi"), ["test", "cat"]);
    }

    #[test]
    fn programs_and_network_are_checked() {
        let p = only(&["git", "gh", "ls"], "listed", &["git", "gh"]);
        assert_eq!(check(&p, "git push origin main"), Verdict::Run { network: true });
        assert_eq!(check(&p, "git status | ls"), Verdict::Run { network: false }, "ls isn't on the network list");
        assert_eq!(check(&p, "curl https://x"), Verdict::Blocked { program: "curl".into() });
        assert_eq!(check(&p, "sh -c 'git log'"), Verdict::Run { network: false }, "shells always start");
        let any = Policy { enabled: true, network: "off".into(), ..Policy::default() };
        assert_eq!(check(&any, "curl https://x"), Verdict::Run { network: false });
    }

    #[test]
    fn a_project_makes_it_stricter_never_looser() {
        let tab = Policy { enabled: false, write: vec!["~/.cargo".into(), "~/.npm".into()], ..Policy::default() };
        let project: Spec = serde_yaml::from_str("write: [\"~/.npm\"]\nrun: [git, npm]\nnetwork: [git]\n").unwrap();
        let p = tighten(&tab, &project);
        assert!(p.enabled, "a project's file turns it on");
        assert_eq!(p.write, ["~/.npm"]);
        assert_eq!((p.any_program, p.programs.clone()), (false, vec!["git".to_string(), "npm".to_string()]));
        assert_eq!((p.network.as_str(), p.network_programs.clone()), ("listed", vec!["git".to_string()]));
        let off = tighten(&p, &serde_yaml::from_str("network: false\n").unwrap());
        assert_eq!(off.network, "off");
        let open = tighten(&off, &serde_yaml::from_str("network: true\nrun: [git, npm, curl]\n").unwrap());
        assert_eq!(open.network, "off", "a project can't loosen it");
        assert_eq!(open.programs, ["git", "npm"], "nor add programs");
    }

    #[test]
    fn a_factorys_section_turns_it_on_over_settings() {
        let spec: Spec = serde_yaml::from_str("run: [git, gh]\nnetwork: [gh]\n").unwrap();
        let p = spec.over(&Policy::default());
        assert!(p.enabled && !p.any_program);
        assert_eq!(p.network_programs, ["gh"]);
        assert!(serde_yaml::from_str::<Spec>("run: [\"/usr/bin/curl\"]\n").unwrap().check().is_err());
        assert!(!serde_yaml::from_str::<Spec>("enabled: false\n").unwrap().over(&Policy::default()).enabled);
    }

    #[test]
    fn writes_stay_in_the_roots() {
        let base = std::env::temp_dir().join(format!("paw-sb-{}", std::process::id()));
        std::fs::create_dir_all(base.join("proj/src")).unwrap();
        let roots = vec![std::fs::canonicalize(base.join("proj")).unwrap()];
        assert!(may_write(&roots, &base.join("proj/src/new.rs")), "a new file inside");
        assert!(!may_write(&roots, &base.join("proj/../outside.txt")), "no stepping out with ..");
        assert!(!may_write(&roots, Path::new("/etc/hosts")));
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn the_profile_says_what_the_policy_says() {
        let p = only(&["git"], "off", &[]);
        let prof = profile(&p, &[PathBuf::from("/work/app")], false);
        assert!(prof.contains("(subpath \"/work/app\")"));
        assert!(prof.contains("(deny network*)"));
        assert!(prof.contains("(deny process-exec)") && prof.contains("git"));
        let open = profile(&Policy { enabled: true, ..Policy::default() }, &[], true);
        assert!(!open.contains("deny network") && !open.contains("process-exec"));
    }
}

/// The sandbox on Linux: Paw starts each command through itself
/// (`paw --paw-sandbox <rules> <command…>`), which starts bubblewrap with the
/// system read-only, the allowed folders writable and, when the network is
/// off, a network of its own (no interfaces but its own loopback). For "only
/// these programs", bubblewrap starts Paw again inside (`--paw-sandbox-exec`),
/// which allows only those programs to be executed (Landlock) and starts the
/// command.
#[cfg(target_os = "linux")]
pub mod linux {
    use super::{Rules, ALWAYS};
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    pub const HELPER: &str = "--paw-sandbox";
    const INNER: &str = "--paw-sandbox-exec";

    /// What `bwrap` is started with for a command (after `bwrap`).
    pub fn bwrap_args(rules: &Rules, exe: &Path, rules_path: &Path, command: &[OsString]) -> Vec<OsString> {
        let mut a: Vec<OsString> = ["--die-with-parent", "--ro-bind", "/", "/", "--dev", "/dev"].iter().map(OsString::from).collect();
        let mut seen: Vec<&PathBuf> = vec![];
        for w in &rules.write {
            if w.as_os_str().is_empty() || seen.contains(&w) || !w.exists() || w == Path::new("/") {
                continue;
            }
            seen.push(w);
            a.extend([OsString::from("--bind"), w.into(), w.into()]);
        }
        if !rules.network {
            a.push("--unshare-net".into());
        }
        a.push("--".into());
        if rules.programs.is_some() {
            a.extend([exe.into(), OsString::from(INNER), rules_path.into()]);
        }
        a.extend(command.iter().cloned());
        a
    }

    /// `paw --paw-sandbox …` and `paw --paw-sandbox-exec …`: run as the
    /// helper (never returns when the command starts). None: not a helper call.
    pub fn helper(args: &[OsString]) -> Option<i32> {
        let which = args.get(1)?.to_str()?;
        if which != HELPER && which != INNER {
            return None;
        }
        let (Some(rules_path), command) = (args.get(2), args.get(3..).unwrap_or_default()) else {
            eprintln!("paw: {which} needs its rules and a command");
            return Some(2);
        };
        if command.is_empty() {
            eprintln!("paw: {which} needs a command");
            return Some(2);
        }
        let rules: Rules = match std::fs::read(rules_path).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
            Some(r) => r,
            None => {
                eprintln!("Paw's sandbox: couldn't read its rules ({})", Path::new(rules_path).display());
                return Some(126);
            }
        };
        let err = if which == HELPER {
            let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from(&args[0]));
            let Some(bwrap) = find_bwrap() else {
                eprintln!("{}", MISSING);
                return Some(127);
            };
            exec(std::process::Command::new(bwrap).args(bwrap_args(&rules, &exe, Path::new(rules_path), command)))
        } else {
            if let Err(e) = restrict_exec(rules.programs.as_deref().unwrap_or_default()) {
                eprintln!("Paw's sandbox couldn't limit the programs this command may run, so it didn't run it: {e}");
                return Some(126);
            }
            exec(std::process::Command::new(&command[0]).args(&command[1..]))
        };
        eprintln!("Paw's sandbox couldn't start {}: {err}", Path::new(&command[0]).display());
        Some(if err.kind() == std::io::ErrorKind::NotFound { 127 } else { 126 })
    }

    fn exec(cmd: &mut std::process::Command) -> std::io::Error {
        use std::os::unix::process::CommandExt;
        cmd.exec()
    }

    const MISSING: &str = "Paw's sandbox needs bubblewrap (bwrap), which isn't installed. Install it (on Ubuntu: sudo apt install bubblewrap), or turn the sandbox off for this tab.";

    fn find_bwrap() -> Option<PathBuf> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        ["/usr/bin".into(), "/bin".into()]
            .into_iter()
            .chain(std::env::split_paths(&path))
            .map(|d: PathBuf| d.join("bwrap"))
            .find(|p| p.is_file())
    }

    /// Does bubblewrap work here (and Landlock, for "only these programs")?
    /// A working answer is kept; a failing one is asked again next time, so
    /// installing bubblewrap helps without restarting Paw.
    pub fn ready(programs: bool) -> Result<(), String> {
        use std::sync::atomic::{AtomicBool, Ordering};
        static BWRAP_OK: AtomicBool = AtomicBool::new(false);
        if !BWRAP_OK.load(Ordering::Relaxed) {
            probe_bwrap()?;
            BWRAP_OK.store(true, Ordering::Relaxed);
        }
        if programs {
            landlock_ready()?;
        }
        Ok(())
    }

    fn probe_bwrap() -> Result<(), String> {
        let bwrap = find_bwrap().ok_or_else(|| MISSING.to_string())?;
        let out = std::process::Command::new(&bwrap)
            .args(["--die-with-parent", "--ro-bind", "/", "/", "--dev", "/dev", "--unshare-net", "--", "true"])
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("Paw's sandbox couldn't start bubblewrap ({}): {e}", bwrap.display()))?;
        if out.status.success() {
            return Ok(());
        }
        let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(explain_bwrap(&why))
    }

    /// bubblewrap's complaint, said plainly.
    pub fn explain_bwrap(stderr: &str) -> String {
        let l = stderr.to_ascii_lowercase();
        if l.contains("permission denied") || l.contains("operation not permitted") || l.contains("no permissions") || l.contains("namespace") {
            let apparmor = std::fs::read_to_string("/proc/sys/kernel/apparmor_restrict_unprivileged_userns").is_ok_and(|v| v.trim() == "1");
            let why = if apparmor {
                "this system's AppArmor doesn't let programs create user namespaces (Ubuntu 24.04: kernel.apparmor_restrict_unprivileged_userns = 1). \
                 Ubuntu comes with an AppArmor profile that allows it for bubblewrap; turn it on with \
                 sudo cp /usr/share/apparmor/extra-profiles/bwrap-userns-restrict /etc/apparmor.d/ && sudo apparmor_parser -r /etc/apparmor.d/bwrap-userns-restrict"
            } else {
                "this system doesn't let programs create user namespaces (kernel.unprivileged_userns_clone or user.max_user_namespaces), \
                 or Paw itself runs in a container that doesn't"
            };
            format!("Paw's sandbox can't start: bubblewrap couldn't set up its namespaces ({stderr}), because {why}. Until then, commands can't run in the sandbox; turn it off for this tab to run them without it.")
        } else {
            format!("Paw's sandbox can't start: bubblewrap failed ({stderr}). Until that's fixed, commands can't run in the sandbox; turn it off for this tab to run them without it.")
        }
    }

    fn landlock_ready() -> Result<(), String> {
        use landlock::{Access, AccessFs, CompatLevel, Compatible, Ruleset, RulesetAttr, ABI};
        Ruleset::default()
            .set_compatibility(CompatLevel::HardRequirement)
            .handle_access(AccessFs::from_all(ABI::V1) & AccessFs::Execute)
            .and_then(|r| r.create())
            .map(|_| ())
            .map_err(|e| {
                format!(
                    "Paw's sandbox can't keep commands to “only these programs” here: that needs Landlock (Linux 5.13 or later, with Landlock on), and this system doesn't have it ({e}). \
                     Choose “any program” in Settings › Sandbox, or turn the sandbox off for this tab."
                )
            })
    }

    /// Allow only these programs (and the shells, and their helpers named
    /// `<program>-…`) to be executed from now on, in this process and every
    /// one it starts.
    fn restrict_exec(programs: &[String]) -> Result<(), String> {
        use landlock::{Access, AccessFs, CompatLevel, Compatible, PathBeneath, PathFd, Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetStatus, ABI};
        let exec = AccessFs::from_all(ABI::V1) & AccessFs::Execute;
        let mut ruleset = Ruleset::default()
            .set_compatibility(CompatLevel::HardRequirement)
            .handle_access(exec)
            .and_then(|r| r.create())
            .map_err(|e| format!("this system has no Landlock (Linux 5.13 or later, with Landlock on), which “only these programs” needs ({e})"))?;
        for file in allowed_files(programs) {
            let Ok(fd) = PathFd::new(&file) else { continue };
            ruleset = ruleset.add_rule(PathBeneath::new(fd, exec)).map_err(|e| e.to_string())?;
        }
        let status = ruleset.restrict_self().map_err(|e| e.to_string())?;
        if status.ruleset != RulesetStatus::FullyEnforced {
            return Err("Landlock isn't enforced on this system".into());
        }
        Ok(())
    }

    /// Where programs are looked for: the command's PATH, the usual places,
    /// the folders git and the like keep their helpers in, rustup's
    /// toolchains, and the project's node_modules/.bin.
    fn search_dirs(names: &[String]) -> Vec<PathBuf> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
        dirs.extend(["/usr/local/bin", "/usr/bin", "/bin", "/usr/local/sbin", "/usr/sbin", "/sbin"].map(PathBuf::from));
        for n in names {
            for d in [format!("/usr/lib/{n}-core"), format!("/usr/libexec/{n}-core"), format!("/usr/lib/{n}"), format!("/usr/libexec/{n}")] {
                dirs.push(d.into());
            }
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let rustup = std::env::var_os("RUSTUP_HOME").map(PathBuf::from).or_else(|| home.as_ref().map(|h| h.join(".rustup")));
        if let Some(toolchains) = rustup.map(|r| r.join("toolchains")) {
            if let Ok(rd) = std::fs::read_dir(toolchains) {
                dirs.extend(rd.flatten().map(|e| e.path().join("bin")));
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            dirs.push(cwd.join("node_modules/.bin"));
        }
        dirs
    }

    /// The files these programs are: by name (or `<name>-…`) in the search
    /// folders, each as the file its links lead to; and the dynamic loader,
    /// which every program needs.
    pub fn allowed_files(programs: &[String]) -> Vec<PathBuf> {
        let names: Vec<String> = programs.iter().map(String::as_str).chain(ALWAYS.iter().copied()).filter(|n| !n.is_empty()).map(str::to_string).collect();
        let mut out: Vec<PathBuf> = vec![];
        let mut add = |p: PathBuf| {
            if let Ok(real) = std::fs::canonicalize(&p) {
                if real.is_file() && !out.contains(&real) {
                    out.push(real);
                }
            }
        };
        for dir in search_dirs(&names) {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let file = e.file_name();
                let Some(f) = file.to_str() else { continue };
                if names.iter().any(|n| f == n || f.strip_prefix(n.as_str()).is_some_and(|rest| rest.starts_with('-') && rest.len() > 1)) {
                    add(e.path());
                }
            }
        }
        for dir in ["/lib", "/lib64", "/usr/lib", "/usr/lib64", "/lib/x86_64-linux-gnu", "/lib/aarch64-linux-gnu", "/usr/lib/x86_64-linux-gnu", "/usr/lib/aarch64-linux-gnu"] {
            let Ok(rd) = std::fs::read_dir(dir) else { continue };
            for e in rd.flatten() {
                let f = e.file_name();
                let f = f.to_string_lossy();
                if f.starts_with("ld-linux") || f.starts_with("ld-musl") || f == "ld.so" {
                    add(e.path());
                }
            }
        }
        out
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn bubblewrap_gets_the_rules() {
            let tmp = std::env::temp_dir();
            let rules = Rules { write: vec![tmp.clone(), PathBuf::from("/nowhere/at/all")], network: false, programs: None };
            let a: Vec<String> = bwrap_args(&rules, Path::new("/usr/bin/paw"), Path::new("/r.json"), &["sh".into(), "-c".into(), "ls".into()])
                .iter()
                .map(|s| s.to_string_lossy().into_owned())
                .collect();
            let t = tmp.display().to_string();
            assert!(a.windows(3).any(|w| w == ["--bind", t.as_str(), t.as_str()]), "{a:?}");
            assert!(!a.iter().any(|x| x == "/nowhere/at/all"), "a folder that isn't there is left out");
            assert!(a.contains(&"--unshare-net".to_string()));
            assert_eq!(a[a.len() - 4..], ["--", "sh", "-c", "ls"]);
            let only = Rules { programs: Some(vec!["git".into()]), network: true, ..rules };
            let a: Vec<String> = bwrap_args(&only, Path::new("/usr/bin/paw"), Path::new("/r.json"), &["sh".into()]).iter().map(|s| s.to_string_lossy().into_owned()).collect();
            assert!(!a.contains(&"--unshare-net".to_string()));
            assert_eq!(a[a.len() - 5..], ["--", "/usr/bin/paw", INNER, "/r.json", "sh"]);
        }

        #[test]
        fn bubblewraps_complaints_said_plainly() {
            // Ubuntu 24.04's AppArmor, and a kernel without unprivileged user namespaces.
            for e in ["bwrap: setting up uid map: Permission denied", "bwrap: No permissions to creating new namespace, likely because the kernel does not allow non-privileged user namespaces."] {
                let m = explain_bwrap(e);
                assert!(m.contains("namespaces") && m.contains("turn it off for this tab"), "{m}");
            }
            assert!(explain_bwrap("bwrap: Can't mount proc").contains("bubblewrap failed"));
        }

        #[test]
        fn not_a_helper_call() {
            assert_eq!(helper(&["paw".into()]), None);
            assert_eq!(helper(&["paw".into(), "--daemon".into()]), None);
            assert_eq!(helper(&["paw".into(), HELPER.into()]), Some(2));
        }

        #[test]
        fn the_shells_are_always_allowed() {
            let files = allowed_files(&[]);
            assert!(files.iter().any(|f| f.file_name().is_some_and(|n| n == "dash" || n == "bash")), "{files:?}");
            assert!(files.iter().any(|f| f.to_string_lossy().contains("ld-")), "the dynamic loader: {files:?}");
        }
    }
}
