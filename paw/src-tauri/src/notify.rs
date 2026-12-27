//! macOS notifications from Paw itself: Paw's icon on them, and a click
//! brings Paw's window to the front (at what the notification was about).
//!
//! An app bundle posts through UserNotifications; macOS asks once whether
//! Paw may. A development build isn't a bundle, and UserNotifications won't
//! work without one, so it falls back to `osascript` (Script Editor's icon,
//! and a click does nothing useful).
//!
//! On Linux they go to the desktop's notification server (freedesktop
//! notifications); a click on one brings the window up the same way.

use serde_json::Value;
use tauri::AppHandle;

/// What a click does: show the window at `target` (what `send` was given).
pub type OnClick = fn(&AppHandle, Value);

/// Get ready to hear clicks. Call it in setup, in every Paw process: a
/// notification's click goes to whichever process of the bundle macOS picks.
pub fn init(app: &AppHandle, on_click: OnClick) {
    #[cfg(target_os = "macos")]
    if mac::bundled() {
        mac::init(app.clone(), on_click);
    }
    #[cfg(not(target_os = "macos"))]
    linux::init(app.clone(), on_click);
}

/// Post a notification. `target` says what a click opens (null: just the window).
pub fn send(title: &str, body: &str, target: Value) {
    if cfg!(test) {
        return;
    }
    #[cfg(target_os = "macos")]
    if mac::bundled() {
        mac::send(title, body, &target);
        return;
    }
    #[cfg(not(target_os = "macos"))]
    {
        linux::send(title, body, target);
        return;
    }
    #[cfg(target_os = "macos")]
    let _ = target;
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", "on run argv", "-e", "display notification (item 2 of argv) with title (item 1 of argv)", "-e", "end run"])
        .arg(title)
        .arg(body)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// The request's identifier carries the target, so a click still knows it
/// after Paw has restarted.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn identifier(target: &Value) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    serde_json::json!({ "open": target, "n": format!("{now}-{}", N.fetch_add(1, Ordering::Relaxed)) }).to_string()
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn target_of(identifier: &str) -> Value {
    serde_json::from_str::<Value>(identifier).ok().and_then(|v| v.get("open").cloned()).unwrap_or(Value::Null)
}

#[cfg(not(target_os = "macos"))]
mod linux {
    use super::OnClick;
    use serde_json::Value;
    use std::sync::OnceLock;
    use tauri::AppHandle;

    static CLICK: OnceLock<(AppHandle, OnClick)> = OnceLock::new();

    pub fn init(app: AppHandle, on_click: OnClick) {
        let _ = CLICK.set((app, on_click));
    }

    /// Post it, and wait (on a thread of its own) for a click on it.
    pub fn send(title: &str, body: &str, target: Value) {
        let (title, body) = (title.to_string(), body.to_string());
        std::thread::spawn(move || {
            let shown = notify_rust::Notification::new()
                .appname(crate::edition::current().name())
                .summary(&title)
                .body(&body)
                .icon("paw")
                .action("default", "Open")
                .show();
            let Ok(handle) = shown else { return };
            handle.wait_for_action(|action| {
                if action != "default" {
                    return;
                }
                if let Some((app, on_click)) = CLICK.get() {
                    let (app, on_click, target) = (app.clone(), *on_click, target.clone());
                    let _ = app.clone().run_on_main_thread(move || on_click(&app, target));
                }
            });
        });
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::OnClick;
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, AllocAnyThread};
    use objc2_foundation::{NSBundle, NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationPresentationOptions,
        UNNotificationRequest, UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter,
        UNUserNotificationCenterDelegate,
    };
    use std::sync::OnceLock;
    use tauri::AppHandle;

    static CLICK: OnceLock<(AppHandle, OnClick)> = OnceLock::new();

    /// Inside Paw.app (UserNotifications needs a bundle).
    pub fn bundled() -> bool {
        static B: OnceLock<bool> = OnceLock::new();
        *B.get_or_init(|| {
            let b = NSBundle::mainBundle();
            b.bundleIdentifier().is_some() && b.bundlePath().to_string().ends_with(".app")
        })
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "PawNotificationDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            // Shown even while Paw is the active app.
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present(
                &self,
                _center: &UNUserNotificationCenter,
                _notification: &UNNotification,
                handler: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
            ) {
                handler.call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List
                    | UNNotificationPresentationOptions::Sound,));
            }

            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(
                &self,
                _center: &UNUserNotificationCenter,
                response: &UNNotificationResponse,
                handler: &block2::DynBlock<dyn Fn()>,
            ) {
                let id = response.notification().request().identifier().to_string();
                if let Some((app, on_click)) = CLICK.get() {
                    let (app, on_click, target) = (app.clone(), *on_click, super::target_of(&id));
                    // On the main thread: it shows a window.
                    let _ = app.clone().run_on_main_thread(move || on_click(&app, target));
                }
                handler.call(());
            }
        }
    );

    impl Delegate {
        fn new() -> Retained<Self> {
            let this = Self::alloc().set_ivars(());
            unsafe { msg_send![super(this), init] }
        }
    }

    pub fn init(app: AppHandle, on_click: OnClick) {
        if CLICK.set((app, on_click)).is_err() {
            return;
        }
        let delegate = Delegate::new();
        UNUserNotificationCenter::currentNotificationCenter().setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        // The center holds its delegate weakly: this one lives as long as Paw.
        std::mem::forget(delegate);
    }

    pub fn send(title: &str, body: &str, target: &serde_json::Value) {
        let (title, body, id) = (title.to_string(), body.to_string(), super::identifier(target));
        let center = UNUserNotificationCenter::currentNotificationCenter();
        // macOS asks the first time; after that this answers at once.
        let done = RcBlock::new(move |granted: Bool, _err: *mut NSError| {
            if !granted.as_bool() {
                return; // turned off for Paw in System Settings › Notifications
            }
            let content = UNMutableNotificationContent::new();
            content.setTitle(&NSString::from_str(&title));
            content.setBody(&NSString::from_str(&body));
            content.setSound(Some(&UNNotificationSound::defaultSound()));
            let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&id), &content, None);
            UNUserNotificationCenter::currentNotificationCenter().addNotificationRequest_withCompletionHandler(&request, None);
        });
        center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound, &done);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_click_finds_its_target_in_the_identifier() {
        let t = serde_json::json!({ "factory": "deploy:prod", "run": "r1", "node": "review" });
        let a = super::identifier(&t);
        assert_ne!(a, super::identifier(&t), "each notification is its own");
        assert_eq!(super::target_of(&a), t);
        assert_eq!(super::target_of("not json"), serde_json::Value::Null);
    }
}
