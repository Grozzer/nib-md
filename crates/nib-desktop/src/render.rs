//! Paints a core [`Grid`] into a pixel buffer.

use std::collections::HashMap;

use fontdue::{Font, FontSettings};
use nib_core::{Cell, Grid};

use crate::theme::{Theme, mix};

/// A bundled monospace font.
pub struct FontFace {
    font: Font,
    /// For a pixel font: the size its pixels are designed for. It is drawn only
    /// at whole multiples of this size, without smoothing.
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Metrics {
    pub cell_w: u32,
    pub cell_h: u32,
    /// Size of one font pixel (pixel fonts), or 1.
    pub scale: u32,
    /// Font size the glyphs are rasterised at.
    pub px: u32,
    /// Distance from the top of a cell to the baseline.
    pub baseline: u32,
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
            self.metrics = m;
            self.glyphs.clear();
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
        let px = self.metrics.px as f32;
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
            let thick = m.scale.max(2) as i32;
            let top = y + (m.baseline + m.scale) as i32;
            canvas.fill(x, top, m.cell_w as i32, thick, theme.text);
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
        let baseline = y + m.baseline as i32;
        if !cell.text.is_empty() {
            // Draw every char of the grapheme at the same origin, so combining
            // marks land on their base letter. Any missing char gives a box.
            let missing = cell.text.chars().any(|c| self.glyph(c).is_none());
            if missing {
                let s = m.scale as i32;
                canvas.outline(x + s, y + s, w - 2 * s, m.cell_h as i32 - 2 * s, s, fg);
            } else {
                let offsets: &[i32] = if cell.style.bold { &[0, 1] } else { &[0] };
                for c in cell.text.chars() {
                    let pixel_font = self.face.native_px.is_some();
                    let g = self.glyph(c).expect("checked above");
                    for &dx in offsets {
                        draw_glyph(
                            canvas,
                            g,
                            x + dx,
                            baseline,
                            m.scale as i32,
                            pixel_font,
                            fg,
                            bg,
                        );
                    }
                }
            }
        }
        let s = m.scale as i32;
        if cell.style.underline {
            canvas.fill(x, baseline + s, w, s, fg);
        }
        if cell.style.strike {
            canvas.fill(x, baseline - 3 * s, w, s, fg);
        }
    }
}

fn compute_metrics(face: &FontFace, cell_h: u32) -> Metrics {
    let cell_h = cell_h.max(1);
    match face.native_px {
        Some(native) => {
            let lm = face
                .font
                .horizontal_line_metrics(native)
                .expect("font has horizontal metrics");
            let glyph_h = (lm.ascent - lm.descent).round() as u32;
            let advance = face.font.metrics('M', native).advance_width.round() as u32;
            let scale = (cell_h / glyph_h).max(1);
            let cell_h = cell_h.max(glyph_h * scale);
            let pad = (cell_h - glyph_h * scale) / 2;
            Metrics {
                cell_w: advance * scale,
                cell_h,
                scale,
                px: native as u32,
                baseline: pad + lm.ascent.round() as u32 * scale,
            }
        }
        None => {
            // Outline fonts: fit ascent + descent into about 80% of the cell.
            let probe = 100.0;
            let lm = face
                .font
                .horizontal_line_metrics(probe)
                .expect("font has horizontal metrics");
            let px = (cell_h as f32 * 0.8 * probe / (lm.ascent - lm.descent))
                .floor()
                .max(1.0);
            let lm = face
                .font
                .horizontal_line_metrics(px)
                .expect("font has horizontal metrics");
            let advance = face.font.metrics('M', px).advance_width.round().max(1.0) as u32;
            let glyph_h = (lm.ascent - lm.descent).round() as u32;
            let pad = cell_h.saturating_sub(glyph_h) / 2;
            Metrics {
                cell_w: advance,
                cell_h,
                scale: (cell_h / 24).max(1),
                px: px as u32,
                baseline: pad + lm.ascent.round() as u32,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_glyph(
    canvas: &mut Canvas,
    g: &Glyph,
    x: i32,
    baseline: i32,
    scale: i32,
    pixel_font: bool,
    fg: u32,
    bg: u32,
) {
    let top = baseline - (g.ymin + g.height as i32) * scale;
    for gy in 0..g.height {
        for gx in 0..g.width {
            let a = g.coverage[gy * g.width + gx];
            if a == 0 {
                continue;
            }
            let px = x + (g.xmin + gx as i32) * scale;
            let py = top + gy as i32 * scale;
            if pixel_font {
                canvas.fill(px, py, scale, scale, fg);
            } else {
                canvas.blend(px, py, fg, bg, a);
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

    #[test]
    fn pixel_font_scales_by_whole_numbers() {
        let face = FontFace::departure_mono;
        let m = |h| compute_metrics(&face(), h);
        // Departure Mono is 7 x 14 pixels at its native 11 px.
        assert_eq!((m(14).cell_w, m(14).scale), (7, 1));
        assert_eq!((m(20).cell_w, m(20).scale), (7, 1));
        assert_eq!((m(28).cell_w, m(28).scale), (14, 2));
        assert_eq!((m(48).cell_w, m(48).scale), (21, 3));
        assert_eq!(m(20).cell_h, 20);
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
