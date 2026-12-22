//! The font families installed on this computer, for Settings › Appearance ›
//! Font: macOS's font manager, or fontconfig (`fc-list`) on Linux.

use serde::Serialize;

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct FontFamily {
    pub name: String,
    /// Every character as wide as the next: what a terminal is drawn in.
    pub mono: bool,
}

/// Monospaced families first (they suit the transcript and terminal), then
/// the rest, each by name; macOS's hidden ones (".SF NS…") left out.
fn arrange(mut list: Vec<FontFamily>) -> Vec<FontFamily> {
    list.retain(|f| !f.name.trim().is_empty() && !f.name.starts_with('.'));
    list.sort_by(|a, b| b.mono.cmp(&a.mono).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    list.dedup_by(|a, b| a.name == b.name);
    list
}

#[tauri::command]
pub async fn font_families(app: tauri::AppHandle) -> Result<Vec<FontFamily>, String> {
    installed(app).await.map(arrange)
}

#[cfg(target_os = "macos")]
async fn installed(app: tauri::AppHandle) -> Result<Vec<FontFamily>, String> {
    // The font manager is the main thread's.
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        use objc2::MainThreadMarker;
        use objc2_app_kit::{NSFontManager, NSFontTraitMask};
        use objc2_foundation::NSNumber;
        let Some(mtm) = MainThreadMarker::new() else {
            let _ = tx.send(Vec::new());
            return;
        };
        let fm = NSFontManager::sharedFontManager(mtm);
        let mut out = Vec::new();
        for fam in fm.availableFontFamilies().iter() {
            // A member is [PostScript name, style, weight, traits]: fixed pitch is one of the traits.
            let mono = fm
                .availableMembersOfFontFamily(&fam)
                .and_then(|members| members.iter().next())
                .and_then(|m| m.iter().nth(3))
                .and_then(|t| t.downcast_ref::<NSNumber>().map(|n| n.unsignedIntegerValue()))
                .is_some_and(|t| t & NSFontTraitMask::FixedPitchFontMask.0 != 0);
            out.push(FontFamily { name: fam.to_string(), mono });
        }
        let _ = tx.send(out);
    })
    .map_err(|e| e.to_string())?;
    rx.await.map_err(|e| e.to_string())
}

#[cfg(not(target_os = "macos"))]
async fn installed(_app: tauri::AppHandle) -> Result<Vec<FontFamily>, String> {
    let list = |args: &[&str]| -> Vec<String> {
        std::process::Command::new("fc-list")
            .args(args)
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| l.split(',').next()).map(|s| s.trim().to_string()).collect())
            .unwrap_or_default()
    };
    let mono: std::collections::HashSet<String> = list(&[":spacing=mono", "family"]).into_iter().collect();
    Ok(list(&[":", "family"]).into_iter().map(|name| FontFamily { mono: mono.contains(&name), name }).collect())
}

// ---------------------------------------------------------------------------
// A font's files, for the windows: WebKit shows web pages (and so Paw's
// windows) only the fonts macOS comes with, not ones installed in
// ~/Library/Fonts or /Library/Fonts. The windows load those from their
// files instead (fonts.js › PawFonts.ensure).
// ---------------------------------------------------------------------------

/// One face of a family (regular, bold, italic…), its file's bytes in base64.
#[derive(Serialize, Debug)]
pub struct FontFace {
    pub data: String,
    /// CSS: "400", "700"…
    pub weight: String,
    /// CSS: "normal" or "italic".
    pub style: String,
}

/// A face as macOS lists it: where its file is, and how it's drawn.
#[derive(Debug, Clone, PartialEq)]
struct FaceFile {
    path: std::path::PathBuf,
    weight: u16,
    italic: bool,
}

/// macOS's weight (0–15, 5 regular, 9 bold) as CSS's (100–900).
fn css_weight(apple: i64) -> u16 {
    match apple {
        i64::MIN..=2 => 100,
        3 => 200,
        4 => 300,
        5 => 400,
        6 | 7 => 500,
        8 => 600,
        9 => 700,
        10 => 800,
        _ => 900,
    }
}

/// Font files a page can load: one font each (a .ttc collection can't be
/// told which of its fonts), within reason in size.
fn loadable(path: &std::path::Path, size: u64) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    matches!(ext.as_deref(), Some("ttf" | "otf" | "woff" | "woff2")) && size > 0 && size <= 30 * 1024 * 1024
}

/// The files of `family`'s faces (empty when it has none a page can load).
#[tauri::command]
pub async fn font_faces(app: tauri::AppHandle, family: String) -> Result<Vec<FontFace>, String> {
    if family.trim().is_empty() || family.len() > 200 {
        return Ok(Vec::new());
    }
    let files = face_files(app, family).await?;
    tauri::async_runtime::spawn_blocking(move || {
        use base64::Engine;
        let mut out = Vec::new();
        let mut total = 0u64;
        let mut seen = std::collections::HashSet::new();
        for f in files {
            let Ok(meta) = std::fs::metadata(&f.path) else { continue };
            if !loadable(&f.path, meta.len()) || total + meta.len() > 80 * 1024 * 1024 || !seen.insert(f.path.clone()) {
                continue;
            }
            let Ok(bytes) = std::fs::read(&f.path) else { continue };
            total += meta.len();
            out.push(FontFace {
                data: base64::engine::general_purpose::STANDARD.encode(bytes),
                weight: f.weight.to_string(),
                style: if f.italic { "italic" } else { "normal" }.into(),
            });
        }
        out
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
async fn face_files(app: tauri::AppHandle, family: String) -> Result<Vec<FaceFile>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        use objc2::MainThreadMarker;
        use objc2_app_kit::{NSFontManager, NSFontTraitMask};
        use objc2_core_foundation::{CFString, CFURL};
        use objc2_core_text::{kCTFontURLAttribute, CTFontDescriptor};
        use objc2_foundation::{NSNumber, NSString};
        let Some(mtm) = MainThreadMarker::new() else {
            let _ = tx.send(Vec::new());
            return;
        };
        let fm = NSFontManager::sharedFontManager(mtm);
        let mut out = Vec::new();
        let num = |o: Option<objc2::rc::Retained<objc2::runtime::AnyObject>>| o.and_then(|o| o.downcast_ref::<NSNumber>().map(|n| n.integerValue() as i64));
        if let Some(members) = fm.availableMembersOfFontFamily(&NSString::from_str(&family)) {
            // Each: [PostScript name, style name, weight, traits].
            for m in members.iter() {
                let Some(name) = m.iter().next().and_then(|n| n.downcast_ref::<NSString>().map(|s| s.to_string())) else { continue };
                let weight = num(m.iter().nth(2)).unwrap_or(5);
                let traits = num(m.iter().nth(3)).unwrap_or(0) as usize;
                // SAFETY: a descriptor for a PostScript name, and its URL attribute (a CFURL when present).
                let path = unsafe {
                    let d = CTFontDescriptor::with_name_and_size(&CFString::from_str(&name), 12.0);
                    d.attribute(kCTFontURLAttribute).and_then(|u| u.downcast_ref::<CFURL>().and_then(|u| u.to_file_path()))
                };
                if let Some(path) = path {
                    out.push(FaceFile { path, weight: css_weight(weight), italic: traits & NSFontTraitMask::ItalicFontMask.0 != 0 });
                }
            }
        }
        let _ = tx.send(out);
    })
    .map_err(|e| e.to_string())?;
    rx.await.map_err(|e| e.to_string())
}

/// Elsewhere the page sees the system's fonts (fontconfig) already.
#[cfg(not(target_os = "macos"))]
async fn face_files(_app: tauri::AppHandle, _family: String) -> Result<Vec<FaceFile>, String> {
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monospaced_first_then_by_name_without_hidden_ones() {
        let f = |name: &str, mono| FontFamily { name: name.into(), mono };
        let got = arrange(vec![f("Helvetica", false), f("menlo", true), f(".SF NS Mono", true), f("Avenir", false), f("Fira Code", true), f("Avenir", false), f(" ", false)]);
        let names: Vec<_> = got.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["Fira Code", "menlo", "Avenir", "Helvetica"]);
    }

    #[test]
    fn faces_get_css_weights_and_only_files_a_page_can_load() {
        assert_eq!((css_weight(5), css_weight(9), css_weight(3), css_weight(0), css_weight(14)), (400, 700, 200, 100, 900));
        let p = std::path::Path::new;
        assert!(loadable(p("/Users/x/Library/Fonts/BerkeleyMono-Regular.ttf"), 100_000));
        assert!(loadable(p("/Library/Fonts/Inter.OTF"), 100_000));
        assert!(!loadable(p("/System/Library/Fonts/Menlo.ttc"), 100_000), "a collection can't be loaded");
        assert!(!loadable(p("/x/huge.ttf"), 40 * 1024 * 1024));
        assert!(!loadable(p("/x/empty.ttf"), 0));
    }
}
