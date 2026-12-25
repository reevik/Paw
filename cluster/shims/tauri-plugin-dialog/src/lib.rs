use std::path::PathBuf;

pub struct FilePath(PathBuf);
impl FilePath {
    pub fn into_path(self) -> Result<PathBuf, String> {
        Ok(self.0)
    }
}

pub struct Dialog;
impl Dialog {
    pub fn file(&self) -> Dialog {
        Dialog
    }
    pub fn set_title(self, _title: impl Into<String>) -> Dialog {
        self
    }
    pub fn blocking_pick_folder(self) -> Option<FilePath> {
        None
    }
}

pub trait DialogExt {
    fn dialog(&self) -> Dialog;
}
impl DialogExt for tauri::AppHandle {
    fn dialog(&self) -> Dialog {
        Dialog
    }
}
