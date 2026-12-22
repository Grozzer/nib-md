//! A screen of character cells. The core draws into this; the desktop crate
//! paints it.

/// How a cell is drawn. The desktop crate maps these to colours and effects.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Style {
    pub dim: bool,
    pub bold: bool,
    pub underline: bool,
    pub strike: bool,
    /// Italic: drawn underlined or slanted, as the italic setting says.
    pub italic: bool,
    /// Dim background, for inline code and fenced blocks.
    pub code: bool,
}

impl Style {
    pub const DIM: Style = Style {
        dim: true,
        bold: false,
        underline: false,
        strike: false,
        italic: false,
        code: false,
    };
    pub const BOLD: Style = Style {
        bold: true,
        dim: false,
        underline: false,
        strike: false,
        italic: false,
        code: false,
    };
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cell {
    /// One grapheme, or empty for a blank cell or the right half of a wide one.
    pub text: String,
    /// 1 for a normal cell, 2 for the left half of a wide grapheme, 0 for its
    /// right half.
    pub width: u8,
    pub style: Style,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Cell>,
    /// Column and row of the cursor, if it is shown.
    pub cursor: Option<(usize, usize)>,
}

impl Grid {
    pub fn new(cols: usize, rows: usize) -> Self {
        let blank = Cell {
            width: 1,
            ..Cell::default()
        };
        Grid {
            cols,
            rows,
            cells: vec![blank; cols * rows],
            cursor: None,
        }
    }

    pub fn cell(&self, col: usize, row: usize) -> &Cell {
        &self.cells[row * self.cols + col]
    }

    /// Put one grapheme of display width `width` (1 or 2) at a cell. Ignored if
    /// it does not fit.
    pub fn put(&mut self, col: usize, row: usize, g: &str, width: usize, style: Style) {
        if row >= self.rows || col + width > self.cols {
            return;
        }
        let i = row * self.cols + col;
        self.cells[i] = Cell {
            text: g.to_string(),
            width: width.min(2) as u8,
            style,
            selected: false,
        };
        if width >= 2 {
            self.cells[i + 1] = Cell {
                text: String::new(),
                width: 0,
                style,
                selected: false,
            };
        }
    }

    /// Put a string starting at a cell, clipped to `max_col`. Returns the column
    /// after the last cell written.
    pub fn put_str(
        &mut self,
        col: usize,
        row: usize,
        s: &str,
        max_col: usize,
        style: Style,
    ) -> usize {
        use unicode_segmentation::UnicodeSegmentation;
        let mut x = col;
        for g in s.graphemes(true) {
            let w = crate::text::grapheme_width(g);
            if x + w > max_col.min(self.cols) {
                break;
            }
            if g != "\t" {
                self.put(x, row, g, w, style);
            }
            x += w;
        }
        x
    }

    /// Mark a cell as selected.
    pub fn set_selected(&mut self, col: usize, row: usize) {
        if col < self.cols && row < self.rows {
            self.cells[row * self.cols + col].selected = true;
        }
    }

    /// Blank a whole row.
    pub fn clear_row(&mut self, row: usize) {
        if row >= self.rows {
            return;
        }
        let blank = Cell {
            width: 1,
            ..Cell::default()
        };
        let start = row * self.cols;
        self.cells[start..start + self.cols].fill(blank);
    }

    /// The grid as plain text, one line per row with trailing spaces removed.
    /// Used by tests.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for r in 0..self.rows {
            let mut line = String::new();
            for c in 0..self.cols {
                let cell = self.cell(c, r);
                match cell.width {
                    0 => {}
                    _ if cell.text.is_empty() => line.push(' '),
                    _ => line.push_str(&cell.text),
                }
            }
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }
}
