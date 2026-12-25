//! A stand-in for Tauri, so Paw's own agent and factory code (../paw/src-tauri/src)
//! builds for a server: shared state, events within the process and background
//! tasks. No windows, no webview.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

pub use tauri_macros::command;

#[derive(Debug)]
pub struct Error(String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
}

/// What `app.state()` returns.
pub struct State<'r, T: Send + Sync + 'static>(&'r T);

impl<'r, T: Send + Sync + 'static> State<'r, T> {
    pub fn inner(&self) -> &'r T {
        self.0
    }
}
impl<T: Send + Sync + 'static> Clone for State<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: Send + Sync + 'static> Copy for State<'_, T> {}
impl<T: Send + Sync + 'static> Deref for State<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.0
    }
}

pub struct Event {
    payload: String,
}

impl Event {
    pub fn payload(&self) -> &str {
        &self.payload
    }
}

type Handler = Arc<dyn Fn(Event) + Send + Sync>;

#[derive(Default)]
struct Inner {
    // Kept for as long as the process runs, like the app's.
    state: RwLock<HashMap<TypeId, &'static (dyn Any + Send + Sync)>>,
    listeners: Mutex<Vec<(String, Handler)>>,
}

#[derive(Clone, Default)]
pub struct AppHandle(Arc<Inner>);

pub struct WebviewWindow;

impl WebviewWindow {
    pub fn label(&self) -> &str {
        ""
    }
    pub fn set_theme(&self, _theme: Option<Theme>) -> Result<()> {
        Ok(())
    }
}

pub struct PathResolver;

impl PathResolver {
    pub fn app_config_dir(&self) -> Result<PathBuf> {
        Err(Error("There's no app folder on a server.".into()))
    }
}

pub trait Manager {
    fn app(&self) -> &AppHandle;

    /// Keep a value for `state`. False: one of its type is there already.
    fn manage<T: Send + Sync + 'static>(&self, value: T) -> bool {
        let mut m = self.app().0.state.write().unwrap();
        if m.contains_key(&TypeId::of::<T>()) {
            return false;
        }
        m.insert(TypeId::of::<T>(), Box::leak(Box::new(value)));
        true
    }
    fn try_state<T: Send + Sync + 'static>(&self) -> Option<State<'_, T>> {
        let m = self.app().0.state.read().unwrap();
        m.get(&TypeId::of::<T>()).and_then(|v| (*v).downcast_ref::<T>()).map(State)
    }
    fn state<T: Send + Sync + 'static>(&self) -> State<'_, T> {
        self.try_state().unwrap_or_else(|| panic!("{} isn't managed", std::any::type_name::<T>()))
    }
    fn webview_windows(&self) -> HashMap<String, WebviewWindow> {
        HashMap::new()
    }
    fn path(&self) -> PathResolver {
        PathResolver
    }
}

impl Manager for AppHandle {
    fn app(&self) -> &AppHandle {
        self
    }
}

pub trait Emitter {
    fn emit<S: serde::Serialize + Clone>(&self, event: &str, payload: S) -> Result<()>;
}

impl Emitter for AppHandle {
    fn emit<S: serde::Serialize + Clone>(&self, event: &str, payload: S) -> Result<()> {
        let text = serde_json::to_string(&payload).map_err(|e| Error(e.to_string()))?;
        let to: Vec<Handler> = self.0.listeners.lock().unwrap().iter().filter(|(n, _)| n == event).map(|(_, h)| h.clone()).collect();
        for h in to {
            h(Event { payload: text.clone() });
        }
        Ok(())
    }
}

pub trait Listener {
    fn listen_any<F: Fn(Event) + Send + Sync + 'static>(&self, event: &str, handler: F);
}

impl Listener for AppHandle {
    fn listen_any<F: Fn(Event) + Send + Sync + 'static>(&self, event: &str, handler: F) {
        self.0.listeners.lock().unwrap().push((event.to_string(), Arc::new(handler)));
    }
}

pub mod async_runtime {
    use std::future::Future;
    use std::sync::OnceLock;
    pub use tokio::task::JoinHandle;

    fn runtime() -> &'static tokio::runtime::Runtime {
        static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
        RT.get_or_init(|| tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a tokio runtime"))
    }
    pub fn block_on<F: Future>(f: F) -> F::Output {
        runtime().block_on(f)
    }
    pub fn spawn<F>(f: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        runtime().spawn(f)
    }
    pub fn spawn_blocking<F, R>(f: F) -> JoinHandle<R>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        runtime().spawn_blocking(f)
    }
}
