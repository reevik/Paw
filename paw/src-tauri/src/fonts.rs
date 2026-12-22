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
}
