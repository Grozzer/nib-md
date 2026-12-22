//! Settings from `config.toml`. The core parses and rewrites the text; the
//! desktop crate finds, reads and writes the file.
//!
//! Every setting is optional. A broken file never stops the app: defaults are
//! used, the user is told once, and the file is left alone until a setting
//! changes. Unknown keys are kept when writing.

use toml::{Table, Value};

/// Text sizes as multiples of Departure Mono's 7 x 14 design grid.
pub const TEXT_SIZES: [f32; 6] = [1.0, 1.5, 2.0, 2.5, 3.0, 4.0];
/// Cell height at 1x, in logical pixels (Departure Mono's 14-pixel line).
pub const BASE_CELL_HEIGHT: f32 = 14.0;
pub const DEFAULT_TEXT_SIZE: usize = 1;
/// Narrowest text column `column_width` accepts.
pub const MIN_COLUMN_WIDTH: usize = 20;
pub const DEFAULT_AUTOSAVE_SECONDS: u64 = 30;
pub const MIN_AUTOSAVE_SECONDS: i64 = 5;
pub const MAX_AUTOSAVE_SECONDS: i64 = 3600;
/// Least window opacity `opacity` accepts, in percent.
pub const MIN_OPACITY: u8 = 50;

/// Cell height in logical pixels for a text size index.
pub fn cell_height(index: usize) -> u32 {
    (TEXT_SIZES[index] * BASE_CELL_HEIGHT).round() as u32
}

/// How a text size is written for people: `1.5x`, `2x`.
pub fn size_label(index: usize) -> String {
    format!("{}x", TEXT_SIZES[index])
}

/// The bundled fonts. The desktop crate holds the font files; the core only
/// keeps the choice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FontChoice {
    /// A pixel font: crisp at whole sizes, smoothed in between.
    #[default]
    DepartureMono,
    /// A smooth font for any size.
    JetBrainsMono,
}

/// How italic text is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ItalicStyle {
    /// Underlined (the pixel font has no italic of its own).
    #[default]
    Underline,
    /// Slanted: the font's real italic, or leaning pixels.
    Slant,
}

impl ItalicStyle {
    pub const ALL: [ItalicStyle; 2] = [ItalicStyle::Underline, ItalicStyle::Slant];

    /// As written in `config.toml`.
    pub fn key(self) -> &'static str {
        match self {
            ItalicStyle::Underline => "underline",
            ItalicStyle::Slant => "slant",
        }
    }

    /// As shown in Settings.
    pub fn label(self) -> &'static str {
        match self {
            ItalicStyle::Underline => "Underlined",
            ItalicStyle::Slant => "Slanted",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        let s = s.trim().to_lowercase();
        Self::ALL
            .into_iter()
            .find(|i| i.key() == s || i.label().to_lowercase() == s)
    }
}

/// The colour themes. The desktop crate holds the colours; the core only
/// keeps the choice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ThemeChoice {
    #[default]
    Sand,
    Paper,
    Moss,
    Night,
    /// Green on black, like an old CRT terminal.
    Phosphor,
    /// Phosphor with scanlines and a glow.
    Crt,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 6] = [
        ThemeChoice::Sand,
        ThemeChoice::Paper,
        ThemeChoice::Moss,
        ThemeChoice::Night,
        ThemeChoice::Phosphor,
        ThemeChoice::Crt,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ThemeChoice::Sand => "Sand",
            ThemeChoice::Paper => "Paper",
            ThemeChoice::Moss => "Moss",
            ThemeChoice::Night => "Night",
            ThemeChoice::Phosphor => "Phosphor",
            ThemeChoice::Crt => "CRT",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|t| t.name().eq_ignore_ascii_case(s.trim()))
    }

    /// The next theme, for Ctrl+L.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

impl FontChoice {
    pub const ALL: [FontChoice; 2] = [FontChoice::DepartureMono, FontChoice::JetBrainsMono];

    pub fn name(self) -> &'static str {
        match self {
            FontChoice::DepartureMono => "Departure Mono",
            FontChoice::JetBrainsMono => "JetBrains Mono",
        }
    }

    /// Match a name loosely: case, spaces, hyphens and underscores are ignored.
    pub fn from_name(s: &str) -> Option<Self> {
        let key = |s: &str| {
            s.chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
                .to_lowercase()
        };
        Self::ALL.into_iter().find(|f| key(f.name()) == key(s))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Index into [`TEXT_SIZES`].
    pub text_size: usize,
    /// Widest the text column may be, in characters; `None` uses the whole
    /// window (less the one-cell margins).
    pub column_width: Option<usize>,
    pub font: FontChoice,
    /// Save to the file after this long with unsaved changes.
    pub autosave_seconds: u64,
    /// Show the status bar when the app starts.
    pub status_bar: bool,
    pub theme: ThemeChoice,
    pub italic: ItalicStyle,
    /// The cursor blinks (it does not by default).
    pub cursor_blink: bool,
    /// Keep the cursor's line in the middle of the window.
    pub typewriter: bool,
    /// Window opacity in percent, [`MIN_OPACITY`] to 100.
    pub opacity: u8,
    /// Ctrl+N while writing opens the new file in a new tab.
    pub new_file_in_new_tab: bool,
    /// Keep the window above other windows.
    pub always_on_top: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            text_size: DEFAULT_TEXT_SIZE,
            column_width: None,
            font: FontChoice::default(),
            autosave_seconds: DEFAULT_AUTOSAVE_SECONDS,
            status_bar: false,
            theme: ThemeChoice::default(),
            italic: ItalicStyle::default(),
            cursor_blink: false,
            typewriter: false,
            opacity: 100,
            new_file_in_new_tab: true,
            always_on_top: false,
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
        const WANT: &str = "text_size should be 1, 1.5, 2, 2.5, 3 or 4";
        match number(v) {
            Some(x) => {
                let x = x as f32;
                let nearest = (0..TEXT_SIZES.len())
                    .min_by(|&a, &b| {
                        (TEXT_SIZES[a] - x)
                            .abs()
                            .total_cmp(&(TEXT_SIZES[b] - x).abs())
                    })
                    .unwrap_or(DEFAULT_TEXT_SIZE);
                if (TEXT_SIZES[nearest] - x).abs() > 0.01 {
                    problems.push(WANT.to_string());
                }
                settings.text_size = nearest;
            }
            None => problems.push(WANT.to_string()),
        }
    }
    if let Some(v) = table.get("column_width") {
        match (v.as_str(), v.as_integer()) {
            (Some(s), _) if s.eq_ignore_ascii_case("full") => settings.column_width = None,
            (_, Some(n)) if n >= MIN_COLUMN_WIDTH as i64 => {
                settings.column_width = Some(n as usize)
            }
            _ => problems.push("column_width should be \"full\" or a number from 20 up".into()),
        }
    }
    if let Some(v) = table.get("autosave_seconds") {
        match v.as_integer() {
            Some(n) if (MIN_AUTOSAVE_SECONDS..=MAX_AUTOSAVE_SECONDS).contains(&n) => {
                settings.autosave_seconds = n as u64
            }
            _ => problems.push(format!(
                "autosave_seconds should be a whole number from {MIN_AUTOSAVE_SECONDS} to {MAX_AUTOSAVE_SECONDS}"
            )),
        }
    }
    if let Some(v) = table.get("italic") {
        match v.as_str().and_then(ItalicStyle::from_key) {
            Some(i) => settings.italic = i,
            None => problems.push("italic should be \"underline\" or \"slant\"".into()),
        }
    }
    if let Some(v) = table.get("theme") {
        match v.as_str().and_then(ThemeChoice::from_name) {
            Some(t) => settings.theme = t,
            None => problems.push(
                "theme should be \"Sand\", \"Paper\", \"Moss\", \"Night\", \"Phosphor\" or \"CRT\""
                    .into(),
            ),
        }
    }
    if let Some(v) = table.get("opacity") {
        match v.as_integer() {
            Some(n) if (MIN_OPACITY as i64..=100).contains(&n) => settings.opacity = n as u8,
            _ => problems.push(format!(
                "opacity should be a whole number from {MIN_OPACITY} to 100"
            )),
        }
    }
    for (key, slot) in [
        ("cursor_blink", &mut settings.cursor_blink),
        ("typewriter", &mut settings.typewriter),
        ("new_file_in_new_tab", &mut settings.new_file_in_new_tab),
        ("always_on_top", &mut settings.always_on_top),
    ] {
        if let Some(v) = table.get(key) {
            match v.as_bool() {
                Some(b) => *slot = b,
                None => problems.push(format!("{key} should be true or false")),
            }
        }
    }
    if let Some(v) = table.get("status_bar") {
        match v.as_bool() {
            Some(b) => settings.status_bar = b,
            None => problems.push("status_bar should be true or false".into()),
        }
    }
    if let Some(v) = table.get("font") {
        match v.as_str().and_then(FontChoice::from_name) {
            Some(f) => settings.font = f,
            None => {
                let names: Vec<String> = FontChoice::ALL
                    .iter()
                    .map(|f| format!("\"{}\"", f.name()))
                    .collect();
                problems.push(format!("font should be {}", names.join(" or ")));
            }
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
        let size = TEXT_SIZES[settings.text_size] as f64;
        let size = if size.fract() == 0.0 {
            Value::Integer(size as i64)
        } else {
            Value::Float(size)
        };
        table.insert("text_size".into(), size);
        let width = match settings.column_width {
            Some(n) => Value::Integer(n as i64),
            None => Value::String("full".into()),
        };
        table.insert("column_width".into(), width);
        table.insert("font".into(), Value::String(settings.font.name().into()));
        table.insert(
            "autosave_seconds".into(),
            Value::Integer(settings.autosave_seconds as i64),
        );
        table.insert("status_bar".into(), Value::Boolean(settings.status_bar));
        table.insert("theme".into(), Value::String(settings.theme.name().into()));
        table.insert("italic".into(), Value::String(settings.italic.key().into()));
        table.insert("cursor_blink".into(), Value::Boolean(settings.cursor_blink));
        table.insert("typewriter".into(), Value::Boolean(settings.typewriter));
        table.insert("opacity".into(), Value::Integer(settings.opacity as i64));
        table.insert(
            "new_file_in_new_tab".into(),
            Value::Boolean(settings.new_file_in_new_tab),
        );
        table.insert(
            "always_on_top".into(),
            Value::Boolean(settings.always_on_top),
        );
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
        assert_eq!(TEXT_SIZES[s.text_size], 1.5);
        assert_eq!(s.column_width, None);
        assert_eq!(s.font, FontChoice::DepartureMono);
        assert!(!f.is_broken());
        assert_eq!(msg, None);
    }

    #[test]
    fn reads_text_size() {
        assert_eq!(TEXT_SIZES[load(Some("text_size = 3")).0.text_size], 3.0);
        assert_eq!(TEXT_SIZES[load(Some("text_size = 1.5")).0.text_size], 1.5);
        let (s, _, msg) = load(Some("text_size = 1.8"));
        assert_eq!(TEXT_SIZES[s.text_size], 2.0);
        assert!(msg.unwrap().contains("text_size"));
        assert_eq!(TEXT_SIZES[load(Some("text_size = 9")).0.text_size], 4.0);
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
    fn reads_font_loosely() {
        for name in ["JetBrains Mono", "jetbrains-mono", "JETBRAINSMONO"] {
            let toml = format!("font = \"{name}\"");
            assert_eq!(load(Some(&toml)).0.font, FontChoice::JetBrainsMono);
        }
        let (s, _, msg) = load(Some("font = \"Comic Sans\""));
        assert_eq!(s.font, FontChoice::DepartureMono);
        assert!(msg.unwrap().contains("\"JetBrains Mono\""));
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
        s.text_size = 3;
        let out = f.write(&s);
        let back: Table = out.parse().unwrap();
        assert_eq!(back["future_thing"].as_str(), Some("keep me"));
        assert_eq!(back["text_size"].as_float(), Some(2.5));
        assert_eq!(back["column_width"].as_integer(), Some(64));
        assert_eq!(back["font"].as_str(), Some("Departure Mono"));
        assert_eq!(back["extra"]["a"].as_integer(), Some(1));
        s.text_size = 2;
        s.column_width = None;
        let out = f.write(&s);
        assert!(out.contains("text_size = 2\n"));
        assert!(out.contains("column_width = \"full\"\n"));
    }

    #[test]
    fn reads_always_on_top() {
        assert!(load(Some("always_on_top = true")).0.always_on_top);
        assert!(!load(None).0.always_on_top);
    }

    #[test]
    fn reads_opacity_and_crt() {
        assert_eq!(load(Some("opacity = 85")).0.opacity, 85);
        let (s, _, msg) = load(Some("opacity = 10"));
        assert_eq!(s.opacity, 100);
        assert!(msg.unwrap().contains("opacity"));
        assert_eq!(load(Some("theme = \"crt\"")).0.theme, ThemeChoice::Crt);
    }

    #[test]
    fn cell_heights() {
        let h: Vec<u32> = (0..TEXT_SIZES.len()).map(cell_height).collect();
        assert_eq!(h, vec![14, 21, 28, 35, 42, 56]);
        assert_eq!(size_label(1), "1.5x");
        assert_eq!(size_label(2), "2x");
    }
}
