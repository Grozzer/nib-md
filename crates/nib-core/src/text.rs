//! Grapheme boundaries and display widths.
//!
//! Positions in the buffer are char indices into the rope. They always sit on
//! grapheme boundaries, so no movement or deletion can split `é` (written as
//! `e` + U+0301) or a ZWJ emoji such as `👩‍🚀`. A CRLF pair is one grapheme.

use ropey::str_utils::byte_to_char_idx;
use ropey::{Rope, RopeSlice};
use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete, UnicodeSegmentation};
use unicode_width::UnicodeWidthStr;

/// Cells a tab character occupies when a file contains one.
pub const TAB_WIDTH: usize = 4;

/// Display width of one grapheme in cells: 1 or 2 (or [`TAB_WIDTH`] for a tab).
/// Zero-width oddities such as a lone combining mark still get one cell, so the
/// cursor can always land on them.
pub fn grapheme_width(g: &str) -> usize {
    if g == "\t" {
        return TAB_WIDTH;
    }
    match g.width() {
        0 | 1 => 1,
        _ => 2,
    }
}

/// Display width of a string, summed over graphemes.
pub fn str_width(s: &str) -> usize {
    s.graphemes(true).map(grapheme_width).sum()
}

/// True for the whitespace graphemes a soft wrap may break after.
pub fn is_blank(g: &str) -> bool {
    g == " " || g == "\t"
}

/// The char index of the grapheme boundary before `char_idx` (0 at the start).
pub fn prev_grapheme(slice: RopeSlice, char_idx: usize) -> usize {
    let byte_idx = slice.char_to_byte(char_idx);
    let (mut chunk, mut chunk_byte, mut chunk_char, _) = slice.chunk_at_byte(byte_idx);
    let mut gc = GraphemeCursor::new(byte_idx, slice.len_bytes(), true);
    loop {
        match gc.prev_boundary(chunk, chunk_byte) {
            Ok(None) => return 0,
            Ok(Some(n)) => return chunk_char + byte_to_char_idx(chunk, n - chunk_byte),
            Err(GraphemeIncomplete::PrevChunk) => {
                let (c, b, ch, _) = slice.chunk_at_byte(chunk_byte - 1);
                chunk = c;
                chunk_byte = b;
                chunk_char = ch;
            }
            Err(GraphemeIncomplete::PreContext(n)) => {
                let ctx = slice.chunk_at_byte(n - 1).0;
                gc.provide_context(ctx, n - ctx.len());
            }
            Err(_) => unreachable!("grapheme cursor asked for an impossible chunk"),
        }
    }
}

/// The char index of the grapheme boundary after `char_idx` (the length at the end).
pub fn next_grapheme(slice: RopeSlice, char_idx: usize) -> usize {
    let byte_idx = slice.char_to_byte(char_idx);
    let (mut chunk, mut chunk_byte, mut chunk_char, _) = slice.chunk_at_byte(byte_idx);
    let mut gc = GraphemeCursor::new(byte_idx, slice.len_bytes(), true);
    loop {
        match gc.next_boundary(chunk, chunk_byte) {
            Ok(None) => return slice.len_chars(),
            Ok(Some(n)) => return chunk_char + byte_to_char_idx(chunk, n - chunk_byte),
            Err(GraphemeIncomplete::NextChunk) => {
                chunk_byte += chunk.len();
                let (c, _, ch, _) = slice.chunk_at_byte(chunk_byte);
                chunk = c;
                chunk_char = ch;
            }
            Err(GraphemeIncomplete::PreContext(n)) => {
                let ctx = slice.chunk_at_byte(n - 1).0;
                gc.provide_context(ctx, n - ctx.len());
            }
            Err(_) => unreachable!("grapheme cursor asked for an impossible chunk"),
        }
    }
}

/// True if `char_idx` is a grapheme boundary.
pub fn is_grapheme_boundary(slice: RopeSlice, char_idx: usize) -> bool {
    let byte_idx = slice.char_to_byte(char_idx);
    let (mut chunk, mut chunk_byte, _, _) = slice.chunk_at_byte(byte_idx);
    let mut gc = GraphemeCursor::new(byte_idx, slice.len_bytes(), true);
    loop {
        match gc.is_boundary(chunk, chunk_byte) {
            Ok(b) => return b,
            Err(GraphemeIncomplete::PreContext(n)) => {
                let ctx = slice.chunk_at_byte(n - 1).0;
                gc.provide_context(ctx, n - ctx.len());
            }
            Err(GraphemeIncomplete::PrevChunk) => {
                let (c, b, _, _) = slice.chunk_at_byte(chunk_byte - 1);
                chunk = c;
                chunk_byte = b;
            }
            Err(_) => unreachable!("grapheme cursor asked for an impossible chunk"),
        }
    }
}

/// Length in chars of the line break at the end of `line` (0, 1 or 2).
pub fn line_ending_len(rope: &Rope, line: usize) -> usize {
    let slice = rope.line(line);
    let n = slice.len_chars();
    if n == 0 {
        return 0;
    }
    match slice.char(n - 1) {
        '\n' if n >= 2 && slice.char(n - 2) == '\r' => 2,
        '\n' | '\r' => 1,
        _ => 0,
    }
}

/// The text of `line` without its line break.
pub fn line_content(rope: &Rope, line: usize) -> String {
    let slice = rope.line(line);
    let end = slice.len_chars() - line_ending_len(rope, line);
    slice.slice(..end).to_string()
}

/// Number of chars in `s` before byte `byte`.
pub fn chars_before(s: &str, byte: usize) -> usize {
    s[..byte].chars().count()
}

/// Byte offset in `s` of char index `chars`.
pub fn byte_of_char(s: &str, chars: usize) -> usize {
    s.char_indices().nth(chars).map_or(s.len(), |(b, _)| b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const E_ACUTE: &str = "e\u{301}";
    const ASTRONAUT: &str = "👩\u{200d}🚀";

    #[test]
    fn widths() {
        assert_eq!(grapheme_width("a"), 1);
        assert_eq!(grapheme_width(E_ACUTE), 1);
        assert_eq!(grapheme_width(ASTRONAUT), 2);
        assert_eq!(grapheme_width("界"), 2);
        assert_eq!(grapheme_width("\t"), TAB_WIDTH);
        assert_eq!(grapheme_width("\u{301}"), 1);
    }

    #[test]
    fn boundaries_do_not_split_graphemes() {
        let text = format!("a{E_ACUTE}{ASTRONAUT}\r\nb");
        let rope = Rope::from_str(&text);
        let s = rope.slice(..);
        let mut stops = vec![0];
        let mut i = 0;
        while i < rope.len_chars() {
            i = next_grapheme(s, i);
            stops.push(i);
        }
        // a | é (2 chars) | astronaut (3 chars) | CRLF (2 chars) | b
        assert_eq!(stops, vec![0, 1, 3, 6, 8, 9]);
        let mut back = vec![rope.len_chars()];
        let mut i = rope.len_chars();
        while i > 0 {
            i = prev_grapheme(s, i);
            back.push(i);
        }
        back.reverse();
        assert_eq!(back, stops);
        assert!(!is_grapheme_boundary(s, 2));
        assert!(!is_grapheme_boundary(s, 4));
        assert!(!is_grapheme_boundary(s, 7));
        assert!(is_grapheme_boundary(s, 6));
    }

    #[test]
    fn line_endings() {
        let rope = Rope::from_str("one\r\ntwo\nthree");
        assert_eq!(rope.len_lines(), 3);
        assert_eq!(line_ending_len(&rope, 0), 2);
        assert_eq!(line_ending_len(&rope, 1), 1);
        assert_eq!(line_ending_len(&rope, 2), 0);
        assert_eq!(line_content(&rope, 0), "one");
        assert_eq!(line_content(&rope, 2), "three");
    }

    #[test]
    fn unicode_line_separator_is_not_a_line_break() {
        let rope = Rope::from_str("a\u{2028}b");
        assert_eq!(rope.len_lines(), 1);
    }
}
