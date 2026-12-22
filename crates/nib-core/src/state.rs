//! Things Nib remembers between runs, kept apart from settings in
//! `state.toml` in local app data: the writing folder, the last file and where
//! the cursor was in each file, and the open tabs. A missing or broken file just means starting
//! fresh.

use std::path::{Path, PathBuf};

use toml::{Table, Value};

/// Files whose cursor position is remembered.
const MAX_CURSORS: usize = 200;

/// The window's place: position in physical pixels, size in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowPlace {
    pub x: i32,
    pub y: i32,
    pub width: f64,
    pub height: f64,
    pub maximized: bool,
}

impl Eq for WindowPlace {}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    /// The writing folder.
    pub library: Option<PathBuf>,
    pub last_file: Option<PathBuf>,
    /// Where the window was, to reopen it there.
    pub window: Option<WindowPlace>,
    /// Cursor char index per file, most recent first.
    pub cursors: Vec<(PathBuf, usize)>,
    /// The open tabs, in order, and which one was in front.
    pub tabs: Vec<PathBuf>,
    pub current_tab: usize,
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
        if let Some(Value::Table(w)) = t.get("window") {
            let int = |k: &str| w.get(k).and_then(Value::as_integer);
            let num = |k: &str| {
                w.get(k)
                    .and_then(|v| v.as_float().or(v.as_integer().map(|i| i as f64)))
            };
            if let (Some(x), Some(y), Some(width), Some(height)) =
                (int("x"), int("y"), num("width"), num("height"))
            {
                s.window = Some(WindowPlace {
                    x: x as i32,
                    y: y as i32,
                    width,
                    height,
                    maximized: w.get("maximized").and_then(Value::as_bool).unwrap_or(false),
                });
            }
        }
        if let Some(Value::Array(a)) = t.get("tabs") {
            s.tabs = a.iter().filter_map(path).collect();
        }
        s.current_tab = t
            .get("current_tab")
            .and_then(Value::as_integer)
            .map_or(0, |n| n.max(0) as usize);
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
        if !self.tabs.is_empty() {
            t.insert(
                "tabs".into(),
                Value::Array(self.tabs.iter().map(|p| s(p)).collect()),
            );
            t.insert(
                "current_tab".into(),
                Value::Integer(self.current_tab as i64),
            );
        }
        if let Some(w) = &self.window {
            let mut wt = Table::new();
            wt.insert("x".into(), Value::Integer(w.x as i64));
            wt.insert("y".into(), Value::Integer(w.y as i64));
            wt.insert("width".into(), Value::Float(w.width));
            wt.insert("height".into(), Value::Float(w.height));
            wt.insert("maximized".into(), Value::Boolean(w.maximized));
            t.insert("window".into(), Value::Table(wt));
        }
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
        self.cursors.iter_mut().for_each(|(p, _)| fix(p));
        self.tabs.iter_mut().for_each(fix);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut s = State {
            library: Some(PathBuf::from("C:/Users/me/OneDrive/Writing")),
            last_file: Some(PathBuf::from(
                "C:/Users/me/OneDrive/Writing/Stories/harbour.md",
            )),
            ..State::default()
        };
        s.remember_cursor(Path::new("a.md"), 42);
        s.tabs = vec![PathBuf::from("a.md"), PathBuf::from("b.md")];
        s.current_tab = 1;
        s.window = Some(WindowPlace {
            x: -1200,
            y: 40,
            width: 800.0,
            height: 480.0,
            maximized: false,
        });
        assert_eq!(State::parse(&s.to_text()), s);
    }

    #[test]
    fn broken_or_missing_state_starts_fresh() {
        assert_eq!(State::parse("not [ toml"), State::default());
        assert_eq!(State::parse(""), State::default());
    }

    #[test]
    fn older_state_with_recent_folders_still_reads() {
        let s = State::parse("library = \"W\"\nrecent = [\"x\", \"y\"]\n");
        assert_eq!(s.library, Some(PathBuf::from("W")));
    }

    #[test]
    fn renames_follow_into_folders() {
        let mut s = State::default();
        s.remember_cursor(Path::new("lib/Stories/harbour.md"), 7);
        s.last_file = Some(PathBuf::from("lib/Stories/harbour.md"));
        s.tabs = vec![PathBuf::from("lib/Stories/harbour.md")];
        s.renamed(Path::new("lib/Stories"), Path::new("lib/Tales"));
        assert_eq!(s.cursor_for(Path::new("lib/Tales/harbour.md")), Some(7));
        assert_eq!(s.last_file, Some(PathBuf::from("lib/Tales/harbour.md")));
        assert_eq!(s.tabs, vec![PathBuf::from("lib/Tales/harbour.md")]);
    }
}
