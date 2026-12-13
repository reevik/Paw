//! Images for plugins (the "images" permission): a file on disk or a picture
//! on the web, read here and handed to the window as bytes.
//!
//! Why here and not in the window: Paw's window only shows images from
//! itself (`img-src 'self' data: blob:`). Opening that to `https:` or to
//! files would let anything rendered in the window load from anywhere: an
//! agent's Markdown could then send what it read to any server, one image
//! request at a time. Instead the backend fetches, checks that what came
//! back really is an image (by its bytes, not by what the server or the file
//! name claims) and gives the window the bytes, which it shows from a `blob:`
//! URL. Anything that isn't an image is refused, so the permission can't be
//! used to read other files or pages.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Largest image Paw reads for a plugin.
pub const IMAGE_LIMIT: u64 = 50 * 1024 * 1024;

/// File extensions the picker offers and `nearby` lists.
pub const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "jpe", "jfif", "gif", "webp", "svg", "bmp", "ico", "avif", "tif", "tiff", "heic", "heif", "apng"];

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct ImageInfo {
    /// The file's name (or the last part of the URL).
    pub name: String,
    /// The canonical path, for a file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The URL it finally came from (after redirects), for a web image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// What its bytes say it is.
    pub mime: &'static str,
    pub size: u64,
    /// Last change, in ms since 1970 (files only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified: Option<u64>,
}

/// What kind of image these bytes are, or None when they aren't one.
pub fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    // BMP: "BM", then the DIB header's size at 14 is one of the known ones.
    if b.len() >= 18 && b.starts_with(b"BM") && matches!(u32::from_le_bytes([b[14], b[15], b[16], b[17]]), 12 | 40 | 52 | 56 | 64 | 108 | 124) {
        return Some("image/bmp");
    }
    // ICO: reserved 0, type 1, at least one image.
    if b.len() >= 6 && b[0..4] == [0, 0, 1, 0] && (b[4] != 0 || b[5] != 0) {
        return Some("image/x-icon");
    }
    if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
        return Some("image/tiff");
    }
    if b.len() >= 12 && &b[4..8] == b"ftyp" {
        match &b[8..12] {
            b"avif" | b"avis" => return Some("image/avif"),
            b"heic" | b"heix" | b"hevc" | b"heim" | b"heis" | b"mif1" | b"msf1" => return Some("image/heic"),
            _ => {}
        }
    }
    is_svg(b).then_some("image/svg+xml")
}

/// SVG: text whose first element (after an XML declaration, comments and a
/// doctype) is <svg>.
fn is_svg(b: &[u8]) -> bool {
    let head = &b[..b.len().min(64 * 1024)];
    let Ok(text) = std::str::from_utf8(head).or_else(|e| std::str::from_utf8(&head[..e.valid_up_to()])) else { return false };
    let mut s = text.trim_start_matches('\u{feff}');
    loop {
        s = s.trim_start();
        let skip = if s.starts_with("<?") {
            s.find("?>").map(|i| i + 2)
        } else if s.starts_with("<!--") {
            s.find("-->").map(|i| i + 3)
        } else if s.get(..9).is_some_and(|d| d.eq_ignore_ascii_case("<!doctype")) {
            // A doctype may carry an internal subset in [...].
            match (s.find('['), s.find('>')) {
                (Some(open), Some(gt)) if open < gt => s.find("]>").map(|i| i + 2),
                (_, Some(gt)) => Some(gt + 1),
                _ => None,
            }
        } else {
            break;
        };
        match skip {
            Some(i) => s = &s[i..],
            None => return false,
        }
    }
    s.starts_with("<svg") && s[4..].chars().next().is_some_and(|c| c.is_whitespace() || c == '>' || c == '/')
}

fn is_url(s: &str) -> bool {
    let l = s.get(..8).unwrap_or(s).to_ascii_lowercase();
    l.starts_with("https://") || l.starts_with("http://")
}

/// `%20` and friends in a file:// URL.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Where a typed or dropped path points: `~`, a file:// URL, or relative to `cwd`.
pub fn resolve_path(source: &str, cwd: Option<&str>) -> PathBuf {
    let s = source.trim();
    // Pasted from a shell: 'quoted' or with escaped spaces.
    let s = if s.len() >= 2 && ((s.starts_with('\'') && s.ends_with('\'')) || (s.starts_with('"') && s.ends_with('"'))) { s[1..s.len() - 1].to_string() } else { s.replace("\\ ", " ") };
    let s = match s.strip_prefix("file://") {
        Some(rest) => percent_decode(rest.strip_prefix("localhost").unwrap_or(rest)),
        None => s,
    };
    if s.starts_with('/') || s == "~" || s.starts_with("~/") {
        crate::agents::expand_home(&s)
    } else {
        crate::agents::expand_home(cwd.unwrap_or("~")).join(s)
    }
}

fn not_an_image(what: &str, claimed: Option<&str>) -> String {
    match claimed.filter(|c| !c.is_empty()) {
        Some(c) => format!("{what} isn't an image (it's {c})"),
        None => format!("{what} isn't an image Paw can show"),
    }
}

/// An image file on disk.
pub fn load_file(path: &Path) -> Result<(ImageInfo, Vec<u8>), String> {
    let shown = path.display().to_string();
    let meta = std::fs::metadata(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("{shown} isn't there"),
        _ => format!("{shown}: {e}"),
    })?;
    if meta.is_dir() {
        return Err(format!("{shown} is a folder"));
    }
    if meta.len() > IMAGE_LIMIT {
        return Err(format!("{shown} is bigger than {} MB", IMAGE_LIMIT / 1024 / 1024));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{shown}: {e}"))?;
    let mime = sniff(&bytes).ok_or_else(|| not_an_image(&shown, None))?;
    let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64);
    let info = ImageInfo {
        name: canon.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| shown.clone()),
        path: Some(canon.display().to_string()),
        url: None,
        mime,
        size: bytes.len() as u64,
        modified,
    };
    Ok((info, bytes))
}

/// The last part of a URL's path, or its host.
fn url_name(url: &reqwest::Url) -> String {
    url.path_segments()
        .and_then(|mut s| s.rfind(|p| !p.is_empty()).map(|p| percent_decode(p)))
        .or_else(|| url.host_str().map(str::to_string))
        .unwrap_or_else(|| url.to_string())
}

/// An image on the web. Only http(s); the answer must be an image by its bytes.
pub async fn load_url(source: &str) -> Result<(ImageInfo, Vec<u8>), String> {
    let key = source.trim().to_string();
    if let Some(hit) = url_cache::get(&key) {
        return Ok(hit);
    }
    let (info, bytes) = fetch_url(source).await?;
    url_cache::put(key, &info, &bytes);
    Ok((info, bytes))
}

/// Images downloaded lately, kept in memory a while: a gallery's thumbnail
/// and then the picture itself, or a tab shown again, download once.
mod url_cache {
    use super::ImageInfo;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    const KEEP: Duration = Duration::from_secs(10 * 60);
    const BUDGET: usize = 160 * 1024 * 1024;

    pub(super) type Entry = (String, Instant, ImageInfo, Arc<Vec<u8>>);
    static CACHE: Mutex<VecDeque<Entry>> = Mutex::new(VecDeque::new());

    pub fn get(url: &str) -> Option<(ImageInfo, Vec<u8>)> {
        get_in(&mut *CACHE.lock().ok()?, url)
    }

    pub fn put(url: String, info: &ImageInfo, bytes: &[u8]) {
        if let Ok(mut c) = CACHE.lock() {
            put_in(&mut c, url, info, bytes, BUDGET);
        }
    }

    pub(super) fn get_in(c: &mut VecDeque<Entry>, url: &str) -> Option<(ImageInfo, Vec<u8>)> {
        c.retain(|e| e.1.elapsed() < KEEP);
        let i = c.iter().position(|e| e.0 == url)?;
        let e = c.remove(i)?;
        let out = (e.2.clone(), e.3.to_vec());
        c.push_back(e); // the most recently used last
        Some(out)
    }

    pub(super) fn put_in(c: &mut VecDeque<Entry>, url: String, info: &ImageInfo, bytes: &[u8], budget: usize) {
        c.retain(|e| e.0 != url && e.1.elapsed() < KEEP);
        c.push_back((url, Instant::now(), info.clone(), Arc::new(bytes.to_vec())));
        let mut total: usize = c.iter().map(|e| e.3.len()).sum();
        while total > budget && c.len() > 1 {
            if let Some(e) = c.pop_front() {
                total -= e.3.len();
            }
        }
    }
}

async fn fetch_url(source: &str) -> Result<(ImageInfo, Vec<u8>), String> {
    let url = reqwest::Url::parse(source.trim()).map_err(|e| format!("“{source}” isn't a valid URL: {e}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only http and https URLs can be opened".into());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(45))
        .connect_timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::limited(8))
        .user_agent(concat!("Paw/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let mut resp = client
        .get(url.clone())
        .header(reqwest::header::ACCEPT, "image/avif,image/webp,image/png,image/svg+xml,image/*;q=0.8")
        .send()
        .await
        .map_err(|e| format!("Couldn't reach {url}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("{url}: {}", resp.status()));
    }
    let final_url = resp.url().clone();
    let claimed = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(|v| v.split(';').next().unwrap_or("").trim().to_string());
    // Clearly not an image: stop before downloading it.
    if let Some(c) = claimed.as_deref() {
        if c.starts_with("text/html") || c.starts_with("application/json") || c.starts_with("application/javascript") || c.starts_with("text/javascript") {
            return Err(not_an_image(final_url.as_str(), Some(c)));
        }
    }
    if resp.content_length().is_some_and(|n| n > IMAGE_LIMIT) {
        return Err(format!("{final_url} is bigger than {} MB", IMAGE_LIMIT / 1024 / 1024));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("{final_url}: {e}"))? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 > IMAGE_LIMIT {
            return Err(format!("{final_url} is bigger than {} MB", IMAGE_LIMIT / 1024 / 1024));
        }
        // The first bytes already show it isn't an image.
        if bytes.len() >= 512 && bytes.len() - chunk.len() < 512 && sniff(&bytes).is_none() {
            return Err(not_an_image(final_url.as_str(), claimed.as_deref()));
        }
    }
    let mime = sniff(&bytes).ok_or_else(|| not_an_image(final_url.as_str(), claimed.as_deref()))?;
    let info = ImageInfo { name: url_name(&final_url), path: None, url: Some(final_url.to_string()), mime, size: bytes.len() as u64, modified: None };
    Ok((info, bytes))
}

/// One answer for the window: 4 bytes (big-endian) with the length of the
/// info as JSON, the JSON, then the image's bytes; no base64 on the way.
pub fn frame(info: &ImageInfo, bytes: &[u8]) -> Vec<u8> {
    let json = serde_json::to_vec(info).unwrap_or_default();
    let mut out = Vec::with_capacity(4 + json.len() + bytes.len());
    out.extend_from_slice(&(json.len() as u32).to_be_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(bytes);
    out
}

/// The images in the same folder as `path` (it included), by name: for
/// going to the next and previous one.
pub fn nearby_in(path: &Path) -> Vec<String> {
    let Some(dir) = path.parent() else { return vec![] };
    images_in(dir).into_iter().map(|(p, _)| p.display().to_string()).collect()
}

/// The images in a folder (by their names: no hidden files, at most 10,000),
/// sorted by name the way people count (img2 before img10), with their sizes.
pub fn images_in(dir: &Path) -> Vec<(PathBuf, u64)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
    let mut out: Vec<(PathBuf, u64)> = entries
        .flatten()
        .filter(|e| {
            let p = e.path();
            !p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'))
                && p.extension().and_then(|e| e.to_str()).is_some_and(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        })
        .filter_map(|e| {
            let p = e.path();
            let m = std::fs::metadata(&p).ok()?; // links followed
            m.is_file().then_some((p, m.len()))
        })
        .take(10_000)
        .collect();
    out.sort_by(|(a, _), (b, _)| natural_cmp(&name_of(a), &name_of(b)));
    out
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Names compared with their runs of digits as numbers: "img2" < "img10".
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (na, nb) = (take(&mut a), take(&mut b));
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let o = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb)).then_with(|| na.len().cmp(&nb.len()));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                a.next();
                b.next();
            }
        }
    }
}

#[derive(Serialize, Debug)]
pub struct FolderImage {
    pub path: String,
    pub name: String,
    pub size: u64,
}

#[derive(Serialize, Debug)]
pub struct Folder {
    /// The folder's canonical path.
    pub path: String,
    pub name: String,
    pub images: Vec<FolderImage>,
}

/// A folder's images, for a gallery. Refused unless it's a folder.
pub fn folder(source: &str, cwd: Option<&str>) -> Result<Folder, String> {
    let dir = resolve_path(source, cwd);
    if !dir.is_dir() {
        return Err(format!("{} isn't a folder", dir.display()));
    }
    let dir = dir.canonicalize().unwrap_or(dir);
    let images = images_in(&dir)
        .into_iter()
        .map(|(p, size)| FolderImage { name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path: p.display().to_string(), size })
        .collect();
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dir.display().to_string());
    Ok(Folder { path: dir.display().to_string(), name, images })
}

// ---------------------------------------------------------------------------
// A folder's files, for a file browser (a plugin's "files" permission)
// ---------------------------------------------------------------------------

/// How many entries a listing gives at most.
pub const LIST_LIMIT: usize = 10_000;

#[derive(Serialize, Debug)]
pub struct Entry {
    pub name: String,
    pub path: String,
    /// "folder" or "file" (a link counts as what it points at).
    pub kind: &'static str,
    pub size: u64,
    /// Last changed, in ms since 1970 (0 when unknown).
    pub modified: u64,
    /// An image, by its extension (its bytes are checked when it's loaded).
    pub image: bool,
    pub hidden: bool,
    pub link: bool,
}

#[derive(Serialize, Debug)]
pub struct Listing {
    /// The folder's canonical path.
    pub path: String,
    pub name: String,
    /// The folder it's in (None at /).
    pub parent: Option<String>,
    /// Folders first, then files, by name the way people count.
    pub entries: Vec<Entry>,
    /// More than LIST_LIMIT entries: the first ones by name.
    pub truncated: bool,
}

/// Everything in a folder (hidden files only when asked). Refused unless it's a folder.
pub fn list(source: &str, cwd: Option<&str>, hidden: bool) -> Result<Listing, String> {
    let dir = resolve_path(source, cwd);
    if !dir.is_dir() {
        return Err(format!("{} isn't a folder", dir.display()));
    }
    let dir = dir.canonicalize().unwrap_or(dir);
    let read = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut entries: Vec<Entry> = read
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let is_hidden = name.starts_with('.');
            if is_hidden && !hidden {
                return None;
            }
            let p = e.path();
            let link = e.file_type().is_ok_and(|t| t.is_symlink());
            // Links followed; one that leads nowhere is a file of no size.
            let meta = std::fs::metadata(&p).ok();
            let folder = meta.as_ref().is_some_and(|m| m.is_dir());
            let modified = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as u64);
            let image = !folder && p.extension().and_then(|x| x.to_str()).is_some_and(|x| IMAGE_EXTS.contains(&x.to_ascii_lowercase().as_str()));
            Some(Entry {
                path: p.display().to_string(),
                kind: if folder { "folder" } else { "file" },
                size: if folder { 0 } else { meta.as_ref().map_or(0, |m| m.len()) },
                modified,
                image,
                hidden: is_hidden,
                link,
                name,
            })
        })
        .collect();
    entries.sort_by(|a, b| (a.kind != "folder").cmp(&(b.kind != "folder")).then_with(|| natural_cmp(&a.name.to_lowercase(), &b.name.to_lowercase())));
    let truncated = entries.len() > LIST_LIMIT;
    entries.truncate(LIST_LIMIT);
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dir.display().to_string());
    let parent = dir.parent().map(|p| p.display().to_string());
    Ok(Listing { path: dir.display().to_string(), name, parent, entries, truncated })
}

/// A folder's files and folders (a path, `~/…` or relative to `cwd`).
#[tauri::command]
pub async fn files_list(path: String, cwd: Option<String>, hidden: Option<bool>) -> Result<Listing, String> {
    tauri::async_runtime::spawn_blocking(move || list(&path, cwd.as_deref(), hidden.unwrap_or(false))).await.map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------------------
// Commands (for a plugin, the window checks its "images" permission first)
// ---------------------------------------------------------------------------

/// A file (a path, `~/…`, relative to `cwd`, or file://) or an http(s) URL.
#[tauri::command]
pub async fn image_load(source: String, cwd: Option<String>) -> Result<tauri::ipc::Response, String> {
    let (info, bytes) = if is_url(&source) {
        load_url(&source).await?
    } else {
        let path = resolve_path(&source, cwd.as_deref());
        tauri::async_runtime::spawn_blocking(move || load_file(&path)).await.map_err(|e| e.to_string())??
    };
    Ok(tauri::ipc::Response::new(frame(&info, &bytes)))
}

/// Pick an image file; None when the user cancels.
#[tauri::command]
pub async fn image_pick(app: tauri::AppHandle, cwd: Option<String>) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let start = crate::agents::expand_home(cwd.as_deref().unwrap_or("~"));
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut d = app.dialog().file().set_title(crate::i18n::t("Open Image")).add_filter(crate::i18n::t("Images"), IMAGE_EXTS);
        if start.is_dir() {
            d = d.set_directory(start);
        }
        d.blocking_pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(file) = picked else { return Ok(None) };
    Ok(Some(file.into_path().map_err(|e| e.to_string())?.display().to_string()))
}

/// The images beside a file, for next/previous.
#[tauri::command]
pub fn image_nearby(path: String) -> Vec<String> {
    nearby_in(&resolve_path(&path, None))
}

/// A folder's images (a path, `~/…` or relative to `cwd`), for a gallery.
#[tauri::command]
pub async fn image_folder(path: String, cwd: Option<String>) -> Result<Folder, String> {
    tauri::async_runtime::spawn_blocking(move || folder(&path, cwd.as_deref())).await.map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------------------
// /open: an image gets a preview in the tab; anything else, its app
// ---------------------------------------------------------------------------

#[derive(Serialize, Debug, PartialEq)]
pub struct Probe {
    /// "image", "text" (for the terminal's editor), "file", "folder" or "url"
    /// (a web address: /open tries it as an image first).
    pub kind: &'static str,
    /// The file's canonical path, or the URL.
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<&'static str>,
}

/// What `/open <source>` points at. Only the file's first bytes are read.
pub fn probe(source: &str, cwd: Option<&str>) -> Result<Probe, String> {
    if is_url(source.trim()) {
        return Ok(Probe { kind: "url", path: source.trim().to_string(), mime: None });
    }
    let path = resolve_path(source, cwd);
    let meta = std::fs::metadata(&path).map_err(|_| format!("{} isn't there", path.display()))?;
    let canon = path.canonicalize().unwrap_or(path);
    let shown = canon.display().to_string();
    if meta.is_dir() {
        return Ok(Probe { kind: "folder", path: shown, mime: None });
    }
    // Enough to tell (an SVG's root element comes within its first 64 KB);
    // an image too big to preview opens in its app like any file.
    use std::io::Read;
    let mut head = Vec::with_capacity(64 * 1024);
    std::fs::File::open(&canon).and_then(|f| f.take(64 * 1024).read_to_end(&mut head)).map_err(|e| format!("{shown}: {e}"))?;
    let mime = if meta.len() <= IMAGE_LIMIT { sniff(&head) } else { None };
    let kind = if mime.is_some() { "image" } else if is_text(&head) { "text" } else { "file" };
    Ok(Probe { kind, path: shown, mime })
}

/// Text, as far as a file's first bytes tell: UTF-16 with its byte order
/// mark, or no NUL bytes and valid UTF-8 (a character cut off at the end of
/// what was read aside). An empty file is text too.
pub fn is_text(head: &[u8]) -> bool {
    if head.starts_with(&[0xFF, 0xFE]) || head.starts_with(&[0xFE, 0xFF]) {
        return true;
    }
    if head.contains(&0) {
        return false;
    }
    match std::str::from_utf8(head) {
        Ok(_) => true,
        Err(e) => e.error_len().is_none() && head.len() - e.valid_up_to() < 4,
    }
}

/// A file name for a downloaded image: no folders, nothing hidden, and the
/// extension its bytes call for (so the desktop picks an image app).
pub fn download_name(name: &str, mime: &str) -> String {
    let ext = match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "image/avif" => "avif",
        "image/heic" => "heic",
        "image/bmp" => "bmp",
        "image/x-icon" => "ico",
        "image/tiff" => "tiff",
        _ => "img",
    };
    let mut base: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') { c } else { '_' }).collect();
    base = base.trim().trim_start_matches('.').chars().take(80).collect();
    if base.is_empty() {
        base = "image".into();
    }
    let has_ext = Path::new(&base).extension().and_then(|e| e.to_str()).is_some_and(|e| {
        let e = e.to_ascii_lowercase();
        e == ext || (ext == "jpg" && matches!(e.as_str(), "jpeg" | "jpe" | "jfif")) || (ext == "tiff" && e == "tif") || (ext == "heic" && e == "heif")
    });
    if has_ext { base } else { format!("{base}.{ext}") }
}

/// Open a file or folder with the desktop's app for it (/open, for anything
/// that isn't an image).
#[tauri::command]
pub fn open_path(path: String, cwd: Option<String>) -> Result<(), String> {
    let p = resolve_path(&path, cwd.as_deref());
    if !p.exists() {
        return Err(format!("{} isn't there", p.display()));
    }
    crate::platform::open(&p).map_err(|e| e.to_string())
}

/// What /open's previews and Paw's plugins can tell about a file or URL.
#[tauri::command]
pub fn open_probe(source: String, cwd: Option<String>) -> Result<Probe, String> {
    probe(&source, cwd.as_deref())
}

/// An image in the desktop's image app (a preview clicked without an image
/// viewer plugin): a file as it is; one from the web is downloaded first (an
/// image only) to a folder of Paw's in the temporary folder.
#[tauri::command]
pub async fn open_image_externally(source: String, cwd: Option<String>) -> Result<(), String> {
    let path = if is_url(&source) {
        let (info, bytes) = load_url(&source).await?;
        let dir = std::env::temp_dir().join("paw-images");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let p = dir.join(download_name(&info.name, info.mime));
        std::fs::write(&p, bytes).map_err(|e| format!("{}: {e}", p.display()))?;
        p
    } else {
        let p = resolve_path(&source, cwd.as_deref());
        load_file(&p)?; // still there, and still an image
        p
    };
    crate::platform::open(&path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("paw-images-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    // A 1×1 PNG.
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\0\0\0\rIDATx\x9cc\xf8\xff\xff?\0\x05\xfe\x02\xfe\xa75\x81\x84\0\0\0\0IEND\xaeB`\x82";

    #[test]
    fn knows_images_by_their_bytes() {
        assert_eq!(sniff(PNG), Some("image/png"));
        assert_eq!(sniff(b"\xff\xd8\xff\xe0\0\x10JFIF"), Some("image/jpeg"));
        assert_eq!(sniff(b"GIF89a\x01\0\x01\0"), Some("image/gif"));
        assert_eq!(sniff(b"RIFF\x24\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff(b"\0\0\0\x1cftypavif\0\0\0\0"), Some("image/avif"));
        assert_eq!(sniff(b"\0\0\0\x18ftypheic\0\0\0\0"), Some("image/heic"));
        assert_eq!(sniff(b"II*\0\x08\0\0\0"), Some("image/tiff"));
        assert_eq!(sniff(b"BM\0\0\0\0\0\0\0\0\0\0\0\0\x28\0\0\0"), Some("image/bmp"));
        assert_eq!(sniff(b"\0\0\x01\0\x01\0\x10\x10"), Some("image/x-icon"));
        // Not images.
        for b in [&b"<!doctype html><html><body>"[..], b"BM is a band", b"{\"svg\": 1}", b"#!/bin/sh\necho <svg>", b"", b"\0\0\0\x18ftypisom", b"-----BEGIN OPENSSH PRIVATE KEY-----"] {
            assert_eq!(sniff(b), None, "{:?}", String::from_utf8_lossy(b));
        }
    }

    #[test]
    fn knows_svg() {
        assert!(is_svg(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"));
        assert!(is_svg(b"\xef\xbb\xbf<?xml version=\"1.0\"?>\n<!-- made by hand -->\n<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"x.dtd\">\n<svg>"));
        assert!(is_svg(b"<!DOCTYPE svg [ <!ENTITY a \"b\"> ]>\n  <svg\nwidth='1'>"));
        assert!(!is_svg(b"<html><svg></svg></html>"));
        assert!(!is_svg(b"<svgfoo>"));
        assert!(!is_svg(b"<!-- never closed <svg>"));
        assert!(!is_svg(b"<?xml version=\"1.0\"?><rss><svg/></rss>"));
    }

    #[test]
    fn reads_image_files_and_refuses_others() {
        let d = tmp("files");
        std::fs::write(d.join("dot.png"), PNG).unwrap();
        std::fs::write(d.join("My Pic.SVG"), "<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/>").unwrap();
        std::fs::write(d.join("secret.png"), "not really a png").unwrap();
        std::fs::write(d.join("notes.txt"), "hello").unwrap();
        std::fs::write(d.join(".hidden.png"), PNG).unwrap();
        std::fs::create_dir(d.join("folder.png")).unwrap();

        let (info, bytes) = load_file(&d.join("dot.png")).unwrap();
        assert_eq!((info.mime, info.size, info.name.as_str()), ("image/png", PNG.len() as u64, "dot.png"));
        assert_eq!(bytes, PNG);
        assert!(info.path.unwrap().ends_with("dot.png") && info.modified.is_some());

        // Relative to the tab's folder, with a space escaped as a shell would.
        let dir = d.display().to_string();
        let p = resolve_path("My\\ Pic.SVG", Some(&dir));
        assert_eq!(load_file(&p).unwrap().0.mime, "image/svg+xml");
        assert_eq!(resolve_path(&format!("file://{}/My%20Pic.SVG", dir), None), d.join("My Pic.SVG"));
        assert_eq!(resolve_path(&format!("'{}/My Pic.SVG'", dir), None), d.join("My Pic.SVG"));

        // The name says png, the bytes don't: refused, and so is anything else.
        assert!(load_file(&d.join("secret.png")).unwrap_err().contains("isn't an image"));
        assert!(load_file(&d.join("notes.txt")).unwrap_err().contains("isn't an image"));
        assert!(load_file(&d.join("folder.png")).unwrap_err().contains("folder"));
        assert!(load_file(&d.join("gone.png")).unwrap_err().contains("isn't there"));

        // The images beside one, by name; hidden files, folders and other files left out.
        let names: Vec<String> = nearby_in(&d.join("dot.png")).iter().map(|p| Path::new(p).file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["dot.png", "My Pic.SVG", "secret.png"]);
    }

    #[test]
    fn tells_what_open_points_at() {
        let d = tmp("probe");
        std::fs::write(d.join("dot.png"), PNG).unwrap();
        std::fs::write(d.join("pic.jpg.txt"), "text").unwrap();
        std::fs::write(d.join("tall.svg"), format!("<?xml version='1.0'?>\n<!--{}-->\n<svg/>", "x".repeat(5000))).unwrap();
        std::fs::create_dir(d.join("sub")).unwrap();
        let dir = d.display().to_string();
        let p = probe("dot.png", Some(&dir)).unwrap();
        assert_eq!((p.kind, p.mime), ("image", Some("image/png")));
        assert!(p.path.ends_with("/dot.png") && p.path.starts_with('/'));
        assert_eq!(probe("tall.svg", Some(&dir)).unwrap().mime, Some("image/svg+xml"));
        assert_eq!(probe("pic.jpg.txt", Some(&dir)).unwrap().kind, "text");
        std::fs::write(d.join("blob.bin"), [0x7f, b'E', b'L', b'F', 2, 1, 1, 0, 0, 0]).unwrap();
        assert_eq!(probe("blob.bin", Some(&dir)).unwrap().kind, "file");
        assert_eq!(probe("sub", Some(&dir)).unwrap().kind, "folder");
        assert!(probe("gone.png", Some(&dir)).unwrap_err().contains("isn't there"));
        let u = probe(" https://example.com/a.png ", None).unwrap();
        assert_eq!((u.kind, u.path.as_str()), ("url", "https://example.com/a.png"));
    }

    #[test]
    fn lists_a_folders_images_in_order() {
        let d = tmp("folder");
        for n in ["img10.png", "img2.png", "IMG1.JPG", "a.txt", ".hidden.png", "b.svg"] {
            std::fs::write(d.join(n), PNG).unwrap();
        }
        std::fs::create_dir(d.join("sub.png")).unwrap(); // a folder named like an image
        let f = folder(".", Some(&d.display().to_string())).unwrap();
        let names: Vec<&str> = f.images.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["b.svg", "IMG1.JPG", "img2.png", "img10.png"]);
        assert_eq!(f.images[0].size, PNG.len() as u64);
        assert!(f.images[0].path.starts_with('/') && f.images[0].path.ends_with("/b.svg"));
        assert!(f.name.starts_with("paw-images-folder"), "{}", f.name);
        assert!(folder("img2.png", Some(&d.display().to_string())).unwrap_err().contains("isn't a folder"));
        assert!(folder("nowhere", Some(&d.display().to_string())).is_err());
    }

    #[test]
    fn lists_everything_in_a_folder() {
        let d = tmp("listing");
        for n in ["b10.txt", "b2.txt", "Photo.JPG", ".env"] {
            std::fs::write(d.join(n), "x").unwrap();
        }
        std::fs::create_dir(d.join("zeta")).unwrap();
        std::fs::create_dir(d.join("Alpha")).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(d.join("zeta"), d.join("to-zeta")).unwrap();
            std::os::unix::fs::symlink(d.join("gone"), d.join("broken")).unwrap();
        }
        let cwd = d.display().to_string();
        let l = list(".", Some(&cwd), false).unwrap();
        let names: Vec<&str> = l.entries.iter().map(|e| e.name.as_str()).collect();
        #[cfg(unix)]
        assert_eq!(names, ["Alpha", "to-zeta", "zeta", "b2.txt", "b10.txt", "broken", "Photo.JPG"]);
        let photo = l.entries.iter().find(|e| e.name == "Photo.JPG").unwrap();
        assert!(photo.image && photo.kind == "file" && photo.size == 1 && photo.modified > 0 && !photo.hidden);
        assert!(l.entries.iter().all(|e| e.kind == "file" || !e.image));
        #[cfg(unix)]
        {
            let link = l.entries.iter().find(|e| e.name == "to-zeta").unwrap();
            assert!(link.link && link.kind == "folder");
            assert_eq!(l.entries.iter().find(|e| e.name == "broken").unwrap().kind, "file");
        }
        assert_eq!(l.parent.as_deref(), d.canonicalize().unwrap().parent().map(|p| p.display().to_string()).as_deref());
        assert!(!l.truncated);
        let all = list(".", Some(&cwd), true).unwrap();
        assert!(all.entries.iter().any(|e| e.name == ".env" && e.hidden));
        assert!(list("b2.txt", Some(&cwd), false).unwrap_err().contains("isn't a folder"));
        assert_eq!(list("/", None, false).unwrap().parent, None);
    }

    #[test]
    fn counts_in_names() {
        use std::cmp::Ordering::*;
        assert_eq!(natural_cmp("img2", "img10"), Less);
        assert_eq!(natural_cmp("img10", "img9"), Greater);
        assert_eq!(natural_cmp("a01", "a1"), Greater);
        assert_eq!(natural_cmp("a1b", "a1c"), Less);
        assert_eq!(natural_cmp("x", "x1"), Less);
        assert_eq!(natural_cmp("99999999999999999999999", "100000000000000000000000"), Less);
    }

    #[test]
    fn knows_text() {
        assert!(is_text(b"fn main() {}\n") && is_text(b"") && is_text("Grüße, çok güzel\n".as_bytes()));
        // A character cut off where the read stopped is still text.
        assert!(is_text(&"ü".as_bytes()[..1]));
        assert!(is_text(&[0xFF, 0xFE, b'h', 0, b'i', 0]), "UTF-16 with its BOM");
        assert!(!is_text(b"\x7fELF\x02\x01\x01\0"), "a program");
        assert!(!is_text(b"%PDF-1.7\n\xe2\xe3\xcf\xd3\n"), "a PDF's binary marker");
        assert!(!is_text(&[0xC3, 0x28, b'a', b'b']), "not UTF-8");
    }

    #[test]
    fn names_downloads_for_their_type() {
        assert_eq!(download_name("cat.png", "image/png"), "cat.png");
        assert_eq!(download_name("photo.JPEG", "image/jpeg"), "photo.JPEG");
        assert_eq!(download_name("render", "image/webp"), "render.webp");
        assert_eq!(download_name("a.png", "image/gif"), "a.png.gif");
        assert_eq!(download_name("../../.zshrc", "image/png"), "_.._.zshrc.png");
        assert_eq!(download_name("..", "image/svg+xml"), "image.svg");
        assert_eq!(download_name("a/b\\c:d", "image/png"), "a_b_c_d.png");
    }

    #[test]
    fn frames_info_and_bytes() {
        let info = ImageInfo { name: "a.png".into(), path: Some("/a.png".into()), url: None, mime: "image/png", size: 3, modified: None };
        let f = frame(&info, &[1, 2, 3]);
        let n = u32::from_be_bytes([f[0], f[1], f[2], f[3]]) as usize;
        let v: serde_json::Value = serde_json::from_slice(&f[4..4 + n]).unwrap();
        assert_eq!((v["name"].as_str(), v["mime"].as_str(), v.get("url")), (Some("a.png"), Some("image/png"), None));
        assert_eq!(&f[4 + n..], &[1, 2, 3]);
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("a%20b%2Fc"), "a b/c");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
        assert_eq!(percent_decode("%C3%BC"), "ü");
    }

    /// A web server on 127.0.0.1 that answers each path with (content type, body).
    async fn serve(routes: Vec<(&'static str, &'static str, Vec<u8>)>) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { return };
                let mut buf = vec![0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let resp = match routes.iter().find(|r| r.0 == path) {
                    Some((_, "redirect", to)) => format!("HTTP/1.1 302 Found\r\nLocation: {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", String::from_utf8_lossy(to)).into_bytes(),
                    Some((_, ct, body)) => [format!("HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes(), body.clone()].concat(),
                    None => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
                };
                let _ = sock.write_all(&resp).await;
            }
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn loads_images_from_the_web_and_nothing_else() {
        let base = serve(vec![
            ("/cat.png", "image/png", PNG.to_vec()),
            // The server says it's a JPEG; the bytes say PNG, and win.
            ("/wrong-type", "image/jpeg", PNG.to_vec()),
            ("/page", "text/html", b"<html>hi</html>".to_vec()),
            ("/fake.png", "image/png", vec![b'x'; 2000]),
            ("/moved", "redirect", b"/cat.png".to_vec()),
        ])
        .await;
        let (info, bytes) = load_url(&format!("{base}/cat.png")).await.unwrap();
        assert_eq!((info.name.as_str(), info.mime, bytes.as_slice()), ("cat.png", "image/png", PNG));
        assert_eq!(load_url(&format!("{base}/wrong-type")).await.unwrap().0.mime, "image/png");
        let (moved, _) = load_url(&format!("{base}/moved")).await.unwrap();
        assert!(moved.url.unwrap().ends_with("/cat.png"), "the URL it came from in the end");
        assert!(load_url(&format!("{base}/page")).await.unwrap_err().contains("text/html"));
        assert!(load_url(&format!("{base}/fake.png")).await.unwrap_err().contains("isn't an image"));
        assert!(load_url(&format!("{base}/missing.png")).await.unwrap_err().contains("404"));
    }

    #[test]
    fn keeps_recent_downloads_within_a_budget() {
        use url_cache::{get_in, put_in};
        let info = |n: &str| ImageInfo { name: n.into(), path: None, url: None, mime: "image/png", size: 10, modified: None };
        let mut c = std::collections::VecDeque::new();
        put_in(&mut c, "a".into(), &info("a"), &[1; 10], 25);
        put_in(&mut c, "b".into(), &info("b"), &[2; 10], 25);
        assert_eq!(get_in(&mut c, "a").unwrap().1, vec![1; 10]); // a: used last now
        put_in(&mut c, "c".into(), &info("c"), &[3; 10], 25);
        assert!(get_in(&mut c, "b").is_none(), "the least recently used went");
        assert_eq!(get_in(&mut c, "a").unwrap().0.name, "a");
        assert_eq!(get_in(&mut c, "c").unwrap().1, vec![3; 10]);
        put_in(&mut c, "a".into(), &info("a2"), &[4; 10], 25);
        assert_eq!((c.len(), get_in(&mut c, "a").unwrap().0.name.as_str()), (2, "a2"), "put again: replaced");
    }

    #[tokio::test]
    async fn refuses_urls_that_are_not_http() {
        assert!(load_url("file:///etc/passwd").await.unwrap_err().contains("http"));
        assert!(load_url("ftp://example.com/a.png").await.unwrap_err().contains("http"));
        assert!(load_url("not a url").await.is_err());
    }
}
