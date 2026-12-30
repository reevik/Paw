//! A hidden login shell per session, running in a real PTY.
//!
//! The shell is the user's own (`$SHELL -l -i`, zsh or bash) so aliases,
//! functions and PATH match their terminal. Right after it starts we send a
//! setup line that silences prompts/echo and defines `__paw_run`:
//!
//! ```text
//! __paw_run '<command>'   →  eval the command in the shell itself (so `cd`,
//!                              `export`, aliases all work), then print
//!                              ESC ] 7770 ; done ; <exit code> ; <cwd> BEL
//! ```
//!
//! The reader thread splits PTY output into lines, cleans terminal escapes,
//! and turns the invisible OSC 7770 markers into `shell:ready` / `shell:done`
//! events. Everything printed before `ready` (rc-file noise) is dropped.

use crate::agents::render_terminal_line;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use base64::Engine;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};

const MARK: &[u8] = b"\x1b]7770;";

struct Shell {
    writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
    /// Set by the UI before running an interactive command (ssh, python…).
    want_raw: Arc<AtomicBool>,
    child: Box<dyn Child + Send + Sync>,
    pid: Option<i32>,
    ready: bool,
    busy: bool,
    /// Counts the commands run, to tell one from the next.
    runs: u64,
    /// Commands submitted before the shell finished starting.
    queued: Vec<String>,
}

#[derive(Default)]
pub struct ShellManager {
    next_id: AtomicU32,
    shells: Arc<Mutex<HashMap<u32, Shell>>>,
}

impl ShellManager {
    /// Still open (a window that comes back keeps using it).
    pub fn alive(&self, id: u32) -> bool {
        self.shells.lock().unwrap().contains_key(&id)
    }

    pub fn kill_all(&self) {
        let mut map = self.shells.lock().unwrap();
        for (_, mut s) in map.drain() {
            kill_shell(&mut s);
        }
    }
}

fn kill_shell(s: &mut Shell) {
    if let Some(pid) = s.pid {
        unsafe { libc::killpg(pid, libc::SIGHUP) };
    }
    let _ = s.child.kill();
}

/// Chunks read but not parsed yet, at most. A command that prints faster than
/// its lines are handled (`yes`, `cat` of a huge file) then waits, as it would
/// on a terminal, instead of piling up output in memory: unbounded, what came
/// after a Ctrl-C (the end of the command) sat behind gigabytes of it, and the
/// command looked as if it couldn't be stopped.
const CHUNKS_QUEUED: usize = 16;

/// The terminal's output, read on a thread of its own (reading blocks), in chunks.
fn spawn_reader(mut reader: Box<dyn Read + Send>) -> std::sync::mpsc::Receiver<Vec<u8>> {
    let (chunks_tx, chunks) = std::sync::mpsc::sync_channel::<Vec<u8>>(CHUNKS_QUEUED);
    thread::spawn(move || {
        let mut buf = [0u8; 16384];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if chunks_tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    chunks
}

#[derive(Clone, Serialize)]
struct OutputEvent {
    id: u32,
    /// Complete lines, in order (one event per chunk read, not per line).
    lines: Vec<String>,
    /// An unfinished last line (e.g. "Continue? [y/N] "); replaced by the next event.
    partial: Option<String>,
}

/// After this many lines from one command, output is no longer forwarded to
/// the window (a runaway `yes` or `cat huge.log` must not freeze Paw).
const MAX_LINES_PER_COMMAND: usize = 10_000;

/// Collects lines for one event and enforces the per-command cap.
#[derive(Default)]
struct OutputBatch {
    lines: Vec<String>,
    partial: Option<String>,
    command_lines: usize,
    skipped: usize,
}

impl OutputBatch {
    fn line(&mut self, text: String) {
        self.command_lines += 1;
        self.partial = None;
        if self.command_lines <= MAX_LINES_PER_COMMAND {
            self.lines.push(text);
        } else {
            if self.skipped == 0 {
                self.lines.push(format!(
                    "… output truncated after {MAX_LINES_PER_COMMAND} lines — Ctrl-C (or ⌘.) stops the command"
                ));
            }
            self.skipped += 1;
        }
    }

    fn partial(&mut self, text: String) {
        if self.skipped == 0 {
            self.partial = Some(text);
        }
    }

    /// The command finished: report what was held back, start counting afresh.
    fn command_done(&mut self) {
        if self.skipped > 0 {
            self.lines.push(format!("… {} more lines were not shown", self.skipped));
        }
        self.command_lines = 0;
        self.skipped = 0;
    }

    fn flush(&mut self, app: &AppHandle, id: u32) {
        if self.lines.is_empty() && self.partial.is_none() {
            return;
        }
        let ev = OutputEvent { id, lines: std::mem::take(&mut self.lines), partial: self.partial.take() };
        let _ = app.emit("shell:output", ev);
    }
}

#[derive(Clone, Serialize)]
struct NamesEvent {
    id: u32,
    names: Vec<String>,
}

#[derive(Clone, Serialize)]
struct RawEvent {
    id: u32,
    on: bool,
    forced: bool,
    /// The shell isn't ready yet: its startup files wait for an answer.
    startup: bool,
}

#[derive(Clone, Serialize)]
struct DataEvent {
    id: u32,
    /// Raw PTY bytes, base64-encoded (may split UTF-8 sequences; xterm.js copes).
    data: String,
}

#[derive(Clone, Serialize)]
struct DoneEvent {
    id: u32,
    code: i32,
    cwd: String,
}

fn sq(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

const MARKER_FN: &str = r#"printf '\033]7770;done;%s;%s\007' "$__rc" "$PWD""#;
const READY: &str = r#"printf '\033]7770;ready;0;%s\007' "$PWD""#;
/// After every command, the hidden shell is put back as it was set up: a
/// command may have changed it. `reset`, `stty sane` or an interactive one
/// (see `with_echo`) turn the terminal's echo on, and every later command line
/// would show up as output. `source ~/.zshrc` or `PS1=…` bring prompts back,
/// and a history file that `__paw_run` lines would go into. The terminal
/// settings are restored to those saved at setup (`__paw_stty`).
const ZSH_QUIET_FN: &str = r#"__paw_quiet() { unset HISTFILE; SAVEHIST=0; unsetopt zle prompt_cr prompt_sp 2>/dev/null; PROMPT=''; PS1=''; RPROMPT=''; RPS1=''; PS2=''; precmd_functions=(); preexec_functions=(); unfunction precmd preexec 2>/dev/null; [[ -n "$__paw_stty" ]] && stty "$__paw_stty" 2>/dev/null; unset __paw_tty; }"#;
const BASH_QUIET_FN: &str = r#"__paw_quiet() { unset HISTFILE; set +o emacs +o vi 2>/dev/null; PS1=''; PS2=''; PROMPT_COMMAND=''; [[ -n "$__paw_stty" ]] && stty "$__paw_stty" 2>/dev/null; unset __paw_tty; }"#;

/// Every command runs with the terminal's echo on, as in a terminal. The
/// hidden shell keeps it off between commands (so `__paw_run` lines never show),
/// and programs take that over: ssh copies the terminal's settings to the
/// remote one, whose shell then doesn't show what you type. With echo on, an
/// answer typed in the prompt (`read`, a y/N question) shows after the
/// program's question in the output, and a program that asks for a password
/// turns echo off itself, so what you type never shows: the prompt hides it too
/// (see `shell_echo`). `__paw_quiet` turns echo off again after.
fn with_echo(command: &str) -> String {
    format!("__paw_tty=1; stty echo 2>/dev/null; {command}")
}
/// zsh: report alias / function / builtin names (only when they changed), so
/// the UI can recognise `gs`, `ll`, `mkcd`… as commands. `_*` completion
/// functions are skipped.
const ZSH_NAMES_FN: &str = r#"__paw_names() { local n="${(k)aliases} ${(k)functions:#_*} ${(k)builtins}"; [[ "$n" == "$__paw_last_names" ]] && return; __paw_last_names="$n"; printf '\033]7770;names;0;%s\007' "$n"; }"#;
const BASH_NAMES_FN: &str = r#"__paw_names() { local n; n="$(compgen -A alias -A function -A builtin | grep -v '^_' | tr '\n' ' ')"; [[ "$n" == "$__paw_last_names" ]] && return; __paw_last_names="$n"; printf '\033]7770;names;0;%s\007' "$n"; }"#;

/// bash has no startup-dir trick as clean as zsh's, so its setup is typed in.
/// `unset HISTFILE` comes first: bash only writes history on exit (or via
/// PROMPT_COMMAND, cleared here), so none of this reaches ~/.bash_history.
fn bash_setup_line() -> String {
    format!(
        "unset HISTFILE; stty -echo 2>/dev/null; __paw_stty=\"$(stty -g 2>/dev/null)\"; set +o emacs +o vi 2>/dev/null; PS1=''; PS2=''; PROMPT_COMMAND=''; \
         {BASH_NAMES_FN}; {BASH_QUIET_FN}; __paw_run() {{ eval \"$1\"; local __rc=$?; __paw_quiet; __paw_names; {MARKER_FN}; }}; __paw_names; {READY}\n"
    )
}

/// zsh: a private ZDOTDIR whose startup files load the user's own
/// (.zshenv, .zprofile, .zshrc, .zlogin — from their ZDOTDIR if they set one)
/// and then configure the hidden shell. Nothing is typed in, and history saving
/// is switched off, so the user's ~/.zsh_history is never touched. Paw keeps
/// its own history.
fn prepare_zdotdir() -> std::io::Result<PathBuf> {
    let uid = unsafe { libc::getuid() };
    let dir = std::env::temp_dir().join(format!("paw-zdotdir-{uid}"));
    std::fs::create_dir_all(&dir)?;
    let chain = |name: &str| {
        format!(
            "ZDOTDIR=\"$PAW_USER_ZDOTDIR\"\n[[ -r \"$ZDOTDIR/{name}\" ]] && source \"$ZDOTDIR/{name}\"\nZDOTDIR=\"$PAW_ZDOTDIR\"\n"
        )
    };
    std::fs::write(
        dir.join(".zshenv"),
        "PAW_ZDOTDIR=\"$ZDOTDIR\"\nZDOTDIR=\"$HOME\"\n[[ -r \"$HOME/.zshenv\" ]] && source \"$HOME/.zshenv\"\n\
         PAW_USER_ZDOTDIR=\"${ZDOTDIR:-$HOME}\"\nZDOTDIR=\"$PAW_ZDOTDIR\"\n",
    )?;
    std::fs::write(dir.join(".zprofile"), chain(".zprofile"))?;
    std::fs::write(dir.join(".zshrc"), chain(".zshrc"))?;
    let setup = format!(
        "{chain}\
         # Paw's hidden shell: no history file, no prompt, no echo, no line editor.\n\
         unset HISTFILE; SAVEHIST=0\n\
         setopt no_inc_append_history no_share_history no_append_history 2>/dev/null\n\
         stty -echo 2>/dev/null; unsetopt zle prompt_cr prompt_sp 2>/dev/null; __paw_stty=\"$(stty -g 2>/dev/null)\"\n\
         PROMPT=''; PS1=''; RPROMPT=''; RPS1=''; PS2=''; precmd_functions=(); preexec_functions=()\n\
         # `always` runs even when Ctrl-C aborts the command.\n\
         {ZSH_NAMES_FN}\n\
         {ZSH_QUIET_FN}\n\
         __paw_run() {{ {{ eval \"$1\" }} always {{ local __rc=$?; (( TRY_BLOCK_INTERRUPT )) && __rc=130; \
         TRY_BLOCK_INTERRUPT=0; __paw_quiet; __paw_names; {MARKER_FN}; }} }}\n\
         if [[ \"$PAW_USER_ZDOTDIR\" == \"$HOME\" ]]; then unset ZDOTDIR; else ZDOTDIR=\"$PAW_USER_ZDOTDIR\"; fi\n\
         unset PAW_ZDOTDIR PAW_USER_ZDOTDIR\n\
         __paw_names\n\
         {READY}\n",
        chain = chain(".zlogin"),
    );
    std::fs::write(dir.join(".zlogin"), setup)?;
    Ok(dir)
}

/// The shell a tab runs: the one chosen in Settings › General › Shell (a
/// path, or `zsh` / `bash` found in the usual places), else the login shell.
/// Only zsh and bash: Paw's line protocol is set up for those two.
fn resolve_shell(choice: Option<&str>) -> Result<String, String> {
    let choice = choice.map(str::trim).unwrap_or("");
    if choice.is_empty() {
        return Ok(pick_shell());
    }
    let path = if choice.contains('/') {
        crate::agents::expand_home(choice)
    } else {
        SHELL_DIRS.iter().map(|d| PathBuf::from(d).join(choice)).find(|p| p.is_file()).unwrap_or_else(|| PathBuf::from(choice))
    };
    if !is_supported_shell(&path) {
        return Err(format!("{choice} isn't zsh or bash: tabs run zsh or bash (Settings › General › Shell)"));
    }
    if !is_executable(&path) {
        return Err(format!("{choice} isn't there (Settings › General › Shell)"));
    }
    Ok(path.to_string_lossy().into_owned())
}

/// Where `zsh` / `bash` are looked for, and installed ones listed from.
const SHELL_DIRS: [&str; 4] = ["/bin", "/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"];

fn is_supported_shell(p: &std::path::Path) -> bool {
    matches!(p.file_name().and_then(|n| n.to_str()), Some("zsh" | "bash"))
}

#[derive(Serialize)]
pub struct ShellChoices {
    /// The login shell, which tabs run unless another is chosen.
    login: String,
    /// zsh and bash installed here (/etc/shells and the usual folders).
    installed: Vec<String>,
}

/// For Settings › General › Shell.
#[tauri::command]
pub fn shell_choices() -> ShellChoices {
    let mut installed: Vec<String> = vec![];
    let listed = std::fs::read_to_string("/etc/shells").unwrap_or_default();
    let candidates = listed
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with('/'))
        .map(String::from)
        .chain(SHELL_DIRS.iter().flat_map(|d| ["zsh", "bash"].map(|n| format!("{d}/{n}"))));
    for c in candidates {
        let p = std::path::Path::new(&c);
        // /usr/bin/zsh and /bin/zsh are one shell on macOS: keep the first.
        let real = std::fs::canonicalize(p).ok();
        if is_supported_shell(p) && is_executable(p) && !installed.iter().any(|x| x == &c || std::fs::canonicalize(x).ok() == real && real.is_some()) {
            installed.push(c);
        }
    }
    ShellChoices { login: pick_shell(), installed }
}

fn pick_shell() -> String {
    let user = std::env::var("SHELL").unwrap_or_default();
    if user.ends_with("/zsh") || user.ends_with("/bash") {
        user
    } else if is_executable(std::path::Path::new("/bin/zsh")) || !is_executable(std::path::Path::new("/bin/bash")) {
        "/bin/zsh".into()
    } else {
        // Linux without zsh (Ubuntu's default).
        "/bin/bash".into()
    }
}

/// Is the terminal's echo on? What the program in the foreground asked for:
/// a program reading a password turns it off. `None` when it can't be read.
fn echo_is_on(master: &(dyn MasterPty + Send)) -> Option<bool> {
    let fd = master.as_raw_fd()?;
    let mut t: libc::termios = unsafe { std::mem::zeroed() };
    (unsafe { libc::tcgetattr(fd, &mut t) } == 0).then_some(t.c_lflag & libc::ECHO != 0)
}

/// Turn the terminal's echo off before Paw types a line of its own into the
/// shell: the terminal echoes as the bytes arrive, so a command that left echo
/// on (one interrupted before `__paw_quiet` ran) would show the line as output.
fn echo_off(master: &(dyn MasterPty + Send)) {
    let Some(fd) = master.as_raw_fd() else { return };
    let mut t: libc::termios = unsafe { std::mem::zeroed() };
    if unsafe { libc::tcgetattr(fd, &mut t) } == 0 && t.c_lflag & libc::ECHO != 0 {
        t.c_lflag &= !libc::ECHO;
        unsafe { libc::tcsetattr(fd, libc::TCSANOW, &t) };
    }
}

/// The key that drops the unfinished line waiting in the terminal (Ctrl-U).
/// Sent before a line of Paw's own: letters typed while the shell started (in
/// the terminal that asks "update? [Y/n]") are still there, and the shell would
/// read them and Paw's line as one ("inst__paw_run: command not found").
fn drop_typed(master: &(dyn MasterPty + Send)) -> Option<u8> {
    let fd = master.as_raw_fd()?;
    let mut t: libc::termios = unsafe { std::mem::zeroed() };
    if unsafe { libc::tcgetattr(fd, &mut t) } != 0 || t.c_lflag & libc::ICANON == 0 {
        return None; // no line editing: the key would be input itself
    }
    Some(t.c_cc[libc::VKILL]).filter(|&k| k != 0 && k != 0xff)
}

/// Type a line of Paw's own into the shell.
fn write_own(master: &(dyn MasterPty + Send), writer: &mut dyn Write, line: &str) -> std::io::Result<()> {
    echo_off(master);
    let mut bytes: Vec<u8> = drop_typed(master).into_iter().collect();
    bytes.extend_from_slice(line.as_bytes());
    writer.write_all(&bytes)?;
    writer.flush()
}

fn write_cmd(s: &mut Shell, command: &str) -> std::io::Result<()> {
    s.busy = true;
    s.runs += 1;
    write_own(&*s.master, &mut *s.writer, &format!("__paw_run {}\n", sq(command)))
}

/// Reports the end of a command in the shell's place. The empty line first:
/// after a Ctrl-C with nothing running, zsh drops the next line it reads.
const REPORT_END: &str = "\nprintf '\\033]7770;done;130;%s\\007' \"$PWD\"\n";

/// How long after a Ctrl-C the shell may take to report the end itself, and
/// how long a program that takes its time to stop is waited for.
const REPORT_WAIT: Duration = Duration::from_millis(600);
const STOP_WAIT: Duration = Duration::from_secs(10);

/// Ctrl-C, and a safety net: if the shell then has nothing in the foreground
/// but didn't report the end (bash aborting the wrapper function, a line that
/// never reached it), report it ourselves. Not while a program still runs: it
/// would get the line as its input.
fn ctrl_c(shells: &Arc<Mutex<HashMap<u32, Shell>>>, id: u32) -> Result<(), String> {
    let run = {
        let mut map = shells.lock().unwrap();
        let s = map.get_mut(&id).ok_or("shell is not running")?;
        s.writer.write_all(b"\x03").and_then(|_| s.writer.flush()).map_err(|e| e.to_string())?;
        s.runs
    };
    let shells = shells.clone();
    thread::spawn(move || {
        let end = std::time::Instant::now() + STOP_WAIT;
        while std::time::Instant::now() < end {
            thread::sleep(REPORT_WAIT);
            let mut map = shells.lock().unwrap();
            let Some(s) = map.get_mut(&id).filter(|s| s.busy && s.ready && s.runs == run) else { return };
            if foreground_job(&*s.master, s.pid).is_none() {
                let _ = write_own(&*s.master, &mut *s.writer, REPORT_END);
                return;
            }
        }
    });
    Ok(())
}

/// Split PTY output into lines and markers — or, in raw mode, pass bytes
/// straight through for the embedded terminal emulator.
///
/// Raw mode starts when a program switches to the alternate screen (vim, top,
/// less…), when the UI asks for it (ssh, REPLs…), or when the line protocol is
/// clearly broken (we ended up inside a shell that has no `__paw_run`). It ends
/// when the program leaves the alternate screen (unless forced) or when the
/// end-of-command marker arrives.
struct Parser {
    pending: Vec<u8>,
    /// What the shell printed before it was ready (normally dropped): shown
    /// when its startup waits for an answer.
    boot: Vec<u8>,
    ready: bool,
    raw: bool,
    /// Raw mode requested explicitly; only the end marker (or the UI) ends it.
    raw_forced: bool,
}

enum Item {
    Line(String),
    Partial(String),
    Ready(String),
    Done(i32, String),
    /// Alias / function / builtin names known to the shell.
    Names(String),
    RawOn { forced: bool, startup: bool },
    RawOff,
    Data(Vec<u8>),
    /// The screen was cleared: what the tab shows so far goes.
    Clear,
}

/// Startup output kept, at most, in case it has to be shown.
const BOOT_KEEP: usize = 64 * 1024;
/// How long a shell may take to start before its startup is shown.
const STARTUP_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

const ALT_ENTER: [&[u8]; 3] = [b"\x1b[?1049h", b"\x1b[?1047h", b"\x1b[?47h"];
const ALT_EXIT: [&[u8]; 3] = [b"\x1b[?1049l", b"\x1b[?1047l", b"\x1b[?47l"];
/// Erase the screen (`clear`, `tput clear`) or reset the terminal (`printf '\ec'`):
/// outside a command's terminal, the tab's output is cleared.
const CLEAR: [&[u8]; 2] = [b"\x1b[2J", b"\x1bc"];

fn find_any(hay: &[u8], needles: &[&[u8]]) -> Option<(usize, usize)> {
    needles
        .iter()
        .filter_map(|n| find(hay, n).map(|p| (p, n.len())))
        .min_by_key(|(p, _)| *p)
}

/// Length of the longest suffix of `hay` that is a proper prefix of any needle
/// (bytes we must hold back because a sequence may continue in the next read).
fn held_back(hay: &[u8], needles: &[&[u8]]) -> usize {
    let mut keep = 0;
    for n in needles {
        for k in (1..n.len()).rev() {
            if k <= hay.len() && hay.ends_with(&n[..k]) {
                keep = keep.max(k);
                break;
            }
        }
    }
    keep
}

impl Parser {
    fn new() -> Self {
        Parser { pending: Vec::new(), boot: Vec::new(), ready: false, raw: false, raw_forced: false }
    }

    /// The shell isn't ready after a while: something in its startup files
    /// most likely waits for an answer (oh-my-zsh's "update? [Y/n]", a
    /// passphrase…). Show what it printed in the terminal so it can be
    /// answered; the ready marker ends the terminal as usual.
    fn show_startup(&mut self, out: &mut Vec<Item>) {
        if self.ready || self.raw {
            return;
        }
        self.raw = true;
        self.raw_forced = true;
        out.push(Item::RawOn { forced: true, startup: true });
        let boot = std::mem::take(&mut self.boot);
        if !boot.is_empty() {
            out.push(Item::Data(boot));
        }
        while self.step_raw(out) {}
    }

    fn enter_raw(&mut self, forced: bool, out: &mut Vec<Item>) {
        if !self.raw {
            self.raw = true;
            self.raw_forced = forced;
            out.push(Item::RawOn { forced, startup: false });
        }
    }

    fn leave_raw(&mut self, out: &mut Vec<Item>) {
        if self.raw {
            self.raw = false;
            self.raw_forced = false;
            out.push(Item::RawOff);
        }
    }

    fn feed(&mut self, data: &[u8]) -> Vec<Item> {
        self.pending.extend_from_slice(data);
        let mut out = Vec::new();
        loop {
            let progressed = if self.raw { self.step_raw(&mut out) } else { self.step_line(&mut out) };
            if !progressed {
                break;
            }
        }
        if !self.raw && self.ready && !self.pending.is_empty() && find(&self.pending, b"\x1b]").is_none()
            && held_back(&self.pending, &ALT_ENTER) == 0 && held_back(&self.pending, &CLEAR) == 0
        {
            let text = render_terminal_line(&String::from_utf8_lossy(&self.pending));
            if !text.is_empty() {
                out.push(Item::Partial(text));
            }
        }
        out
    }

    fn parse_marker(&mut self, m: usize, end: usize, out: &mut Vec<Item>) {
        let body = String::from_utf8_lossy(&self.pending[m + MARK.len()..m + end]).into_owned();
        self.pending.drain(..m + end + 1);
        let mut parts = body.splitn(3, ';');
        let kind = parts.next().unwrap_or("");
        let code = parts.next().and_then(|c| c.parse().ok()).unwrap_or(0);
        let cwd = parts.next().unwrap_or("").to_string();
        match kind {
            "ready" => {
                self.ready = true;
                out.push(Item::Ready(cwd));
            }
            "done" if self.ready => out.push(Item::Done(code, cwd)),
            "names" => out.push(Item::Names(cwd)),
            _ => {}
        }
    }

    fn push_line(&mut self, raw: &[u8], out: &mut Vec<Item>) {
        let raw = String::from_utf8_lossy(raw).into_owned();
        let text = render_terminal_line(&raw);
        // Skip lines that were only spinner redraws; keep real blank lines.
        if !text.is_empty() || raw.trim_matches('\r').is_empty() {
            // We are talking to a shell that doesn't know our wrapper (e.g. an
            // ssh session that outlived its command): hand over to the terminal.
            // (Only that very name: in "x__paw_run" something got in front of
            // it, and the shell is ours.)
            let foreign = text.contains("not found")
                && text.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| w == "__paw_run");
            out.push(Item::Line(text));
            if foreign {
                self.enter_raw(true, out);
            }
        }
    }

    fn step_line(&mut self, out: &mut Vec<Item>) -> bool {
        let nl = self.pending.iter().position(|&b| b == b'\n');
        // Only what comes before the line's end counts (none of these sequences
        // holds a newline), so only the line is searched: searching all that's
        // pending for every line made a chunk of many short lines quadratic.
        let line = &self.pending[..nl.unwrap_or(self.pending.len())];
        let mk = find(line, MARK);
        let alt = if self.ready { find_any(line, &ALT_ENTER) } else { None };
        let first = |x: Option<usize>| x.unwrap_or(usize::MAX);

        let clear = if self.ready { find_any(line, &CLEAR) } else { None };
        if let Some((c, len)) = clear {
            if c < first(mk) && c < first(nl) && c < alt.map_or(usize::MAX, |(a, _)| a) {
                // What came before it on this line is cleared too.
                self.pending.drain(..c + len);
                out.push(Item::Clear);
                return true;
            }
        }
        if let Some((a, _)) = alt {
            if a < first(mk) && a < first(nl) {
                let before: Vec<u8> = self.pending.drain(..a).collect();
                let text = render_terminal_line(&String::from_utf8_lossy(&before));
                if !text.is_empty() {
                    out.push(Item::Line(text));
                }
                self.enter_raw(false, out);
                return true;
            }
        }
        if let Some(m) = mk {
            if m < first(nl) {
                let Some(end) = self.pending[m..].iter().position(|&b| b == 0x07) else { return false };
                let before: Vec<u8> = self.pending[..m].to_vec();
                if self.ready {
                    let text = render_terminal_line(&String::from_utf8_lossy(&before));
                    if !text.is_empty() {
                        out.push(Item::Line(text));
                    }
                }
                self.parse_marker(m, end, out);
                return true;
            }
        }
        if let Some(n) = nl {
            let raw: Vec<u8> = self.pending.drain(..=n).collect();
            if self.ready {
                self.push_line(&raw[..raw.len() - 1], out);
            } else if self.boot.len() < BOOT_KEEP {
                self.boot.extend_from_slice(&raw);
            }
            return true;
        }
        false
    }

    fn step_raw(&mut self, out: &mut Vec<Item>) -> bool {
        if self.pending.is_empty() {
            return false;
        }
        let mk = find(&self.pending, MARK);
        let exit = if self.raw_forced { None } else { find_any(&self.pending, &ALT_EXIT) };
        if let Some((e, len)) = exit {
            if mk.map_or(true, |m| e < m) {
                let data: Vec<u8> = self.pending.drain(..e + len).collect();
                out.push(Item::Data(data));
                self.leave_raw(out);
                return true;
            }
        }
        if let Some(m) = mk {
            let Some(end) = self.pending[m..].iter().position(|&b| b == 0x07) else {
                if m > 0 {
                    out.push(Item::Data(self.pending.drain(..m).collect()));
                }
                return false;
            };
            if m > 0 {
                out.push(Item::Data(self.pending[..m].to_vec()));
            }
            self.leave_raw(out);
            self.parse_marker(m, end, out);
            return true;
        }
        let mut needles: Vec<&[u8]> = vec![MARK];
        if !self.raw_forced {
            needles.extend_from_slice(&ALT_EXIT);
        }
        let keep = held_back(&self.pending, &needles);
        let n = self.pending.len() - keep;
        if n > 0 {
            out.push(Item::Data(self.pending.drain(..n).collect()));
        }
        false
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn expand_home(p: &str) -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    match p.strip_prefix("~/") {
        Some(rest) => PathBuf::from(home).join(rest),
        None if p.is_empty() || p == "~" => PathBuf::from(home),
        None => PathBuf::from(p),
    }
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn shell_open(app: AppHandle, state: State<'_, ShellManager>, cwd: String, shell: Option<String>) -> Result<u32, String> {
    let shell = resolve_shell(shell.as_deref())?;
    let pair = native_pty_system()
        .openpty(PtySize { rows: 50, cols: 160, pixel_width: 0, pixel_height: 0 })
        .map_err(|e| e.to_string())?;
    let mut cmd = CommandBuilder::new(&shell);
    cmd.args(["-l", "-i"]);
    cmd.cwd(expand_home(&cwd));
    for (k, v) in std::env::vars() {
        cmd.env(k, v);
    }
    cmd.env("TERM", "xterm-256color");
    cmd.env("PAGER", "cat");
    cmd.env("GIT_PAGER", "cat");
    cmd.env("MANPAGER", "cat");
    cmd.env("PAW_SHELL", "1");
    let is_bash = shell.ends_with("bash");
    if !is_bash {
        let zdot = prepare_zdotdir().map_err(|e| format!("could not prepare shell startup files: {e}"))?;
        cmd.env("ZDOTDIR", zdot);
    }
    let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    let mut writer = pair.master.take_writer().map_err(|e| e.to_string())?;
    if is_bash {
        writer.write_all(bash_setup_line().as_bytes()).map_err(|e| e.to_string())?;
        let _ = writer.flush();
    }

    let id = state.next_id.fetch_add(1, Ordering::SeqCst) + 1;
    let pid = child.process_id().map(|p| p as i32);
    let want_raw = Arc::new(AtomicBool::new(false));
    state.shells.lock().unwrap().insert(
        id,
        Shell {
            writer,
            master: pair.master,
            want_raw: want_raw.clone(),
            child,
            pid,
            ready: false,
            busy: false,
            runs: 0,
            queued: vec![],
        },
    );

    let shells = state.shells.clone();
    // Reading blocks, so it has a thread of its own; the parser wakes up now
    // and then without output too, to notice a shell whose startup waits.
    let chunks = spawn_reader(reader);
    thread::spawn(move || {
        use std::sync::mpsc::RecvTimeoutError;
        let mut parser = Parser::new();
        let mut batch = OutputBatch::default();
        let started = std::time::Instant::now();
        let mut startup_shown = false;
        loop {
            let chunk = match chunks.recv_timeout(std::time::Duration::from_millis(250)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            let mut items = Vec::new();
            // A command's terminal: once the shell runs commands (one asked for
            // before then waits in the queue until the shell is ready).
            if parser.ready && want_raw.swap(false, Ordering::SeqCst) {
                parser.enter_raw(true, &mut items);
            }
            if !parser.ready && !startup_shown && started.elapsed() >= STARTUP_WAIT {
                startup_shown = true;
                parser.show_startup(&mut items);
            }
            match chunk {
                Some(c) => items.extend(parser.feed(&c)),
                None if items.is_empty() => continue,
                None => {}
            }
            for item in items {
                // Lines and partials accumulate; anything else first sends them.
                match &item {
                    Item::Line(_) | Item::Partial(_) => {}
                    _ => batch.flush(&app, id),
                }
                match item {
                    Item::RawOn { forced, startup } => {
                        let _ = app.emit("shell:raw", RawEvent { id, on: true, forced, startup });
                    }
                    Item::Names(list) => {
                        let names: Vec<String> = list.split_whitespace().map(String::from).collect();
                        let _ = app.emit("shell:names", NamesEvent { id, names });
                    }
                    Item::RawOff => {
                        let _ = app.emit("shell:raw", RawEvent { id, on: false, forced: false, startup: false });
                    }
                    Item::Data(bytes) => {
                        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
                        let _ = app.emit("shell:data", DataEvent { id, data });
                    }
                    Item::Line(text) => batch.line(text),
                    Item::Partial(text) => batch.partial(text),
                    Item::Clear => {
                        let _ = app.emit("shell:clear", id);
                    }
                    Item::Ready(cwd) => {
                        let queued = {
                            let mut map = shells.lock().unwrap();
                            map.get_mut(&id).map(|s| {
                                s.ready = true;
                                std::mem::take(&mut s.queued)
                            })
                        };
                        let _ = app.emit("shell:ready", DoneEvent { id, code: 0, cwd });
                        for c in queued.unwrap_or_default() {
                            if let Some(s) = shells.lock().unwrap().get_mut(&id) {
                                let _ = write_cmd(s, &c);
                            }
                        }
                    }
                    Item::Done(code, cwd) => {
                        batch.command_done();
                        batch.flush(&app, id);
                        if let Some(s) = shells.lock().unwrap().get_mut(&id) {
                            s.busy = false;
                        }
                        let _ = app.emit("shell:done", DoneEvent { id, code, cwd });
                    }
                }
            }
            // One event per chunk read, however many lines it held.
            batch.flush(&app, id);
        }
        batch.flush(&app, id);
        shells.lock().unwrap().remove(&id);
        let _ = app.emit("shell:exit", id);
    });
    Ok(id)
}

/// Run a command line in the session's shell.
#[tauri::command]
pub fn shell_run(state: State<'_, ShellManager>, id: u32, command: String, raw: Option<bool>) -> Result<(), String> {
    let mut map = state.shells.lock().unwrap();
    let s = map.get_mut(&id).ok_or("shell is not running")?;
    if raw.unwrap_or(false) {
        // Interactive program: its output goes to the embedded terminal, and
        // what you type shows (here, and on the far side of ssh).
        s.want_raw.store(true, Ordering::SeqCst);
    }
    let command = with_echo(&command);
    if !s.ready {
        s.queued.push(command);
        s.busy = true;
        return Ok(());
    }
    if s.busy {
        return Err("a command is still running".into());
    }
    write_cmd(s, &command).map_err(|e| e.to_string())
}

/// Type a line into the running command (e.g. answering a y/N question).
#[tauri::command]
pub fn shell_write(state: State<'_, ShellManager>, id: u32, text: String) -> Result<(), String> {
    let mut map = state.shells.lock().unwrap();
    let s = map.get_mut(&id).ok_or("shell is not running")?;
    s.writer.write_all(format!("{text}\n").as_bytes()).and_then(|_| s.writer.flush()).map_err(|e| e.to_string())
}

/// Whether what's typed for the running command should show: false while
/// it has the terminal's echo off (a password), so the prompt hides it.
#[tauri::command]
pub fn shell_echo(state: State<'_, ShellManager>, id: u32) -> Result<bool, String> {
    let map = state.shells.lock().unwrap();
    let s = map.get(&id).ok_or("shell is not running")?;
    Ok(echo_is_on(&*s.master).unwrap_or(true))
}

/// Ctrl-C for the running command.
#[tauri::command]
pub fn shell_interrupt(state: State<'_, ShellManager>, id: u32) -> Result<(), String> {
    ctrl_c(&state.shells, id)
}

/// Keystrokes from the embedded terminal, written as-is.
#[tauri::command]
pub fn shell_write_raw(state: State<'_, ShellManager>, id: u32, data: String) -> Result<(), String> {
    let mut map = state.shells.lock().unwrap();
    let s = map.get_mut(&id).ok_or("shell is not running")?;
    s.writer.write_all(data.as_bytes()).and_then(|_| s.writer.flush()).map_err(|e| e.to_string())
}

/// Match the PTY to the embedded terminal's size (programs get SIGWINCH).
#[tauri::command]
pub fn shell_resize(state: State<'_, ShellManager>, id: u32, cols: u16, rows: u16) -> Result<(), String> {
    let map = state.shells.lock().unwrap();
    let s = map.get(&id).ok_or("shell is not running")?;
    s.master
        .resize(PtySize { rows: rows.max(2), cols: cols.max(10), pixel_width: 0, pixel_height: 0 })
        .map_err(|e| e.to_string())
}

/// How long a program asked to end may take before it's killed.
const END_WAIT: Duration = Duration::from_millis(1500);

/// The program in the terminal's foreground (its process group), unless
/// that's the tab's shell itself.
fn foreground_job(master: &(dyn MasterPty + Send), shell: Option<i32>) -> Option<i32> {
    master.process_group_leader().filter(|&g| g > 1 && Some(g) != shell)
}

/// End the program in the terminal (ssh, vim…) as closing a terminal's window
/// would. Nothing is typed: whatever runs on the far side of ssh would get it.
/// The shell then reports the end of the command as always. Returns the
/// program it told to end, to be killed if it's still there after a while.
fn end_job(master: &(dyn MasterPty + Send), shell: Option<i32>) -> Option<i32> {
    let job = foreground_job(master, shell)?;
    unsafe {
        libc::killpg(job, libc::SIGHUP);
        libc::killpg(job, libc::SIGCONT); // a stopped one wouldn't notice
    }
    Some(job)
}

/// "Disconnect" / "Stop it": end what runs in the tab's terminal.
#[tauri::command]
pub fn shell_end(state: State<'_, ShellManager>, id: u32) -> Result<(), String> {
    let job = {
        let map = state.shells.lock().unwrap();
        let s = map.get(&id).ok_or("shell is not running")?;
        if !s.busy {
            return Ok(());
        }
        end_job(&*s.master, s.pid)
    };
    // The shell itself is at it (a builtin, a loop), or lost track: Ctrl-C.
    let Some(job) = job else { return ctrl_c(&state.shells, id) };
    let shells = state.shells.clone();
    thread::spawn(move || {
        thread::sleep(END_WAIT);
        if let Some(s) = shells.lock().unwrap().get(&id) {
            if foreground_job(&*s.master, s.pid) == Some(job) {
                unsafe { libc::killpg(job, libc::SIGKILL) };
            }
        }
    });
    Ok(())
}

#[tauri::command]
pub fn shell_close(state: State<'_, ShellManager>, id: u32) {
    if let Some(mut s) = state.shells.lock().unwrap().remove(&id) {
        kill_shell(&mut s);
    }
}

fn is_executable(p: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let ok = std::fs::metadata(p).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false);
    // macOS file systems ignore case: "Yes" would open /usr/bin/yes. Only an
    // entry with exactly this name counts, so "Yes, start" stays a prompt.
    ok && match (p.parent(), p.file_name()) {
        (Some(dir), Some(name)) => std::fs::read_dir(dir)
            .map(|rd| rd.flatten().any(|e| e.file_name() == name))
            .unwrap_or(false),
        _ => false,
    }
}

/// Background check for a word the UI doesn't know: is it an executable on
/// PATH right now, or a path (`./run.sh`, `bin/tool`, `~/x`) to one?
#[tauri::command]
pub fn command_exists(word: String, cwd: String) -> bool {
    let word = word.trim();
    if word.is_empty() || word.len() > 255 {
        return false;
    }
    if word.contains('/') {
        let p = if word.starts_with('/') || word.starts_with('~') {
            expand_home(word)
        } else {
            expand_home(&cwd).join(word)
        };
        return is_executable(&p);
    }
    crate::registry::login_path().split(':').any(|dir| is_executable(&PathBuf::from(dir).join(word)))
}

/// Executable names on the login PATH plus common shell builtins — used by the
/// UI to tell commands from prompts.
#[tauri::command]
pub fn shell_commands() -> Vec<String> {
    let mut names: Vec<String> = BUILTINS.iter().map(|s| s.to_string()).collect();
    for dir in crate::registry::login_path().split(':') {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            use std::os::unix::fs::PermissionsExt;
            // follow symlinks: Homebrew, nix, asdf… install commands as links
            let Ok(meta) = std::fs::metadata(e.path()) else { continue };
            if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
                if let Some(n) = e.file_name().to_str() {
                    names.push(n.to_string());
                }
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

const BUILTINS: &[&str] = &[
    "cd", "pwd", "echo", "export", "unset", "source", ".", "alias", "unalias", "set", "type", "which",
    "history", "jobs", "fg", "bg", "kill", "exit", "pushd", "popd", "dirs", "printf", "read", "eval",
    "exec", "test", "[", "ulimit", "umask", "wait", "true", "false", "builtin", "command", "hash",
    "rehash", "setopt", "unsetopt", "print", "whence", "where", "time",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(items: Vec<Item>) -> Vec<String> {
        items
            .into_iter()
            .map(|i| match i {
                Item::Line(t) => format!("L:{t}"),
                Item::Partial(t) => format!("P:{t}"),
                Item::Ready(c) => format!("R:{c}"),
                Item::Done(code, c) => format!("D:{code}:{c}"),
                Item::RawOn { forced, .. } => format!("RAW-ON{}", if forced { "!" } else { "" }),
                Item::RawOff => "RAW-OFF".into(),
                Item::Data(d) => format!("B:{}", String::from_utf8_lossy(&d)),
                Item::Names(n) => format!("N:{n}"),
                Item::Clear => "CLEAR".into(),
            })
            .collect()
    }

    #[test]
    fn parses_protocol() {
        let mut p = Parser::new();
        // rc noise before ready is dropped
        assert_eq!(lines(p.feed(b"Last login: x\r\n\x1b]7770;ready;0;/Users/me\x07")), vec!["R:/Users/me"]);
        // output split across reads, colors stripped
        assert_eq!(lines(p.feed(b"hel")), vec!["P:hel"]);
        assert_eq!(lines(p.feed(b"lo\r\n\x1b[35m/tmp\x1b[0m\r\n")), vec!["L:hello", "L:\x1b[0;35m/tmp\x1b[0m"]);
        // output without trailing newline right before the marker
        assert_eq!(
            lines(p.feed(b"no newline\x1b]7770;done;0;/tmp\x07")),
            vec!["L:no newline", "D:0:/tmp"]
        );
        // marker split across reads
        assert!(lines(p.feed(b"\x1b]7770;done;1")).is_empty());
        assert_eq!(lines(p.feed(b"30;/tmp\x07")), vec!["D:130:/tmp"]);
    }

    #[test]
    fn a_cleared_screen_clears_the_output() {
        let mut p = Parser::new();
        p.feed(b"\x1b]7770;ready;0;/tmp\x07");
        // clear (macOS and Linux), tput clear, printf '\ec': text before it on its line goes too.
        assert_eq!(lines(p.feed(b"before\r\n\x1b[3J\x1b[H\x1b[2Jafter\r\n")), vec!["L:before", "CLEAR", "L:after"]);
        assert_eq!(lines(p.feed(b"\x1b[H\x1b[2J\x1b[3J\x1b]7770;done;0;/tmp\x07")), vec!["CLEAR", "D:0:/tmp"]);
        assert_eq!(lines(p.feed(b"gone\x1bcshown\r\n")), vec!["CLEAR", "L:shown"]);
        // Split across reads: held back, not shown as a partial line.
        assert!(lines(p.feed(b"\x1b[2")).is_empty());
        assert_eq!(lines(p.feed(b"J\x1b]7770;done;0;/tmp\x07")), vec!["CLEAR", "D:0:/tmp"]);
        // Not the cursor moving alone, nor line erasing.
        assert_eq!(lines(p.feed(b"\x1b[Hxy\x1b[K\r\n")), vec!["L:xy"]);
    }

    #[test]
    fn the_chosen_shell_is_zsh_or_bash() {
        // Nothing chosen: the login shell.
        assert_eq!(resolve_shell(None).unwrap(), pick_shell());
        assert_eq!(resolve_shell(Some("  ")).unwrap(), pick_shell());
        // A name is looked up, a path taken as it is.
        // (Ubuntu comes without zsh.)
        let zsh = is_executable(std::path::Path::new("/bin/zsh"));
        if zsh {
            assert_eq!(resolve_shell(Some("zsh")).unwrap(), "/bin/zsh");
        }
        assert_eq!(resolve_shell(Some("/bin/bash")).unwrap(), "/bin/bash");
        // Others are turned down, with where to change it.
        assert!(resolve_shell(Some("/bin/sh")).unwrap_err().contains("isn't zsh or bash"));
        assert!(resolve_shell(Some("/nowhere/zsh")).unwrap_err().contains("isn't there"));
        let c = shell_choices();
        let mine = if zsh { "/bin/zsh" } else { "/bin/bash" };
        assert!(c.installed.iter().any(|p| p == mine), "{:?}", c.installed);
        assert!(!c.installed.iter().any(|p| p.ends_with("/sh")), "{:?}", c.installed);
    }

    #[test]
    fn a_startup_that_waits_is_shown_until_the_shell_is_ready() {
        let mut p = Parser::new();
        // Startup output is held back while the shell starts…
        assert!(lines(p.feed(b"Last login: x\r\n[oh-my-zsh] Would you like to update? [Y/n] ")).is_empty());
        // …and shown when it doesn't get ready: the question waits for an answer.
        let mut out = vec![];
        p.show_startup(&mut out);
        assert_eq!(lines(out), vec!["RAW-ON!", "B:Last login: x\r\n", "B:[oh-my-zsh] Would you like to update? [Y/n] "]);
        // Typed answers echo back in the terminal; the shell's markers end it.
        assert_eq!(lines(p.feed(b"n\r\n\x1b]7770;names;0;ll gs\x07\x1b]7770;ready;0;/Users/me\x07")),
            vec!["B:n\r\n", "RAW-OFF", "N:ll gs", "R:/Users/me"]);
        // A ready shell's startup isn't shown again.
        let mut out = vec![];
        p.show_startup(&mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn alternate_screen_switches_to_raw() {
        let mut p = Parser::new();
        p.feed(b"\x1b]7770;ready;0;/\x07");
        // vim/top: everything from the alt-screen switch on is raw
        assert_eq!(lines(p.feed(b"before\r\n\x1b[?1049h\x1b[2Jhello")),
            vec!["L:before", "RAW-ON", "B:\x1b[?1049h\x1b[2Jhello"]);
        // exit sequence split across reads is held back, then ends raw mode
        assert_eq!(lines(p.feed(b"bye\x1b[?10")), vec!["B:bye"]);
        assert_eq!(lines(p.feed(b"49l\r\n\x1b]7770;done;0;/\x07")), vec!["B:\x1b[?1049l", "RAW-OFF", "L:", "D:0:/"]);
    }

    #[test]
    fn forced_raw_ends_at_marker_and_foreign_shell_is_detected() {
        let mut p = Parser::new();
        p.feed(b"\x1b]7770;ready;0;/\x07");
        let mut out = vec![];
        p.enter_raw(true, &mut out);
        // ssh: alt-screen exit inside the session doesn't end forced raw mode
        assert_eq!(lines(p.feed(b"remote$ \x1b[?1049l")), vec!["B:remote$ \x1b[?1049l"]);
        assert_eq!(lines(p.feed(b"logout\r\n\x1b]7770;done;0;/home\x07")), vec!["B:logout\r\n", "RAW-OFF", "D:0:/home"]);
        // a shell without our wrapper → terminal mode
        assert_eq!(lines(p.feed(b"bash: __paw_run: command not found\r\nroot@box:~# ")),
            vec!["L:bash: __paw_run: command not found", "RAW-ON!", "B:root@box:~# "]);
    }
}

#[cfg(test)]
mod pty_tests {
    use super::*;

    /// Real PTY + the user's shell: `cargo test pty_roundtrip -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn pty_roundtrip() {
        let shell = pick_shell();
        let pair = native_pty_system().openpty(PtySize { rows: 50, cols: 160, pixel_width: 0, pixel_height: 0 }).unwrap();
        let mut cmd = CommandBuilder::new(&shell);
        cmd.args(["-l", "-i"]);
        cmd.cwd(expand_home("~"));
        for (k, v) in std::env::vars() { cmd.env(k, v); }
        cmd.env("TERM", "xterm-256color");
        if !shell.ends_with("bash") {
            cmd.env("ZDOTDIR", prepare_zdotdir().unwrap());
        }
        let mut child = pair.slave.spawn_command(cmd).unwrap();
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().unwrap();
        let mut writer = pair.master.take_writer().unwrap();
        if shell.ends_with("bash") {
            writer.write_all(bash_setup_line().as_bytes()).unwrap();
        }
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let mut p = Parser::new();
            let mut buf = [0u8; 8192];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 { break; }
                for it in p.feed(&buf[..n]) { let _ = tx.send(it); }
            }
        });
        let wait = |want_done: bool| -> Vec<String> {
            let mut got = vec![];
            while let Ok(it) = rx.recv_timeout(Duration::from_secs(15)) {
                match it {
                    Item::Line(t) => got.push(t),
                    Item::Partial(_) => {}
                    Item::Ready(c) => { got.push(format!("<ready {c}>")); if !want_done { break; } }
                    Item::Done(code, c) => { got.push(format!("<done {code} {c}>")); break; }
                    Item::RawOn { .. } => got.push("<raw on>".into()),
                    Item::RawOff => got.push("<raw off>".into()),
                    Item::Data(d) => got.push(format!("<{} raw bytes>", d.len())),
                    Item::Names(n) => got.push(format!("<{} names>", n.split_whitespace().count())),
                    Item::Clear => got.push("<clear>".into()),
                }
            }
            got
        };
        println!("{:?}", wait(false));
        for c in ["echo hello && pwd", "cd /tmp", "ls -d /tmp", "false", "printf 'x\\ny'", "echo \"HISTFILE=[$HISTFILE] ZDOTDIR=[$ZDOTDIR]\"", "alias | wc -l", "alias pawtest=true", "pwd"] {
            writer.write_all(format!("__paw_run {}\n", sq(c)).as_bytes()).unwrap();
            println!("{c:22} => {:?}", wait(true));
        }
        writer.write_all(format!("__paw_run {}\n", sq("sleep 5")).as_bytes()).unwrap();
        thread::sleep(Duration::from_millis(500));
        writer.write_all(b"\x03").unwrap();
        println!("{:22} => {:?}", "sleep 5 + ^C", wait(true));
        let _ = child.kill();
    }
}

#[cfg(test)]
mod raw_pty_tests {
    use super::*;

    /// `cargo test raw_programs -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn raw_programs() {
        let shell = pick_shell();
        let pair = native_pty_system().openpty(PtySize { rows: 30, cols: 100, pixel_width: 0, pixel_height: 0 }).unwrap();
        let mut cmd = CommandBuilder::new(&shell);
        cmd.args(["-l", "-i"]);
        cmd.cwd(expand_home("~"));
        for (k, v) in std::env::vars() { cmd.env(k, v); }
        cmd.env("TERM", "xterm-256color");
        if !shell.ends_with("bash") { cmd.env("ZDOTDIR", prepare_zdotdir().unwrap()); }
        let mut child = pair.slave.spawn_command(cmd).unwrap();
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().unwrap();
        let mut writer = pair.master.take_writer().unwrap();
        let want_raw = Arc::new(AtomicBool::new(false));
        let wr = want_raw.clone();
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        thread::spawn(move || {
            let mut p = Parser::new();
            let mut buf = [0u8; 8192];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 { break; }
                let mut items = vec![];
                if wr.swap(false, Ordering::SeqCst) { p.enter_raw(true, &mut items); }
                items.extend(p.feed(&buf[..n]));
                for it in items {
                    let s = match it {
                        Item::Line(t) => format!("line {t:?}"),
                        Item::Partial(_) => continue,
                        Item::Ready(_) => "ready".into(),
                        Item::Done(c, _) => format!("done {c}"),
                        Item::RawOn { forced, .. } => format!("RAW ON (forced={forced})"),
                        Item::RawOff => "RAW OFF".into(),
                        Item::Data(d) => format!("data {}B", d.len()),
                        Item::Names(_) => continue,
                        Item::Clear => "CLEAR".into(),
                    };
                    let _ = tx.send(s);
                }
            }
        });
        let collect = |until: &str| -> Vec<String> {
            let mut got: Vec<String> = vec![];
            while let Ok(s) = rx.recv_timeout(Duration::from_secs(10)) {
                let stop = s.starts_with(until);
                // squash consecutive data chunks
                if s.starts_with("data") && got.last().map_or(false, |l| l.starts_with("data")) { continue; }
                got.push(s);
                if stop { break; }
            }
            got
        };
        println!("{:?}", collect("ready"));
        // 1. vim: alternate screen in, alternate screen out
        writer.write_all(format!("__paw_run {}\n", sq("vim -u NONE -N -c 'sleep 300m' -c q")).as_bytes()).unwrap();
        println!("vim      => {:?}", collect("done"));
        // 2. python REPL: forced raw, typed input, exits at the end marker
        want_raw.store(true, Ordering::SeqCst);
        writer.write_all(format!("__paw_run {}\n", sq("python3 -q")).as_bytes()).unwrap();
        thread::sleep(Duration::from_millis(800));
        writer.write_all(b"print(6*7)\r").unwrap();
        thread::sleep(Duration::from_millis(300));
        writer.write_all(b"exit()\r").unwrap();
        println!("python3  => {:?}", collect("done"));
        // 3a. interactive commands run with the terminal's echo on (ssh copies it
        // to the remote terminal, whose shell then shows what you type); off after.
        let probe = "stty -a | tr ' ' '\\n' | grep -E '^-?echo$'";
        writer.write_all(format!("__paw_run {}\n", sq(probe)).as_bytes()).unwrap();
        println!("plain    => {:?}", collect("done"));
        writer.write_all(format!("__paw_run {}\n", sq(&with_echo(probe))).as_bytes()).unwrap();
        println!("tty      => {:?}", collect("done"));
        writer.write_all(format!("__paw_run {}\n", sq(probe)).as_bytes()).unwrap();
        println!("after    => {:?}", collect("done"));
        // 3. nested shell without our wrapper → terminal mode
        writer.write_all(format!("__paw_run {}\n", sq("bash --norc -i")).as_bytes()).unwrap();
        thread::sleep(Duration::from_millis(500));
        writer.write_all(format!("__paw_run {}\n", sq("ls")).as_bytes()).unwrap();
        let got = collect("RAW ON");
        println!("nested   => {:?}", got);
        let _ = child.kill();
    }
}

#[cfg(test)]
mod echo_tests {
    use super::*;

    /// A real bash in a PTY, set up as Paw sets up its hidden shell (without
    /// rc files, so the test doesn't depend on the machine).
    #[test]
    fn answers_show_after_the_question_and_passwords_never_show() {
        if !std::path::Path::new("/bin/bash").exists() {
            return;
        }
        let pair = native_pty_system().openpty(PtySize { rows: 50, cols: 160, pixel_width: 0, pixel_height: 0 }).unwrap();
        let mut cmd = CommandBuilder::new("/bin/bash");
        cmd.args(["--norc", "--noprofile", "-i"]);
        cmd.env("TERM", "xterm-256color");
        let mut child = pair.slave.spawn_command(cmd).unwrap();
        drop(pair.slave);
        let master = pair.master;
        let mut reader = master.try_clone_reader().unwrap();
        let mut writer = master.take_writer().unwrap();
        writer.write_all(bash_setup_line().as_bytes()).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let mut p = Parser::new();
            let mut buf = [0u8; 8192];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 { break; }
                for it in p.feed(&buf[..n]) { let _ = tx.send(it); }
            }
        });
        // Lines until the item `stop` says to stop at.
        let until = |stop: &dyn Fn(&Item) -> bool| -> Vec<String> {
            let mut got = vec![];
            while let Ok(it) = rx.recv_timeout(Duration::from_secs(10)) {
                if let Item::Line(t) = &it { got.push(t.clone()); }
                if stop(&it) { return got; }
            }
            panic!("timed out; got {got:?}");
        };
        let partial = |want: &'static str| move |it: &Item| matches!(it, Item::Partial(p) if p.contains(want));
        let done = |it: &Item| matches!(it, Item::Done(..));
        until(&|it| matches!(it, Item::Ready(_)));
        // Between commands, echo is off: Paw's own lines never show.
        assert_eq!(echo_is_on(&*master), Some(false));
        let run = |w: &mut Box<dyn Write + Send>, c: &str| {
            echo_off(&*master);
            w.write_all(format!("__paw_run {}\n", sq(&with_echo(c))).as_bytes()).unwrap();
        };

        // A question: what's typed shows after it, as in a terminal.
        run(&mut writer, r#"printf 'Name: '; read n; echo "got [$n]""#);
        until(&partial("Name:"));
        assert_eq!(echo_is_on(&*master), Some(true));
        writer.write_all(b"Paw\n").unwrap();
        let got = until(&done);
        assert!(got.iter().any(|l| l == "Name: Paw"), "{got:?}");
        assert!(got.iter().any(|l| l == "got [Paw]"), "{got:?}");
        assert_eq!(echo_is_on(&*master), Some(false));

        // A password: the program turns echo off, and what's typed never shows.
        run(&mut writer, r#"printf 'Password: '; read -s p; echo; echo "length ${#p}""#);
        until(&partial("Password:"));
        let off = (0..50).any(|_| { thread::sleep(Duration::from_millis(20)); echo_is_on(&*master) == Some(false) });
        assert!(off, "echo stayed on for a password");
        writer.write_all(b"s3cret-pw\n").unwrap();
        let got = until(&done);
        assert!(got.iter().all(|l| !l.contains("s3cret")), "{got:?}");
        assert!(got.iter().any(|l| l == "length 9"), "{got:?}");

        // An interrupted command can leave echo on; Paw's next line still doesn't show.
        run(&mut writer, "stty echo; true");
        until(&done);
        run(&mut writer, "echo after");
        let got = until(&done);
        assert_eq!(got, vec!["after"]);
        let _ = child.kill();
    }
}

#[cfg(test)]
mod interrupt_tests {
    use super::*;

    /// A flood of output (`yes`) stops at Ctrl-C, in bash and in zsh set up
    /// as Paw sets them up. `cargo test ctrl_c_stops -- --nocapture`
    #[test]
    fn ctrl_c_stops_a_command_that_floods_the_output() {
        for shell in ["/bin/bash", "/bin/zsh"] {
            if !std::path::Path::new(shell).exists() {
                continue;
            }
            let pair = native_pty_system().openpty(PtySize { rows: 50, cols: 160, pixel_width: 0, pixel_height: 0 }).unwrap();
            let mut cmd = CommandBuilder::new(shell);
            if shell.ends_with("bash") {
                cmd.args(["--norc", "--noprofile", "-i"]);
            } else {
                cmd.args(["-l", "-i"]);
                cmd.env("ZDOTDIR", prepare_zdotdir().unwrap());
            }
            cmd.env("TERM", "xterm-256color");
            let mut child = pair.slave.spawn_command(cmd).unwrap();
            drop(pair.slave);
            let master = pair.master;
            // As Paw reads it: the reader thread, and a parser taking its chunks.
            let chunks = spawn_reader(master.try_clone_reader().unwrap());
            let mut writer = master.take_writer().unwrap();
            if shell.ends_with("bash") {
                writer.write_all(bash_setup_line().as_bytes()).unwrap();
            }
            let (tx, rx) = std::sync::mpsc::channel();
            thread::spawn(move || {
                let mut p = Parser::new();
                while let Ok(c) = chunks.recv() {
                    for it in p.feed(&c) { if matches!(it, Item::Line(_)) { continue; } let _ = tx.send(it); }
                    let _ = tx.send(Item::Line(String::new())); // a chunk was parsed
                }
            });
            let wait = |what: &str, secs: u64, stop: &dyn Fn(&Item) -> bool| -> usize {
                let end = std::time::Instant::now() + Duration::from_secs(secs);
                let mut lines = 0;
                while std::time::Instant::now() < end {
                    if let Ok(it) = rx.recv_timeout(Duration::from_millis(100)) {
                        if matches!(it, Item::Line(_)) { lines += 1; }
                        if stop(&it) { return lines; }
                    }
                }
                panic!("{shell}: no {what} within {secs}s ({lines} lines)");
            };
            wait("ready", 15, &|it| matches!(it, Item::Ready(_)));
            echo_off(&*master);
            writer.write_all(format!("__paw_run {}\n", sq(&with_echo("yes"))).as_bytes()).unwrap();
            wait("output", 5, &|it| matches!(it, Item::Line(_)));
            thread::sleep(Duration::from_millis(300));
            writer.write_all(b"\x03").unwrap();
            writer.flush().unwrap();
            let after = wait("end of the command", 5, &|it| matches!(it, Item::Done(..)));
            println!("{shell}: stopped; {after} chunks parsed after Ctrl-C");
            let _ = child.kill();
        }
    }
}

#[cfg(test)]
mod end_tests {
    use super::*;

    /// "Disconnect" ends a program that has the terminal in raw mode with echo
    /// off, as ssh does, also one that ignores Ctrl-C and hangups; the shell
    /// reports the end and runs the next command. In bash and in zsh.
    #[test]
    fn ending_the_terminals_program_brings_the_shell_back() {
        let home = std::env::temp_dir().join(format!("paw-end-test-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        for shell in ["/bin/bash", "/bin/zsh"] {
            if !std::path::Path::new(shell).exists() {
                continue;
            }
            let pair = native_pty_system().openpty(PtySize { rows: 50, cols: 160, pixel_width: 0, pixel_height: 0 }).unwrap();
            let mut cmd = CommandBuilder::new(shell);
            if shell.ends_with("bash") {
                cmd.args(["--norc", "--noprofile", "-i"]);
            } else {
                cmd.args(["-l", "-i"]);
                cmd.env("ZDOTDIR", prepare_zdotdir().unwrap());
                // Not this machine's startup files, which may ask something.
                cmd.env("HOME", &home);
            }
            cmd.env("TERM", "xterm-256color");
            let mut child = pair.slave.spawn_command(cmd).unwrap();
            let pid = child.process_id().map(|p| p as i32);
            drop(pair.slave);
            let master = pair.master;
            let chunks = spawn_reader(master.try_clone_reader().unwrap());
            let mut writer = master.take_writer().unwrap();
            if shell.ends_with("bash") {
                writer.write_all(bash_setup_line().as_bytes()).unwrap();
            }
            let (tx, rx) = std::sync::mpsc::channel();
            thread::spawn(move || {
                let mut p = Parser::new();
                while let Ok(c) = chunks.recv() {
                    for it in p.feed(&c) { let _ = tx.send(it); }
                }
            });
            let wait = |what: &str, stop: &dyn Fn(&Item) -> bool| {
                let end = std::time::Instant::now() + Duration::from_secs(15);
                while std::time::Instant::now() < end {
                    if let Ok(it) = rx.recv_timeout(Duration::from_millis(100)) {
                        if stop(&it) { return; }
                    }
                }
                panic!("{shell}: no {what}");
            };
            wait("ready", &|it| matches!(it, Item::Ready(_)));
            assert_eq!(foreground_job(&*master, pid), None, "{shell}: the shell itself isn't a job");
            for (traps, hard) in [("", false), ("trap '' INT HUP TERM; ", true)] {
                echo_off(&*master);
                let far = format!("/bin/sh -c {}", sq(&format!("{traps}stty raw -echo; printf 'on\\r\\n'; while :; do sleep 1; done")));
                writer.write_all(format!("__paw_run {}\n", sq(&with_echo(&far))).as_bytes()).unwrap();
                wait("start of the program", &|it| matches!(it, Item::Line(l) if l.trim() == "on"));
                assert_eq!(echo_is_on(&*master), Some(false));
                let job = end_job(&*master, pid).expect("a job in the foreground");
                if hard {
                    thread::sleep(Duration::from_millis(300));
                    assert_eq!(foreground_job(&*master, pid), Some(job), "{shell}: it ignores the hangup");
                    unsafe { libc::killpg(job, libc::SIGKILL) };
                }
                wait("end of the command", &|it| matches!(it, Item::Done(..)));
                echo_off(&*master);
                writer.write_all(format!("__paw_run {}\n", sq(&with_echo("echo next"))).as_bytes()).unwrap();
                wait("the next command", &|it| matches!(it, Item::Line(l) if l.trim() == "next"));
                wait("its end", &|it| matches!(it, Item::Done(0, _)));
            }
            let _ = child.kill();
        }
        let _ = std::fs::remove_dir_all(&home);
    }
}

#[cfg(test)]
mod typed_ahead_tests {
    use super::*;

    /// Letters typed while the shell starts (its startup files ask something)
    /// don't get stuck to the first command, and Ctrl-C ends a command the
    /// shell lost track of, but isn't followed by a line of Paw's while a
    /// program still runs. In bash and in zsh.
    #[test]
    fn letters_typed_ahead_dont_spoil_a_command_and_ctrl_c_always_ends_one() {
        let home = std::env::temp_dir().join(format!("paw-ahead-test-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join(".zshrc"), "printf 'update? '; read -k1 a; sleep 1\n").unwrap();
        for shell in ["/bin/bash", "/bin/zsh"] {
            if !std::path::Path::new(shell).exists() {
                continue;
            }
            let bash = shell.ends_with("bash");
            let pair = native_pty_system().openpty(PtySize { rows: 50, cols: 160, pixel_width: 0, pixel_height: 0 }).unwrap();
            let mut cmd = CommandBuilder::new(shell);
            if bash {
                cmd.args(["--norc", "--noprofile", "-i"]);
            } else {
                cmd.args(["-l", "-i"]);
                cmd.env("ZDOTDIR", prepare_zdotdir().unwrap());
                cmd.env("HOME", &home);
            }
            cmd.env("TERM", "xterm-256color");
            let child = pair.slave.spawn_command(cmd).unwrap();
            let pid = child.process_id().map(|p| p as i32);
            drop(pair.slave);
            let chunks = spawn_reader(pair.master.try_clone_reader().unwrap());
            let mut writer = pair.master.take_writer().unwrap();
            if bash {
                writer.write_all(bash_setup_line().as_bytes()).unwrap();
            } else {
                thread::sleep(Duration::from_millis(700));
                writer.write_all(b"n").unwrap(); // the answer
                thread::sleep(Duration::from_millis(300));
                writer.write_all(b"inst").unwrap(); // and typed on
            }
            let shells = Arc::new(Mutex::new(HashMap::from([(1, Shell {
                writer, master: pair.master, want_raw: Default::default(), child, pid,
                ready: true, busy: false, runs: 0, queued: vec![],
            })])));
            let (tx, rx) = std::sync::mpsc::channel();
            thread::spawn(move || {
                let mut p = Parser::new();
                while let Ok(c) = chunks.recv() {
                    for it in p.feed(&c) { let _ = tx.send(it); }
                }
            });
            // The lines until the end of a command, and its exit code.
            let done = |what: &str, secs: u64| -> Option<(Vec<String>, i32)> {
                let end = std::time::Instant::now() + Duration::from_secs(secs);
                let mut got = vec![];
                while std::time::Instant::now() < end {
                    match rx.recv_timeout(Duration::from_millis(50)) {
                        Ok(Item::Line(l)) if l.is_empty() => {} // bash, after Ctrl-C
                        Ok(Item::Line(l)) => got.push(l),
                        Ok(Item::Done(code, _)) => return Some((got, code)),
                        Ok(Item::RawOn { .. }) => panic!("{shell}: {what}: taken for another shell"),
                        _ => {}
                    }
                }
                None
            };
            let end = std::time::Instant::now() + Duration::from_secs(15);
            while !matches!(rx.recv_timeout(Duration::from_millis(100)), Ok(Item::Ready(_))) {
                assert!(std::time::Instant::now() < end, "{shell}: not ready");
            }
            let with = |f: &dyn Fn(&mut Shell)| f(shells.lock().unwrap().get_mut(&1).unwrap());
            if bash {
                with(&|s| s.writer.write_all(b"inst").unwrap());
                thread::sleep(Duration::from_millis(100));
            }
            with(&|s| write_cmd(s, &with_echo("echo hi")).unwrap());
            assert_eq!(done("echo", 10), Some((vec!["hi".to_string()], 0)), "{shell}");

            // A command the shell never got: only Paw waits for its end.
            with(&|s| { s.busy = true; s.runs += 1; });
            ctrl_c(&shells, 1).unwrap();
            assert_eq!(done("lost", 10), Some((vec![], 130)), "{shell}");
            with(&|s| s.busy = false);
            with(&|s| write_cmd(s, &with_echo("echo again")).unwrap());
            assert_eq!(done("again", 10), Some((vec!["again".to_string()], 0)), "{shell}");

            // A program that ignores Ctrl-C and reads: it gets nothing from Paw.
            with(&|s| write_cmd(s, &with_echo("/bin/sh -c 'trap \"\" INT; echo on; read x; echo \"[$x]\"'")).unwrap());
            thread::sleep(Duration::from_millis(500));
            ctrl_c(&shells, 1).unwrap();
            assert_eq!(done("stubborn", 2).map(|d| d.1), None, "{shell}: something was typed into the program");
            with(&|s| s.writer.write_all(b"me\n").unwrap());
            let (_, code) = done("answer", 10).unwrap_or_else(|| panic!("{shell}: no end"));
            println!("{shell}: ended with {code}");
            with(&|s| { s.busy = false; kill_shell(s) });
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_glued_command_isnt_another_shell() {
        let raw = |line: &str| {
            let mut p = Parser::new();
            p.ready = true;
            p.feed(line.as_bytes()).iter().any(|i| matches!(i, Item::RawOn { .. }))
        };
        assert!(raw("zsh: command not found: __paw_run\r\n"));
        assert!(raw("bash: __paw_run: command not found\r\n"));
        assert!(!raw("zsh: command not found: inst__paw_run\r\n"));
    }
}

#[cfg(test)]
mod command_list_tests {
    /// `cargo test commands_include_symlinked -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn commands_include_symlinked() {
        let list = super::shell_commands();
        for c in ["nvim", "git", "node", "htop", "cargo"] {
            println!("{c:6} {}", if list.iter().any(|x| x == c) { "found" } else { "missing" });
        }
        println!("{} commands total", list.len());
    }
}

#[cfg(test)]
mod flood_tests {
    use super::*;

    #[test]
    fn caps_lines_per_command_and_reports_skipped() {
        let mut b = OutputBatch::default();
        for i in 0..(MAX_LINES_PER_COMMAND + 5) {
            b.line(format!("line {i}"));
        }
        assert_eq!(b.lines.len(), MAX_LINES_PER_COMMAND + 1); // + the truncation notice
        assert!(b.lines.last().unwrap().starts_with("… output truncated"));
        b.partial("Continue? ".into());
        assert!(b.partial.is_none(), "no partials once truncated");
        b.lines.clear();
        b.command_done();
        assert_eq!(b.lines, vec!["… 5 more lines were not shown".to_string()]);
        b.lines.clear();
        b.line("next command".into());
        assert_eq!(b.lines, vec!["next command".to_string()]);
    }

    #[test]
    fn executable_lookup_is_case_exact() {
        // /bin/ls exists; /bin/LS resolves on case-insensitive volumes but must not count.
        assert!(is_executable(std::path::Path::new("/bin/ls")));
        assert!(!is_executable(std::path::Path::new("/bin/LS")));
        assert!(!command_exists("Yes".into(), "/".into()));
        assert!(command_exists("yes".into(), "/".into()));
    }
}
