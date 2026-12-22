//! What the desktop and terminal front ends share: reading the clock,
//! finding and writing `config.toml`, the data folder, watching the open
//! file, and the theme colours. No editing or file rules: those are in
//! `nib-core`.

pub mod clock;
pub mod config;
pub mod theme;
pub mod watch;

use std::path::PathBuf;

use nib_core::APP_NAME;

/// The app's local (not roaming) data folder: recovery copies and
/// `state.toml`. Never inside the user's folders.
pub fn data_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", APP_NAME).map(|d| d.data_local_dir().to_path_buf())
}

/// The user's home folder.
pub fn home_dir() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf())
}
