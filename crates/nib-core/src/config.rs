//! Settings from `config.toml`. The core parses and rewrites the text; the
//! desktop crate finds, reads and writes the file.
//!
//! Every setting is optional. A broken file never stops the app: defaults are
//! used, the user is told once, and the file is left alone until a setting
//! changes. Unknown keys are kept when writing.

use toml::{Table, Value};

/// Text sizes: whole multiples of the font's 7 x 14 design grid.
pub const TEXT_SIZES: [u32; 4] = [1, 2, 3, 4];
/// Cell height at 1x, in logical pixels (Departure Mono's 14-pixel line).
pub const BASE_CELL_HEIGHT: u32 = 14;
pub const DEFAULT_TEXT_SIZE: usize = 1;
/// Narrowest text column `column_width` accepts.
pub const MIN_COLUMN_WIDTH: usize = 20;

/// Cell height in logical pixels for a text size index.
pub fn cell_height(index: usize) -> u32 {
    TEXT_SIZES[index] * BASE_CELL_HEIGHT
}

/// How a text size is written for people: `2x`.
pub fn size_label(index: usize) -> String {
    format!("{}x", TEXT_SIZES[index])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Index into [`TEXT_SIZES`].
    pub text_size: usize,
    /// Widest the text column may be, in characters; `None` uses the whole
    /// window (less the one-cell margins).
    pub column_width: Option<usize>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            text_size: DEFAULT_TEXT_SIZE,
            column_width: None,
        }
    }
}

/// The config file as read, so it can be rewritten keeping unknown keys.
#[derive(Debug, Clone, Default)]
pub struct ConfigFile {
    /// Parsed contents; `None` if there was no file or it could not be parsed.
    table: Option<Table>,
    /// The file exists but could not be parsed.
    broken: bool,
}

/// Read settings from the text of `config.toml` (`None` if there is no file).
/// Returns the settings, the file for later rewriting, and a one-line problem
/// to show the user, if any.
pub fn load(text: Option<&str>) -> (Settings, ConfigFile, Option<String>) {
    let mut settings = Settings::default();
    let Some(text) = text else {
        return (settings, ConfigFile::default(), None);
    };
    let table = match text.parse::<Table>() {
        Ok(t) => t,
        Err(_) => {
            let file = ConfigFile {
                table: None,
                broken: true,
            };
            let msg = "config.toml could not be read, so default settings are in use.";
            return (settings, file, Some(msg.into()));
        }
    };
    let mut problems = Vec::new();
    if let Some(v) = table.get("text_size") {
        match number(v) {
            Some(x) => {
                // Nearest size, rounding halves up (an old 1.5 becomes 2).
                let want = (x + 0.5)
                    .floor()
                    .clamp(1.0, *TEXT_SIZES.last().unwrap() as f64)
                    as u32;
                settings.text_size = TEXT_SIZES
                    .iter()
                    .position(|&s| s == want)
                    .unwrap_or(DEFAULT_TEXT_SIZE);
                if x != want as f64 {
                    problems.push("text_size should be 1, 2, 3 or 4");
                }
            }
            None => problems.push("text_size should be 1, 2, 3 or 4"),
        }
    }
    if let Some(v) = table.get("column_width") {
        match (v.as_str(), v.as_integer()) {
            (Some(s), _) if s.eq_ignore_ascii_case("full") => settings.column_width = None,
            (_, Some(n)) if n >= MIN_COLUMN_WIDTH as i64 => {
                settings.column_width = Some(n as usize)
            }
            _ => problems.push("column_width should be \"full\" or a number from 20 up"),
        }
    }
    let msg = (!problems.is_empty()).then(|| format!("config.toml: {}.", problems.join("; ")));
    let file = ConfigFile {
        table: Some(table),
        broken: false,
    };
    (settings, file, msg)
}

fn number(v: &Value) -> Option<f64> {
    v.as_float().or_else(|| v.as_integer().map(|i| i as f64))
}

impl ConfigFile {
    /// True if the file on disk could not be parsed. Before writing over it, the
    /// desktop crate keeps a copy.
    pub fn is_broken(&self) -> bool {
        self.broken
    }

    /// Store `settings` and return the new file text. Keys this version does not
    /// know about are kept. After this the file is no longer broken.
    pub fn write(&mut self, settings: &Settings) -> String {
        let table = self.table.get_or_insert_with(Table::new);
        let size = TEXT_SIZES[settings.text_size] as i64;
        table.insert("text_size".into(), Value::Integer(size));
        let width = match settings.column_width {
            Some(n) => Value::Integer(n as i64),
            None => Value::String("full".into()),
        };
        table.insert("column_width".into(), width);
        self.broken = false;
        toml::to_string(table).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_file_means_defaults() {
        let (s, f, msg) = load(None);
        assert_eq!(s, Settings::default());
        assert_eq!(s.column_width, None);
        assert!(!f.is_broken());
        assert_eq!(msg, None);
    }

    #[test]
    fn reads_text_size() {
        assert_eq!(load(Some("text_size = 3")).0.text_size, 2);
        assert_eq!(load(Some("text_size = 3.0")).0.text_size, 2);
        // Half sizes from an earlier version round up and are mentioned once.
        let (s, _, msg) = load(Some("text_size = 1.5"));
        assert_eq!(TEXT_SIZES[s.text_size], 2);
        assert!(msg.unwrap().contains("text_size"));
        assert_eq!(TEXT_SIZES[load(Some("text_size = 9")).0.text_size], 4);
        let (s, _, msg) = load(Some("text_size = \"big\""));
        assert_eq!(s.text_size, DEFAULT_TEXT_SIZE);
        assert!(msg.is_some());
    }

    #[test]
    fn reads_column_width() {
        assert_eq!(load(Some("column_width = 64")).0.column_width, Some(64));
        assert_eq!(load(Some("column_width = \"full\"")).0.column_width, None);
        let (s, _, msg) = load(Some("column_width = 3"));
        assert_eq!(s.column_width, None);
        assert!(msg.unwrap().contains("column_width"));
    }

    #[test]
    fn broken_file_uses_defaults_and_says_so() {
        let (s, f, msg) = load(Some("text_size = = 3\n[[["));
        assert_eq!(s, Settings::default());
        assert!(f.is_broken());
        assert!(msg.is_some());
    }

    #[test]
    fn writing_keeps_unknown_keys() {
        let (mut s, mut f, _) = load(Some(
            "future_thing = \"keep me\"\ntext_size = 1\ncolumn_width = 64\n\n[extra]\na = 1\n",
        ));
        s.text_size = 2;
        let out = f.write(&s);
        let back: Table = out.parse().unwrap();
        assert_eq!(back["future_thing"].as_str(), Some("keep me"));
        assert_eq!(back["text_size"].as_integer(), Some(3));
        assert_eq!(back["column_width"].as_integer(), Some(64));
        assert_eq!(back["extra"]["a"].as_integer(), Some(1));
        s.column_width = None;
        assert!(f.write(&s).contains("column_width = \"full\"\n"));
    }

    #[test]
    fn cell_heights() {
        let h: Vec<u32> = (0..TEXT_SIZES.len()).map(cell_height).collect();
        assert_eq!(h, vec![14, 28, 42, 56]);
        assert_eq!(size_label(1), "2x");
    }
}
