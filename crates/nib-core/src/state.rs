//! Things Nib remembers between runs, kept apart from settings in
//! `state.toml` in local app data: the library, recent folders, the last file
//! and where the cursor was in each file. A missing or broken file just means
//! starting fresh.

use std::path::{Path, PathBuf};

use toml::{Table, Value};

/// Recent folders opened with "Open another folder...".
pub const MAX_RECENT: usize = 10;
/// Files whose cursor position is remembered.
const MAX_CURSORS: usize = 200;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    /// The folder whose subfolders are projects.
    pub library: Option<PathBuf>,
    /// Most recent first.
    pub recent: Vec<PathBuf>,
    pub last_file: Option<PathBuf>,
    /// Cursor char index per file, most recent first.
    pub cursors: Vec<(PathBuf, usize)>,
}

impl State {
    pub fn parse(text: &str) -> State {
        let Ok(t) = text.parse::<Table>() else {
            return State::default();
        };
        let path = |v: &Value| v.as_str().map(PathBuf::from);
        let mut s = State {
            library: t.get("library").and_then(path),
            last_file: t.get("last_file").and_then(path),
            ..State::default()
        };
        if let Some(Value::Array(a)) = t.get("recent") {
            s.recent = a.iter().filter_map(path).take(MAX_RECENT).collect();
        }
        if let Some(Value::Array(a)) = t.get("cursor") {
            for entry in a {
                if let (Some(p), Some(pos)) = (
                    entry.get("path").and_then(path),
                    entry.get("pos").and_then(Value::as_integer),
                ) {
                    s.cursors.push((p, pos.max(0) as usize));
                }
            }
        }
        s
    }

    pub fn to_text(&self) -> String {
        let mut t = Table::new();
        let s = |p: &Path| Value::String(p.to_string_lossy().into_owned());
        if let Some(l) = &self.library {
            t.insert("library".into(), s(l));
        }
        if let Some(f) = &self.last_file {
            t.insert("last_file".into(), s(f));
        }
        t.insert(
            "recent".into(),
            Value::Array(self.recent.iter().map(|p| s(p)).collect()),
        );
        let cursors = self
            .cursors
            .iter()
            .map(|(p, pos)| {
                let mut e = Table::new();
                e.insert("path".into(), s(p));
                e.insert("pos".into(), Value::Integer(*pos as i64));
                Value::Table(e)
            })
            .collect();
        t.insert("cursor".into(), Value::Array(cursors));
        toml::to_string(&t).unwrap_or_default()
    }

    /// Put a folder at the front of the recent list.
    pub fn add_recent(&mut self, dir: &Path) {
        self.recent.retain(|p| p != dir);
        self.recent.insert(0, dir.to_path_buf());
        self.recent.truncate(MAX_RECENT);
    }

    pub fn remember_cursor(&mut self, file: &Path, pos: usize) {
        self.cursors.retain(|(p, _)| p != file);
        self.cursors.insert(0, (file.to_path_buf(), pos));
        self.cursors.truncate(MAX_CURSORS);
    }

    pub fn cursor_for(&self, file: &Path) -> Option<usize> {
        self.cursors
            .iter()
            .find(|(p, _)| p == file)
            .map(|(_, c)| *c)
    }

    /// A file or folder was renamed: update every path inside it.
    pub fn renamed(&mut self, from: &Path, to: &Path) {
        let fix = |p: &mut PathBuf| {
            if let Some(new) = crate::names::rebase(p, from, to) {
                *p = new;
            }
        };
        if let Some(l) = &mut self.library {
            fix(l);
        }
        if let Some(f) = &mut self.last_file {
            fix(f);
        }
        self.recent.iter_mut().for_each(fix);
        self.cursors.iter_mut().for_each(|(p, _)| fix(p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut s = State {
            library: Some(PathBuf::from("C:/Users/me/OneDrive/Writing")),
            last_file: Some(PathBuf::from("C:/Users/me/OneDrive/Writing/Novel/ch1.md")),
            ..State::default()
        };
        s.add_recent(Path::new("D:/other"));
        s.remember_cursor(Path::new("a.md"), 42);
        assert_eq!(State::parse(&s.to_text()), s);
    }

    #[test]
    fn broken_or_missing_state_starts_fresh() {
        assert_eq!(State::parse("not [ toml"), State::default());
        assert_eq!(State::parse(""), State::default());
    }

    #[test]
    fn recent_folders_are_limited_and_unique() {
        let mut s = State::default();
        for i in 0..15 {
            s.add_recent(Path::new(&format!("f{i}")));
        }
        s.add_recent(Path::new("f10"));
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(s.recent[0], PathBuf::from("f10"));
        assert_eq!(
            s.recent.iter().filter(|p| **p == Path::new("f10")).count(),
            1
        );
    }

    #[test]
    fn renames_follow_into_folders() {
        let mut s = State::default();
        s.remember_cursor(Path::new("lib/Novel/ch1.md"), 7);
        s.last_file = Some(PathBuf::from("lib/Novel/ch1.md"));
        s.renamed(Path::new("lib/Novel"), Path::new("lib/Book"));
        assert_eq!(s.cursor_for(Path::new("lib/Book/ch1.md")), Some(7));
        assert_eq!(s.last_file, Some(PathBuf::from("lib/Book/ch1.md")));
    }
}
