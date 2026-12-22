//! Paints the core's grid with terminal escape codes, redrawing only the
//! rows that changed since the last frame (which matters over SSH and on a
//! Pi's console).

use std::io::{self, Write};

use crossterm::cursor::{Hide, MoveTo, Show};
use crossterm::queue;
use crossterm::style::{Attribute, Print, SetAttribute};
use nib_core::config::ItalicStyle;
use nib_core::grid::{Cell, Grid};
use nib_host::theme::Theme;

/// How many colours the terminal shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Colours {
    /// Any colour: themes look as they do in the window.
    Rgb,
    /// The 256-colour palette: themes come out close.
    Palette,
    /// The terminal's own colours, with dim, bold and reverse (the Linux
    /// console, or `NO_COLOR`).
    Terminal,
}

impl Colours {
    /// Guess from the environment, as other terminal programs do.
    pub fn detect() -> Self {
        let var = |k: &str| std::env::var(k).unwrap_or_default();
        if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
            return Colours::Terminal;
        }
        let colorterm = var("COLORTERM").to_lowercase();
        if colorterm == "truecolor" || colorterm == "24bit" {
            return Colours::Rgb;
        }
        // Windows Terminal and the modern Windows console take any colour.
        if cfg!(windows) {
            return Colours::Rgb;
        }
        let term = var("TERM");
        match term.as_str() {
            "" | "dumb" | "linux" | "vt100" | "vt220" => Colours::Terminal,
            _ => Colours::Palette,
        }
    }
}

/// A colour as the terminal is told it. Written by hand rather than with
/// crossterm's colour commands, which leave colours out whenever
/// `NO_COLOR` is set; [`Colours::detect`] has already looked at that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Color {
    Rgb { r: u8, g: u8, b: u8 },
    AnsiValue(u8),
}

impl Color {
    /// The SGR parameters, after 38 (text) or 48 (background).
    fn sgr(self) -> String {
        match self {
            Color::Rgb { r, g, b } => format!("2;{r};{g};{b}"),
            Color::AnsiValue(n) => format!("5;{n}"),
        }
    }
}

/// What one cell looks like on the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    fg: Option<Color>,
    bg: Option<Color>,
    bold: bool,
    dim: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    reverse: bool,
}

pub struct Painter {
    pub colours: Colours,
    theme: Theme,
    italic: ItalicStyle,
    /// What is on the terminal now; `None` draws everything next time.
    shown: Option<Grid>,
}

impl Painter {
    pub fn new(colours: Colours, theme: Theme, italic: ItalicStyle) -> Self {
        Painter {
            colours,
            theme,
            italic,
            shown: None,
        }
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.shown = None;
    }

    pub fn set_italic(&mut self, italic: ItalicStyle) {
        self.italic = italic;
        self.shown = None;
    }

    /// Draw everything next time (after a resize, or if the screen may have
    /// been disturbed).
    pub fn invalidate(&mut self) {
        self.shown = None;
    }

    fn colour(&self, rgb: u32) -> Option<Color> {
        let (r, g, b) = ((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
        match self.colours {
            Colours::Rgb => Some(Color::Rgb { r, g, b }),
            Colours::Palette => Some(Color::AnsiValue(palette_index(r, g, b))),
            Colours::Terminal => None,
        }
    }

    fn look(&self, cell: &Cell) -> Look {
        let s = cell.style;
        let slant = self.italic == ItalicStyle::Slant;
        let mut look = Look {
            fg: None,
            bg: None,
            bold: s.bold,
            dim: false,
            italic: s.italic && slant,
            underline: s.underline || (s.italic && !slant),
            strike: s.strike,
            reverse: false,
        };
        if self.colours == Colours::Terminal {
            look.dim = s.dim;
            look.reverse = cell.selected;
            return look;
        }
        let t = &self.theme;
        let bg = if cell.selected {
            t.selection
        } else if s.code {
            t.code_background()
        } else {
            t.background
        };
        look.bg = self.colour(bg);
        look.fg = self.colour(if s.dim { t.dim } else { t.text });
        look
    }

    /// Write the escape codes that bring the terminal from the last frame
    /// to `grid`.
    pub fn frame(&mut self, grid: &Grid, out: &mut impl Write) -> io::Result<()> {
        let old = self
            .shown
            .take()
            .filter(|g| g.cols == grid.cols && g.rows == grid.rows);
        let mut current: Option<Look> = None;
        queue!(out, Hide)?;
        for row in 0..grid.rows {
            let cells = &grid.cells[row * grid.cols..(row + 1) * grid.cols];
            if old
                .as_ref()
                .is_some_and(|o| &o.cells[row * o.cols..(row + 1) * o.cols] == cells)
            {
                continue;
            }
            queue!(out, MoveTo(0, row as u16))?;
            for cell in cells {
                if cell.width == 0 {
                    // The right half of a wide character, already drawn.
                    continue;
                }
                let look = self.look(cell);
                if current != Some(look) {
                    set_look(out, &look)?;
                    current = Some(look);
                }
                let text = if cell.text.is_empty() {
                    " "
                } else {
                    &cell.text
                };
                queue!(out, Print(text))?;
            }
        }
        queue!(out, SetAttribute(Attribute::Reset))?;
        if let Some((x, y)) = grid.cursor {
            queue!(out, MoveTo(x as u16, y as u16), Show)?;
        }
        out.flush()?;
        self.shown = Some(grid.clone());
        Ok(())
    }
}

fn set_look(out: &mut impl Write, l: &Look) -> io::Result<()> {
    queue!(out, SetAttribute(Attribute::Reset))?;
    if let Some(c) = l.fg {
        queue!(out, Print(format!("\u{1b}[38;{}m", c.sgr())))?;
    }
    if let Some(c) = l.bg {
        queue!(out, Print(format!("\u{1b}[48;{}m", c.sgr())))?;
    }
    for (on, a) in [
        (l.bold, Attribute::Bold),
        (l.dim, Attribute::Dim),
        (l.italic, Attribute::Italic),
        (l.underline, Attribute::Underlined),
        (l.strike, Attribute::CrossedOut),
        (l.reverse, Attribute::Reverse),
    ] {
        if on {
            queue!(out, SetAttribute(a))?;
        }
    }
    Ok(())
}

/// The nearest colour in the 256-colour palette: the 6x6x6 cube or the grey
/// ramp.
fn palette_index(r: u8, g: u8, b: u8) -> u8 {
    const LEVELS: [i32; 6] = [0, 95, 135, 175, 215, 255];
    let nearest_level = |v: u8| {
        (0..6)
            .min_by_key(|&i| (LEVELS[i] - v as i32).abs())
            .unwrap_or(0)
    };
    let (ri, gi, bi) = (nearest_level(r), nearest_level(g), nearest_level(b));
    let dist = |(x, y, z): (i32, i32, i32)| {
        (x - r as i32).pow(2) + (y - g as i32).pow(2) + (z - b as i32).pow(2)
    };
    let cube = (LEVELS[ri], LEVELS[gi], LEVELS[bi]);
    let avg = (r as i32 + g as i32 + b as i32) / 3;
    let gi_grey = ((avg - 8 + 5) / 10).clamp(0, 23);
    let grey = 8 + 10 * gi_grey;
    if dist((grey, grey, grey)) < dist(cube) {
        (232 + gi_grey) as u8
    } else {
        (16 + 36 * ri + 6 * gi + bi) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nib_core::grid::Style;
    use nib_host::theme::SAND;

    fn painter(colours: Colours) -> Painter {
        Painter::new(colours, SAND, ItalicStyle::Underline)
    }

    fn frame(p: &mut Painter, g: &Grid) -> String {
        let mut out = Vec::new();
        p.frame(g, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn only_changed_rows_are_drawn_again() {
        let mut p = painter(Colours::Rgb);
        let mut g = Grid::new(10, 3);
        g.put_str(0, 0, "hello", 10, Style::default());
        g.put_str(0, 2, "there", 10, Style::default());
        let first = frame(&mut p, &g);
        assert!(first.contains("hello") && first.contains("there"));
        // Sand's background, as an RGB colour.
        assert!(first.contains("48;2;205;190;158"), "{first:?}");
        g.put_str(0, 2, "world", 10, Style::default());
        let second = frame(&mut p, &g);
        assert!(second.contains("world"));
        assert!(!second.contains("hello"), "row 0 did not change");
        p.invalidate();
        assert!(frame(&mut p, &g).contains("hello"));
    }

    #[test]
    fn the_cursor_shows_where_the_grid_puts_it() {
        let mut p = painter(Colours::Rgb);
        let mut g = Grid::new(10, 3);
        g.cursor = Some((4, 1));
        let s = frame(&mut p, &g);
        // MoveTo is 1-based: row 2, column 5.
        assert!(s.ends_with("\u{1b}[2;5H\u{1b}[?25h"), "{s:?}");
        g.cursor = None;
        assert!(!frame(&mut p, &g).contains("[?25h"), "hidden");
    }

    #[test]
    fn wide_characters_are_printed_once() {
        let mut p = painter(Colours::Terminal);
        let mut g = Grid::new(6, 1);
        g.put(0, 0, "日", 2, Style::default());
        g.put(2, 0, "x", 1, Style::default());
        let s = frame(&mut p, &g);
        assert_eq!(s.matches('日').count(), 1);
        assert!(s.contains("日x"), "{s:?}");
    }

    #[test]
    fn plain_terminals_get_attributes_not_colours() {
        let mut p = painter(Colours::Terminal);
        let mut g = Grid::new(10, 1);
        g.put_str(0, 0, "dim", 10, Style::DIM);
        g.set_selected(5, 0);
        let s = frame(&mut p, &g);
        assert!(!s.contains("48;") && !s.contains("38;"), "{s:?}");
        assert!(s.contains("\u{1b}[2m"), "dim: {s:?}");
        assert!(s.contains("\u{1b}[7m"), "selection is reversed: {s:?}");
    }

    #[test]
    fn italic_follows_the_setting() {
        let mut g = Grid::new(4, 1);
        let italic = Style {
            italic: true,
            ..Style::default()
        };
        g.put_str(0, 0, "it", 4, italic);
        let mut p = painter(Colours::Terminal);
        assert!(frame(&mut p, &g).contains("\u{1b}[4m"), "underlined");
        p.set_italic(ItalicStyle::Slant);
        assert!(frame(&mut p, &g).contains("\u{1b}[3m"), "real italic");
    }

    #[test]
    fn palette_colours_are_close() {
        assert_eq!(palette_index(0, 0, 0), 16);
        assert_eq!(palette_index(255, 255, 255), 231);
        // Night's text is nearest a light grey.
        assert_eq!(palette_index(0xD8, 0xD2, 0xC4), 252);
        assert_eq!(palette_index(0x33, 0xFF, 0x66), 83);
        // A mid grey uses the grey ramp.
        assert_eq!(palette_index(128, 128, 128), 244);
    }
}
