//! Paints a core [`Grid`] into a pixel buffer.
//!
//! Geometry is worked out on the font's design grid: a cell is 7 x 14 "dots"
//! (Departure Mono's pixels at its native 11 px), and one dot is `cell_h / 14`
//! physical pixels. The window only uses heights that are whole multiples of
//! 14 (see [`physical_cell_height`]), so every dot is the same size.

use std::collections::HashMap;

use fontdue::{Font, FontSettings};
use nib_core::{Cell, Grid};

use crate::theme::{Theme, mix};

/// Rows of dots in a cell, and the row of the baseline (counted from the top).
const CELL_DOTS_H: i32 = 14;
const BASELINE_DOT: i32 = 11;
/// Columns of dots in a cell.
const CELL_DOTS_W: i32 = 7;

/// A bundled monospace font.
pub struct FontFace {
    font: Font,
    /// For a pixel font: the size its pixels are designed for. It is rasterised
    /// at this size and its pixels are drawn as dots, without smoothing.
    native_px: Option<f32>,
}

pub const DEPARTURE_MONO: &[u8] =
    include_bytes!("../fonts/departure-mono/DepartureMono-Regular.otf");

impl FontFace {
    pub fn departure_mono() -> Self {
        let font = Font::from_bytes(DEPARTURE_MONO, FontSettings::default())
            .expect("bundled Departure Mono font is valid");
        FontFace {
            font,
            native_px: Some(11.0),
        }
    }
}

/// Cell and glyph geometry in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub cell_w: u32,
    pub cell_h: u32,
    /// Physical pixels per dot.
    pub dot: f32,
    /// Font size the glyphs are rasterised at.
    pub px: f32,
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
    glyphs: HashMap<char, Option<Glyph>>,
}

impl Painter {
    /// `cell_h` is the cell height in physical pixels.
    pub fn new(face: FontFace, cell_h: u32) -> Self {
        let metrics = compute_metrics(&face, cell_h);
        Painter {
            face,
            metrics,
            glyphs: HashMap::new(),
        }
    }

    #[cfg(test)]
    pub fn metrics(&self) -> Metrics {
        self.metrics
    }

    pub fn set_cell_height(&mut self, cell_h: u32) {
        let m = compute_metrics(&self.face, cell_h);
        if m != self.metrics {
            if m.px != self.metrics.px {
                self.glyphs.clear();
            }
            self.metrics = m;
        }
    }

    /// How many whole cells fit in a buffer of this size.
    pub fn grid_size(&self, width: u32, height: u32) -> (usize, usize) {
        (
            (width / self.metrics.cell_w) as usize,
            (height / self.metrics.cell_h) as usize,
        )
    }

    fn glyph(&mut self, c: char) -> Option<&Glyph> {
        let face = &self.face;
        let px = self.metrics.px;
        self.glyphs
            .entry(c)
            .or_insert_with(|| {
                if face.font.lookup_glyph_index(c) == 0 {
                    return None;
                }
                let (m, mut coverage) = face.font.rasterize(c, px);
                if face.native_px.is_some() {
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
            let (top, h) = m.span(BASELINE_DOT + 1);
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
            let missing = cell.text.chars().any(|c| self.glyph(c).is_none());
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
                let offsets: &[i32] = if cell.style.bold { &[0, 1] } else { &[0] };
                let pixel_font = self.face.native_px.is_some();
                for c in cell.text.chars() {
                    let g = self.glyph(c).expect("checked above");
                    for &dx in offsets {
                        let pen = Pen {
                            x: x + dx,
                            y,
                            fg,
                            bg,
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
        if cell.style.underline {
            let (top, h) = m.span(BASELINE_DOT + 1);
            canvas.fill(x, y + top, w, h, fg);
        }
        if cell.style.strike {
            let (top, h) = m.span(BASELINE_DOT - 3);
            canvas.fill(x, y + top, w, h, fg);
        }
    }
}

/// Cell height in physical pixels for a cell height in logical pixels, snapped
/// to a whole multiple of the font's 14-pixel grid so the pixel font is never
/// drawn at an in-between scale. Ties go to the smaller size.
pub fn physical_cell_height(logical: u32, scale_factor: f64) -> u32 {
    let grid = CELL_DOTS_H as u32;
    let multiple = logical as f64 / grid as f64 * scale_factor;
    let whole = (multiple - 1e-6).round().max(1.0) as u32;
    whole * grid
}

fn compute_metrics(face: &FontFace, cell_h: u32) -> Metrics {
    let cell_h = cell_h.max(CELL_DOTS_H as u32 / 2);
    let dot = cell_h as f32 / CELL_DOTS_H as f32;
    let mut m = Metrics {
        cell_w: 0,
        cell_h,
        dot,
        px: 0.0,
        baseline: 0,
    };
    m.cell_w = m.at(CELL_DOTS_W).max(1) as u32;
    m.baseline = m.at(BASELINE_DOT);
    match face.native_px {
        Some(native) => m.px = native,
        None => {
            // Outline fonts: fit ascent + descent into about 80% of the cell.
            let probe = 100.0;
            let lm = face
                .font
                .horizontal_line_metrics(probe)
                .expect("font has horizontal metrics");
            m.px = (cell_h as f32 * 0.8 * probe / (lm.ascent - lm.descent)).max(1.0);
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
}

/// Draw a pixel-font glyph: each of its pixels becomes one dot.
fn draw_dots(canvas: &mut Canvas, g: &Glyph, m: &Metrics, pen: Pen) {
    // Row of the glyph bitmap's top edge, counted in dots from the cell top.
    let top_dot = BASELINE_DOT - (g.ymin + g.height as i32);
    for gy in 0..g.height {
        let (py, ph) = m.span(top_dot + gy as i32);
        for gx in 0..g.width {
            if g.coverage[gy * g.width + gx] == 0 {
                continue;
            }
            let (px, pw) = m.span(g.xmin + gx as i32);
            canvas.fill(pen.x + px, pen.y + py, pw, ph, pen.fg);
        }
    }
}

/// Draw an outline-font glyph with its own smoothing, on the baseline.
fn draw_smooth(canvas: &mut Canvas, g: &Glyph, m: &Metrics, pen: Pen) {
    let top = pen.y + m.baseline - (g.ymin + g.height as i32);
    for gy in 0..g.height {
        for gx in 0..g.width {
            let a = g.coverage[gy * g.width + gx];
            if a > 0 {
                let px = pen.x + g.xmin + gx as i32;
                canvas.blend(px, top + gy as i32, pen.fg, pen.bg, a);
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
    fn whole_scales_have_even_dots() {
        for k in 1..=4 {
            let m = metrics(14 * k);
            assert!((0..14).all(|i| m.span(i).1 == k as i32));
        }
    }

    #[test]
    fn display_scaling_snaps_to_whole_multiples() {
        assert_eq!(physical_cell_height(28, 1.0), 28);
        assert_eq!(physical_cell_height(28, 1.25), 28); // 2.5x: tie goes smaller
        assert_eq!(physical_cell_height(28, 1.5), 42);
        assert_eq!(physical_cell_height(28, 2.0), 56);
        assert_eq!(physical_cell_height(14, 1.25), 14);
        assert_eq!(physical_cell_height(14, 0.5), 14);
    }

    #[test]
    fn departure_mono_is_drawn_without_smoothing() {
        let mut p = Painter::new(FontFace::departure_mono(), 28);
        let mut grid = Grid::new(3, 1);
        grid.put(0, 0, "a", 1, Default::default());
        grid.put(1, 0, "g", 1, Default::default());
        let m = p.metrics();
        let (w, h) = (3 * m.cell_w, m.cell_h);
        let mut buf = vec![0; (w * h) as usize];
        p.paint(&grid, &crate::theme::SAND, &mut buf, w, h);
        let sand = crate::theme::SAND;
        assert!(
            buf.iter()
                .all(|&px| px == sand.background || px == sand.text)
        );
        assert!(buf.contains(&sand.text));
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
