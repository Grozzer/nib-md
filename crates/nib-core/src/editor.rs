//! The text being edited: rope, cursor, movement, scrolling and drawing the
//! text area into a grid.

use ropey::Rope;
use unicode_segmentation::UnicodeSegmentation;

use crate::grid::{Grid, Style};
use crate::text::{self, grapheme_width};
use crate::wrap::Wrapped;

/// A visual row: logical line and row within its soft wrap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct VRow {
    pub line: usize,
    pub row: usize,
}

/// Cursor movements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    WordLeft,
    WordRight,
    RowStart,
    RowEnd,
    DocStart,
    DocEnd,
    PageUp,
    PageDown,
}

#[derive(Debug, Clone)]
pub struct Editor {
    rope: Rope,
    /// The line break Enter inserts: the file's most common one, or LF.
    newline: &'static str,
    /// Char index, always on a grapheme boundary.
    cursor: usize,
    /// At a soft-wrap boundary, show the cursor at the end of the earlier row.
    upstream: bool,
    /// Column that Up and Down try to keep.
    preferred_x: Option<usize>,
    /// First visual row on screen.
    top: VRow,
    width: usize,
    height: usize,
    /// Goes up with every change to the text.
    version: u64,
}

impl Editor {
    pub fn new(text: &str) -> Self {
        Editor {
            rope: Rope::from_str(text),
            newline: detect_newline(text),
            cursor: 0,
            upstream: false,
            preferred_x: None,
            top: VRow { line: 0, row: 0 },
            width: 64,
            height: 20,
            version: 0,
        }
    }

    /// Goes up by one with every change to the text.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Replace all the text (a reload), keeping the cursor on the same line
    /// and column where that still exists. Counts as a change.
    pub fn replace_text(&mut self, text: &str) {
        let line = self.rope.char_to_line(self.cursor);
        let col = self.cursor - self.rope.line_to_char(line);
        self.rope = Rope::from_str(text);
        self.newline = detect_newline(text);
        let line = line.min(self.rope.len_lines() - 1);
        let len = text::line_content(&self.rope, line).chars().count();
        let pos = self.rope.line_to_char(line) + col.min(len);
        self.version += 1;
        self.set_cursor(pos);
    }

    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn newline(&self) -> &'static str {
        self.newline
    }

    /// Place the cursor, snapping back to a grapheme boundary if needed.
    pub fn set_cursor(&mut self, pos: usize) {
        let mut pos = pos.min(self.rope.len_chars());
        let s = self.rope.slice(..);
        if !text::is_grapheme_boundary(s, pos) {
            pos = text::prev_grapheme(s, pos);
        }
        self.cursor = pos;
        self.upstream = false;
        self.preferred_x = None;
        self.ensure_visible();
    }

    /// Text column width and number of text rows.
    pub fn set_size(&mut self, width: usize, height: usize) {
        self.width = width.max(1);
        self.height = height;
        self.ensure_visible();
    }

    pub fn top(&self) -> VRow {
        self.top
    }

    // ----- editing -----

    /// Insert typed or pasted text at the cursor. Line breaks of any kind become
    /// this file's line break.
    pub fn insert(&mut self, s: &str) {
        let s = normalize_newlines(s, self.newline);
        if s.is_empty() {
            return;
        }
        self.rope.insert(self.cursor, &s);
        self.cursor += s.chars().count();
        self.after_edit();
    }

    pub fn insert_newline(&mut self) {
        self.insert(self.newline);
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let start = text::prev_grapheme(self.rope.slice(..), self.cursor);
        self.rope.remove(start..self.cursor);
        self.cursor = start;
        self.after_edit();
    }

    pub fn delete(&mut self) {
        if self.cursor >= self.rope.len_chars() {
            return;
        }
        let end = text::next_grapheme(self.rope.slice(..), self.cursor);
        self.rope.remove(self.cursor..end);
        self.after_edit();
    }

    fn after_edit(&mut self) {
        self.version += 1;
        self.upstream = false;
        self.preferred_x = None;
        self.ensure_visible();
    }

    // ----- movement -----

    pub fn move_cursor(&mut self, m: Motion) {
        let keep_x = matches!(
            m,
            Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown
        );
        if !keep_x {
            self.preferred_x = None;
        }
        match m {
            Motion::Left => {
                self.cursor = text::prev_grapheme(self.rope.slice(..), self.cursor);
                self.upstream = false;
            }
            Motion::Right => {
                self.cursor = text::next_grapheme(self.rope.slice(..), self.cursor);
                self.upstream = false;
            }
            Motion::Up => self.move_rows(-1),
            Motion::Down => self.move_rows(1),
            Motion::PageUp | Motion::PageDown => {
                let n = self.height.saturating_sub(1).max(1) as isize;
                let n = if m == Motion::PageUp { -n } else { n };
                self.top = self.step_n(self.top, n);
                self.move_rows(n);
            }
            Motion::RowStart => {
                let (v, _, w) = self.place();
                self.cursor =
                    self.line_start(v.line) + text::chars_before(&w.content, w.rows[v.row].start);
                self.upstream = false;
            }
            Motion::RowEnd => {
                let (v, _, w) = self.place();
                let end = w.rows[v.row].end;
                self.cursor = self.line_start(v.line) + text::chars_before(&w.content, end);
                self.upstream = v.row + 1 < w.rows.len();
            }
            Motion::DocStart => {
                self.cursor = 0;
                self.upstream = false;
            }
            Motion::DocEnd => {
                self.cursor = self.rope.len_chars();
                self.upstream = false;
            }
            Motion::WordLeft => self.word_left(),
            Motion::WordRight => self.word_right(),
        }
        self.ensure_visible();
    }

    fn move_rows(&mut self, delta: isize) {
        let (v, x, _) = self.place();
        let px = *self.preferred_x.get_or_insert(x);
        let target = self.step_n(v, delta);
        if target == v {
            // Already on the first or last row: go to the very start or end.
            if delta < 0 {
                self.cursor = 0;
            } else {
                self.cursor = self.rope.len_chars();
            }
            self.upstream = false;
            return;
        }
        let w = self.wrapped(target.line);
        let (byte, upstream) = w.byte_at_x(target.row, px);
        self.cursor = self.line_start(target.line) + text::chars_before(&w.content, byte);
        self.upstream = upstream;
    }

    fn word_right(&mut self) {
        let line = self.rope.char_to_line(self.cursor);
        let content = text::line_content(&self.rope, line);
        let start = self.line_start(line);
        let byte = text::byte_of_char(&content, self.cursor - start);
        if byte >= content.len() {
            if line + 1 < self.rope.len_lines() {
                self.cursor = self.line_start(line + 1);
            }
        } else {
            let target = content
                .split_word_bound_indices()
                .find(|&(b, seg)| b > byte && is_word(seg))
                .map_or(content.len(), |(b, _)| b);
            self.cursor = start + text::chars_before(&content, target);
        }
        self.upstream = false;
    }

    fn word_left(&mut self) {
        let line = self.rope.char_to_line(self.cursor);
        let content = text::line_content(&self.rope, line);
        let start = self.line_start(line);
        let byte = text::byte_of_char(&content, self.cursor - start);
        if byte == 0 {
            if line > 0 {
                let prev = text::line_content(&self.rope, line - 1);
                self.cursor = self.line_start(line - 1) + prev.chars().count();
            }
        } else {
            let target = content
                .split_word_bound_indices()
                .rev()
                .find(|&(b, seg)| b < byte && is_word(seg))
                .map_or(0, |(b, _)| b);
            self.cursor = start + text::chars_before(&content, target);
        }
        self.upstream = false;
    }

    // ----- layout -----

    fn line_start(&self, line: usize) -> usize {
        self.rope.line_to_char(line)
    }

    fn wrapped(&self, line: usize) -> Wrapped {
        Wrapped::new(text::line_content(&self.rope, line), self.width)
    }

    fn rows_in(&self, line: usize) -> usize {
        self.wrapped(line).rows.len()
    }

    /// The cursor's visual row, its column within that row, and its line.
    pub fn place(&self) -> (VRow, usize, Wrapped) {
        let line = self.rope.char_to_line(self.cursor);
        let w = self.wrapped(line);
        let byte = text::byte_of_char(&w.content, self.cursor - self.line_start(line));
        let row = w.row_of(byte, self.upstream);
        let x = w.x_of(row, byte);
        (VRow { line, row }, x, w)
    }

    fn step_down(&self, v: VRow) -> Option<VRow> {
        if v.row + 1 < self.rows_in(v.line) {
            Some(VRow {
                line: v.line,
                row: v.row + 1,
            })
        } else if v.line + 1 < self.rope.len_lines() {
            Some(VRow {
                line: v.line + 1,
                row: 0,
            })
        } else {
            None
        }
    }

    fn step_up(&self, v: VRow) -> Option<VRow> {
        if v.row > 0 {
            Some(VRow {
                line: v.line,
                row: v.row - 1,
            })
        } else if v.line > 0 {
            let line = v.line - 1;
            Some(VRow {
                line,
                row: self.rows_in(line) - 1,
            })
        } else {
            None
        }
    }

    /// Move `delta` visual rows from `v`, stopping at the start or end.
    fn step_n(&self, mut v: VRow, delta: isize) -> VRow {
        for _ in 0..delta.unsigned_abs() {
            let next = if delta < 0 {
                self.step_up(v)
            } else {
                self.step_down(v)
            };
            match next {
                Some(n) => v = n,
                None => break,
            }
        }
        v
    }

    fn clamp_top(&mut self) {
        let lines = self.rope.len_lines();
        if self.top.line >= lines {
            self.top = VRow {
                line: lines - 1,
                row: 0,
            };
        }
        let n = self.rows_in(self.top.line);
        if self.top.row >= n {
            self.top.row = n - 1;
        }
    }

    /// Scroll so the cursor is on screen with a row of context above and below
    /// when there is room.
    fn ensure_visible(&mut self) {
        self.clamp_top();
        if self.height == 0 {
            return;
        }
        let (cur, _, _) = self.place();
        let ctx = if self.height >= 3 { 1 } else { 0 };
        let upper = self.step_n(cur, -(ctx as isize));
        if upper < self.top {
            self.top = upper;
            return;
        }
        let limit = self.height - 1 - ctx;
        let mut v = self.top;
        let mut d = 0;
        while v < cur && d <= limit {
            match self.step_down(v) {
                Some(n) => v = n,
                None => break,
            }
            d += 1;
        }
        if d > limit {
            self.top = self.step_n(cur, -(limit as isize));
        }
    }

    // ----- drawing -----

    /// Draw the visible text into `grid`, starting at cell (`left`, `top_row`).
    pub fn draw(&self, grid: &mut Grid, left: usize, top_row: usize) {
        let (cur, cur_x, _) = self.place();
        let mut v = self.top;
        let mut wrapped = self.wrapped(v.line);
        for screen_row in 0..self.height {
            if screen_row > 0 {
                match self.step_down(v) {
                    Some(n) => {
                        if n.line != v.line {
                            wrapped = self.wrapped(n.line);
                        }
                        v = n;
                    }
                    None => break,
                }
            }
            let y = top_row + screen_row;
            let range = wrapped.rows[v.row].clone();
            let mut x = 0;
            for g in wrapped.content[range].graphemes(true) {
                let w = grapheme_width(g);
                if x + w > self.width {
                    break;
                }
                if g == "\t" {
                    // Tabs show as blank cells.
                    x += w;
                    continue;
                }
                grid.put(left + x, y, g, w, Style::default());
                x += w;
            }
            if v == cur {
                grid.cursor = Some((left + cur_x.min(self.width), y));
            }
        }
    }
}

fn is_word(seg: &str) -> bool {
    seg.chars().any(|c| c.is_alphanumeric())
}

/// The line break used most in `text`; LF if there are none.
fn detect_newline(text: &str) -> &'static str {
    let crlf = text.matches("\r\n").count();
    let lf = text.matches('\n').count() - crlf;
    if crlf > lf { "\r\n" } else { "\n" }
}

fn normalize_newlines(s: &str, newline: &str) -> String {
    if !s.contains(['\r', '\n']) {
        return s.to_string();
    }
    s.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', newline)
}

#[cfg(test)]
mod tests {
    use super::*;

    const E_ACUTE: &str = "e\u{301}";
    const ASTRONAUT: &str = "👩\u{200d}🚀";

    fn ed(text: &str, width: usize, height: usize) -> Editor {
        let mut e = Editor::new(text);
        e.set_size(width, height);
        e
    }

    #[test]
    fn typing_and_deleting_whole_graphemes() {
        let mut e = ed("", 20, 5);
        e.insert(&format!("a{E_ACUTE}{ASTRONAUT}b"));
        e.move_cursor(Motion::Left);
        e.backspace();
        assert_eq!(e.text(), format!("a{E_ACUTE}b"));
        e.backspace();
        assert_eq!(e.text(), "ab");
        e.move_cursor(Motion::DocStart);
        e.insert(E_ACUTE);
        e.move_cursor(Motion::Left);
        e.delete();
        assert_eq!(e.text(), "ab");
    }

    #[test]
    fn set_cursor_snaps_to_a_boundary() {
        let mut e = ed(ASTRONAUT, 20, 5);
        e.set_cursor(1);
        assert_eq!(e.cursor(), 0);
    }

    #[test]
    fn crlf_is_one_step_and_enter_keeps_the_file_style() {
        let mut e = ed("ab\r\ncd", 20, 5);
        e.move_cursor(Motion::Right);
        e.move_cursor(Motion::Right);
        e.move_cursor(Motion::Right);
        assert_eq!(e.cursor(), 4);
        e.backspace();
        assert_eq!(e.text(), "abcd");
        e.insert_newline();
        assert_eq!(e.text(), "ab\r\ncd");
        e.insert("x\ny");
        assert_eq!(e.text(), "ab\r\nx\r\nycd");
    }

    #[test]
    fn mixed_endings_pick_the_most_common() {
        assert_eq!(detect_newline("a\r\nb\r\nc\n"), "\r\n");
        assert_eq!(detect_newline("a\nb"), "\n");
        assert_eq!(detect_newline("abc"), "\n");
    }

    #[test]
    fn up_and_down_follow_wrapped_rows_and_remember_the_column() {
        // Rows at width 10: "the boats " / "had " / "already " / "gone"
        let mut e = ed("the boats had already gone\nshort\nlonger line", 10, 10);
        e.move_cursor(Motion::Right);
        e.move_cursor(Motion::Right);
        e.move_cursor(Motion::Right); // x = 3
        e.move_cursor(Motion::Down);
        assert_eq!(e.place().0, VRow { line: 0, row: 1 });
        assert_eq!(e.place().1, 3); // after "had"
        e.move_cursor(Motion::Down);
        e.move_cursor(Motion::Down);
        assert_eq!(e.place().0, VRow { line: 0, row: 3 });
        e.move_cursor(Motion::Down);
        assert_eq!(e.place().0, VRow { line: 1, row: 0 });
        e.move_cursor(Motion::Down);
        assert_eq!((e.place().0, e.place().1), (VRow { line: 2, row: 0 }, 3));
        e.move_cursor(Motion::Down); // "longer line" wraps to "longer " / "line"
        assert_eq!((e.place().0, e.place().1), (VRow { line: 2, row: 1 }, 3));
        e.move_cursor(Motion::Down);
        assert_eq!(e.cursor(), e.rope().len_chars());
    }

    #[test]
    fn down_into_a_short_wrapped_row_sits_at_its_end() {
        let mut e = ed("abcdefgh ijklmnop\nx", 9, 10);
        // Row 0 "abcdefgh ", row 1 "ijklmnop".
        e.move_cursor(Motion::Down);
        e.move_cursor(Motion::RowEnd);
        assert_eq!(e.place().1, 8);
        e.move_cursor(Motion::Up);
        assert_eq!(e.place().0, VRow { line: 0, row: 0 });
        assert_eq!(e.place().1, 8);
    }

    #[test]
    fn home_and_end_use_the_wrapped_row() {
        let mut e = ed("abcd efgh", 5, 5);
        e.move_cursor(Motion::RowEnd);
        assert_eq!(e.cursor(), 5);
        assert_eq!(e.place().0.row, 0);
        assert_eq!(e.place().1, 5);
        e.move_cursor(Motion::Right);
        e.move_cursor(Motion::RowStart);
        assert_eq!(e.cursor(), 5);
        assert_eq!(e.place().0.row, 1);
        e.move_cursor(Motion::RowEnd);
        assert_eq!(e.cursor(), 9);
    }

    #[test]
    fn word_movement() {
        let mut e = ed("hello, big world\nnext", 40, 5);
        e.move_cursor(Motion::WordRight);
        assert_eq!(e.cursor(), 7);
        e.move_cursor(Motion::WordRight);
        assert_eq!(e.cursor(), 11);
        e.move_cursor(Motion::WordRight);
        assert_eq!(e.cursor(), 16);
        e.move_cursor(Motion::WordRight);
        assert_eq!(e.cursor(), 17);
        e.move_cursor(Motion::WordLeft);
        assert_eq!(e.cursor(), 16);
        e.move_cursor(Motion::WordLeft);
        assert_eq!(e.cursor(), 11);
        e.move_cursor(Motion::WordLeft);
        e.move_cursor(Motion::WordLeft);
        assert_eq!(e.cursor(), 0);
    }

    #[test]
    fn scrolling_keeps_a_row_of_context() {
        let text: String = (0..30).map(|i| format!("line {i}\n")).collect();
        let mut e = ed(&text, 20, 5);
        for _ in 0..4 {
            e.move_cursor(Motion::Down);
        }
        // Cursor on line 4 with 5 rows: line 4 must not be the last row shown.
        assert_eq!(e.top(), VRow { line: 1, row: 0 });
        e.move_cursor(Motion::DocEnd);
        assert_eq!(e.top(), VRow { line: 27, row: 0 });
        e.move_cursor(Motion::Up);
        e.move_cursor(Motion::Up);
        e.move_cursor(Motion::Up);
        assert_eq!(e.top(), VRow { line: 26, row: 0 });
        e.move_cursor(Motion::DocStart);
        assert_eq!(e.top(), VRow { line: 0, row: 0 });
    }

    #[test]
    fn page_down_moves_a_screen() {
        let text: String = (0..30).map(|i| format!("line {i}\n")).collect();
        let mut e = ed(&text, 20, 5);
        e.move_cursor(Motion::PageDown);
        assert_eq!(e.place().0.line, 4);
        e.move_cursor(Motion::PageDown);
        assert_eq!(e.place().0.line, 8);
        e.move_cursor(Motion::PageUp);
        assert_eq!(e.place().0.line, 4);
    }
}
