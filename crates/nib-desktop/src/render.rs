//! Paints a core [`Grid`] into a pixel buffer.
//!
//! Geometry is worked out on Departure Mono's design grid: a cell is 7 x 14
//! "dots" (its pixels at its native 11 px), and one dot is `cell_h / 14`
//! physical pixels. When that is a whole number, Departure Mono is drawn as
//! crisp dots; otherwise it is drawn smoothly at the matching size. Outline
//! fonts are always drawn smoothly, using the same grid for the baseline,
//! underline and cursor.

use std::collections::HashMap;

use fontdue::{Font, FontSettings};
use nib_core::config::{FontChoice, ItalicStyle};
use nib_core::{Cell, Grid};

use crate::theme::{Theme, mix};

/// A bundled monospace font.
pub struct FontFace {
    font: Font,
    /// A real bold style; without one, bold is drawn twice, a pixel apart.
    bold: Option<Font>,
    /// A real italic style; without one, slanted italic leans the pixels.
    italic: Option<Font>,
    /// For a pixel font: the size its pixels are designed for.
    native_px: Option<f32>,
    /// The cell in dots: width, height, and baseline row counted from the top.
    dots: (i32, i32, i32),
}

pub const DEPARTURE_MONO: &[u8] =
    include_bytes!("../fonts/departure-mono/DepartureMono-Regular.otf");
pub const JETBRAINS_MONO: &[u8] =
    include_bytes!("../fonts/jetbrains-mono/JetBrainsMono-Regular.ttf");
pub const JETBRAINS_MONO_ITALIC: &[u8] =
    include_bytes!("../fonts/jetbrains-mono/JetBrainsMono-Italic.ttf");
pub const JETBRAINS_MONO_BOLD: &[u8] =
    include_bytes!("../fonts/jetbrains-mono/JetBrainsMono-Bold.ttf");

impl FontFace {
    pub fn new(choice: FontChoice) -> Self {
        match choice {
            FontChoice::DepartureMono => FontFace {
                font: Font::from_bytes(DEPARTURE_MONO, FontSettings::default())
                    .expect("bundled Departure Mono font is valid"),
                bold: None,
                italic: None,
                native_px: Some(11.0),
                dots: (7, 14, 11),
            },
            FontChoice::JetBrainsMono => FontFace {
                font: Font::from_bytes(JETBRAINS_MONO, FontSettings::default())
                    .expect("bundled JetBrains Mono font is valid"),
                italic: Some(
                    Font::from_bytes(JETBRAINS_MONO_ITALIC, FontSettings::default())
                        .expect("bundled JetBrains Mono Italic font is valid"),
                ),
                bold: Some(
                    Font::from_bytes(JETBRAINS_MONO_BOLD, FontSettings::default())
                        .expect("bundled JetBrains Mono Bold font is valid"),
                ),
                native_px: None,
                dots: (7, 14, 11),
            },
        }
    }

    pub fn departure_mono() -> Self {
        Self::new(FontChoice::DepartureMono)
    }
}

/// Cell and glyph geometry in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub cell_w: u32,
    pub cell_h: u32,
    /// Baseline row in dots, counted from the top of the cell.
    pub base_dot: i32,
    /// Physical pixels per dot.
    pub dot: f32,
    /// Font size the glyphs are rasterised at.
    pub px: f32,
    /// Pixel font at a whole scale: glyph pixels are drawn as dots, unsmoothed.
    pub crisp: bool,
    /// Distance from the top of a cell to the baseline.
    pub baseline: i32,
}

impl Metrics {
    /// Pixel offset of dot edge `i` from the cell's edge.
    fn at(&self, i: i32) -> i32 {
        (i as f32 * self.dot + 1e-3).floor() as i32
    }

    /// Start and length in pixels of dot `i`, never less than one pixel long.
    fn span(&self, i: i32) -> (i32, i32) {
        let a = self.at(i);
        (a, (self.at(i + 1) - a).max(1))
    }
}

struct Glyph {
    xmin: i32,
    ymin: i32,
    width: usize,
    height: usize,
    /// Coverage, 0 to 255, row by row from the top.
    coverage: Vec<u8>,
}

pub struct Painter {
    face: FontFace,
    metrics: Metrics,
    /// Rasterised glyphs by character and boldness.
    glyphs: HashMap<(char, bool, bool), Option<Glyph>>,
    /// How italic text is drawn.
    italic: ItalicStyle,
}

impl Painter {
    /// `cell_h` is the cell height in physical pixels.
    pub fn new(face: FontFace, cell_h: u32) -> Self {
        let metrics = compute_metrics(&face, cell_h);
        Painter {
            face,
            metrics,
            glyphs: HashMap::new(),
            italic: ItalicStyle::default(),
        }
    }

    #[cfg(test)]
    pub fn metrics(&self) -> Metrics {
        self.metrics
    }

    /// How italic text is drawn: underlined or slanted.
    pub fn set_italic(&mut self, style: ItalicStyle) {
        self.italic = style;
    }

    pub fn set_cell_height(&mut self, cell_h: u32) {
        let m = compute_metrics(&self.face, cell_h);
        if m != self.metrics {
            if (m.px, m.crisp) != (self.metrics.px, self.metrics.crisp) {
                self.glyphs.clear();
            }
            self.metrics = m;
        }
    }

    /// The grid cell under pixel (`x`, `y`) of a `width` x `height` buffer that
    /// holds a `cols` x `rows` grid painted by [`Painter::paint`]. Points
    /// outside the grid give the nearest cell.
    pub fn cell_at(
        &self,
        (x, y): (f64, f64),
        (cols, rows): (usize, usize),
        (width, height): (u32, u32),
    ) -> (usize, usize) {
        let m = self.metrics;
        let ox = width.saturating_sub(cols as u32 * m.cell_w) / 2;
        let oy = height.saturating_sub(rows as u32 * m.cell_h) / 2;
        let col = ((x - ox as f64) / m.cell_w as f64).floor().max(0.0) as usize;
        let row = ((y - oy as f64) / m.cell_h as f64).floor().max(0.0) as usize;
        (
            col.min(cols.saturating_sub(1)),
            row.min(rows.saturating_sub(1)),
        )
    }

    /// Cell height in pixels, for turning pixel scrolling into rows.
    pub fn cell_height(&self) -> u32 {
        self.metrics.cell_h
    }

    /// How many whole cells fit in a buffer of this size.
    pub fn grid_size(&self, width: u32, height: u32) -> (usize, usize) {
        (
            (width / self.metrics.cell_w) as usize,
            (height / self.metrics.cell_h) as usize,
        )
    }

    fn glyph(&mut self, c: char, bold: bool, italic: bool) -> Option<&Glyph> {
        let face = &self.face;
        let px = self.metrics.px;
        let crisp = self.metrics.crisp;
        self.glyphs
            .entry((c, bold, italic))
            .or_insert_with(|| {
                let font = match (&face.italic, &face.bold) {
                    (Some(i), _) if italic => i,
                    (_, Some(b)) if bold => b,
                    _ => &face.font,
                };
                if font.lookup_glyph_index(c) == 0 {
                    return None;
                }
                let (m, mut coverage) = font.rasterize(c, px);
                if crisp {
                    for v in &mut coverage {
                        *v = if *v >= 128 { 255 } else { 0 };
                    }
                }
                Some(Glyph {
                    xmin: m.xmin,
                    ymin: m.ymin,
                    width: m.width,
                    height: m.height,
                    coverage,
                })
            })
            .as_ref()
    }

    /// Paint `grid` into `buf` (`width` x `height` pixels, 0x00RRGGBB), centred.
    pub fn paint(&mut self, grid: &Grid, theme: &Theme, buf: &mut [u32], width: u32, height: u32) {
        buf.fill(theme.background);
        let m = self.metrics;
        let mut canvas = Canvas {
            buf,
            width: width as i32,
            height: height as i32,
        };
        let ox = (width.saturating_sub(grid.cols as u32 * m.cell_w) / 2) as i32;
        let oy = (height.saturating_sub(grid.rows as u32 * m.cell_h) / 2) as i32;
        for row in 0..grid.rows {
            for col in 0..grid.cols {
                let cell = grid.cell(col, row);
                if cell.width == 0 {
                    continue;
                }
                let x = ox + (col as u32 * m.cell_w) as i32;
                let y = oy + (row as u32 * m.cell_h) as i32;
                self.paint_cell(&mut canvas, cell, theme, x, y);
            }
        }
        if let Some((col, row)) = grid.cursor {
            let x = ox + (col as u32 * m.cell_w) as i32;
            let y = oy + (row as u32 * m.cell_h) as i32;
            // An underscore one dot below the baseline, at least two pixels thick.
            let (top, h) = m.span(m.base_dot + 1);
            canvas.fill(x, y + top, m.cell_w as i32, h.max(2), theme.text);
        }
    }

    fn paint_cell(&mut self, canvas: &mut Canvas, cell: &Cell, theme: &Theme, x: i32, y: i32) {
        let m = self.metrics;
        let w = (m.cell_w * cell.width as u32) as i32;
        let bg = if cell.selected {
            theme.selection
        } else if cell.style.code {
            theme.code_background()
        } else {
            theme.background
        };
        if bg != theme.background {
            canvas.fill(x, y, w, m.cell_h as i32, bg);
        }
        let fg = if cell.style.dim && !cell.selected {
            theme.dim
        } else {
            theme.text
        };
        if !cell.text.is_empty() {
            // Draw every char of the grapheme at the same origin, so combining
            // marks land on their base letter. Any missing char gives a box.
            let slanted = cell.style.italic && self.italic == ItalicStyle::Slant;
            let real_italic = slanted && self.face.italic.is_some();
            // The italic font has no bold of its own: bold italic draws it twice.
            let real_bold = cell.style.bold && self.face.bold.is_some() && !real_italic;
            let missing = cell
                .text
                .chars()
                .any(|c| self.glyph(c, real_bold, real_italic).is_none());
            if missing {
                let inset = m.at(1);
                let t = (m.dot.floor() as i32).max(1);
                canvas.outline(
                    x + inset,
                    y + inset,
                    w - 2 * inset,
                    m.cell_h as i32 - 2 * inset,
                    t,
                    fg,
                );
            } else {
                let offsets: &[i32] = if cell.style.bold && !real_bold {
                    &[0, 1]
                } else {
                    &[0]
                };
                let pixel_font = m.crisp;
                for c in cell.text.chars() {
                    let g = self
                        .glyph(c, real_bold, real_italic)
                        .expect("checked above");
                    for &dx in offsets {
                        let pen = Pen {
                            x: x + dx,
                            y,
                            fg,
                            bg,
                            slant: slanted && !real_italic,
                        };
                        if pixel_font {
                            draw_dots(canvas, g, &m, pen);
                        } else {
                            draw_smooth(canvas, g, &m, pen);
                        }
                    }
                }
            }
        }
        let underlined =
            cell.style.underline || (cell.style.italic && self.italic == ItalicStyle::Underline);
        if underlined {
            let (top, h) = m.span(m.base_dot + 1);
            canvas.fill(x, y + top, w, h, fg);
        }
        if cell.style.strike {
            let (top, h) = m.span(m.base_dot - 3);
            canvas.fill(x, y + top, w, h, fg);
        }
    }
}

/// Cell height in physical pixels for a cell height in logical pixels.
pub fn physical_cell_height(logical: u32, scale_factor: f64) -> u32 {
    (logical as f64 * scale_factor).round().max(1.0) as u32
}

fn compute_metrics(face: &FontFace, cell_h: u32) -> Metrics {
    let (dots_w, dots_h, base_dot) = face.dots;
    let cell_h = cell_h.max(dots_h as u32 / 2);
    let dot = cell_h as f32 / dots_h as f32;
    let mut m = Metrics {
        cell_w: 0,
        cell_h,
        base_dot,
        dot,
        px: 0.0,
        crisp: false,
        baseline: 0,
    };
    m.cell_w = m.at(dots_w).max(1) as u32;
    m.baseline = m.at(base_dot);
    match face.native_px {
        Some(native) if (dot - dot.round()).abs() < 0.01 => {
            m.crisp = true;
            m.px = native;
        }
        // In-between scale: draw the pixel font smoothly at the matching size.
        Some(native) => m.px = native * dot,
        None => {
            // Outline fonts: the same em size Departure Mono would have (11 of
            // its 14-pixel line), and their own character width.
            m.px = (cell_h as f32 * 11.0 / 14.0).max(1.0);
            m.cell_w = face.font.metrics('M', m.px).advance_width.round().max(1.0) as u32;
        }
    }
    m
}
#[derive(Clone, Copy)]
struct Pen {
    x: i32,
    y: i32,
    fg: u32,
    bg: u32,
    /// Lean the glyph to fake italic.
    slant: bool,
}

/// Draw a pixel-font glyph: each of its pixels becomes one dot. A slanted
/// glyph shifts its rows right by one dot for every four above the baseline.
fn draw_dots(canvas: &mut Canvas, g: &Glyph, m: &Metrics, pen: Pen) {
    // Row of the glyph bitmap's top edge, counted in dots from the cell top.
    let top_dot = m.base_dot - (g.ymin + g.height as i32);
    for gy in 0..g.height {
        let row = top_dot + gy as i32;
        let (py, ph) = m.span(row);
        let lean = if pen.slant {
            (m.base_dot - row).div_euclid(4)
        } else {
            0
        };
        for gx in 0..g.width {
            if g.coverage[gy * g.width + gx] == 0 {
                continue;
            }
            let (px, pw) = m.span(g.xmin + gx as i32 + lean);
            canvas.fill(pen.x + px, pen.y + py, pw, ph, pen.fg);
        }
    }
}

/// Draw an outline-font glyph with its own smoothing, on the baseline. A
/// slanted glyph shears by about one pixel in five.
fn draw_smooth(canvas: &mut Canvas, g: &Glyph, m: &Metrics, pen: Pen) {
    let top = pen.y + m.baseline - (g.ymin + g.height as i32);
    let baseline = pen.y + m.baseline;
    for gy in 0..g.height {
        let py = top + gy as i32;
        let lean = if pen.slant { (baseline - py) / 5 } else { 0 };
        for gx in 0..g.width {
            let a = g.coverage[gy * g.width + gx];
            if a > 0 {
                let px = pen.x + g.xmin + gx as i32 + lean;
                canvas.blend(px, py, pen.fg, pen.bg, a);
            }
        }
    }
}

struct Canvas<'a> {
    buf: &'a mut [u32],
    width: i32,
    height: i32,
}

impl Canvas<'_> {
    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width);
        let y1 = (y + h).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for row in y0..y1 {
            let start = (row * self.width + x0) as usize;
            let end = (row * self.width + x1) as usize;
            self.buf[start..end].fill(color);
        }
    }

    fn blend(&mut self, x: i32, y: i32, fg: u32, bg: u32, a: u8) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let i = (y * self.width + x) as usize;
        self.buf[i] = if a == 255 { fg } else { mix(bg, fg, a) };
    }

    fn outline(&mut self, x: i32, y: i32, w: i32, h: i32, t: i32, color: u32) {
        self.fill(x, y, w, t, color);
        self.fill(x, y + h - t, w, t, color);
        self.fill(x, y, t, h, color);
        self.fill(x + w - t, y, t, h, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics(cell_h: u32) -> Metrics {
        compute_metrics(&FontFace::departure_mono(), cell_h)
    }

    /// Paint two letters and return the distinct colours used.
    fn colours(face: FontFace, cell_h: u32) -> Vec<u32> {
        let mut p = Painter::new(face, cell_h);
        let mut grid = Grid::new(3, 1);
        grid.put(0, 0, "a", 1, Default::default());
        grid.put(1, 0, "g", 1, Default::default());
        let m = p.metrics();
        let (w, h) = (3 * m.cell_w, m.cell_h);
        let mut buf = vec![0; (w * h) as usize];
        p.paint(&grid, &crate::theme::SAND, &mut buf, w, h);
        buf.sort_unstable();
        buf.dedup();
        buf
    }

    #[test]
    fn cells_follow_the_seven_by_fourteen_grid() {
        let sizes: Vec<(u32, u32)> = [14, 21, 28, 35, 42, 56]
            .iter()
            .map(|&h| (metrics(h).cell_w, metrics(h).cell_h))
            .collect();
        assert_eq!(
            sizes,
            vec![(7, 14), (10, 21), (14, 28), (17, 35), (21, 42), (28, 56)]
        );
    }

    #[test]
    fn whole_scales_are_crisp_with_even_dots() {
        for k in 1..=4 {
            let m = metrics(14 * k);
            assert!(m.crisp);
            assert_eq!(m.px, 11.0);
            assert!((0..14).all(|i| m.span(i).1 == k as i32));
        }
        let sand = crate::theme::SAND;
        let mut two = vec![sand.text, sand.background];
        two.sort_unstable();
        assert_eq!(colours(FontFace::departure_mono(), 28), two);
    }

    #[test]
    fn in_between_scales_are_smooth() {
        let m = metrics(21);
        assert!(!m.crisp);
        assert_eq!(m.px, 16.5);
        // Smoothed edges use colours between text and background.
        assert!(colours(FontFace::departure_mono(), 21).len() > 2);
        // Display scaling can make a whole logical size in-between, or the reverse.
        assert_eq!(physical_cell_height(28, 1.25), 35);
        assert!(metrics(physical_cell_height(21, 2.0)).crisp);
    }

    #[test]
    fn jetbrains_mono_is_smooth_with_its_own_width() {
        let m = compute_metrics(&FontFace::new(FontChoice::JetBrainsMono), 21);
        assert!(!m.crisp);
        assert_eq!(m.px, 16.5);
        assert_eq!(m.cell_w, 10);
        assert!(colours(FontFace::new(FontChoice::JetBrainsMono), 21).len() > 2);
    }

    #[test]
    fn missing_glyphs_are_boxes_not_crashes() {
        let mut p = Painter::new(FontFace::departure_mono(), 28);
        let mut grid = Grid::new(4, 1);
        grid.put(0, 0, "👩\u{200d}🚀", 2, Default::default());
        grid.put(2, 0, "e\u{301}", 1, Default::default());
        let m = p.metrics();
        let (w, h) = (4 * m.cell_w, m.cell_h);
        let mut buf = vec![0; (w * h) as usize];
        p.paint(&grid, &crate::theme::SAND, &mut buf, w, h);
        assert!(buf.contains(&crate::theme::SAND.text));
    }
}
