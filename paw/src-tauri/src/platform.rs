//! What differs between macOS and Linux, in one place: opening a link or a
//! folder with the desktop's app for it, and the menu's default shortcuts.

use std::ffi::OsStr;

/// Open a link, file or folder with the desktop's app for it (`open` on
/// macOS, `xdg-open` on Linux), without waiting for it.
pub fn open(target: impl AsRef<OsStr>) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("/usr/bin/open");
    #[cfg(not(target_os = "macos"))]
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| {
            if cfg!(target_os = "linux") && e.kind() == std::io::ErrorKind::NotFound {
                std::io::Error::new(e.kind(), "xdg-open isn't installed (it comes with xdg-utils)")
            } else {
                e
            }
        })
}

/// Show a file in the file manager, selected (Finder's Reveal). On Linux
/// through the file manager's FileManager1 interface, else its folder opens.
pub fn reveal(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/bin/open").arg("-R").arg(path).spawn().map(|_| ())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let url = format!("file://{}", percent_path(&path.to_string_lossy()));
        let shown = std::process::Command::new("dbus-send")
            .args(["--session", "--print-reply", "--dest=org.freedesktop.FileManager1", "--type=method_call"])
            .args(["/org/freedesktop/FileManager1", "org.freedesktop.FileManager1.ShowItems"])
            .arg(format!("array:string:{url}"))
            .arg("string:")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if shown {
            return Ok(());
        }
        open(path.parent().unwrap_or(path))
    }
}

/// A path for a file:// URL (and dbus-send, which splits arrays at commas).
#[cfg(not(target_os = "macos"))]
fn percent_path(p: &str) -> String {
    let mut out = String::new();
    for b in p.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A shortcut as macOS writes it ("Shift+Cmd+D"), as this platform takes it.
/// On Linux, Ctrl does what ⌘ does; Paw's ⌃⌘ and ⌥⌘ keys become Ctrl+Alt;
/// and ⌘W becomes Ctrl+Shift+W, as Ctrl+W deletes a word in the prompt.
/// keys.js › keyForPlatform does the same for the window.
pub fn key(mac: &str) -> String {
    if cfg!(target_os = "macos") {
        return mac.to_string();
    }
    linux_key(mac)
}

pub(crate) fn linux_key(mac: &str) -> String {
    let mut parts: Vec<&str> = mac.split('+').collect();
    let Some(k) = parts.pop() else { return mac.to_string() };
    if !parts.contains(&"Cmd") {
        return mac.to_string();
    }
    let has = |m: &str| parts.contains(&m);
    let alt = has("Alt") || has("Ctrl");
    let shift = has("Shift") || (parts.len() == 1 && k == "W");
    let mut out: Vec<&str> = vec!["Ctrl"];
    if alt {
        out.push("Alt");
    }
    if shift {
        out.push("Shift");
    }
    out.push(k);
    out.join("+")
}

#[cfg(test)]
mod tests {
    use super::linux_key;

    #[test]
    fn macos_shortcuts_on_linux() {
        assert_eq!(linux_key("Cmd+T"), "Ctrl+T");
        assert_eq!(linux_key("Shift+Cmd+D"), "Ctrl+Shift+D");
        assert_eq!(linux_key("Ctrl+Cmd+S"), "Ctrl+Alt+S");
        assert_eq!(linux_key("Alt+Cmd+Up"), "Ctrl+Alt+Up");
        assert_eq!(linux_key("Cmd+W"), "Ctrl+Shift+W", "Ctrl+W deletes a word in the prompt");
        assert_eq!(linux_key("Ctrl+R"), "Ctrl+R", "the prompt's own keys stay");
        assert_eq!(linux_key("Shift+Tab"), "Shift+Tab");
    }
}
