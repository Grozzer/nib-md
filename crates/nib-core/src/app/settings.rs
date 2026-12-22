//! The Settings screen (SPEC.md section 4): Up and Down choose a setting,
//! Left and Right change it, and every change applies and is saved at once.

use super::{App, BottomLine, text_area};
use crate::config::{self, FontChoice, ItalicStyle, ThemeChoice};
use crate::grid::{Grid, Style};
use crate::input::{Effect, Key, KeyPress};

/// The settings, in the order shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Font,
    TextSize,
    Theme,
    Opacity,
    OnTop,
    Italic,
    ColumnWidth,
    CursorBlink,
    StatusBar,
    Typewriter,
    Autosave,
    NewFileTab,
    WritingFolder,
}

pub const ROWS: [Row; 13] = [
    Row::Font,
    Row::TextSize,
    Row::Theme,
    Row::Opacity,
    Row::OnTop,
    Row::Italic,
    Row::ColumnWidth,
    Row::CursorBlink,
    Row::StatusBar,
    Row::Typewriter,
    Row::Autosave,
    Row::NewFileTab,
    Row::WritingFolder,
];

/// The settings that mean something in a terminal, which has its own font,
/// text size and window.
const TERMINAL_ROWS: [Row; 9] = [
    Row::Theme,
    Row::Italic,
    Row::ColumnWidth,
    Row::CursorBlink,
    Row::StatusBar,
    Row::Typewriter,
    Row::Autosave,
    Row::NewFileTab,
    Row::WritingFolder,
];

/// Column widths offered (`None` is the full window).
const COLUMN_WIDTHS: [Option<usize>; 7] = [
    None,
    Some(50),
    Some(60),
    Some(64),
    Some(72),
    Some(80),
    Some(100),
];
/// Window opacities offered, in percent.
const OPACITY: [u64; 7] = [100, 95, 90, 85, 80, 75, 70];
/// Autosave intervals offered, in seconds.
const AUTOSAVE: [u64; 5] = [10, 30, 60, 120, 300];

impl Row {
    fn label(self) -> &'static str {
        match self {
            Row::Font => "Font",
            Row::TextSize => "Text size",
            Row::Theme => "Theme",
            Row::Opacity => "Window opacity",
            Row::OnTop => "Always on top",
            Row::Italic => "Italic shown as",
            Row::ColumnWidth => "Column width",
            Row::CursorBlink => "Cursor blink",
            Row::StatusBar => "Status bar on start",
            Row::Typewriter => "Typewriter scrolling",
            Row::Autosave => "Save to the file after",
            Row::NewFileTab => "New file opens in",
            Row::WritingFolder => "Writing folder",
        }
    }
}

fn on_off(b: bool) -> String {
    if b { "On".into() } else { "Off".into() }
}

/// Step through `options` from the one nearest `current`.
fn step<T: Copy>(options: &[T], current: usize, delta: isize) -> T {
    let i = (current as isize + delta).rem_euclid(options.len() as isize) as usize;
    options[i]
}

fn nearest(options: &[u64], value: u64) -> usize {
    (0..options.len())
        .min_by_key(|&i| options[i].abs_diff(value))
        .unwrap_or(0)
}

fn seconds(s: u64) -> String {
    if s < 60 {
        format!("{s} seconds")
    } else if s == 60 {
        "1 minute".into()
    } else {
        format!("{} minutes", s / 60)
    }
}

impl App {
    /// The rows of the Settings screen.
    fn setting_rows(&self) -> &'static [Row] {
        if self.terminal { &TERMINAL_ROWS } else { &ROWS }
    }

    pub(super) fn setting_value(&self, row: Row) -> String {
        let s = &self.settings;
        match row {
            Row::Font => s.font.name().into(),
            Row::TextSize => config::size_label(s.text_size),
            Row::Theme => s.theme.name().into(),
            Row::Opacity => format!("{}%", s.opacity),
            Row::OnTop => on_off(s.always_on_top),
            Row::Italic => s.italic.label().into(),
            Row::ColumnWidth => match s.column_width {
                None => "Full width".into(),
                Some(n) => format!("{n} characters"),
            },
            Row::CursorBlink => on_off(s.cursor_blink),
            Row::StatusBar => on_off(s.status_bar),
            Row::Typewriter => on_off(s.typewriter),
            Row::Autosave => seconds(s.autosave_seconds),
            Row::NewFileTab => match s.new_file_in_new_tab {
                true => "A new tab".into(),
                false => "This tab".into(),
            },
            Row::WritingFolder => match &self.state.library {
                Some(p) => p.to_string_lossy().into_owned(),
                None => "Not chosen".into(),
            },
        }
    }

    /// Change a setting by one step (Left is -1, Right is +1), apply it and
    /// save it.
    pub(super) fn change_setting(&mut self, row: Row, delta: isize) -> Vec<Effect> {
        let mut effects = Vec::new();
        let s = &mut self.settings;
        match row {
            Row::Font => {
                let i = FontChoice::ALL
                    .iter()
                    .position(|f| *f == s.font)
                    .unwrap_or(0);
                s.font = step(&FontChoice::ALL, i, delta);
                effects.push(Effect::SetFont(s.font));
            }
            Row::TextSize => {
                let last = config::TEXT_SIZES.len() as isize - 1;
                s.text_size = (s.text_size as isize + delta).clamp(0, last) as usize;
                effects.push(Effect::SetTextSize(config::cell_height(s.text_size)));
            }
            Row::Theme => {
                let i = ThemeChoice::ALL
                    .iter()
                    .position(|t| *t == s.theme)
                    .unwrap_or(0);
                s.theme = step(&ThemeChoice::ALL, i, delta);
                effects.push(Effect::SetTheme(s.theme));
            }
            Row::Opacity => {
                // Right makes the window more see-through; the ends stop.
                let i = nearest(&OPACITY, s.opacity as u64);
                let last = OPACITY.len() as isize - 1;
                s.opacity = OPACITY[(i as isize + delta).clamp(0, last) as usize] as u8;
                effects.push(Effect::SetOpacity(s.opacity));
            }
            Row::Italic => {
                let i = ItalicStyle::ALL
                    .iter()
                    .position(|x| *x == s.italic)
                    .unwrap_or(0);
                s.italic = step(&ItalicStyle::ALL, i, delta);
                effects.push(Effect::SetItalic(s.italic));
            }
            Row::ColumnWidth => {
                let i = COLUMN_WIDTHS
                    .iter()
                    .position(|w| *w == s.column_width)
                    .unwrap_or(0);
                s.column_width = step(&COLUMN_WIDTHS, i, delta);
            }
            Row::CursorBlink => {
                s.cursor_blink = !s.cursor_blink;
                effects.push(Effect::SetCursorBlink(s.cursor_blink));
            }
            Row::StatusBar => {
                s.status_bar = !s.status_bar;
                self.bottom_line = if s.status_bar {
                    BottomLine::Status
                } else {
                    BottomLine::Hidden
                };
            }
            Row::Typewriter => s.typewriter = !s.typewriter,
            Row::Autosave => {
                let i = nearest(&AUTOSAVE, s.autosave_seconds);
                s.autosave_seconds = step(&AUTOSAVE, i, delta);
            }
            Row::NewFileTab => s.new_file_in_new_tab = !s.new_file_in_new_tab,
            Row::OnTop => {
                s.always_on_top = !s.always_on_top;
                effects.push(Effect::SetAlwaysOnTop(s.always_on_top));
            }
            Row::WritingFolder => return self.pick_folder(),
        }
        self.layout();
        effects.push(self.config_write());
        effects
    }

    /// Keys on the Settings screen.
    pub(super) fn settings_key(&mut self, selected: usize, k: KeyPress) -> Vec<Effect> {
        let rows = self.setting_rows();
        let row = rows[selected.min(rows.len() - 1)];
        let mut move_to = |d: isize| {
            let n = (selected as isize + d).clamp(0, rows.len() as isize - 1) as usize;
            if let Some(super::Screen::Settings { selected }) = self.screens.last_mut() {
                *selected = n;
            }
        };
        match k.key {
            Key::Up => move_to(-1),
            Key::Down => move_to(1),
            Key::Home => move_to(-(rows.len() as isize)),
            Key::End => move_to(rows.len() as isize),
            Key::Left => return self.change_setting(row, -1),
            Key::Right | Key::Enter | Key::Space => return self.change_setting(row, 1),
            Key::Escape => {
                self.screens.pop();
            }
            _ => {}
        }
        Vec::new()
    }

    pub(super) fn draw_settings(&self, grid: &mut Grid, selected: usize) {
        let area = text_area(grid.cols, grid.rows, self.column_limit().min(72));
        let (left, right) = (area.left, area.left + area.width);
        // The title and the hint only when there is room for some rows too.
        let top = if grid.rows >= 8 { 3 } else { 0 };
        let end = if grid.rows >= 5 {
            grid.rows - 1
        } else {
            grid.rows
        };
        let visible = end.saturating_sub(top).max(1);
        // Scroll just enough to keep the selected row in view.
        let first = (selected + 1).saturating_sub(visible);
        if top > 0 {
            grid.put_str(left, 1, "Settings", right, Style::default());
        }
        for (i, row) in self
            .setting_rows()
            .iter()
            .enumerate()
            .skip(first)
            .take(visible)
        {
            let y = top + i - first;
            let mark = if i == selected { "> " } else { "  " };
            let label_end = grid.put_str(
                left,
                y,
                &format!("{mark}{}", row.label()),
                right,
                Style::default(),
            );
            let mut value = self.setting_value(*row);
            if i == selected {
                value = format!("< {value} >");
            }
            // Long values (the folder path) are shortened from the left.
            let room = right.saturating_sub(label_end + 2);
            let chars: Vec<char> = value.chars().collect();
            if chars.len() > room && room > 1 {
                value = format!(
                    "…{}",
                    chars[chars.len() - (room - 1)..].iter().collect::<String>()
                );
            }
            let x = right.saturating_sub(crate::text::str_width(&value));
            let style = if i == selected {
                Style::default()
            } else {
                Style::DIM
            };
            grid.put_str(x, y, &value, right, style);
        }
        if end < grid.rows {
            grid.put_str(
                left,
                end,
                "Left and Right change a setting. Esc goes back.",
                right,
                Style::DIM,
            );
        }
    }
}
