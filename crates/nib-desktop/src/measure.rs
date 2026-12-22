//! `nib --measure FILE`: time what happens on each key press (the core's
//! work, building the grid and painting the pixels) on a real file, without
//! a window. The spec's target is under 16 ms per key on a 1 MB file.

use std::path::Path;
use std::time::{Duration, Instant};

use nib_core::disk::ReadOnlyDisk;
use nib_core::time::Now;
use nib_core::{App, Input, parse_keys};

use crate::render::{FontFace, Painter};
use nib_host::theme;

const SIZE: (u32, u32) = (800, 480);

pub fn run(path: &Path) -> Result<String, String> {
    let bytes = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    let started = Instant::now();
    let mut app = App::new(Box::new(ReadOnlyDisk), None);
    let mut painter = Painter::new(FontFace::departure_mono(), app.text_size());
    let (cols, rows) = painter.grid_size(SIZE.0, SIZE.1);
    app.handle(Input::Resize { cols, rows }, Now::at(0));
    app.start(Some(path.to_path_buf()), Now::at(0));
    let mut buf = vec![0u32; (SIZE.0 * SIZE.1) as usize];
    let grid = app.view(cols, rows);
    painter.paint(&grid, &theme::SAND, &mut buf, SIZE.0, SIZE.1);
    let open = started.elapsed();

    let mut report = format!(
        "{}: {:.1} KB\nopen and first frame: {:.1} ms\n",
        path.display(),
        bytes as f64 / 1024.0,
        ms(open)
    );
    // Jump to the middle, then type, move, and edit as a writer would.
    let middle = format!("<C-Home>{}", "<PgDn>".repeat(200));
    let script = "The boats had gone. <Enter>- a list item<Enter>more<BS><BS><Down><Down><Up><C-Right><C-Left><End><Home>**bold** <C-z><C-y>";
    let mut t = 0u64;
    let mut step = |app: &mut App, painter: &mut Painter, keys: &str, label: &str| -> String {
        let mut times = Vec::new();
        for input in parse_keys(keys).unwrap_or_default() {
            t += 50;
            let start = Instant::now();
            app.handle(input, Now::at(t));
            let grid = app.view(cols, rows);
            painter.paint(&grid, &theme::SAND, &mut buf, SIZE.0, SIZE.1);
            times.push(start.elapsed());
        }
        summary(label, &mut times)
    };
    report += &step(&mut app, &mut painter, &middle, "page down x200");
    report += &step(&mut app, &mut painter, script, "typing and editing");
    report += &step(
        &mut app,
        &mut painter,
        "<C-S-Space>",
        "status bar on (counts words)",
    );
    report += &step(&mut app, &mut painter, script, "typing with the status bar");
    report += &step(&mut app, &mut painter, "<C-End>", "jump to the end");
    report += &step(&mut app, &mut painter, "x", "type at the end");
    report += &step(&mut app, &mut painter, "<C-Home>", "jump to the start");
    report += &step(&mut app, &mut painter, "y", "type at the start");
    Ok(report)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn summary(label: &str, times: &mut [Duration]) -> String {
    if times.is_empty() {
        return String::new();
    }
    times.sort();
    let avg = times.iter().map(|d| ms(*d)).sum::<f64>() / times.len() as f64;
    let p95 = times[(times.len() * 95 / 100).min(times.len() - 1)];
    format!(
        "{label}: {} keys, average {:.2} ms, 95% under {:.2} ms, slowest {:.2} ms\n",
        times.len(),
        avg,
        ms(p95),
        ms(*times.last().unwrap())
    )
}
