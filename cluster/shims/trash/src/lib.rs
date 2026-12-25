use std::path::Path;

/// Deletes for good: the definition lives in the cluster, not in this file.
pub fn delete(p: impl AsRef<Path>) -> std::io::Result<()> {
    let p = p.as_ref();
    if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }
}
