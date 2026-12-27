//! Tabs in windows of their own: a tab dragged out of the tab bar (or moved
//! with its menu's "Move to New Window") opens in a window labeled `tab-N`
//! that runs the same page (index.html?win=tab-N) with only its tabs. Its
//! agent and shell keep running in the daemon; the new window re-attaches to
//! them like a window that starts again does. "Plug back" (its button, its
//! close button, or dragging its tab onto the main window) hands the tabs
//! back to the main window.
//!
//! The main window keeps what each of these windows shows (`tab:state`), so
//! workspace.json has those tabs too and they come back after a restart.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::registry::Registry;

/// The labels of these windows start with this.
pub const PREFIX: &str = "tab-";

/// Each window's tabs (as the page saves them), for the page to load (again,
/// after a reload) and for the main window to keep.
#[derive(Default)]
pub struct TabWindows {
    tabs: Mutex<HashMap<String, Vec<Value>>>,
    next: AtomicU32,
}

/// Where a window is and how big, in logical pixels of the screen.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The size a new window gets: as asked, within sensible limits.
fn sized(b: Option<Bounds>) -> (f64, f64) {
    let (w, h) = b.map(|b| (b.w, b.h)).unwrap_or((900.0, 640.0));
    let ok = |v: f64, lo: f64, def: f64| if v.is_finite() && v >= lo { v.min(4000.0) } else { def };
    (ok(w, 520.0, 900.0), ok(h, 360.0, 640.0))
}

fn is_tab_window(w: &WebviewWindow) -> Result<(), String> {
    if w.label().starts_with(PREFIX) {
        Ok(())
    } else {
        Err("only a tab's own window can do that".into())
    }
}

/// Open a window for `tabs` (each as the page saves a tab), at `bounds` when
/// given. Returns the window's label.
#[tauri::command]
pub fn tab_window_open(app: AppHandle, state: State<'_, TabWindows>, tabs: Vec<Value>, title: String, bounds: Option<Bounds>) -> Result<String, String> {
    if tabs.is_empty() {
        return Err("no tabs to show".into());
    }
    let label = format!("{PREFIX}{}", state.next.fetch_add(1, Ordering::SeqCst) + 1);
    state.tabs.lock().unwrap().insert(label.clone(), tabs.clone());
    let (w, h) = sized(bounds);
    let mode = app.state::<Registry>().settings(&app).appearance.mode;
    let url = format!("index.html?win={label}");
    let b = crate::chrome(WebviewWindowBuilder::new(&app, &label, WebviewUrl::App(url.into())));
    #[cfg(target_os = "macos")]
    let b = b.traffic_light_position(tauri::LogicalPosition::new(18.0, 22.0));
    let b = b
        .theme(crate::registry::window_theme(&mode))
        .title(if title.trim().is_empty() { crate::edition::current().name().to_string() } else { title })
        .inner_size(w, h)
        .min_inner_size(520.0, 360.0);
    let b = match bounds.filter(|b| b.x.is_finite() && b.y.is_finite()) {
        Some(p) => b.position(p.x, p.y),
        None => b.center(),
    };
    let win = match b.build() {
        Ok(w) => w,
        Err(e) => {
            state.tabs.lock().unwrap().remove(&label);
            return Err(e.to_string());
        }
    };
    crate::registry::apply_window_blur(&app, app.state::<Registry>().settings(&app).appearance.opacity);
    {
        let app = app.clone();
        let label = label.clone();
        win.on_window_event(move |e| match e {
            // Its close button plugs the tabs back into the main window (the page does it).
            tauri::WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = app.emit_to(label.as_str(), "tab:plug-back", ());
            }
            tauri::WindowEvent::Destroyed => {
                app.state::<TabWindows>().tabs.lock().unwrap().remove(&label);
            }
            _ => {}
        });
    }
    // The main window keeps these tabs from now on (workspace.json).
    let _ = app.emit_to("main", "tab:state", json!({ "win": label, "tabs": tabs, "bounds": bounds }));
    Ok(label)
}

/// This window's tabs, for its page to show.
#[tauri::command]
pub fn tab_window_tabs(window: WebviewWindow, state: State<'_, TabWindows>) -> Vec<Value> {
    state.tabs.lock().unwrap().get(window.label()).cloned().unwrap_or_default()
}

/// What this window shows now (its tabs as saved, their menu bar entries,
/// where it is): kept here and by the main window.
#[tauri::command]
pub fn tab_window_state(app: AppHandle, window: WebviewWindow, state: State<'_, TabWindows>, tabs: Vec<Value>, tray: Value, title: String) -> Result<(), String> {
    is_tab_window(&window)?;
    let label = window.label().to_string();
    {
        let mut all = state.tabs.lock().unwrap();
        // Gone already (plugged back): nothing to keep.
        let Some(kept) = all.get_mut(&label) else { return Ok(()) };
        *kept = tabs.clone();
    }
    if !title.trim().is_empty() {
        let _ = window.set_title(&title);
    }
    let bounds = window_bounds(&window);
    app.emit_to("main", "tab:state", json!({ "win": label, "tabs": tabs, "tray": tray, "bounds": bounds }))
        .map_err(|e| e.to_string())
}

/// Hand `tabs` to the main window (and show it); with `close`, this window
/// goes away (it had no others).
#[tauri::command]
pub fn tab_window_dock(app: AppHandle, window: WebviewWindow, state: State<'_, TabWindows>, tabs: Vec<Value>, close: bool) -> Result<(), String> {
    is_tab_window(&window)?;
    let label = window.label().to_string();
    if close {
        state.tabs.lock().unwrap().remove(&label);
    }
    app.emit_to("main", "tab:dock", json!({ "win": label, "tabs": tabs, "closed": close })).map_err(|e| e.to_string())?;
    crate::menubar::show_main(&app);
    if close {
        window.destroy().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// This window's last tab was closed: the window goes, and the main window forgets it.
#[tauri::command]
pub fn tab_window_gone(app: AppHandle, window: WebviewWindow, state: State<'_, TabWindows>) -> Result<(), String> {
    is_tab_window(&window)?;
    let label = window.label().to_string();
    state.tabs.lock().unwrap().remove(&label);
    let _ = app.emit_to("main", "tab:gone", json!({ "win": label }));
    window.destroy().map_err(|e| e.to_string())
}

/// The tab windows open now, with their tabs (for a main window that loaded
/// again: they're kept, not opened a second time from workspace.json).
#[tauri::command]
pub fn tab_windows_list(app: AppHandle, state: State<'_, TabWindows>) -> Vec<Value> {
    let all = state.tabs.lock().unwrap();
    all.iter()
        .filter_map(|(label, tabs)| {
            let w = app.get_webview_window(label)?;
            Some(json!({ "win": label, "tabs": tabs, "bounds": window_bounds(&w) }))
        })
        .collect()
}

/// Bring a tab's window to the front (the menu bar picked one of its tabs).
#[tauri::command]
pub fn tab_window_focus(app: AppHandle, win: String) -> Result<bool, String> {
    if !win.starts_with(PREFIX) {
        return Ok(false);
    }
    let Some(w) = app.get_webview_window(&win) else { return Ok(false) };
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    let _ = w.unminimize();
    let _ = w.show();
    let _ = w.set_focus();
    Ok(true)
}

/// Where the main window is, when it's on screen: a tab dropped there plugs back in.
#[tauri::command]
pub fn main_window_bounds(app: AppHandle) -> Option<Bounds> {
    let w = app.get_webview_window("main")?;
    if !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false) {
        return None;
    }
    window_bounds(&w)
}

/// Something only the main window does (a new tab, a split…), asked in a
/// tab's own window: the main window does it, in front.
#[tauri::command]
pub fn main_window_action(app: AppHandle, id: String) -> Result<(), String> {
    crate::menubar::show_main(&app);
    app.emit_to("main", "ui:menu", id).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// The tab being dragged out: drawn in a window of its own, so it follows the
// pointer past the edge of the window it came from (the page can't draw there).
// ---------------------------------------------------------------------------

/// Not "tab-…": menus, blur and permissions go by that prefix, and this window needs none.
const GHOST: &str = "drag-ghost";

/// How the dragged tab looks: its text and colors (CSS colors, as the page computed them).
#[derive(Deserialize)]
pub struct GhostLook {
    label: String,
    bg: String,
    fg: String,
    dot: String,
    font: String,
}

/// Percent-encode a value for ghost.html's query.
fn query_value(v: &str) -> String {
    v.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The space around the tab in its window, for its shadow (ghost.css has the same).
const GHOST_PAD: f64 = 12.0;

/// Show the dragged tab at (x, y) on the screen (its top-left corner), w × h big.
#[tauri::command]
pub fn tab_ghost_show(app: AppHandle, look: GhostLook, x: f64, y: f64, w: f64, h: f64) -> Result<(), String> {
    if let Some(old) = app.get_webview_window(GHOST) {
        let _ = old.destroy();
    }
    let cut = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    let url = format!(
        "ghost.html?label={}&bg={}&fg={}&dot={}&font={}",
        query_value(&cut(&look.label, 200)),
        query_value(&cut(&look.bg, 80)),
        query_value(&cut(&look.fg, 80)),
        query_value(&cut(&look.dot, 80)),
        query_value(&cut(&look.font, 200)),
    );
    let (w, h) = (w.clamp(40.0, 600.0) + 2.0 * GHOST_PAD, h.clamp(16.0, 120.0) + 2.0 * GHOST_PAD);
    let win = WebviewWindowBuilder::new(&app, GHOST, WebviewUrl::App(url.into()))
        .title("")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .inner_size(w, h)
        .position(x - GHOST_PAD, y - GHOST_PAD)
        .build()
        .map_err(|e| e.to_string())?;
    // The pointer goes through it (the drop is the tab's window's to handle).
    let _ = win.set_ignore_cursor_events(true);
    Ok(())
}

/// Move the dragged tab with the pointer.
#[tauri::command]
pub fn tab_ghost_move(app: AppHandle, x: f64, y: f64) {
    if let Some(w) = app.get_webview_window(GHOST) {
        let _ = w.set_position(tauri::LogicalPosition::new(x - GHOST_PAD, y - GHOST_PAD));
    }
}

/// The drag is over: the dragged tab goes.
#[tauri::command]
pub fn tab_ghost_hide(app: AppHandle) {
    if let Some(w) = app.get_webview_window(GHOST) {
        let _ = w.destroy();
    }
}

fn window_bounds(w: &WebviewWindow) -> Option<Bounds> {
    let k = w.scale_factor().ok()?;
    let p = w.outer_position().ok()?;
    let s = w.inner_size().ok()?;
    Some(Bounds { x: p.x as f64 / k, y: p.y as f64 / k, w: s.width as f64 / k, h: s.height as f64 / k })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ghost_s_query_is_encoded() {
        assert_eq!(query_value("a b&c=d/é"), "a%20b%26c%3Dd%2F%C3%A9");
        assert_eq!(query_value("rgb(1, 2, 3)"), "rgb%281%2C%202%2C%203%29");
        assert!(!GHOST.starts_with(PREFIX), "the ghost isn't a tab window");
    }

    #[test]
    fn new_windows_get_a_usable_size() {
        assert_eq!(sized(None), (900.0, 640.0));
        assert_eq!(sized(Some(Bounds { x: 0.0, y: 0.0, w: 1000.0, h: 700.0 })), (1000.0, 700.0));
        // Too small, or nonsense: the default.
        assert_eq!(sized(Some(Bounds { x: 0.0, y: 0.0, w: 100.0, h: f64::NAN })), (900.0, 640.0));
        assert_eq!(sized(Some(Bounds { x: 0.0, y: 0.0, w: 9000.0, h: 400.0 })), (4000.0, 400.0));
    }
}
