//! Soft wrapping of one logical line into visual rows.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::text::{grapheme_width, is_blank, str_width};

/// Split `content` (one line, without its line break) into rows no wider than
/// `width` cells. Rows break after spaces or tabs; a word longer than the row is
/// broken between graphemes. Spaces may hang past the right edge rather than
/// start the next row. Returns byte ranges; there is always at least one row.
pub fn wrap(content: &str, width: usize) -> Vec<Range<usize>> {
    let width = width.max(1);
    let mut rows = Vec::new();
    let mut row_start = 0;
    let mut x = 0;
    // Byte just after the last blank in this row, and the row width up to it.
    let mut brk: Option<(usize, usize)> = None;
    for (b, g) in content.grapheme_indices(true) {
        let w = grapheme_width(g);
        let blank = is_blank(g);
        if !blank && x + w > width && b > row_start {
            match brk {
                Some((bb, bx)) if bb > row_start => {
                    rows.push(row_start..bb);
                    row_start = bb;
                    x -= bx;
                    if x + w > width && b > row_start {
                        rows.push(row_start..b);
                        row_start = b;
                        x = 0;
                    }
                }
                _ => {
                    rows.push(row_start..b);
                    row_start = b;
                    x = 0;
                }
            }
            brk = None;
        }
        x += w;
        if blank {
            brk = Some((b + g.len(), x));
        }
    }
    rows.push(row_start..content.len());
    rows
}

/// A line with its rows, for cursor placement.
#[derive(Debug, Clone)]
pub struct Wrapped {
    pub content: String,
    pub rows: Vec<Range<usize>>,
}

impl Wrapped {
    pub fn new(content: String, width: usize) -> Self {
        let rows = wrap(&content, width);
        Wrapped { content, rows }
    }

    /// The row holding byte offset `byte`. A position where one row ends and the
    /// next begins belongs to the later row, unless `upstream` asks for the end
    /// of the earlier one.
    pub fn row_of(&self, byte: usize, upstream: bool) -> usize {
        let mut r = self.rows.partition_point(|row| row.start <= byte).max(1) - 1;
        if upstream && r > 0 && self.rows[r].start == byte {
            r -= 1;
        }
        r
    }

    /// Cells from the start of `row` to `byte`.
    pub fn x_of(&self, row: usize, byte: usize) -> usize {
        str_width(&self.content[self.rows[row].start..byte])
    }

    /// The position in `row` nearest to column `x` without passing it. Returns
    /// the byte offset and whether it should display at the end of this row
    /// (true when it is the shared boundary with the next row).
    pub fn byte_at_x(&self, row: usize, x: usize) -> (usize, bool) {
        let r = self.rows[row].clone();
        let mut acc = 0;
        for (b, g) in self.content[r.clone()].grapheme_indices(true) {
            let w = grapheme_width(g);
            if acc + w > x {
                return (r.start + b, false);
            }
            acc += w;
        }
        (r.end, row + 1 < self.rows.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(s: &str, w: usize) -> Vec<&str> {
        wrap(s, w).into_iter().map(|r| &s[r]).collect()
    }

    #[test]
    fn short_line_is_one_row() {
        assert_eq!(rows("hello", 10), vec!["hello"]);
        assert_eq!(rows("", 10), vec![""]);
    }

    #[test]
    fn breaks_after_spaces() {
        assert_eq!(
            rows("the boats had already gone", 10),
            vec!["the boats ", "had ", "already ", "gone"]
        );
    }

    #[test]
    fn exact_fit_does_not_wrap() {
        assert_eq!(rows("abcde fghij", 11), vec!["abcde fghij"]);
        assert_eq!(rows("abcde fghij", 10), vec!["abcde ", "fghij"]);
    }

    #[test]
    fn spaces_hang_at_the_edge() {
        assert_eq!(rows("abcde     fg", 5), vec!["abcde     ", "fg"]);
    }

    #[test]
    fn long_words_break_anywhere() {
        assert_eq!(rows("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
        assert_eq!(rows("a bcdefghij", 4), vec!["a ", "bcde", "fghi", "j"]);
    }

    #[test]
    fn wide_graphemes_are_not_split() {
        assert_eq!(rows("ab👩\u{200d}🚀", 3), vec!["ab", "👩\u{200d}🚀"]);
        assert_eq!(rows("界界界", 5), vec!["界界", "界"]);
    }

    #[test]
    fn row_boundaries_and_affinity() {
        let w = Wrapped::new("abcd efgh".into(), 5);
        assert_eq!(w.rows, vec![0..5, 5..9]);
        assert_eq!(w.row_of(5, false), 1);
        assert_eq!(w.row_of(5, true), 0);
        assert_eq!(w.row_of(9, false), 1);
        assert_eq!(w.x_of(0, 5), 5);
        assert_eq!(w.byte_at_x(0, 2), (2, false));
        assert_eq!(w.byte_at_x(0, 40), (5, true));
        assert_eq!(w.byte_at_x(1, 40), (9, false));
    }
}
