//! Watching the open file for changes made by other programs.

use std::path::Path;

use nib_core::APP_NAME;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};

/// Watch the folder holding `path` (not following links) and call `changed`
/// when that one file changes. Keep the watcher: dropping it stops watching.
pub fn watch_file(path: &Path, changed: impl Fn() + Send + 'static) -> Option<RecommendedWatcher> {
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty())?;
    let name = path.file_name().map(|n| n.to_os_string());
    let handler = move |res: notify::Result<notify::Event>| {
        if let Ok(ev) = res
            && ev.paths.iter().any(|p| p.file_name() == name.as_deref())
        {
            changed();
        }
    };
    match notify::recommended_watcher(handler) {
        Ok(mut w) => w
            .watch(dir, RecursiveMode::NonRecursive)
            .is_ok()
            .then_some(w),
        Err(e) => {
            eprintln!("{APP_NAME}: not watching for changes: {e}");
            None
        }
    }
}

/// A file watcher; watching stops when it is dropped.
pub type FileWatcher = RecommendedWatcher;
