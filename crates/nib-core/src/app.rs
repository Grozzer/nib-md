//! All app state, and the single entry point for input and drawing.

use std::path::{Path, PathBuf};

use crate::APP_NAME;
use crate::config::{self, ConfigFile, Settings};
use crate::editor::{Editor, Motion};
use crate::grid::{Grid, Style};
use crate::input::{Effect, Input, Key, KeyPress};

/// Files larger than this open with a warning.
pub const LARGE_FILE_BYTES: usize = 5 * 1024 * 1024;

/// Placement of the text area inside the grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextArea {
    pub left: usize,
    pub top: usize,
    pub width: usize,
    pub height: usize,
}

/// Where the text goes in a window of `cols` x `rows` cells: a centred column
/// no wider than `limit`, with at least one cell of margin, and the last row
/// kept for the status line.
pub fn text_area(cols: usize, rows: usize, limit: usize) -> TextArea {
    let width = limit.min(cols.saturating_sub(2)).max(1);
    let left = cols.saturating_sub(width) / 2;
    let (top, height) = if rows >= 3 { (1, rows - 2) } else { (0, rows) };
    TextArea {
        left,
        top,
        width,
        height,
    }
}

#[derive(Debug, Clone, Default)]
struct DocInfo {
    path: Option<PathBuf>,
    /// The file started with a UTF-8 byte order mark (kept out of the buffer).
    bom: bool,
    read_only: bool,
}

pub struct App {
    editor: Editor,
    doc: DocInfo,
    cols: usize,
    rows: usize,
    settings: Settings,
    config: ConfigFile,
    /// One-line message shown at the bottom until the next key.
    notice: Option<String>,
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    pub fn new() -> Self {
        App {
            editor: Editor::new(""),
            doc: DocInfo::default(),
            cols: 80,
            rows: 24,
            settings: Settings::default(),
            config: ConfigFile::default(),
            notice: None,
        }
    }

    /// Open file contents. Text that is not valid UTF-8 opens read-only.
    pub fn open_bytes(&mut self, path: Option<PathBuf>, bytes: &[u8]) {
        let (bom, body) = match bytes.strip_prefix(b"\xEF\xBB\xBF") {
            Some(rest) => (true, rest),
            None => (false, bytes),
        };
        let (text, read_only) = match std::str::from_utf8(body) {
            Ok(t) => (t.to_string(), false),
            Err(_) => (String::from_utf8_lossy(body).into_owned(), true),
        };
        let notice = if read_only {
            Some("This file is not UTF-8 text, so it is open read-only.".into())
        } else if bytes.len() > LARGE_FILE_BYTES {
            Some("This file is over 5 MB and may be slow to edit.".into())
        } else {
            None
        };
        if notice.is_some() {
            self.notice = notice;
        }
        self.editor = Editor::new(&text);
        self.doc = DocInfo {
            path,
            bom,
            read_only,
        };
        self.layout();
    }

    /// The whole text, as it would be written (with the BOM if it had one).
    pub fn text(&self) -> String {
        let mut s = String::new();
        if self.doc.bom {
            s.push('\u{FEFF}');
        }
        s.push_str(&self.editor.text());
        s
    }

    pub fn editor(&self) -> &Editor {
        &self.editor
    }

    pub fn path(&self) -> Option<&Path> {
        self.doc.path.as_deref()
    }

    pub fn font(&self) -> config::FontChoice {
        self.settings.font
    }

    /// Cell height in logical pixels.
    pub fn text_size(&self) -> u32 {
        config::cell_height(self.settings.text_size)
    }

    pub fn title(&self) -> String {
        match self.doc.path.as_deref().and_then(Path::file_stem) {
            Some(name) => format!("{} - {APP_NAME}", name.to_string_lossy()),
            None => APP_NAME.to_string(),
        }
    }

    fn layout(&mut self) {
        let area = text_area(self.cols, self.rows, self.column_limit());
        self.editor.set_size(area.width, area.height);
    }

    pub fn handle(&mut self, input: Input) -> Vec<Effect> {
        match input {
            Input::Resize { cols, rows } => {
                if (cols, rows) != (self.cols, self.rows) {
                    self.cols = cols;
                    self.rows = rows;
                    self.layout();
                }
                vec![Effect::Redraw]
            }
            Input::Text(s) => {
                self.notice = None;
                if self.doc.read_only {
                    self.notice = Some("Read-only: this file is not UTF-8 text.".into());
                } else {
                    self.editor.insert(&s);
                }
                vec![Effect::Redraw]
            }
            Input::Key(k) => {
                self.notice = None;
                let mut effects = self.key(k);
                effects.push(Effect::Redraw);
                effects
            }
        }
    }

    fn key(&mut self, k: KeyPress) -> Vec<Effect> {
        use Key::*;
        let ed = &mut self.editor;
        let writable = !self.doc.read_only;
        match (k.key, k.ctrl) {
            (Left, false) => ed.move_cursor(Motion::Left),
            (Right, false) => ed.move_cursor(Motion::Right),
            (Left, true) => ed.move_cursor(Motion::WordLeft),
            (Right, true) => ed.move_cursor(Motion::WordRight),
            (Up, _) => ed.move_cursor(Motion::Up),
            (Down, _) => ed.move_cursor(Motion::Down),
            (Home, false) => ed.move_cursor(Motion::RowStart),
            (End, false) => ed.move_cursor(Motion::RowEnd),
            (Home, true) => ed.move_cursor(Motion::DocStart),
            (End, true) => ed.move_cursor(Motion::DocEnd),
            (PageUp, _) => ed.move_cursor(Motion::PageUp),
            (PageDown, _) => ed.move_cursor(Motion::PageDown),
            (Enter, false) if writable => ed.insert_newline(),
            (Backspace, false) if writable => ed.backspace(),
            (Delete, false) if writable => ed.delete(),
            (Tab, false) if writable => ed.insert("    "),
            (F(11), _) => return vec![Effect::ToggleFullscreen],
            (Char('q'), true) => return vec![Effect::Quit],
            (Char('=') | Char('+'), true) => return self.change_text_size(1),
            (Char('-'), true) => return self.change_text_size(-1),
            _ => {}
        }
        Vec::new()
    }

    fn change_text_size(&mut self, delta: isize) -> Vec<Effect> {
        let last = config::TEXT_SIZES.len() as isize - 1;
        let i = (self.settings.text_size as isize + delta).clamp(0, last) as usize;
        if i == self.settings.text_size {
            let end = if delta > 0 { "largest" } else { "smallest" };
            self.notice = Some(format!("Text size {} is the {end}.", config::size_label(i)));
            return Vec::new();
        }
        self.settings.text_size = i;
        self.notice = Some(format!("Text size {}", config::size_label(i)));
        vec![
            Effect::SetTextSize(config::cell_height(i)),
            self.config_write(),
        ]
    }

    /// An effect that saves the current settings to `config.toml`.
    fn config_write(&mut self) -> Effect {
        let keep_broken_copy = self.config.is_broken();
        Effect::WriteConfig {
            text: self.config.write(&self.settings),
            keep_broken_copy,
        }
    }

    /// Apply settings from the text of `config.toml` (`None` if there is none).
    pub fn load_config(&mut self, text: Option<&str>) {
        let (settings, file, problem) = config::load(text);
        self.settings = settings;
        self.config = file;
        if problem.is_some() {
            self.notice = problem;
        }
        self.layout();
    }

    /// Widest the text column may be: the setting, or the whole window.
    fn column_limit(&self) -> usize {
        self.settings.column_width.unwrap_or(usize::MAX)
    }

    /// Draw the current screen into a grid of `cols` x `rows` cells. Call after
    /// sending [`Input::Resize`] with the same size.
    pub fn view(&self, cols: usize, rows: usize) -> Grid {
        let mut grid = Grid::new(cols, rows);
        if cols == 0 || rows == 0 {
            return grid;
        }
        let area = text_area(cols, rows, self.column_limit());
        self.editor.draw(&mut grid, area.left, area.top);
        let bottom = rows - 1;
        if rows >= 3 {
            let msg = match (&self.notice, self.doc.read_only) {
                (Some(n), _) => n.as_str(),
                (None, true) => "Read-only: this file is not UTF-8 text.",
                (None, false) => "Saving is not built yet: changes are not kept.",
            };
            grid.put_str(area.left, bottom, msg, area.left + area.width, Style::DIM);
        }
        grid
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::parse_keys;

    fn app_with(text: &str, cols: usize, rows: usize) -> App {
        let mut app = App::new();
        app.open_bytes(None, text.as_bytes());
        app.handle(Input::Resize { cols, rows });
        app
    }

    fn send(app: &mut App, keys: &str) {
        for i in parse_keys(keys).unwrap() {
            app.handle(i);
        }
    }

    #[test]
    fn text_area_is_centred_with_margins() {
        assert_eq!(
            text_area(100, 20, 64),
            TextArea {
                left: 18,
                top: 1,
                width: 64,
                height: 18
            }
        );
        let narrow = text_area(30, 10, 64);
        assert_eq!((narrow.left, narrow.width), (1, 28));
    }

    #[test]
    fn typing_shows_in_the_grid() {
        let mut app = app_with("", 24, 6);
        send(&mut app, "The harbour was quiet when she came down");
        let grid = app.view(24, 6);
        let text = grid.to_text();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "");
        assert_eq!(lines[1], " The harbour was quiet");
        assert_eq!(lines[2], " when she came down");
        assert_eq!(grid.cursor, Some((19, 2)));
    }

    #[test]
    fn bom_is_kept_out_of_the_text_and_restored() {
        let mut app = app_with("\u{FEFF}hello", 20, 5);
        assert_eq!(app.editor().text(), "hello");
        send(&mut app, "<C-End>!");
        assert_eq!(app.text(), "\u{FEFF}hello!");
    }

    #[test]
    fn invalid_utf8_is_read_only() {
        let mut app = App::new();
        app.open_bytes(None, b"ab\xFFcd");
        app.handle(Input::Resize { cols: 40, rows: 5 });
        send(&mut app, "x<BS>");
        assert_eq!(app.editor().text(), "ab\u{FFFD}cd");
        assert!(app.view(40, 5).to_text().contains("Read-only"));
    }

    #[test]
    fn text_size_steps_stops_and_is_remembered() {
        let mut app = app_with("", 40, 5);
        assert_eq!(app.text_size(), 21);
        assert_eq!(
            app.handle(Input::Key(KeyPress::ctrl(Key::Char('=')))),
            vec![
                Effect::SetTextSize(28),
                Effect::WriteConfig {
                    text: "text_size = 2\ncolumn_width = \"full\"\nfont = \"Departure Mono\"\n"
                        .into(),
                    keep_broken_copy: false
                },
                Effect::Redraw
            ]
        );
        assert!(app.view(40, 5).to_text().contains("Text size 2x"));
        send(&mut app, "<C-=><C-=><C-=>");
        assert_eq!(app.text_size(), 56);
        let effects = app.handle(Input::Key(KeyPress::ctrl(Key::Char('='))));
        assert_eq!(effects, vec![Effect::Redraw]);
        assert!(app.view(40, 5).to_text().contains("largest"));
        send(&mut app, "<C--><C--><C--><C--><C-->");
        assert_eq!(app.text_size(), 14);
    }

    #[test]
    fn config_sets_the_starting_size_and_problems_are_shown_once() {
        let mut app = App::new();
        app.load_config(Some(
            "text_size = 1\nfont = \"JetBrains Mono\"\nother = true\n",
        ));
        assert_eq!(app.text_size(), 14);
        assert_eq!(app.font(), config::FontChoice::JetBrainsMono);
        app.load_config(Some("[[[ not toml"));
        app.handle(Input::Resize { cols: 80, rows: 5 });
        assert_eq!(app.text_size(), 21);
        assert!(
            app.view(80, 5)
                .to_text()
                .contains("config.toml could not be read")
        );
        send(&mut app, "<Right>");
        assert!(!app.view(80, 5).to_text().contains("config.toml"));
        // Changing a setting replaces the broken file, keeping a copy first.
        let effects = app.handle(Input::Key(KeyPress::ctrl(Key::Char('-'))));
        assert!(effects.contains(&Effect::WriteConfig {
            text: "text_size = 1\ncolumn_width = \"full\"\nfont = \"Departure Mono\"\n".into(),
            keep_broken_copy: true
        }));
    }

    #[test]
    fn text_uses_the_full_width_unless_a_column_width_is_set() {
        let line = "word ".repeat(30);
        let mut app = app_with(&line, 100, 6);
        let text = app.view(100, 6).to_text();
        // One cell of margin each side: rows hold up to 98 characters.
        assert!(text.lines().nth(1).unwrap().starts_with(" word"));
        // 19 words ("word " x 19, less the trailing space) plus the margin.
        assert_eq!(text.lines().nth(1).unwrap().trim_end().len(), 1 + 94);
        app.load_config(Some("column_width = 40"));
        let text = app.view(100, 6).to_text();
        let row = text.lines().nth(1).unwrap();
        assert_eq!(row.len() - row.trim_start().len(), 30);
        assert!(row.trim().len() <= 40);
    }

    #[test]
    fn wide_graphemes_fill_two_cells() {
        let mut app = app_with("a👩\u{200d}🚀b", 20, 5);
        send(&mut app, "<End>");
        let grid = app.view(20, 5);
        assert_eq!(grid.cell(2, 1).width, 2);
        assert_eq!(grid.cell(3, 1).width, 0);
        assert_eq!(grid.cell(4, 1).text, "b");
        assert_eq!(grid.cursor, Some((5, 1)));
    }
}
