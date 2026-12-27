//! What another edition of Paw adds to this one.
//!
//! Everything here is Paw as it is, open source and for one computer. Another
//! edition (Paw Enterprise, whose factories also run on a Kubernetes cluster)
//! is a program of its own that uses this crate: it gives [`crate::run`] an
//! [`Edition`], and Paw asks it at the few places where it may have more to
//! say. The window has the same in `ui/edition.js`.

use crate::factories::Factory;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::OnceLock;
use tauri::AppHandle;

/// An answer to a command, or None: Paw answers it itself.
pub type Answer<'a> = Pin<Box<dyn Future<Output = Option<Result<Value, String>>> + Send + 'a>>;

/// Files built into the program, by their path in the plugin catalog.
pub type Files = &'static [(&'static str, &'static [u8])];

pub trait Edition: Send + Sync {
    /// What the app is called.
    fn name(&self) -> &'static str {
        "Paw"
    }
    /// Its icon (a PNG), for the Dock when it isn't an app bundle.
    fn icon(&self) -> &'static [u8] {
        include_bytes!("../icons/128x128@2x.png")
    }

    // ---------- the background process ----------

    /// Commands of its own, for the window to call.
    fn commands(&self) -> &'static [&'static str] {
        &[]
    }
    /// Asked for every command before Paw answers it: one of its own, or one
    /// about something of its own (a factory that runs elsewhere).
    fn call<'a>(&'a self, _app: &'a AppHandle, _cmd: &'a str, _args: &'a Value) -> Answer<'a> {
        Box::pin(async { None })
    }
    /// The background process has started.
    fn start(&self, _app: &AppHandle) {}
    /// An agent that isn't one of this computer's, for a window that comes back.
    fn agent_info(&self, _app: &AppHandle, _id: u32) -> Option<Value> {
        None
    }
    /// Its own factories and runs, added to `factory_list`'s answer.
    fn add_to_list(&self, _app: &AppHandle, _list: &mut Value) {}

    // ---------- factories ----------

    /// What a factory's file says for it (`runs_on: substrate`, `project`,
    /// `harness`, `connectors`): is that right?
    fn check_factory(&self, _f: &Factory) -> Result<(), String> {
        Ok(())
    }
    /// Why a factory that doesn't run on this computer can't be started here.
    fn not_here(&self, f: &Factory) -> String {
        format!("“{}” runs on Substrate, in a Kubernetes cluster. That needs Paw Enterprise.", f.name)
    }

    // ---------- plugins ----------

    /// Permissions of its own a plugin may ask for.
    fn permissions(&self) -> &'static [&'static str] {
        &[]
    }
    /// Its plugins, listed with the official ones: `index.json` and their files.
    fn plugins(&self) -> Files {
        &[]
    }
    /// More of the `paw` object plugins get (JavaScript; ui/plugins.js › PLUGIN_BOOTSTRAP).
    fn plugin_api(&self) -> &'static str {
        ""
    }
}

/// Paw as it is.
pub struct OpenSource;
impl Edition for OpenSource {}

static EDITION: OnceLock<&'static dyn Edition> = OnceLock::new();

/// Set once, before anything else runs (tests set it too).
pub fn set(edition: &'static dyn Edition) {
    let _ = EDITION.set(edition);
}

pub fn current() -> &'static dyn Edition {
    EDITION.get().copied().unwrap_or(&OpenSource)
}

/// A text that names Paw, with this edition's name.
pub fn named(text: String) -> String {
    match current().name() {
        "Paw" => text,
        name => text.replace("Paw", name),
    }
}
