//! Finds, reads and writes `config.toml` in the per-user config folder. What
//! the file means is decided in `nib_core::config`.

use std::io;
use std::path::PathBuf;

use directories::ProjectDirs;
use nib_core::APP_NAME;

fn config_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", APP_NAME).map(|d| d.config_dir().join("config.toml"))
}

/// The text of `config.toml`, or `None` if there is none. A file that exists
/// but is not UTF-8 is returned as text that cannot parse, so it counts as
/// broken.
pub fn read() -> Option<String> {
    let path = config_path()?;
    match std::fs::read(&path) {
        Ok(bytes) => Some(String::from_utf8(bytes).unwrap_or_else(|_| "\u{0}".into())),
        Err(_) => None,
    }
}

/// Write `config.toml`. With `keep_broken_copy`, the unreadable file already
/// there is first copied to `config.broken.toml`; if that fails, nothing is
/// written. The new text goes to a temporary file that then replaces the old
/// one, so a crash never leaves half a config.
pub fn write(text: &str, keep_broken_copy: bool) -> io::Result<()> {
    let path = config_path().ok_or_else(|| io::Error::other("no config folder"))?;
    let dir = path.parent().expect("config path has a folder");
    std::fs::create_dir_all(dir)?;
    if keep_broken_copy && path.exists() {
        std::fs::copy(&path, dir.join("config.broken.toml"))?;
    }
    let tmp = dir.join("config.toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)
}
