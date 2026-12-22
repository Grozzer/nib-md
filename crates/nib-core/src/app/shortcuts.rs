//! The Keyboard shortcuts screen (F1, or from the menu): every key, grouped,
//! named as this platform names them. Up and Down scroll; Esc goes back.

use super::{App, text_area};
use crate::grid::{Grid, Style};
use crate::input::{Effect, Key, KeyPress};
use crate::text::str_width;

/// One entry of the list.
enum Entry {
    Heading(&'static str),
    Key(String, &'static str),
}

/// One row on screen: keys (blank when an action wraps), text, and whether
/// it is a heading.
struct Row {
    keys: String,
    text: String,
    heading: bool,
}

/// Space between the keys column and the actions.
const GAP: usize = 2;

impl App {
    fn shortcut_entries(&self) -> Vec<Entry> {
        use Entry::{Heading, Key as K};
        let mac = self.mac;
        let s = |pc: &str| self.shortcut(pc);
        let pick = |m: &str, pc: &str| if mac { m.to_string() } else { pc.to_string() };
        let mut entries = vec![
            Heading("Writing"),
            K("Arrows".into(), "Move; Up and Down follow wrapped lines"),
            K(
                pick("Option+Left / Right", "Ctrl+Left / Right"),
                "Move by word",
            ),
            K(
                pick("Cmd+Left / Right", "Home / End"),
                "Start / end of the line",
            ),
            K(
                pick("Cmd+Up / Down", "Ctrl+Home / End"),
                "Start / end of the file",
            ),
            K("Page Up / Down".into(), "One screen"),
            K("Shift + any movement".into(), "Select"),
            K(
                pick("Option+Shift+Left / Right", "Ctrl+Shift+Left / Right"),
                "Select a word at a time",
            ),
            K(s("Ctrl+A"), "Select all"),
            K(s("Ctrl+C / X / V"), "Copy / cut / paste"),
            K(s("Ctrl+Z"), "Undo"),
            K(format!("{} or {}", s("Ctrl+Y"), s("Ctrl+Shift+Z")), "Redo"),
            K(
                pick("Option+Backspace / Delete", "Ctrl+Backspace / Delete"),
                "Delete the previous / next word",
            ),
            Heading("Find"),
            K(
                s("Ctrl+F"),
                "Find (Enter stays at the match, Esc goes back)",
            ),
            K(s("Ctrl+G / Ctrl+Shift+G"), "Next / previous match"),
            Heading("Markdown"),
            K(
                "Enter in a list".into(),
                "Start the next item; on an empty item, end the list",
            ),
            K(
                "Tab / Shift+Tab in a list".into(),
                "Indent / outdent the item",
            ),
            K(
                s("Ctrl+B / Ctrl+I"),
                "Wrap or unwrap the selection in ** / *",
            ),
            K(s("Ctrl+Enter"), "Tick or untick a task"),
            Heading("Files"),
            K(
                "Esc".into(),
                "Menu (with a selection, the first Esc clears it)",
            ),
            K(s("Ctrl+O"), "Files"),
            K(s("Ctrl+N"), "New file"),
            K(s("Ctrl+Shift+N"), "New folder"),
            K(s("Ctrl+S"), "Save now"),
            K(s("Ctrl+Shift+S"), "Save as a new file and carry on in it"),
            K(s("Ctrl+Q"), "Save and quit"),
            Heading("In a list"),
            K("Up / Down, Page Up / Down".into(), "Move"),
            K("Enter".into(), "Open"),
            K("Type".into(), "Filter by name"),
            K("Left / Right".into(), "Parent folder / open a folder"),
            K("Tab".into(), "Sort by newest or by name"),
            K("F2 / Delete".into(), "Rename / delete"),
            Heading("Tabs"),
            K(s("Ctrl+T"), "Open tabs: the list of tabs"),
            K(s("Ctrl+Enter"), "In Files: open in a new tab"),
            K(s("Ctrl+1 to Ctrl+8"), "Go to tab 1 to 8"),
            K(s("Ctrl+9"), "Go to the last tab"),
            K(pick("Control+Tab or Cmd+Shift+]", "Ctrl+Tab"), "Next tab"),
            K(
                pick("Control+Shift+Tab or Cmd+Shift+[", "Ctrl+Shift+Tab"),
                "Previous tab",
            ),
            K(
                s("Ctrl+Shift+< / Ctrl+Shift+>"),
                "Previous / next tab, where Ctrl+Tab is taken",
            ),
            K(s("Ctrl+W"), "Close the tab (saving first)"),
            Heading("Screen"),
            K(
                s("Ctrl+Shift+Space"),
                "Status bar, then tabs, then file path (click it to copy), then nothing",
            ),
            K(
                s("Ctrl+Shift+/"),
                "The same, where Ctrl+Shift+Space is taken",
            ),
            K(s("Ctrl+= / Ctrl+-"), "Larger / smaller text"),
            K(s("Ctrl+L"), "Next colour theme"),
            K(pick("Cmd+Ctrl+F", "F11"), "Full screen"),
            K("F1".into(), "These shortcuts"),
        ];
        if self.terminal {
            // The terminal owns the text size and the window.
            entries
                .retain(|e| !matches!(e, Entry::Key(_, "Larger / smaller text" | "Full screen")));
            // Most terminals cannot send these, so Alt stands in.
            entries.extend([
                Heading("In a terminal"),
                K(
                    "Alt+letter".into(),
                    "Ctrl+Shift+letter (Alt+S save as, Alt+N new folder)",
                ),
                K("Alt+I".into(), "Italic (Ctrl+I is Tab in a terminal)"),
                K(
                    "Alt+Space".into(),
                    "Ctrl+Shift+Space (where the window allows)",
                ),
                K("Alt+Enter".into(), "Ctrl+Enter"),
                K("Alt+1 to Alt+9".into(), "Ctrl+1 to Ctrl+9"),
                K(
                    "Alt+. / Alt+,".into(),
                    "Next / previous tab (also Ctrl+Page Down / Up)",
                ),
            ]);
        }
        entries
    }

    /// The list laid out for `width` columns: actions wrap under themselves.
    fn shortcut_rows(&self, width: usize) -> Vec<Row> {
        let entries = self.shortcut_entries();
        let key_width = entries
            .iter()
            .map(|e| match e {
                Entry::Key(k, _) => str_width(k),
                Entry::Heading(_) => 0,
            })
            .max()
            .unwrap_or(0);
        // On a narrow window the action goes on its own line under the keys.
        let side_by_side = width >= key_width + GAP + 24;
        let text_width = if side_by_side {
            width - key_width - GAP
        } else {
            width.saturating_sub(GAP).max(1)
        };
        let mut rows = Vec::new();
        for (i, e) in entries.into_iter().enumerate() {
            match e {
                Entry::Heading(h) => {
                    if i > 0 {
                        rows.push(Row {
                            keys: String::new(),
                            text: String::new(),
                            heading: false,
                        });
                    }
                    rows.push(Row {
                        keys: h.into(),
                        text: String::new(),
                        heading: true,
                    });
                }
                Entry::Key(keys, action) => {
                    let mut keys = Some(keys);
                    if !side_by_side {
                        rows.push(Row {
                            keys: keys.take().unwrap_or_default(),
                            text: String::new(),
                            heading: false,
                        });
                    }
                    for line in wrap_words(action, text_width) {
                        rows.push(Row {
                            keys: keys.take().unwrap_or_default(),
                            text: line,
                            heading: false,
                        });
                    }
                }
            }
        }
        rows
    }

    /// The text column, and the first and last screen rows the list may use.
    fn shortcut_frame(&self, cols: usize, rows: usize) -> (usize, usize, usize, usize) {
        let area = text_area(cols, rows, self.column_limit().min(72));
        // Title and hint only when there is room for some of the list too.
        let top = if rows >= 8 { 3 } else { 0 };
        let end = if rows >= 5 { rows - 1 } else { rows };
        (area.left, area.width, top, end)
    }

    /// How far the list can scroll in a window this size.
    fn shortcut_max_scroll(&self) -> usize {
        let (_, width, top, end) = self.shortcut_frame(self.cols, self.rows);
        let visible = end.saturating_sub(top);
        self.shortcut_rows(width).len().saturating_sub(visible)
    }

    /// Keys on the shortcuts screen.
    pub(super) fn shortcuts_key(&mut self, scroll: usize, k: KeyPress) -> Vec<Effect> {
        let (_, _, top, end) = self.shortcut_frame(self.cols, self.rows);
        let page = end.saturating_sub(top).saturating_sub(1).max(1) as isize;
        let max = self.shortcut_max_scroll();
        let to = |d: isize| (scroll.min(max) as isize + d).clamp(0, max as isize) as usize;
        let new = match k.key {
            Key::Up => to(-1),
            Key::Down => to(1),
            Key::PageUp => to(-page),
            Key::PageDown | Key::Space => to(page),
            Key::Home => 0,
            Key::End => max,
            Key::Escape | Key::Enter => {
                self.screens.pop();
                return Vec::new();
            }
            _ => return Vec::new(),
        };
        if let Some(super::Screen::Shortcuts { scroll }) = self.screens.last_mut() {
            *scroll = new;
        }
        Vec::new()
    }

    pub(super) fn draw_shortcuts(&self, grid: &mut Grid, scroll: usize) {
        let (left, width, top, end) = self.shortcut_frame(grid.cols, grid.rows);
        let right = left + width;
        let rows = self.shortcut_rows(width);
        let visible = end.saturating_sub(top);
        let scroll = scroll.min(rows.len().saturating_sub(visible));
        let key_width = rows
            .iter()
            .filter(|r| !r.heading && !r.text.is_empty())
            .map(|r| str_width(&r.keys))
            .max()
            .unwrap_or(0);
        let side_by_side = rows
            .iter()
            .any(|r| !r.keys.is_empty() && !r.text.is_empty());
        let text_x = if side_by_side {
            left + key_width + GAP
        } else {
            left + GAP
        };
        if top > 0 {
            let more = if rows.len() > visible {
                format!(
                    "  {}-{} of {}",
                    scroll + 1,
                    (scroll + visible).min(rows.len()),
                    rows.len()
                )
            } else {
                String::new()
            };
            let end_x = grid.put_str(left, 1, "Keyboard shortcuts", right, Style::default());
            grid.put_str(end_x, 1, &more, right, Style::DIM);
        }
        for (i, row) in rows.iter().skip(scroll).take(visible).enumerate() {
            let y = top + i;
            if row.heading {
                grid.put_str(left, y, &row.keys, right, Style::BOLD);
                continue;
            }
            grid.put_str(left, y, &row.keys, right, Style::default());
            grid.put_str(text_x, y, &row.text, right, Style::DIM);
        }
        if end < grid.rows {
            grid.put_str(
                left,
                end,
                "Up and Down scroll. Esc goes back.",
                right,
                Style::DIM,
            );
        }
    }
}

/// Break `text` into lines of at most `width` columns, at spaces where
/// possible.
fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let need = str_width(&line) + usize::from(!line.is_empty()) + str_width(word);
        if !line.is_empty() && need > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    lines.push(line);
    lines
}
