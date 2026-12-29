//! Paw, as a library: `main.rs` is the app, and another edition is a program
//! of its own that calls [`run`] with what it adds ([`edition`]).

pub mod agents;
mod attachments;
mod history;
pub mod paw_agent;
mod mcp;
pub mod paths;
pub mod registry;
mod shell;
pub mod skills;
mod specs;
mod sessions;
mod stats;
pub mod plugins;
mod plugin_http;
mod files;
mod fonts;
mod images;
mod menubar;
pub mod notify;
pub mod daemon;
pub mod factories;
mod i18n;
mod transfer;
pub mod platform;
pub mod events;
mod tab_windows;
pub mod edition;
pub mod clusters;
mod kube;
mod substrate;
mod carry_over;

use agents::AgentManager;
use history::History;
use paw_agent::PawAgents;
use registry::Registry;
use shell::ShellManager;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
#[cfg(target_os = "macos")]
use tauri::utils::config::WindowEffectsConfig;
#[cfg(target_os = "macos")]
use tauri::window::{Effect, EffectState};
#[cfg(target_os = "macos")]
use tauri::TitleBarStyle;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};

const PREFS_LABEL: &str = "prefs";
const ABOUT_LABEL: &str = "about";

/// Open an http(s)/mailto link from the transcript in the default browser.
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")) {
        return Err("only http(s) and mailto links can be opened".into());
    }
    platform::open(&url).map_err(|e| e.to_string())
}

/// Open a folder in Finder (the status bar's folder).
#[tauri::command]
fn open_folder(path: String) -> Result<(), String> {
    // A folder opens in Finder; a file (a factory's YAML) in its app.
    let dir = agents::expand_home(path.trim());
    if !dir.exists() {
        return Err(format!("{} isn't there any more", dir.display()));
    }
    platform::open(&dir).map_err(|e| e.to_string())
}

/// A tab's session folder (`~/.paw/session/<id>`), created if needed;
/// `reveal` also opens it in Finder.
#[tauri::command]
fn session_dir(id: String, reveal: Option<bool>) -> Result<String, String> {
    let dir = paths::ensure_session_dir(&id)?;
    if reveal.unwrap_or(false) {
        platform::open(&dir).map_err(|e| e.to_string())?;
    }
    Ok(dir.display().to_string())
}

/// The command Paw last started the tab's agent with, as `launch.sh`.
#[tauri::command]
fn session_launch(id: String, cwd: String, command: String) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let dir = paths::ensure_session_dir(&id)?;
    let q = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    let script = format!(
        "#!/bin/sh\n# How Paw last started this tab's agent. Running it starts the agent the same way.\ncd {} || exit 1\nPAW_SESSION_DIR={} exec {command}\n",
        q(&cwd),
        q(&dir.display().to_string()),
    );
    let path = dir.join("launch.sh");
    std::fs::write(&path, script).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())
}

/// Add lines to a tab's `commands.log` (commands you and the agent ran).
#[tauri::command]
fn session_log(id: String, text: String) -> Result<(), String> {
    use std::io::Write;
    let dir = paths::ensure_session_dir(&id)?;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("commands.log")).map_err(|e| e.to_string())?;
    let mut text = text;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    f.write_all(text.as_bytes()).map_err(|e| e.to_string())
}

/// Let the user pick a Ghostty / iTerm theme file; returns (file name, contents).
#[tauri::command]
async fn pick_theme_file(app: AppHandle) -> Result<Option<(String, String)>, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Import Theme")
            .add_filter("Theme files", &["itermcolors", "conf", "txt", "toml"])
            .add_filter("All files", &["*"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(file) = picked else { return Ok(None) };
    let path = file.into_path().map_err(|e| e.to_string())?;
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if meta.len() > 1_000_000 {
        return Err("That file is too large to be a theme.".into());
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Could not read the file: {e}"))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(Some((name, text)))
}

#[tauri::command]
fn open_preferences(app: AppHandle, tab: Option<String>) -> Result<(), String> {
    show_preferences(&app, tab.as_deref()).map_err(|e| e.to_string())
}

pub(crate) fn show_preferences(app: &AppHandle, tab: Option<&str>) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window(PREFS_LABEL) {
        if let Some(tab) = tab {
            let _ = w.eval(&format!("window.selectTab && window.selectTab({:?})", tab));
        }
        w.unminimize()?;
        return w.set_focus();
    }
    let url = match tab {
        Some(t) => format!("prefs.html#{t}"),
        None => "prefs.html".into(),
    };
    let mode = app.state::<Registry>().settings(app).appearance.mode;
    chrome(WebviewWindowBuilder::new(app, PREFS_LABEL, WebviewUrl::App(url.into())))
        .theme(registry::window_theme(&mode))
        .title(i18n::t("Settings"))
        // A fixed size, like macOS's own settings windows: its pages scroll.
        .inner_size(820.0, 580.0)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .center()
        .build()?
        .on_window_event({
            let app = app.clone();
            // Closed while recording a shortcut: the menu gets its keys back.
            move |e| {
                if matches!(e, tauri::WindowEvent::Destroyed) && MENU_KEYS_OFF.load(std::sync::atomic::Ordering::SeqCst) {
                    let _ = menu_shortcuts(app.clone(), true);
                }
            }
        });
    Ok(())
}

/// What the About window shows.
#[derive(serde::Serialize)]
struct AboutInfo {
    name: String,
    version: String,
    /// The Paw it's built from (the same, but for another edition).
    paw: &'static str,
    identifier: String,
    tauri: &'static str,
    /// "macos" or "linux", and the CPU ("aarch64", "x86_64"): for updates.
    os: &'static str,
    arch: &'static str,
    /// How this Paw was installed: "app" (macOS), "deb" (Linux, from the
    /// .deb: under /usr), or "tarball".
    packaged: &'static str,
}

#[tauri::command]
fn about_info(app: AppHandle) -> AboutInfo {
    let info = app.package_info();
    AboutInfo {
        name: info.name.clone(),
        version: info.version.to_string(),
        paw: env!("CARGO_PKG_VERSION"),
        identifier: app.config().identifier.clone(),
        tauri: tauri::VERSION,
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        packaged: if cfg!(target_os = "macos") {
            "app"
        } else if std::env::current_exe().is_ok_and(|e| e.starts_with("/usr/")) {
            "deb"
        } else {
            "tarball"
        },
    }
}

/// Open the About window, on `view` ("license", "oss") when given.
#[tauri::command]
fn open_about(app: AppHandle, view: Option<String>) -> Result<(), String> {
    show_about(&app, view.as_deref()).map_err(|e| e.to_string())
}

fn show_about(app: &AppHandle, view: Option<&str>) -> tauri::Result<()> {
    let view = view.filter(|v| matches!(*v, "license" | "oss"));
    if let Some(w) = app.get_webview_window(ABOUT_LABEL) {
        if let Some(v) = view {
            let _ = w.eval(&format!("window.showView && window.showView({v:?})"));
        }
        w.unminimize()?;
        return w.set_focus();
    }
    let url = match view {
        Some(v) => format!("about.html#{v}"),
        None => "about.html".into(),
    };
    let mode = app.state::<Registry>().settings(app).appearance.mode;
    chrome(WebviewWindowBuilder::new(app, ABOUT_LABEL, WebviewUrl::App(url.into())))
        .theme(registry::window_theme(&mode))
        .title(edition::named(i18n::t("About Paw")))
        .inner_size(440.0, 560.0)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .center()
        .build()?;
    Ok(())
}

/// Off while Settings › Keys records a shortcut: the menu's keys would act
/// (⌘Q quits) before Settings sees them.
static MENU_KEYS_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Settings › Keys: the menu without its shortcuts while one is recorded, and back.
#[tauri::command]
fn menu_shortcuts(app: AppHandle, on: bool) -> Result<(), String> {
    MENU_KEYS_OFF.store(!on, std::sync::atomic::Ordering::SeqCst);
    let menu = if on {
        build_menu(&app)
    } else {
        // Nothing with a key (not even ⌘H, ⌘M, ⌘W or ⌘Q) while recording.
        let quit = MenuItem::with_id(&app, "quit", edition::named(i18n::t("Quit Paw")), true, None::<&str>).map_err(|e| e.to_string())?;
        Submenu::with_items(&app, edition::current().name(), true, &[&quit]).and_then(|paw| Menu::with_items(&app, &[&paw]))
    }
    .map_err(|e| e.to_string())?;
    app.set_menu(menu).map_err(|e| e.to_string())?;
    edit_menu_checks(&app);
    Ok(())
}

/// The menu to start from: macOS's standard one. On Linux the same shape
/// (an application menu first, then File, Window and Help), but without an
/// Edit menu: its keys would take Ctrl+C and Ctrl+V from the page, which
/// handles editing itself.
fn base_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    #[cfg(target_os = "macos")]
    {
        Menu::default(app)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let none = None::<&str>;
        let paw = Submenu::with_items(
            app,
            edition::current().name(),
            true,
            &[&MenuItem::new(app, "About", true, none)?, &PredefinedMenuItem::separator(app)?, &MenuItem::new(app, "Quit", true, none)?],
        )?;
        let file = Submenu::new(app, "File", true)?;
        let view = Submenu::new(app, "View", true)?;
        let window = Submenu::new(app, "Window", true)?;
        let help = Submenu::new(app, "Help", true)?;
        Menu::with_items(app, &[&paw, &file, &view, &window, &help])
    }
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = base_menu(app)?;
    // The first submenu on macOS is the application menu ("Paw").
    if let Some(app_menu) = menu.items()?.first().and_then(|i| i.as_submenu().cloned()) {
        // Paw's own About window instead of the standard panel.
        let about = MenuItem::with_id(app, "about", edition::named(i18n::t("About Paw")), true, None::<&str>)?;
        app_menu.remove_at(0)?;
        app_menu.insert(&about, 0)?;
        let settings = keyed_item(app, "preferences", "settings", i18n::t("Settings…"), "Cmd+,")?;
        app_menu.insert(&PredefinedMenuItem::separator(app)?, 1)?;
        app_menu.insert(&settings, 2)?;
        // Quits the window only: the agents keep running in the daemon.
        let n = app_menu.items()?.len();
        if n > 0 {
            app_menu.remove_at(n - 1)?;
        }
        let quit_key = (!MENU_KEYS_OFF.load(std::sync::atomic::Ordering::SeqCst)).then_some("CmdOrCtrl+Q");
        app_menu.append(&MenuItem::with_id(app, "quit", edition::named(i18n::t("Quit Paw")), true, quit_key)?)?;
    }
    let sep = || PredefinedMenuItem::separator(app);
    // An item with its shortcut (Settings › Keys can change it), or without one.
    let key = |id: &str, text: &'static str, default: &str| keyed_item(app, id, id, i18n::t(text), default);
    let item = |id: &str, text: &'static str| MenuItem::with_id(app, id, i18n::t(text), true, None::<&str>);
    let submenu = |title: &str| -> Option<Submenu<tauri::Wry>> {
        menu.items().ok()?.into_iter().filter_map(|i| i.as_submenu().cloned()).find(|s| s.text().map(|t| t == title).unwrap_or(false))
    };
    // Paw: the shortcuts, right under Settings.
    if let Some(app_menu) = menu.items()?.first().and_then(|i| i.as_submenu().cloned()) {
        app_menu.insert(&item("settings-keys", "Keyboard Shortcuts…")?, 3)?;
        // Right under About, where macOS apps have it.
        app_menu.insert(&item("check-updates", "Check for Updates…")?, 1)?;
    }
    // File: tabs, plans, factories and attachments. (Its Close Window would
    // take ⌘W, which closes a tab in Paw; the window's red button closes it.)
    if let Some(file) = submenu("File") {
        while !file.items()?.is_empty() {
            file.remove_at(0)?;
        }
        file.append_items(&[
            &key("new-tab", "New Tab", "Cmd+T")?,
            &key("new-tab-with", "New Tab with Another Model…", "Shift+Cmd+T")?,
            &item("fork-tab", "Fork Tab")?,
            &sep()?,
            &item("new-plan", "New Plan…")?,
            &item("new-factory", "New Factory…")?,
            &sep()?,
            &item("attach-files", "Attach Files…")?,
            &item("session-folder", "Open the Tab's Folder")?,
            &sep()?,
            &key("close-tab", "Close Tab", "Cmd+W")?,
        ])?;
        file.set_text(i18n::t("File"))?;
    }
    if let Some(edit) = submenu("Edit") {
        edit.set_text(i18n::t("Edit"))?;
    }
    // View: the splits (⌘D, ⌘⇧D, like iTerm2), the side panels (⌃⌘S, the
    // macOS convention for a sidebar; ⌃⌘M), the text size and clearing. In
    // the menu, the keys work wherever the focus is, a terminal included.
    let view_items = [
        &key("split-row", "Split Side by Side", "Cmd+D")? as &dyn tauri::menu::IsMenuItem<tauri::Wry>,
        &key("split-column", "Split Stacked", "Shift+Cmd+D")?,
        &sep()?,
        &key("toggle-sidebar", "Toggle Sidebar", "Ctrl+Cmd+S")?,
        &key("toggle-panel", "Toggle Right Panel", "Ctrl+Cmd+M")?,
        &key("toggle-events", "Toggle Event Console", "Ctrl+Cmd+E")?,
        &sep()?,
        &key("font-bigger", "Bigger Text", "Cmd+=")?,
        &key("font-smaller", "Smaller Text", "Cmd+-")?,
        &key("font-reset", "Actual Size", "Cmd+0")?,
        &sep()?,
        &key("clear", "Clear the Screen", "Cmd+K")?,
        &key("interrupt", "Stop the Agent or Command", "Cmd+.")?,
        &item("sandbox-toggle", "Turn the Tab's Sandbox On or Off")?,
        &sep()?,
    ];
    let view = match submenu("View") {
        Some(view) => {
            for (i, it) in view_items.iter().enumerate() {
                view.insert(*it, i)?;
            }
            view
        }
        None => {
            let v = Submenu::with_items(app, "View", true, &view_items)?;
            menu.append(&v)?;
            v
        }
    };
    view.set_text(i18n::t("View"))?;
    // Factory: what the factory tab you're in does (its buttons, here too).
    let factory = Submenu::with_items(
        app,
        i18n::t("Factory"),
        true,
        &[
            &item("factory-run", "Run a Task")?,
            &item("factory-stop", "Stop Task")?,
            &sep()?,
            &item("factory-lock", "Lock or Unlock the Diagram")?,
            &item("factory-reset-layout", "Reset the Layout…")?,
            &sep()?,
            &item("factory-edit", "Edit the File")?,
            &item("factory-delete", "Delete Factory…")?,
        ],
    )?;
    let at = menu.items()?.iter().position(|i| i.as_submenu().is_some_and(|s| s.text().map(|t| t == i18n::t("View")).unwrap_or(false))).map_or(menu.items()?.len(), |i| i + 1);
    menu.insert(&factory, at)?;
    // Window: next and previous tab; not Close Window (⌘W is Close Tab).
    if let Some(window) = submenu("Window") {
        for (i, it) in window.items()?.iter().enumerate().rev() {
            if it.as_predefined_menuitem().is_some_and(|p| p.text().map(|t| t == "Close Window").unwrap_or(false)) {
                window.remove_at(i)?;
            }
        }
        window.append_items(&[&key("next-tab", "Next Tab", "Shift+Cmd+]")?, &key("prev-tab", "Previous Tab", "Shift+Cmd+[")?])?;
        window.set_text(i18n::t("Window"))?;
    }
    // Help: the guides.
    if let Some(help) = submenu("Help") {
        help.append_items(&[
            &item("help-readme", "Paw Help")?,
            &item("help-factories", "Factories Guide")?,
            &item("help-sandbox", "Sandbox Guide")?,
            &sep()?,
            &item("help-issue", "Report an Issue…")?,
        ])?;
        help.set_text(i18n::t("Help"))?;
    }
    apply_menu_state(&menu);
    Ok(menu)
}

/// Which of the menu's items apply now (the window says, as you switch tabs
/// and runs come and go): {id: enabled}. Kept for a menu built again later.
static MENU_ENABLED: std::sync::Mutex<Option<std::collections::HashMap<String, bool>>> = std::sync::Mutex::new(None);

#[tauri::command]
fn menu_state(app: AppHandle, enabled: std::collections::HashMap<String, bool>) {
    *MENU_ENABLED.lock().unwrap() = Some(enabled);
    if let Some(menu) = app.menu() {
        apply_menu_state(&menu);
    }
}

/// The Edit menu (Undo, Cut, Copy, Paste…) checked by macOS itself: the menu
/// library turns that off for every menu, so Copy stayed on with nothing
/// selected. With it on, macOS asks the focused view: Copy and Cut need a
/// selection, Paste a field to paste into, Undo something to undo.
fn edit_menu_checks(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.run_on_main_thread(|| {
        use objc2::{sel, MainThreadMarker};
        use objc2_app_kit::NSApplication;
        let Some(mtm) = MainThreadMarker::new() else { return };
        let Some(main) = NSApplication::sharedApplication(mtm).mainMenu() else { return };
        for top in main.itemArray().iter() {
            let Some(sub) = top.submenu() else { continue };
            // The Edit menu, whatever its title in your language: the one with Copy.
            if sub.itemArray().iter().any(|i| i.action() == Some(sel!(copy:))) {
                sub.setAutoenablesItems(true);
            }
        }
    });
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// Enable or disable the menu's items as the window last said.
fn apply_menu_state(menu: &Menu<tauri::Wry>) {
    fn walk(items: Vec<tauri::menu::MenuItemKind<tauri::Wry>>, on: &std::collections::HashMap<String, bool>) {
        for it in items {
            match it {
                tauri::menu::MenuItemKind::MenuItem(i) => {
                    if let Some(&e) = on.get(i.id().as_ref()) {
                        let _ = i.set_enabled(e);
                    }
                }
                tauri::menu::MenuItemKind::Submenu(s) => walk(s.items().unwrap_or_default(), on),
                _ => {}
            }
        }
    }
    if let Some(on) = MENU_ENABLED.lock().unwrap().as_ref() {
        walk(menu.items().unwrap_or_default(), on);
    }
}

/// The menu's items the window acts on (ui:menu): Paw's own, by id.
const MENU_ACTIONS: &[&str] = &[
    "new-tab", "new-tab-with", "fork-tab", "new-plan", "new-factory", "attach-files", "session-folder", "close-tab",
    "split-row", "split-column", "toggle-panel", "toggle-events", "font-bigger", "font-smaller", "font-reset", "clear", "interrupt", "sandbox-toggle",
    "factory-run", "factory-stop", "factory-lock", "factory-reset-layout", "factory-edit", "factory-delete",
    "next-tab", "prev-tab", "check-updates", "help-readme", "help-factories", "help-sandbox", "help-issue",
];

/// The focused window, when it's another than the main one (Settings, About): closed.
/// (A tab's own window closes its tab instead, like the main window.)
fn close_other_window(app: &AppHandle) -> bool {
    let other = |w: &tauri::WebviewWindow| w.label() != "main" && !w.label().starts_with(tab_windows::PREFIX);
    match app.webview_windows().into_values().find(|w| other(w) && w.is_focused().unwrap_or(false)) {
        Some(w) => w.close().is_ok(),
        None => false,
    }
}

/// Which window the menu's actions go to: a tab's own window when it's in front, else the main one.
fn menu_target(app: &AppHandle) -> String {
    app.webview_windows()
        .into_values()
        .find(|w| w.label().starts_with(tab_windows::PREFIX) && w.is_focused().unwrap_or(false))
        .map(|w| w.label().to_string())
        .unwrap_or_else(|| "main".into())
}

/// The shortcuts set in Settings › Keys (`keys` in settings.json).
fn menu_keys() -> serde_json::Value {
    paths::home()
        .and_then(|h| std::fs::read_to_string(h.join("settings.json")).ok())
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("keys").cloned())
        .unwrap_or(serde_json::Value::Null)
}

/// A menu item with its shortcut: the one set in Settings › Keys for `action`
/// (none if you removed it), else `default`. A key the menu can't take falls
/// back to the default.
fn keyed_item(app: &AppHandle, id: &str, action: &str, text: String, default: &str) -> tauri::Result<MenuItem<tauri::Wry>> {
    let mine = menu_keys().get(action).and_then(|k| k.as_array().cloned());
    let key = match &mine {
        _ if MENU_KEYS_OFF.load(std::sync::atomic::Ordering::SeqCst) => None,
        Some(list) => list.first().and_then(|k| k.as_str()).map(str::to_string),
        None => Some(default.to_string()),
    };
    let default = platform::key(default);
    let key = key.map(|k| if mine.is_some() { k } else { default.clone() });
    MenuItem::with_id(app, id, &text, true, key.as_deref())
        .or_else(|_| MenuItem::with_id(app, id, &text, true, Some(default.as_str())))
        .or_else(|_| MenuItem::with_id(app, id, &text, true, None::<&str>))
}

#[cfg(test)]
mod tests {
    #[test]
    fn about_window_license_matches_the_repository() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let [notice, license] = ["../../NOTICE", "../../LICENSE"].map(|f| std::fs::read_to_string(root.join(f)).unwrap());
        let shown = std::fs::read_to_string(root.join("../ui/LICENSE.txt")).unwrap();
        assert_eq!(format!("{notice}\n{license}"), shown, "paw/ui/LICENSE.txt is NOTICE, an empty line and LICENSE");
    }

    #[test]
    fn about_window_lists_this_build_s_crates() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let list: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join("../ui/licenses.json")).unwrap()).unwrap();
        let lock = std::fs::read_to_string(root.join("Cargo.lock")).unwrap();
        let rust = list["rust"].as_array().unwrap();
        for name in ["tauri", "rig-core", "rmcp", "tokio"] {
            let c = rust.iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("{name} missing: run paw/scripts/licenses.py"));
            let entry = format!("name = \"{name}\"\nversion = \"{}\"", c["version"].as_str().unwrap());
            assert!(lock.contains(&entry), "{name} changed version: run paw/scripts/licenses.py");
        }
    }
}

/// Paw's window look: on macOS see-through, with the frosted sidebar blur and
/// the content under the title bar (the traffic lights over it); elsewhere a
/// plain window with the desktop's own title bar.
fn chrome<'a, R: tauri::Runtime, M: Manager<R>>(b: WebviewWindowBuilder<'a, R, M>) -> WebviewWindowBuilder<'a, R, M> {
    #[cfg(target_os = "macos")]
    {
        b.transparent(true).title_bar_style(TitleBarStyle::Overlay).hidden_title(true).effects(WindowEffectsConfig {
            effects: vec![Effect::Sidebar],
            state: Some(EffectState::FollowsWindowActiveState),
            radius: Some(12.0),
            color: None,
            ..Default::default()
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        b.decorations(true)
    }
}

/// The main window (created here rather than in tauri.conf.json, so the
/// daemon, which shares the binary, never opens one).
fn create_main_window(app: &AppHandle) -> tauri::Result<()> {
    let mode = app.state::<Registry>().settings(app).appearance.mode;
    let b = chrome(WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into())));
    #[cfg(target_os = "macos")]
    let b = b.traffic_light_position(tauri::LogicalPosition::new(18.0, 22.0));
    b
        .theme(registry::window_theme(&mode))
        .title(edition::current().name())
        .inner_size(1200.0, 780.0)
        .min_inner_size(760.0, 480.0)
        .build()?;
    registry::apply_window_blur(app, app.state::<Registry>().settings(app).appearance.opacity);
    Ok(())
}

/// The main window and its connection to the daemon. When another edition of
/// Paw is running, only after you let this one take its place.
fn open_main(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some((client, other)) = daemon::other_edition().await {
            if !ask_to_replace(&app, &other).await {
                return app.exit(0);
            }
            if !daemon::quit_other(&client).await {
                tell(&app, format!("{other} is still running. Quit it from its icon in the menu bar, then open {} again.", edition::current().name())).await;
                return app.exit(0);
            }
        }
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Err(e) = start_window(&handle) {
                eprintln!("Paw: its window can't open: {e}");
                handle.exit(1);
            }
        });
    });
}

fn start_window(app: &AppHandle) -> tauri::Result<()> {
    create_main_window(app)?;
    #[cfg(target_os = "macos")]
    menubar::set_dock_icon(app);
    // Talk to the daemon (starting it when it isn't running).
    daemon::start_link(app);
    // Closing the window only hides it.
    if let Some(w) = app.get_webview_window("main") {
        let handle = app.clone();
        w.on_window_event(move |e| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                menubar::hide_main(&handle);
            }
        });
    }
    Ok(())
}

async fn ask_to_replace(app: &AppHandle, other: &str) -> bool {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    let me = edition::current().name();
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .message(format!("{other} and {me} share your settings and tabs, so only one of them can run.\n\nQuitting {other} stops the agents, commands and factory runs that are going in it."))
        .title(format!("Quit {other} and open {me}?"))
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(format!("Quit {other}"), "Cancel".into()))
        .show(move |yes| {
            let _ = tx.send(yes);
        });
    rx.await.unwrap_or(false)
}

async fn tell(app: &AppHandle, text: String) {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().message(text).title(edition::current().name()).show(move |_| {
        let _ = tx.send(());
    });
    let _ = rx.await;
}

/// Paw, of this edition: the window, or with `--daemon` the background process.
/// `context` is the app's own (tauri::generate_context!).
pub fn run(edition: &'static dyn edition::Edition, context: tauri::Context) {
    edition::set(edition);
    // `paw --paw-sandbox …`: Paw as its sandbox's helper on Linux, not the app.
    #[cfg(target_os = "linux")]
    if let Some(code) = paw_agent::sandbox::linux::helper(&std::env::args_os().collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    // Before anything reads the Keychain: an update or rebuild while this runs is told apart.
    paths::note_binary();
    // `paw --daemon` runs the agents and the menu bar; `paw` is the window.
    let daemon_mode = std::env::args().any(|a| a == "--daemon");
    if !daemon_mode {
        carry_over::from_paw();
    }
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // Page plugins' files, for their tabs' sandboxed frames (plugins.rs › page_response).
        .register_asynchronous_uri_scheme_protocol(plugins::PAGE_SCHEME, |_ctx, request, responder| {
            std::thread::spawn(move || responder.respond(plugins::serve_page(&request)));
        })
        .manage(AgentManager::default())
        .manage(Registry::default())
        .manage(ShellManager::default())
        .manage(History::default())
        .manage(PawAgents::default())
        .manage(menubar::MenuBar::default())
        .manage(tab_windows::TabWindows::default());
    let builder = if daemon_mode { builder } else { builder.menu(build_menu) };
    let app = builder
        .on_menu_event(|app, event| {
            if event.id() == "about" {
                let _ = show_about(app, None);
            } else if event.id() == "preferences" {
                let _ = show_preferences(app, None);
            } else if event.id() == "settings-keys" {
                let _ = show_preferences(app, Some("keys"));
            } else if event.id() == "toggle-sidebar" {
                let _ = app.emit_to("main", "ui:toggle-sidebar", ());
            } else if event.id() == "close-tab" && close_other_window(app) {
                // ⌘W in Settings or About closes that window, not a tab.
            } else if MENU_ACTIONS.contains(&event.id().as_ref()) {
                // To the window in front: the main one, or a tab's own window
                // (which hands what only the main window does over to it).
                let _ = app.emit_to(menu_target(app).as_str(), "ui:menu", event.id().as_ref());
            } else if event.id() == "quit" {
                // The window quits; the agents keep running in the daemon.
                app.exit(0);
            }
        })
        .setup(move |app| {
            if daemon_mode {
                // No window, no Dock icon: the menu bar, the socket, the agents.
                #[cfg(target_os = "macos")]
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                menubar::setup(app.handle())?;
                daemon::start_daemon(app.handle());
                // A click on a notification: the window, at what it was about.
                notify::init(app.handle(), |app, target| daemon::open_window_at(app, target));
                // Factories run here, whether a window is open or not, and
                // their triggers (schedules, watches, webhooks, files) start them.
                // Topics: plugins, webhooks and Paw send events; triggers and plugins hear them.
                let events = std::sync::Arc::new(events::Events::default());
                app.manage(events.clone());
                {
                    let app = app.handle().clone();
                    events.listen(move |e| {
                        if let Some(d) = app.try_state::<daemon::DaemonState>() {
                            d.server.publish("paw:event", serde_json::json!({ "event": e }));
                        }
                    });
                }
                let runner = factories::runner::Runner::new(app.handle());
                app.manage(factories::triggers::Triggers::new(app.handle(), runner.clone()));
                app.manage(runner);
                app.manage(substrate::Substrate::default());
                edition.start(app.handle());
                // Learning from past sessions on Settings' schedule.
                paw_agent::autolearn::start(app.handle());
                return Ok(());
            }
            // A click on a notification can come here too (macOS picks a process of the bundle).
            notify::init(app.handle(), daemon::show_target);
            // First start after the rename: bring Hive's settings along.
            paths::move_to_paw_home(app.handle());
            if !daemon_mode {
                edit_menu_checks(app.handle());
            }
            // Another language or other shortcuts in Settings: the app menu follows.
            {
                use tauri::Listener;
                let handle = app.handle().clone();
                // The language, and the shortcuts (Settings › Keys).
                let shown = std::sync::Mutex::new((i18n::lang(), menu_keys().to_string()));
                app.listen_any("settings:changed", move |_| {
                    let now = (i18n::lang(), menu_keys().to_string());
                    let mut was = shown.lock().unwrap();
                    if *was != now {
                        *was = now;
                        if let Ok(menu) = build_menu(&handle) {
                            let _ = handle.set_menu(menu);
                            edit_menu_checks(&handle);
                        }
                    }
                });
            }
            // Detect Paw Agent's providers (and, with "cli-agents", agent CLIs) in the background right away.
            registry::start_scan(app.handle().clone());
            open_main(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            agents::spawn_agent,
            agents::send_input,
            agents::close_input,
            agents::stop_agent,
            agents::remove_agent,
            agents::list_agents,
            agents::agent_output,
            agents::home_dir,
            agents::resolve_dir,
            registry::get_settings,
            registry::save_settings,
            registry::get_detections,
            registry::is_scanning,
            registry::render_command,
            registry::reset_agent,
            registry::load_workspace,
            registry::save_workspace,
            shell::shell_open,
            shell::shell_run,
            shell::shell_write,
            shell::shell_echo,
            shell::shell_interrupt,
            shell::shell_close,
            shell::shell_write_raw,
            shell::shell_resize,
            shell::shell_end,
            shell::shell_commands,
            shell::shell_choices,
            shell::command_exists,
            history::history_list,
            history::history_add,
            history::history_clear,
            history::history_trim,
            history::complete_path,
            open_preferences,
            open_about,
            about_info,
            pick_theme_file,
            fonts::font_families,
            fonts::font_faces,
            open_url,
            attachments::pick_attachments,
            attachments::save_pasted_image,
            attachments::save_pasted_text,
            session_dir,
            session_log,
            open_folder,
            session_launch,
            plugins::plugins_catalog,
            plugins::plugins_installed,
            plugins::plugin_install,
            plugins::plugin_preview,
            files::text_read,
            files::text_save,
            files::text_stat,
            plugins::plugin_set_enabled,
            plugins::plugin_remove,
            plugins::plugin_storage_get,
            plugins::plugin_storage_set,
            plugins::plugins_folder,
            plugins::plugin_log,
            tab_windows::tab_window_open,
            tab_windows::tab_window_tabs,
            tab_windows::tab_window_state,
            tab_windows::tab_window_dock,
            tab_windows::tab_window_gone,
            tab_windows::tab_window_focus,
            tab_windows::tab_windows_list,
            tab_windows::tab_ghost_show,
            tab_windows::tab_ghost_move,
            tab_windows::tab_ghost_hide,
            tab_windows::main_window_bounds,
            tab_windows::main_window_action,
            plugin_http::plugin_http_request,
            plugin_http::plugin_http_allow,
            plugin_http::plugin_http_forget,
            plugin_http::plugin_http_list,
            plugin_http::plugin_secret_set,
            plugin_http::plugin_secret_has,
            plugin_http::plugin_secret_delete,
            images::image_load,
            images::image_pick,
            images::image_nearby,
            images::image_folder, images::files_list,
            files::files_copy, files::files_move,
            files::files_drop, files::files_rename, files::files_new_folder, files::files_trash, files::files_info,
            images::open_probe,
            images::open_path,
            images::open_image_externally,
            stats::stats_record,
            stats::stats_summary,
            sessions::list_sessions,
            sessions::prune_sessions,
            sessions::save_session,
            sessions::load_session,
            sessions::delete_session,
            attachments::describe_attachment,
            menu_shortcuts,
            transfer::factories_export,
            transfer::factories_import_pick,
            transfer::factories_import,
            transfer::sandbox_export,
            transfer::sandbox_import_pick,
            menu_state,
            attachments::attach_paths,
            specs::specs_list,
            specs::specs_import,
            specs::specs_save,
            specs::specs_trash,
            skills::skills_scan,
            skills::skills_pick_folder,
            skills::skills_add_source,
            skills::skills_remove_source,
            skills::skills_install,
            skills::skills_uninstall,
            skills::reveal_path,
            skills::skills_external_add,
            skills::skills_external_remove,
            skills::skills_external_setup,
            paw_agent::paw_agent_start,
            paw_agent::paw_agent_send,
            paw_agent::paw_agent_learn,
            paw_agent::paw_agent_title,
            paw_agent::paw_memory_list,
            paw_agent::paw_learn_status,
            paw_agent::paw_agent_cancel,
            paw_agent::paw_agent_note,
            paw_agent::paw_agent_close,
            paw_agent::paw_agent_approve,
            paw_agent::paw_agent_sandbox,
            paw_agent::paw_agent_level,
            paw_agent::paw_agent_plugins,
            paw_agent::paw_agent_plugin_result,
            paw_agent::paw_agent_fork_conversation,
            paw_agent::paw_key_status,
            paw_agent::paw_key_sources,
            paw_agent::paw_key_set,
            paw_agent::paw_key_delete,
            paw_agent::paw_copilot_status,
            paw_agent::paw_copilot_sign_in,
            paw_agent::paw_copilot_cancel_sign_in,
            paw_agent::paw_copilot_sign_out,
            paw_agent::paw_claude_status,
            paw_agent::paw_claude_sign_in,
            paw_agent::paw_claude_cancel_sign_in,
            paw_agent::paw_claude_sign_out,
            paw_agent::paw_chatgpt_status,
            paw_agent::paw_chatgpt_sign_in,
            paw_agent::paw_chatgpt_cancel_sign_in,
            paw_agent::paw_chatgpt_sign_out,
            paw_agent::paw_openrouter_sign_in,
            paw_agent::paw_openrouter_cancel_sign_in,
            mcp::mcp_list,
            mcp::mcp_sign_in,
            mcp::mcp_sign_out,
            mcp::mcp_needs_sign_in,
            mcp::mcp_add,
            mcp::mcp_remove,
            mcp::mcp_update,
            mcp::mcp_set_enabled,
            menubar::tray_update,
            daemon::daemon_call,
            daemon::daemon_hello,
        ])
        .build(context)
        .expect("error while building Paw");

    app.run(move |handle, event| match event {
        // The Dock icon clicked (or Paw opened again): the window comes back.
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => {
            if daemon_mode {
                daemon::open_window(handle, None, false);
            } else {
                menubar::show_main(handle);
            }
        }
        // The daemon quit from the Dock or at logout: ask first when agents are working.
        RunEvent::ExitRequested { api, code, .. } if daemon_mode && code.is_none() && !menubar::quit_allowed(handle) => {
            api.prevent_exit();
            menubar::request_quit(handle);
        }
        RunEvent::Exit => {
            // Never leave orphaned agent processes behind.
            handle.state::<AgentManager>().kill_all();
            handle.state::<ShellManager>().kill_all();
            handle.state::<PawAgents>().close_all();
        }
        _ => {}
    });
}
