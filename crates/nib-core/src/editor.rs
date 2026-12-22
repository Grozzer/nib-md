//! The text being edited: rope, cursor and selection, undo, movement,
//! scrolling, find, and drawing the text area into a grid.

use std::ops::Range;

use ropey::Rope;
use unicode_segmentation::UnicodeSegmentation;

use std::cell::RefCell;

use crate::grid::{Grid, Style};
use crate::markdown::{self, Block};
use crate::text::{self, grapheme_width};
use crate::undo::{Edit, EditKind, History, Selection};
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
    /// The other end of the selection, if there is one.
    anchor: Option<usize>,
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
    history: History,
    /// Keep the cursor's row in the middle of the screen.
    typewriter: bool,
    /// Time of the current input, for grouping undo steps.
    now_ms: u64,
    /// Fence and front matter state at the start of each line, worked out as
    /// far as needed and cut back when a line changes.
    blocks: RefCell<Vec<Block>>,
}

impl Editor {
    pub fn new(text: &str) -> Self {
        Editor {
            rope: Rope::from_str(text),
            newline: detect_newline(text),
            cursor: 0,
            anchor: None,
            upstream: false,
            preferred_x: None,
            top: VRow { line: 0, row: 0 },
            width: 64,
            height: 20,
            version: 0,
            history: History::default(),
            now_ms: 0,
            typewriter: false,
            blocks: RefCell::new(vec![Block::Normal]),
        }
    }

    /// Goes up by one with every change to the text.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The time of the input being handled, for grouping typing into undo steps.
    pub fn set_now(&mut self, ms: u64) {
        self.now_ms = ms;
    }

    /// The next edit starts a new undo step (after switching away and back).
    pub fn end_undo_step(&mut self) {
        self.history.close();
    }

    /// Replace all the text (a reload), keeping the cursor on the same line
    /// and column where that still exists. Counts as a change, and clears the
    /// undo history.
    pub fn replace_text(&mut self, text: &str) {
        let line = self.rope.char_to_line(self.cursor);
        let col = self.cursor - self.rope.line_to_char(line);
        self.rope = Rope::from_str(text);
        self.newline = detect_newline(text);
        let line = line.min(self.rope.len_lines() - 1);
        let len = text::line_content(&self.rope, line).chars().count();
        let pos = self.rope.line_to_char(line) + col.min(len);
        self.version += 1;
        self.history.clear();
        *self.blocks.get_mut() = vec![Block::Normal];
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

    /// Snap a position back to a grapheme boundary.
    fn snap(&self, pos: usize) -> usize {
        let pos = pos.min(self.rope.len_chars());
        let s = self.rope.slice(..);
        if text::is_grapheme_boundary(s, pos) {
            pos
        } else {
            text::prev_grapheme(s, pos)
        }
    }

    /// Place the cursor, clearing the selection.
    pub fn set_cursor(&mut self, pos: usize) {
        self.cursor = self.snap(pos);
        self.anchor = None;
        self.upstream = false;
        self.preferred_x = None;
        self.history.close();
        self.ensure_visible();
    }

    /// Text column width and number of text rows.
    pub fn set_size(&mut self, width: usize, height: usize) {
        self.width = width.max(1);
        self.height = height;
        self.ensure_visible();
    }

    /// Typewriter scrolling: keep the cursor's row in the middle.
    pub fn set_typewriter(&mut self, on: bool) {
        if self.typewriter != on {
            self.typewriter = on;
            self.ensure_visible();
        }
    }

    pub fn top(&self) -> VRow {
        self.top
    }

    // ----- selection -----

    /// The selected range, if any.
    pub fn selection(&self) -> Option<Range<usize>> {
        let a = self.anchor?;
        (a != self.cursor).then(|| a.min(self.cursor)..a.max(self.cursor))
    }

    /// The selection anchor, if a selection was started.
    pub fn anchor(&self) -> Option<usize> {
        self.anchor
    }

    pub fn selected_text(&self) -> Option<String> {
        self.selection().map(|r| self.rope.slice(r).to_string())
    }

    /// Select `range`, with the cursor at its end.
    pub fn select(&mut self, range: Range<usize>) {
        let start = self.snap(range.start);
        let end = self.snap(range.end);
        self.anchor = Some(start);
        self.cursor = end;
        self.upstream = false;
        self.preferred_x = None;
        self.history.close();
        self.ensure_visible();
    }

    pub fn select_all(&mut self) {
        self.select(0..self.rope.len_chars());
    }

    fn selection_state(&self) -> Selection {
        (self.cursor, self.anchor)
    }

    // ----- editing -----

    /// Replace `range` with `text`, recording it for undo. The cursor ends after
    /// the new text and the selection is cleared.
    fn replace(&mut self, range: Range<usize>, text: &str, kind: EditKind) {
        if range.is_empty() && text.is_empty() {
            return;
        }
        let before = self.selection_state();
        self.restyle_from(range.start);
        let removed = self.rope.slice(range.clone()).to_string();
        self.rope.remove(range.clone());
        self.rope.insert(range.start, text);
        self.cursor = range.start + text.chars().count();
        self.anchor = None;
        let edit = Edit {
            at: range.start,
            removed,
            inserted: text.to_string(),
        };
        self.history
            .record(edit, kind, before, self.selection_state(), self.now_ms);
        self.after_edit();
    }

    /// Insert typed text at the cursor, replacing any selection. Line breaks of
    /// any kind become this file's line break.
    pub fn insert(&mut self, s: &str) {
        let s = normalize_newlines(s, self.newline);
        if s.is_empty() {
            return;
        }
        let range = match self.selection() {
            Some(r) => {
                self.history.close();
                r
            }
            None => self.cursor..self.cursor,
        };
        self.replace(range, &s, EditKind::Typing);
    }

    /// Insert pasted text as one undo step.
    pub fn paste(&mut self, s: &str) {
        let s = normalize_newlines(s, self.newline);
        let range = self.selection().unwrap_or(self.cursor..self.cursor);
        self.replace(range, &s, EditKind::Other);
    }

    /// Remove the selection and return it (for cut).
    pub fn cut(&mut self) -> Option<String> {
        let r = self.selection()?;
        let text = self.rope.slice(r.clone()).to_string();
        self.replace(r, "", EditKind::Other);
        Some(text)
    }

    pub fn insert_newline(&mut self) {
        self.insert(self.newline);
    }

    /// Delete the selection, or the grapheme before the cursor.
    pub fn backspace(&mut self) {
        if let Some(r) = self.selection() {
            self.history.close();
            return self.replace(r, "", EditKind::Deleting);
        }
        if self.cursor == 0 {
            return;
        }
        let start = text::prev_grapheme(self.rope.slice(..), self.cursor);
        self.replace(start..self.cursor, "", EditKind::Deleting);
    }

    /// Delete the selection, or the grapheme after the cursor.
    pub fn delete(&mut self) {
        if let Some(r) = self.selection() {
            self.history.close();
            return self.replace(r, "", EditKind::Deleting);
        }
        if self.cursor >= self.rope.len_chars() {
            return;
        }
        let end = text::next_grapheme(self.rope.slice(..), self.cursor);
        self.replace(self.cursor..end, "", EditKind::Deleting);
    }

    /// Ctrl+Backspace: delete the selection, or back to the start of the word.
    pub fn delete_word_left(&mut self) {
        let range = self
            .selection()
            .unwrap_or_else(|| self.word_left_pos()..self.cursor);
        self.replace(range, "", EditKind::Other);
    }

    /// Ctrl+Delete: delete the selection, or up to the start of the next word.
    pub fn delete_word_right(&mut self) {
        let range = self
            .selection()
            .unwrap_or_else(|| self.cursor..self.word_right_pos());
        self.replace(range, "", EditKind::Other);
    }

    fn after_edit(&mut self) {
        self.version += 1;
        self.upstream = false;
        self.preferred_x = None;
        self.ensure_visible();
    }

    // ----- Markdown typing help -----

    /// The cursor's line: its number, first char and text.
    fn cursor_line(&self) -> (usize, usize, String) {
        let line = self.rope.char_to_line(self.cursor);
        (
            line,
            self.line_start(line),
            text::line_content(&self.rope, line),
        )
    }

    /// Replace `range` as one undo step, then put the cursor and selection
    /// where given.
    fn replace_then(
        &mut self,
        range: Range<usize>,
        text: &str,
        cursor: usize,
        anchor: Option<usize>,
    ) {
        self.history.close();
        self.replace(range, text, EditKind::Other);
        self.history.close();
        self.cursor = self.snap(cursor);
        self.anchor = anchor;
        self.history.set_last_after((self.cursor, self.anchor));
        self.ensure_visible();
    }

    /// Enter in a list item starts the next one (numbers go up, tasks start
    /// unticked); Enter on an empty item ends the list. Returns false if the
    /// cursor is not in a list item's text, for a plain Enter.
    pub fn enter_in_list(&mut self) -> bool {
        if self.selection().is_some() {
            return false;
        }
        let (line, start, content) = self.cursor_line();
        if self.block_at(line) != Block::Normal {
            return false;
        }
        let Some(item) = markdown::list_item(&content) else {
            return false;
        };
        let byte = text::byte_of_char(&content, self.cursor - start);
        if byte < item.text_start {
            return false;
        }
        let end = start + content.chars().count();
        if content[item.text_start..].trim().is_empty() {
            // An empty item: end the list by clearing the marker.
            self.replace_then(start..end, "", start, None);
            return true;
        }
        let marker = match item.number {
            Some(n) => format!("{}{}", n + 1, item.marker.chars().last().unwrap_or('.')),
            None => item.marker.clone(),
        };
        let mut next = format!("{}{}{marker} ", self.newline, " ".repeat(item.indent));
        if item.task.is_some() {
            next.push_str("[ ] ");
        }
        let at = self.cursor;
        let after = at + next.chars().count();
        self.replace_then(at..at, &next, after, None);
        true
    }

    /// Tab and Shift+Tab on a list item indent or outdent it by its marker's
    /// width. Returns false if the cursor is not on a list item.
    pub fn indent_list(&mut self, outdent: bool) -> bool {
        if self.selection().is_some() {
            return false;
        }
        let (line, start, content) = self.cursor_line();
        if self.block_at(line) != Block::Normal {
            return false;
        }
        let Some(item) = markdown::list_item(&content) else {
            return false;
        };
        let w = item.marker_width();
        let cursor = self.cursor;
        if outdent {
            let n = item.indent.min(w);
            if n > 0 {
                self.replace_then(
                    start..start + n,
                    "",
                    cursor.saturating_sub(n).max(start),
                    None,
                );
            }
        } else {
            self.replace_then(start..start, &" ".repeat(w), cursor + w, None);
        }
        true
    }

    /// Ctrl+B (`**`) and Ctrl+I (`*`): wrap the selection in the marker, or
    /// unwrap it if it is already wrapped. With no selection, put a pair of
    /// markers at the cursor and the cursor between them.
    pub fn toggle_wrap(&mut self, marker: &str) {
        let m = marker.chars().count();
        let Some(sel) = self.selection() else {
            let at = self.cursor;
            self.replace_then(at..at, &format!("{marker}{marker}"), at + m, None);
            return;
        };
        let text = self.rope.slice(sel.clone()).to_string();
        let star = marker.starts_with('*');
        // How many marker characters sit at each end, inside and outside.
        let run = |s: &mut dyn Iterator<Item = char>| s.take_while(|c| *c == '*').count();
        let has = |lead: usize, trail: usize| {
            if star && m == 1 {
                lead % 2 == 1 && trail % 2 == 1
            } else if star {
                lead >= 2 && trail >= 2
            } else {
                false
            }
        };
        let inner_lead = run(&mut text.chars());
        let inner_trail = run(&mut text.chars().rev());
        let before: String = self
            .rope
            .slice(sel.start.saturating_sub(3)..sel.start)
            .to_string();
        let after_end = (sel.end + 3).min(self.rope.len_chars());
        let after: String = self.rope.slice(sel.end..after_end).to_string();
        let outer_lead = run(&mut before.chars().rev());
        let outer_trail = run(&mut after.chars());
        let len = text.chars().count();
        if len >= 2 * m && has(inner_lead, inner_trail) {
            // **text** selected: take the markers off.
            let inner: String = text.chars().skip(m).take(len - 2 * m).collect();
            let start = sel.start;
            let end = start + inner.chars().count();
            self.replace_then(sel, &inner, end, Some(start));
        } else if has(outer_lead, outer_trail) {
            // text selected inside **...**: take the markers off.
            let start = sel.start - m;
            self.replace_then(start..sel.end + m, &text, start + len, Some(start));
        } else {
            let start = sel.start + m;
            self.replace_then(
                sel,
                &format!("{marker}{text}{marker}"),
                start + len,
                Some(start),
            );
        }
    }

    /// Ctrl+Enter: tick or untick the task on the cursor's line. A list item
    /// without a box becomes a task. Returns false if the line is not a list
    /// item.
    pub fn toggle_task(&mut self) -> bool {
        let (line, start, content) = self.cursor_line();
        if self.block_at(line) != Block::Normal {
            return false;
        }
        let Some(item) = markdown::list_item(&content) else {
            return false;
        };
        let cursor = self.cursor;
        let box_at = item.indent + item.marker.len() + 1;
        match item.task {
            Some(checked) => {
                let at = start + text::chars_before(&content, box_at.min(content.len()));
                let new = if checked { "[ ]" } else { "[x]" };
                self.replace_then(at..at + 3, new, cursor, None);
            }
            None => {
                let at = start + text::chars_before(&content, item.text_start);
                if content.len() == item.indent + item.marker.len() {
                    // "-" alone: add the space too.
                    self.replace_then(at..at, " [ ] ", cursor + 5, None);
                } else {
                    let new_cursor = if cursor >= at { cursor + 4 } else { cursor };
                    self.replace_then(at..at, "[ ] ", new_cursor, None);
                }
            }
        }
        true
    }

    /// Undo the last step. Returns false if there was nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(g) = self.history.take_undo() else {
            return false;
        };
        if let Some(first) = g.edits.iter().map(|e| e.at).min() {
            self.restyle_from(first);
        }
        for e in g.edits.iter().rev() {
            let end = e.at + e.inserted.chars().count();
            self.rope.remove(e.at..end);
            self.rope.insert(e.at, &e.removed);
        }
        (self.cursor, self.anchor) = g.before;
        self.after_edit();
        true
    }

    /// Redo the last undone step. Returns false if there was nothing to redo.
    pub fn redo(&mut self) -> bool {
        let Some(g) = self.history.take_redo() else {
            return false;
        };
        if let Some(first) = g.edits.iter().map(|e| e.at).min() {
            self.restyle_from(first);
        }
        for e in &g.edits {
            let end = e.at + e.removed.chars().count();
            self.rope.remove(e.at..end);
            self.rope.insert(e.at, &e.inserted);
        }
        (self.cursor, self.anchor) = g.after;
        self.after_edit();
        true
    }

    // ----- movement -----

    /// Move the cursor. With `extend`, the selection grows or shrinks (Shift);
    /// without it, any selection is cleared, and Left or Right go to its start
    /// or end.
    pub fn move_cursor(&mut self, m: Motion, extend: bool) {
        self.history.close();
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else if let Some(sel) = self.selection() {
            self.anchor = None;
            if matches!(m, Motion::Left | Motion::Right) {
                self.cursor = if m == Motion::Left {
                    sel.start
                } else {
                    sel.end
                };
                self.upstream = false;
                self.preferred_x = None;
                self.ensure_visible();
                return;
            }
        } else {
            self.anchor = None;
        }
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
            Motion::WordLeft => {
                self.cursor = self.word_left_pos();
                self.upstream = false;
            }
            Motion::WordRight => {
                self.cursor = self.word_right_pos();
                self.upstream = false;
            }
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

    /// The start of the next word, or the end of the line (then the next line).
    fn word_right_pos(&self) -> usize {
        let line = self.rope.char_to_line(self.cursor);
        let content = text::line_content(&self.rope, line);
        let start = self.line_start(line);
        let byte = text::byte_of_char(&content, self.cursor - start);
        if byte >= content.len() {
            if line + 1 < self.rope.len_lines() {
                self.line_start(line + 1)
            } else {
                self.cursor
            }
        } else {
            let target = content
                .split_word_bound_indices()
                .find(|&(b, seg)| b > byte && is_word(seg))
                .map_or(content.len(), |(b, _)| b);
            start + text::chars_before(&content, target)
        }
    }

    /// The start of this or the previous word, or the end of the previous line.
    fn word_left_pos(&self) -> usize {
        let line = self.rope.char_to_line(self.cursor);
        let content = text::line_content(&self.rope, line);
        let start = self.line_start(line);
        let byte = text::byte_of_char(&content, self.cursor - start);
        if byte == 0 {
            if line > 0 {
                let prev = text::line_content(&self.rope, line - 1);
                self.line_start(line - 1) + prev.chars().count()
            } else {
                0
            }
        } else {
            let target = content
                .split_word_bound_indices()
                .rev()
                .find(|&(b, seg)| b < byte && is_word(seg))
                .map_or(0, |(b, _)| b);
            start + text::chars_before(&content, target)
        }
    }

    // ----- mouse -----

    /// The text position shown at row `screen_row` of the text area, column `x`.
    pub fn pos_at(&self, screen_row: usize, x: usize) -> usize {
        let mut v = self.top;
        for _ in 0..screen_row {
            match self.step_down(v) {
                Some(n) => v = n,
                None => return self.rope.len_chars(),
            }
        }
        let w = self.wrapped(v.line);
        let (byte, _) = w.byte_at_x(v.row, x);
        self.line_start(v.line) + text::chars_before(&w.content, byte)
    }

    /// A click: place the cursor there, or with `extend` (Shift, or dragging)
    /// move the selection's end there.
    pub fn click(&mut self, screen_row: usize, x: usize, extend: bool) {
        let pos = self.pos_at(screen_row, x);
        self.history.close();
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        self.cursor = pos;
        self.upstream = false;
        self.preferred_x = None;
        self.ensure_visible();
    }

    /// Scroll the view by `rows` (negative is up) without moving the cursor.
    pub fn scroll(&mut self, rows: isize) {
        self.top = self.step_n(self.top, rows);
    }

    // ----- find -----

    /// Find `query` (case-insensitive) starting at `from`, forwards or
    /// backwards, wrapping around. Matches never split a grapheme.
    pub fn find(&self, query: &str, from: usize, forward: bool) -> Option<Range<usize>> {
        let needle: Vec<char> = query.chars().map(fold).collect();
        if needle.is_empty() {
            return None;
        }
        let hay: Vec<char> = self.rope.chars().map(fold).collect();
        let n = needle.len();
        if n > hay.len() {
            return None;
        }
        let last = hay.len() - n;
        let s = self.rope.slice(..);
        let hit = |i: usize| {
            hay[i..i + n] == needle[..]
                && text::is_grapheme_boundary(s, i)
                && text::is_grapheme_boundary(s, i + n)
        };
        let from = from.min(last + 1);
        let found = if forward {
            (from..=last).chain(0..from.min(last + 1)).find(|&i| hit(i))
        } else {
            (0..from.min(last + 1))
                .rev()
                .chain((from.min(last + 1)..=last).rev())
                .find(|&i| hit(i))
        };
        found.map(|i| i..i + n)
    }

    // ----- layout -----

    fn line_start(&self, line: usize) -> usize {
        self.rope.line_to_char(line)
    }

    fn wrapped(&self, line: usize) -> Wrapped {
        let content = text::line_content(&self.rope, line);
        let indent = markdown::hanging_indent(&content, self.block_at(line));
        Wrapped::with_indent(content, self.width, indent)
    }

    /// The fence or front matter state at the start of `line`, from the cache,
    /// extending it as far as needed.
    pub fn block_at(&self, line: usize) -> Block {
        let mut blocks = self.blocks.borrow_mut();
        if blocks.len() > line {
            return blocks[line];
        }
        // Walk the lines in one pass from the last known state.
        let from = blocks.len() - 1;
        let mut prev = blocks[from];
        for (i, slice) in (from..line).zip(self.rope.lines_at(from)) {
            // Only lines starting (after up to three spaces) with ` ~ - or .
            // can open or close a block; skip copying all the others.
            let first = slice.chars().take(4).find(|c| *c != ' ');
            if i == 0 || matches!(first, Some('`' | '~' | '-' | '.')) {
                let content = text::line_content(&self.rope, i);
                prev = markdown::next_block(prev, &content, i == 0);
            }
            blocks.push(prev);
        }
        blocks[line]
    }

    /// The text changed at char `pos`: block states from its line on must be
    /// worked out again.
    fn restyle_from(&mut self, pos: usize) {
        let line = self.rope.char_to_line(pos.min(self.rope.len_chars()));
        self.blocks.get_mut().truncate(line + 1);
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
        if self.typewriter {
            // The cursor's row stays in the middle (the text starts at the
            // top, so near the start it sits higher).
            self.top = self.step_n(cur, -((self.height / 2) as isize));
            return;
        }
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
        let sel = self.selection().unwrap_or(0..0);
        let mut v = self.top;
        let mut wrapped = self.wrapped(v.line);
        let mut styles: Vec<Style> = Vec::new();
        let mut styled_line = None;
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
            if styled_line != Some(v.line) {
                styles = markdown::style_line(&wrapped.content, self.block_at(v.line), v.line == 0);
                styled_line = Some(v.line);
            }
            let mut pos =
                self.line_start(v.line) + text::chars_before(&wrapped.content, range.start);
            let mut x = wrapped.row_offset(v.row);
            for (b, g) in wrapped.content[range.clone()].grapheme_indices(true) {
                let w = grapheme_width(g);
                if x + w > self.width {
                    break;
                }
                let style = styles.get(range.start + b).copied().unwrap_or_default();
                if g != "\t" {
                    grid.put(left + x, y, g, w, style);
                } else if style.code {
                    for i in 0..w {
                        grid.put(left + x + i, y, " ", 1, style);
                    }
                }
                if sel.contains(&pos) {
                    for i in 0..w {
                        grid.set_selected(left + x + i, y);
                    }
                }
                pos += g.chars().count();
                x += w;
            }
            // A selected line break shows as one selected cell after the text.
            let last_row = v.row + 1 == wrapped.rows.len();
            if last_row && sel.contains(&pos) && pos < self.rope.len_chars() && x < self.width {
                grid.set_selected(left + x, y);
            }
            if v == cur {
                grid.cursor = Some((left + cur_x.min(self.width), y));
            }
        }
    }
}

/// Simple case folding that keeps one char per char, so positions line up.
fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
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
        e.move_cursor(Motion::Left, false);
        e.backspace();
        assert_eq!(e.text(), format!("a{E_ACUTE}b"));
        e.backspace();
        assert_eq!(e.text(), "ab");
        e.move_cursor(Motion::DocStart, false);
        e.insert(E_ACUTE);
        e.move_cursor(Motion::Left, false);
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
        e.move_cursor(Motion::Right, false);
        e.move_cursor(Motion::Right, false);
        e.move_cursor(Motion::Right, false);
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
        e.move_cursor(Motion::Right, false);
        e.move_cursor(Motion::Right, false);
        e.move_cursor(Motion::Right, false); // x = 3
        e.move_cursor(Motion::Down, false);
        assert_eq!(e.place().0, VRow { line: 0, row: 1 });
        assert_eq!(e.place().1, 3); // after "had"
        e.move_cursor(Motion::Down, false);
        e.move_cursor(Motion::Down, false);
        assert_eq!(e.place().0, VRow { line: 0, row: 3 });
        e.move_cursor(Motion::Down, false);
        assert_eq!(e.place().0, VRow { line: 1, row: 0 });
        e.move_cursor(Motion::Down, false);
        assert_eq!((e.place().0, e.place().1), (VRow { line: 2, row: 0 }, 3));
        e.move_cursor(Motion::Down, false); // "longer line" wraps to "longer " / "line"
        assert_eq!((e.place().0, e.place().1), (VRow { line: 2, row: 1 }, 3));
        e.move_cursor(Motion::Down, false);
        assert_eq!(e.cursor(), e.rope().len_chars());
    }

    #[test]
    fn down_into_a_short_wrapped_row_sits_at_its_end() {
        let mut e = ed("abcdefgh ijklmnop\nx", 9, 10);
        // Row 0 "abcdefgh ", row 1 "ijklmnop".
        e.move_cursor(Motion::Down, false);
        e.move_cursor(Motion::RowEnd, false);
        assert_eq!(e.place().1, 8);
        e.move_cursor(Motion::Up, false);
        assert_eq!(e.place().0, VRow { line: 0, row: 0 });
        assert_eq!(e.place().1, 8);
    }

    #[test]
    fn home_and_end_use_the_wrapped_row() {
        let mut e = ed("abcd efgh", 5, 5);
        e.move_cursor(Motion::RowEnd, false);
        assert_eq!(e.cursor(), 5);
        assert_eq!(e.place().0.row, 0);
        assert_eq!(e.place().1, 5);
        e.move_cursor(Motion::Right, false);
        e.move_cursor(Motion::RowStart, false);
        assert_eq!(e.cursor(), 5);
        assert_eq!(e.place().0.row, 1);
        e.move_cursor(Motion::RowEnd, false);
        assert_eq!(e.cursor(), 9);
    }

    #[test]
    fn word_movement() {
        let mut e = ed("hello, big world\nnext", 40, 5);
        e.move_cursor(Motion::WordRight, false);
        assert_eq!(e.cursor(), 7);
        e.move_cursor(Motion::WordRight, false);
        assert_eq!(e.cursor(), 11);
        e.move_cursor(Motion::WordRight, false);
        assert_eq!(e.cursor(), 16);
        e.move_cursor(Motion::WordRight, false);
        assert_eq!(e.cursor(), 17);
        e.move_cursor(Motion::WordLeft, false);
        assert_eq!(e.cursor(), 16);
        e.move_cursor(Motion::WordLeft, false);
        assert_eq!(e.cursor(), 11);
        e.move_cursor(Motion::WordLeft, false);
        e.move_cursor(Motion::WordLeft, false);
        assert_eq!(e.cursor(), 0);
    }

    #[test]
    fn scrolling_keeps_a_row_of_context() {
        let text: String = (0..30).map(|i| format!("line {i}\n")).collect();
        let mut e = ed(&text, 20, 5);
        for _ in 0..4 {
            e.move_cursor(Motion::Down, false);
        }
        // Cursor on line 4 with 5 rows: line 4 must not be the last row shown.
        assert_eq!(e.top(), VRow { line: 1, row: 0 });
        e.move_cursor(Motion::DocEnd, false);
        assert_eq!(e.top(), VRow { line: 27, row: 0 });
        e.move_cursor(Motion::Up, false);
        e.move_cursor(Motion::Up, false);
        e.move_cursor(Motion::Up, false);
        assert_eq!(e.top(), VRow { line: 26, row: 0 });
        e.move_cursor(Motion::DocStart, false);
        assert_eq!(e.top(), VRow { line: 0, row: 0 });
    }

    #[test]
    fn page_down_moves_a_screen() {
        let text: String = (0..30).map(|i| format!("line {i}\n")).collect();
        let mut e = ed(&text, 20, 5);
        e.move_cursor(Motion::PageDown, false);
        assert_eq!(e.place().0.line, 4);
        e.move_cursor(Motion::PageDown, false);
        assert_eq!(e.place().0.line, 8);
        e.move_cursor(Motion::PageUp, false);
        assert_eq!(e.place().0.line, 4);
    }
}
