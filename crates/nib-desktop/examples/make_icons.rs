//! Draws Nib's icon, a pen nib on the Sand theme's colours, and writes the
//! files the packages need:
//!
//! ```text
//! cargo run -p nib-desktop --example make_icons -- packaging/icons
//! ```
//!
//! - `nib-<size>.png` for 16 to 1024 pixels (Linux, and the window icon)
//! - `nib.ico` (Windows installers and shortcuts)
//! - `nib.icns` (the macOS app)
//!
//! The output is committed; run this again only to change the icon.

use std::path::{Path, PathBuf};

/// Sand's background and text colours (see `nib-host/src/theme.rs`).
const PAPER: [u8; 3] = [0xCD, 0xBE, 0x9E];
const INK: [u8; 3] = [0x3A, 0x2E, 0x22];

const SIZES: [u32; 8] = [16, 32, 48, 64, 128, 256, 512, 1024];

/// The nib's outline, in units of the icon's width: shoulders at the top,
/// tapering to the tip.
const NIB: [(f64, f64); 7] = [
    (0.50, 0.88),
    (0.27, 0.50),
    (0.27, 0.34),
    (0.36, 0.20),
    (0.64, 0.20),
    (0.73, 0.34),
    (0.73, 0.50),
];

fn inside_polygon(x: f64, y: f64, poly: &[(f64, f64)]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Inside the rounded square that holds the icon.
fn inside_tile(x: f64, y: f64) -> bool {
    const M: f64 = 0.04; // margin
    const R: f64 = 0.20; // corner radius
    if !(M..=1.0 - M).contains(&x) || !(M..=1.0 - M).contains(&y) {
        return false;
    }
    let cx = x.clamp(M + R, 1.0 - M - R);
    let cy = y.clamp(M + R, 1.0 - M - R);
    (x - cx).powi(2) + (y - cy).powi(2) <= R * R
}

/// Ink: the nib, less its breather hole and the slit down to the tip.
fn inked(x: f64, y: f64, size: u32) -> bool {
    if !inside_polygon(x, y, &NIB) {
        return false;
    }
    // Small icons leave out the hole and slit, which would only blur.
    if size < 32 {
        return true;
    }
    let hole = (x - 0.5).powi(2) + (y - 0.47).powi(2) <= 0.055f64.powi(2);
    let slit = (x - 0.5).abs() <= 0.014 && y >= 0.47;
    !(hole || slit)
}

/// RGBA pixels for one size, 8x8 samples a pixel for smooth edges.
fn draw(size: u32) -> Vec<u8> {
    const S: u32 = 8;
    let mut px = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for pxi in 0..size {
            let (mut tile, mut ink) = (0u32, 0u32);
            for sy in 0..S {
                for sx in 0..S {
                    let x = (pxi as f64 + (sx as f64 + 0.5) / S as f64) / size as f64;
                    let y = (py as f64 + (sy as f64 + 0.5) / S as f64) / size as f64;
                    if inside_tile(x, y) {
                        tile += 1;
                        if inked(x, y, size) {
                            ink += 1;
                        }
                    }
                }
            }
            let n = S * S;
            let alpha = tile * 255 / n;
            // Colour over the tile only, so edges do not darken.
            let mix = |p: u8, i: u8| -> u8 {
                (p as u32 * (tile - ink) + i as u32 * ink)
                    .checked_div(tile)
                    .unwrap_or(0) as u8
            };
            px.extend_from_slice(&[
                mix(PAPER[0], INK[0]),
                mix(PAPER[1], INK[1]),
                mix(PAPER[2], INK[2]),
                alpha as u8,
            ]);
        }
    }
    px
}

fn png_bytes(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, size, size);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().expect("png header");
    w.write_image_data(rgba).expect("png data");
    w.finish().expect("png end");
    out
}

/// An .ico holding PNG images (Windows Vista and later read these).
fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, data) in images {
        let side = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in images {
        out.extend_from_slice(data);
    }
    out
}

/// An .icns holding PNG images.
fn icns(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (size, data) in images {
        let kind: &[u8; 4] = match size {
            16 => b"icp4",
            32 => b"icp5",
            64 => b"icp6",
            128 => b"ic07",
            256 => b"ic08",
            512 => b"ic09",
            1024 => b"ic10",
            _ => continue,
        };
        body.extend_from_slice(kind);
        body.extend_from_slice(&(8 + data.len() as u32).to_be_bytes());
        body.extend_from_slice(data);
    }
    let mut out = b"icns".to_vec();
    out.extend_from_slice(&(8 + body.len() as u32).to_be_bytes());
    out.extend(body);
    out
}

fn write(dir: &Path, name: &str, bytes: &[u8]) {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    println!("wrote {}", path.display());
}

fn main() {
    let dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "packaging/icons".into()),
    );
    std::fs::create_dir_all(&dir).expect("output folder");
    let mut pngs = Vec::new();
    for size in SIZES {
        let data = png_bytes(size, &draw(size));
        write(&dir, &format!("nib-{size}.png"), &data);
        pngs.push((size, data));
    }
    let pick = |sizes: &[u32]| -> Vec<(u32, Vec<u8>)> {
        pngs.iter()
            .filter(|(s, _)| sizes.contains(s))
            .cloned()
            .collect()
    };
    write(&dir, "nib.ico", &ico(&pick(&[16, 32, 48, 64, 256])));
    write(
        &dir,
        "nib.icns",
        &icns(&pick(&[16, 32, 64, 128, 256, 512, 1024])),
    );
}
