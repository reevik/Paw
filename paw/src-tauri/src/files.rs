//! Changing files for a plugin that browses them (the File Browser, with the
//! "files-write" permission): copy, move, rename, make a folder, move to the
//! Trash, and what Get Info shows. Nothing is ever overwritten or deleted
//! outright: a copy next to an existing name gets " copy" (as Finder does), a
//! move or rename onto an existing name is refused, and removing goes to the
//! Trash, where Put Back works.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// A path from the plugin: absolute, and not the file system's root.
fn path_of(p: &str) -> Result<PathBuf, String> {
    let p = Path::new(p.trim());
    if !p.is_absolute() || p.parent().is_none() {
        return Err(format!("“{}” isn't a full path to a file or folder", p.display()));
    }
    Ok(p.to_path_buf())
}

fn folder_of(p: &str) -> Result<PathBuf, String> {
    let d = path_of(p).or_else(|e| if p.trim() == "/" { Ok(PathBuf::from("/")) } else { Err(e) })?;
    if !d.is_dir() {
        return Err(format!("{} isn't a folder", d.display()));
    }
    Ok(d)
}

fn exists(p: &Path) -> bool {
    p.symlink_metadata().is_ok()
}

/// A name for a file or folder: no slashes, not empty, not "." or "..".
fn valid_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') {
        return Err(format!("“{name}” can't be the name of a file or folder"));
    }
    if name.len() > 255 {
        return Err("That name is too long".into());
    }
    Ok(name)
}

/// "report.txt" in `dir`, or the first free "report copy.txt", "report copy 2.txt"…
/// Copying a copy keeps counting ("report copy 3.txt", not "report copy copy").
/// `word` "" (a new folder): "untitled folder", "untitled folder 2"…
fn free_name(dir: &Path, name: &str, word: &str, folder: bool) -> PathBuf {
    let first = dir.join(name);
    if !exists(&first) {
        return first;
    }
    // A file's extension stays at the end ("a copy.txt"); a folder has none.
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 && !folder => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let base = if word.is_empty() {
        stem.to_string()
    } else {
        // "a copy 2" → "a", then " copy".
        let mut root = stem;
        if let Some((head, n)) = root.rsplit_once(' ') {
            if n.chars().all(|c| c.is_ascii_digit()) && head.ends_with(&format!(" {word}")) {
                root = head;
            }
        }
        let root = root.strip_suffix(&format!(" {word}")).unwrap_or(root);
        format!("{root} {word}")
    };
    if !word.is_empty() && !exists(&dir.join(format!("{base}{ext}"))) {
        return dir.join(format!("{base}{ext}"));
    }
    (2..).map(|n| dir.join(format!("{base} {n}{ext}"))).find(|p| !exists(p)).unwrap()
}

/// `inner` is `outer` or inside it (a folder can't go into itself).
fn inside(inner: &Path, outer: &Path) -> bool {
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    canon(inner).starts_with(canon(outer))
}

/// Copy a file, a link (as a link) or a folder with everything in it.
fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    let meta = from.symlink_metadata()?;
    if meta.file_type().is_symlink() {
        let target = std::fs::read_link(from)?;
        #[cfg(unix)]
        return std::os::unix::fs::symlink(target, to);
        #[cfg(not(unix))]
        return std::fs::copy(from, to).map(|_| ());
    }
    if meta.is_dir() {
        std::fs::create_dir(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_all(&e.path(), &to.join(e.file_name()))?;
        }
        let _ = std::fs::set_permissions(to, meta.permissions());
        return Ok(());
    }
    std::fs::copy(from, to).map(|_| ())
}

/// What happened to each path: where it went, or why it didn't.
#[derive(Serialize, Debug, Default)]
pub struct Outcome {
    /// The new paths, in the order asked.
    pub done: Vec<String>,
    /// "name: why" for those that couldn't be done.
    pub failed: Vec<String>,
    /// Those of `done` that were copied, not moved (a copy; a drop from another disk).
    pub copied: Vec<String>,
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

/// Copy one item into `dest` (a folder). A name already there gets " copy" (" copy 2"…).
fn copy_one(s: &str, dest: &Path) -> Result<String, String> {
    let from = path_of(s)?;
    if !exists(&from) {
        return Err("it isn't there any more".to_string());
    }
    if from.is_dir() && inside(dest, &from) {
        return Err("a folder can't be copied into itself".into());
    }
    let to = free_name(dest, &name_of(&from), "copy", from.is_dir());
    copy_all(&from, &to).map_err(|e| {
        let _ = if to.is_dir() { std::fs::remove_dir_all(&to) } else { std::fs::remove_file(&to) };
        e.to_string()
    })?;
    Ok(to.display().to_string())
}

/// Move one item into `dest` (a folder). A name already there is left alone:
/// that one isn't moved. Across disks: a copy, then the original goes.
fn move_one(s: &str, dest: &Path) -> Result<String, String> {
    let from = path_of(s)?;
    if !exists(&from) {
        return Err("it isn't there any more".to_string());
    }
    if from.parent() == Some(dest) {
        return Ok(from.display().to_string()); // already there
    }
    if from.is_dir() && inside(dest, &from) {
        return Err("a folder can't be moved into itself".into());
    }
    let to = dest.join(name_of(&from));
    if exists(&to) {
        return Err(format!("{} already has one with that name", name_of(dest)));
    }
    if std::fs::rename(&from, &to).is_err() {
        // Another disk: a copy, then the original goes (once the copy is whole).
        copy_all(&from, &to).map_err(|e| {
            let _ = if to.is_dir() { std::fs::remove_dir_all(&to) } else { std::fs::remove_file(&to) };
            e.to_string()
        })?;
        let gone = if from.is_dir() && !from.symlink_metadata().map(|m| m.file_type().is_symlink()).unwrap_or(false) {
            std::fs::remove_dir_all(&from)
        } else {
            std::fs::remove_file(&from)
        };
        gone.map_err(|e| format!("copied, but the original couldn't be removed: {e}"))?;
    }
    Ok(to.display().to_string())
}

/// Each source through `one`, into `dest`: what it gave, or "name: why".
fn each(sources: &[String], dest: &str, mut one: impl FnMut(&str, &Path) -> Result<(String, bool), String>) -> Result<Outcome, String> {
    let dest = folder_of(dest)?;
    let mut out = Outcome::default();
    for s in sources {
        match one(s, &dest) {
            Ok((p, copied)) => {
                if copied {
                    out.copied.push(p.clone());
                }
                out.done.push(p);
            }
            Err(e) => out.failed.push(format!("{}: {e}", name_of(Path::new(s)))),
        }
    }
    Ok(out)
}

/// Copy into `dest` (a folder). A name already there gets " copy" (" copy 2"…).
pub fn copy(sources: &[String], dest: &str) -> Result<Outcome, String> {
    each(sources, dest, |s, d| copy_one(s, d).map(|p| (p, true)))
}

/// Move into `dest` (a folder). A name already there is left alone: that one isn't moved.
pub fn move_to(sources: &[String], dest: &str) -> Result<Outcome, String> {
    each(sources, dest, |s, d| move_one(s, d).map(|p| (p, false)))
}

/// Are `a` and `b` on the same disk (file system)? Only Unix can say; elsewhere: no.
fn same_disk(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (a.symlink_metadata(), b.metadata()) {
            (Ok(x), Ok(y)) => x.dev() == y.dev(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (a, b);
        false
    }
}

/// Files dropped on a folder, as Finder takes them: moved when they're on the
/// same disk, copied from another one (the originals stay). `copied` says which.
pub fn drop_into(sources: &[String], dest: &str) -> Result<Outcome, String> {
    each(sources, dest, |s, d| {
        let from = path_of(s)?;
        if same_disk(&from, d) {
            move_one(s, d).map(|p| (p, false))
        } else {
            copy_one(s, d).map(|p| (p, true))
        }
    })
}

/// Give a file or folder a new name, in the same folder. Refused if the name's taken.
pub fn rename(path: &str, name: &str) -> Result<String, String> {
    let from = path_of(path)?;
    if !exists(&from) {
        return Err(format!("{} isn't there any more", name_of(&from)));
    }
    let name = valid_name(name)?;
    let to = from.with_file_name(name);
    if to == from {
        return Ok(to.display().to_string());
    }
    // Taken, unless it's this one under another case ("readme" → "README" on macOS).
    let same = |a: &Path, b: &Path| a.canonicalize().ok().zip(b.canonicalize().ok()).is_some_and(|(x, y)| x == y);
    if exists(&to) && !same(&from, &to) {
        return Err(format!("There's already one named “{name}” in {}", name_of(from.parent().unwrap_or(&from))));
    }
    std::fs::rename(&from, &to).map_err(|e| e.to_string())?;
    Ok(to.display().to_string())
}

/// A new, empty folder in `parent`: `name`, or "untitled folder" (" 2"… when taken).
pub fn new_folder(parent: &str, name: Option<&str>) -> Result<String, String> {
    let dir = folder_of(parent)?;
    let p = match name {
        Some(n) => {
            let n = valid_name(n)?;
            let p = dir.join(n);
            if exists(&p) {
                return Err(format!("There's already one named “{n}” in {}", name_of(&dir)));
            }
            p
        }
        None => free_name(&dir, "untitled folder", "", true),
    };
    std::fs::create_dir(&p).map_err(|e| e.to_string())?;
    Ok(p.display().to_string())
}

/// Move to the Trash (Put Back works).
pub fn trash(paths: &[String]) -> Result<Outcome, String> {
    let mut out = Outcome::default();
    for s in paths {
        let r = path_of(s).and_then(|p| {
            if !exists(&p) {
                return Err("it isn't there any more".into());
            }
            crate::factories::to_trash(&p)
        });
        match r {
            Ok(()) => out.done.push(s.clone()),
            Err(e) => out.failed.push(format!("{}: {e}", name_of(Path::new(s)))),
        }
    }
    Ok(out)
}

/// What Get Info shows.
#[derive(Serialize, Debug, Default)]
pub struct Info {
    pub path: String,
    pub name: String,
    /// "folder", "file" or "link" (a link that points nowhere).
    pub kind: &'static str,
    /// A file's size; a folder's: what's in it, added up (see `partial`).
    pub size: u64,
    /// A folder's files and folders, all the way down.
    pub items: u64,
    /// The folder was too big to add up in time: `size` and `items` are at least that.
    pub partial: bool,
    /// ms since 1970; 0 when the file system doesn't say.
    pub created: u64,
    pub modified: u64,
    /// "rwxr-xr-x".
    pub mode: String,
    pub readonly: bool,
    pub hidden: bool,
    /// Where a link points.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub link: String,
}

fn ms(t: std::io::Result<std::time::SystemTime>) -> u64 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// How long Get Info spends adding up a folder.
const INFO_BUDGET: Duration = Duration::from_secs(3);

pub fn info(path: &str) -> Result<Info, String> {
    let p = if path.trim() == "/" { PathBuf::from("/") } else { path_of(path)? };
    let lmeta = p.symlink_metadata().map_err(|e| format!("{}: {e}", p.display()))?;
    let link = if lmeta.file_type().is_symlink() { std::fs::read_link(&p).map(|t| t.display().to_string()).unwrap_or_default() } else { String::new() };
    let meta = std::fs::metadata(&p).unwrap_or_else(|_| lmeta.clone());
    let mut i = Info {
        path: p.display().to_string(),
        name: name_of(&p),
        kind: if meta.is_dir() { "folder" } else if meta.file_type().is_symlink() { "link" } else { "file" },
        size: if meta.is_dir() { 0 } else { meta.len() },
        created: ms(meta.created()),
        modified: ms(meta.modified()),
        readonly: meta.permissions().readonly(),
        hidden: name_of(&p).starts_with('.'),
        link,
        ..Default::default()
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let m = meta.permissions().mode();
        i.mode = (0..9).map(|b| if m & (1 << (8 - b)) != 0 { ['r', 'w', 'x'][b % 3] } else { '-' }).collect();
    }
    if meta.is_dir() {
        let until = Instant::now() + INFO_BUDGET;
        let mut stack = vec![p.clone()];
        'walk: while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                if Instant::now() > until {
                    i.partial = true;
                    break 'walk;
                }
                let Ok(m) = e.metadata() else { continue }; // links aren't followed
                i.items += 1;
                if m.is_dir() {
                    stack.push(e.path());
                } else {
                    i.size += m.len();
                }
            }
        }
    }
    Ok(i)
}

// ---------------------------------------------------------------------------
// Commands (the window checks the plugin's "files-write" permission first)
// ---------------------------------------------------------------------------

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn files_copy(sources: Vec<String>, dest: String) -> Result<Outcome, String> {
    blocking(move || copy(&sources, &dest)).await
}

#[tauri::command]
pub async fn files_drop(sources: Vec<String>, dest: String) -> Result<Outcome, String> {
    blocking(move || drop_into(&sources, &dest)).await
}

#[tauri::command]
pub async fn files_move(sources: Vec<String>, dest: String) -> Result<Outcome, String> {
    blocking(move || move_to(&sources, &dest)).await
}

#[tauri::command]
pub async fn files_rename(path: String, name: String) -> Result<String, String> {
    blocking(move || rename(&path, &name)).await
}

#[tauri::command]
pub async fn files_new_folder(parent: String, name: Option<String>) -> Result<String, String> {
    blocking(move || new_folder(&parent, name.as_deref())).await
}

#[tauri::command]
pub async fn files_trash(paths: Vec<String>) -> Result<Outcome, String> {
    blocking(move || trash(&paths)).await
}

#[tauri::command]
pub async fn files_info(path: String) -> Result<Info, String> {
    blocking(move || info(&path)).await
}

// ---------------------------------------------------------------------------
// Text files, for a plugin tab that edits one (the "text" permission): the
// window only lets a tab read and save the file Paw opened in it.
// ---------------------------------------------------------------------------

/// Largest text file a plugin may open.
const TEXT_LIMIT: u64 = 10 * 1024 * 1024;

#[derive(Serialize, Debug)]
pub struct Text {
    pub path: String,
    pub name: String,
    pub text: String,
    /// When it was last changed (ms) and its size: a save checks they're unchanged.
    pub modified: u64,
    pub size: u64,
    pub readonly: bool,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Stamp {
    pub modified: u64,
    pub size: u64,
}

fn stamp(p: &Path) -> Result<Stamp, String> {
    let meta = std::fs::metadata(p).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(Stamp { modified: ms(meta.modified()), size: meta.len() })
}

/// A text file: UTF-8 (a byte order mark is dropped), up to 10 MB.
pub fn read_text(path: &str) -> Result<Text, String> {
    let p = path_of(path)?;
    let meta = std::fs::metadata(&p).map_err(|_| format!("{} isn't there", p.display()))?;
    if meta.is_dir() {
        return Err(format!("{} is a folder", p.display()));
    }
    if meta.len() > TEXT_LIMIT {
        return Err(format!("{} is bigger than {} MB", p.display(), TEXT_LIMIT / 1024 / 1024));
    }
    let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes);
    if bytes.contains(&0) {
        return Err(format!("{} isn't a text file", p.display()));
    }
    let text = String::from_utf8(bytes.to_vec()).map_err(|_| format!("{} isn't UTF-8 text", p.display()))?;
    Ok(Text {
        name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        path: p.display().to_string(),
        text,
        modified: ms(meta.modified()),
        size: meta.len(),
        readonly: meta.permissions().readonly(),
    })
}

/// Save a text file in place: written next to it and moved over it (so a
/// crash leaves the old one whole), keeping its permissions; through a link,
/// the file it points to. `expected`: what reading it said; refused if it
/// changed since (someone else saved it), unless there's none.
pub fn save_text(path: &str, text: &str, expected: Option<(u64, u64)>) -> Result<Stamp, String> {
    let p = path_of(path)?;
    let target = std::fs::canonicalize(&p).unwrap_or(p.clone());
    if let (Some((modified, size)), Ok(now)) = (expected, stamp(&target)) {
        if now.modified != modified || now.size != size {
            return Err(format!("{} changed on disk since it was opened", p.display()));
        }
    }
    let dir = target.parent().ok_or("No folder")?;
    let name = target.file_name().ok_or("No file name")?.to_string_lossy().into_owned();
    let tmp = dir.join(format!(".{name}.paw-{}", std::process::id()));
    let result = (|| {
        std::fs::write(&tmp, text.as_bytes())?;
        if let Ok(meta) = std::fs::metadata(&target) {
            std::fs::set_permissions(&tmp, meta.permissions())?;
        }
        std::fs::rename(&tmp, &target)
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("{} couldn't be saved: {e}", p.display()));
    }
    stamp(&target)
}

#[tauri::command]
pub async fn text_read(path: String) -> Result<Text, String> {
    blocking(move || read_text(&path)).await
}

#[tauri::command]
pub async fn text_save(path: String, text: String, modified: Option<u64>, size: Option<u64>) -> Result<Stamp, String> {
    blocking(move || save_text(&path, &text, modified.zip(size))).await
}

#[tauri::command]
pub async fn text_stat(path: String) -> Result<Stamp, String> {
    blocking(move || path_of(&path).and_then(|p| stamp(&p))).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_files_are_read_and_saved_in_place() {
        let d = tmp("text");
        let f = d.join("notes.md");
        std::fs::write(&f, "\u{FEFF}# Hi\r\nthere").unwrap();
        let t = read_text(f.to_str().unwrap()).unwrap();
        assert_eq!((t.name.as_str(), t.text.as_str()), ("notes.md", "# Hi\r\nthere"), "the BOM goes, line endings stay");
        // Saved: what reading it said still holds.
        let s = save_text(f.to_str().unwrap(), "# Hi\nyou", Some((t.modified, t.size))).unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "# Hi\nyou");
        assert_eq!(s.size, 8);
        // Changed by someone else since: refused, unless saved anyway.
        std::fs::write(&f, "theirs!").unwrap();
        let e = save_text(f.to_str().unwrap(), "mine", Some((s.modified, s.size))).unwrap_err();
        assert!(e.contains("changed on disk"), "{e}");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "theirs!");
        save_text(f.to_str().unwrap(), "mine", None).unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "mine");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "nothing left beside it");
        // Through a link: the file it points to, the link stays.
        #[cfg(unix)]
        {
            let l = d.join("link.md");
            std::os::unix::fs::symlink(&f, &l).unwrap();
            save_text(l.to_str().unwrap(), "via link", None).unwrap();
            assert!(l.symlink_metadata().unwrap().file_type().is_symlink());
            assert_eq!(std::fs::read_to_string(&f).unwrap(), "via link");
        }
        // Not text, or not a file.
        std::fs::write(d.join("bin"), [0u8, 1, 2]).unwrap();
        assert!(read_text(d.join("bin").to_str().unwrap()).unwrap_err().contains("isn't a text file"));
        std::fs::write(d.join("latin1"), [0x63, 0x61, 0x66, 0xE9]).unwrap();
        assert!(read_text(d.join("latin1").to_str().unwrap()).unwrap_err().contains("UTF-8"));
        assert!(read_text(d.to_str().unwrap()).unwrap_err().contains("folder"));
        assert!(read_text("relative.txt").is_err());
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("paw-files-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.canonicalize().unwrap()
    }
    fn s(p: &Path) -> String {
        p.display().to_string()
    }

    #[test]
    fn copies_without_overwriting() {
        let d = tmp("copy");
        std::fs::write(d.join("a.txt"), "A").unwrap();
        std::fs::create_dir_all(d.join("dir/sub")).unwrap();
        std::fs::write(d.join("dir/sub/x"), "X").unwrap();
        // Into the same folder: Finder's " copy", then " copy 2".
        let o = copy(&[s(&d.join("a.txt")), s(&d.join("dir"))], &s(&d)).unwrap();
        assert_eq!(o.done, [s(&d.join("a copy.txt")), s(&d.join("dir copy"))], "{:?}", o.failed);
        assert_eq!(std::fs::read_to_string(d.join("dir copy/sub/x")).unwrap(), "X");
        let o = copy(&[s(&d.join("a.txt")), s(&d.join("a copy.txt"))], &s(&d)).unwrap();
        assert_eq!(o.done, [s(&d.join("a copy 2.txt")), s(&d.join("a copy 3.txt"))]);
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "A", "the original stays");
        // Elsewhere: its own name.
        let o = copy(&[s(&d.join("a.txt"))], &s(&d.join("dir"))).unwrap();
        assert_eq!(o.done, [s(&d.join("dir/a.txt"))]);
        // Not into itself; a missing one is reported, the rest done.
        let o = copy(&[s(&d.join("dir")), s(&d.join("nope")), s(&d.join("a.txt"))], &s(&d.join("dir/sub"))).unwrap();
        assert_eq!(o.done, [s(&d.join("dir/sub/a.txt"))]);
        assert!(o.failed[0].contains("itself") && o.failed[1].contains("isn't there"), "{:?}", o.failed);
        assert!(copy(&["relative".into()], &s(&d)).unwrap().failed[0].contains("full path"));
    }

    #[test]
    fn moves_and_renames_without_overwriting() {
        let d = tmp("move");
        std::fs::write(d.join("a.txt"), "A").unwrap();
        std::fs::write(d.join("b.txt"), "B").unwrap();
        std::fs::create_dir(d.join("dir")).unwrap();
        std::fs::write(d.join("dir/b.txt"), "other").unwrap();
        let o = move_to(&[s(&d.join("a.txt")), s(&d.join("b.txt"))], &s(&d.join("dir"))).unwrap();
        assert_eq!(o.done, [s(&d.join("dir/a.txt"))]);
        assert!(o.failed[0].contains("already has one"), "{:?}", o.failed);
        assert!(d.join("b.txt").exists() && std::fs::read_to_string(d.join("dir/b.txt")).unwrap() == "other", "nothing overwritten");
        assert!(move_to(&[s(&d.join("dir"))], &s(&d.join("dir"))).unwrap().failed[0].contains("itself"));
        // Rename.
        assert_eq!(rename(&s(&d.join("b.txt")), "c.txt").unwrap(), s(&d.join("c.txt")));
        assert!(rename(&s(&d.join("c.txt")), "dir").unwrap_err().contains("already one"));
        assert!(rename(&s(&d.join("c.txt")), "x/y").is_err() && rename(&s(&d.join("c.txt")), " ").is_err());
        // New folders.
        assert_eq!(new_folder(&s(&d), None).unwrap(), s(&d.join("untitled folder")));
        assert_eq!(new_folder(&s(&d), None).unwrap(), s(&d.join("untitled folder 2")));
        assert!(new_folder(&s(&d), Some("dir")).is_err());
        assert_eq!(new_folder(&s(&d), Some("Fresh")).unwrap(), s(&d.join("Fresh")));
    }

    #[test]
    fn a_drop_moves_on_the_same_disk() {
        let d = tmp("drop");
        std::fs::create_dir(d.join("into")).unwrap();
        std::fs::write(d.join("a.txt"), "A").unwrap();
        std::fs::write(d.join("taken.txt"), "new").unwrap();
        std::fs::write(d.join("into/taken.txt"), "old").unwrap();
        let o = drop_into(&[s(&d.join("a.txt")), s(&d.join("taken.txt"))], &s(&d.join("into"))).unwrap();
        assert_eq!(o.done, [s(&d.join("into/a.txt"))]);
        assert!(o.copied.is_empty(), "the same disk: moved, not copied");
        assert!(!d.join("a.txt").exists(), "moved");
        assert!(o.failed[0].contains("already has one") && std::fs::read_to_string(d.join("into/taken.txt")).unwrap() == "old", "nothing overwritten");
        let c = copy(&[s(&d.join("taken.txt"))], &s(&d.join("into"))).unwrap();
        assert_eq!(c.copied, c.done, "a copy says so");
    }

    #[test]
    fn get_info_adds_up_a_folder() {
        let d = tmp("info");
        std::fs::create_dir_all(d.join("f/g")).unwrap();
        std::fs::write(d.join("f/one"), "12345").unwrap();
        std::fs::write(d.join("f/g/two"), "123").unwrap();
        let i = info(&s(&d.join("f"))).unwrap();
        assert_eq!((i.kind, i.size, i.items, i.partial), ("folder", 8, 3, false));
        let i = info(&s(&d.join("f/one"))).unwrap();
        assert_eq!((i.kind, i.size, i.name.as_str()), ("file", 5, "one"));
        assert!(i.modified > 0 && i.mode.len() == 9, "{i:?}");
        assert!(info(&s(&d.join("nope"))).is_err());
    }
}
