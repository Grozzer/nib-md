// No console window for release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod config;
mod keys;
mod render;
mod theme;

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;

use nib_core::{APP_NAME, App, Effect, Input};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Ime, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::ModifiersState;
use winit::window::{Fullscreen, Window, WindowId};

use crate::keys::Mods;
use crate::render::{FontFace, Painter};
use crate::theme::Theme;

const DEFAULT_WINDOW: (f64, f64) = (800.0, 480.0);

struct Args {
    path: Option<PathBuf>,
    snapshot: Option<PathBuf>,
    size: (u32, u32),
    keys: String,
}

fn parse_args() -> Result<Args, lexopt::Error> {
    use lexopt::prelude::*;
    let mut args = Args {
        path: None,
        snapshot: None,
        size: (DEFAULT_WINDOW.0 as u32, DEFAULT_WINDOW.1 as u32),
        keys: String::new(),
    };
    let mut parser = lexopt::Parser::from_env();
    while let Some(arg) = parser.next()? {
        match arg {
            Long("snapshot") => args.snapshot = Some(parser.value()?.into()),
            Long("size") => {
                let v: String = parser.value()?.parse()?;
                let (w, h) = v
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                    .ok_or_else(|| {
                        format!("--size wants WIDTHxHEIGHT, such as 800x480, not '{v}'")
                    })?;
                args.size = (w, h);
            }
            Long("keys") => args.keys = parser.value()?.parse()?,
            Long("help") | Short('h') => {
                println!(
                    "Usage: nib [FILE]\n       nib --snapshot OUT.png [--size 800x480] [--keys KEYS] [FILE]"
                );
                std::process::exit(0);
            }
            Value(v) if args.path.is_none() => args.path = Some(v.into()),
            _ => return Err(arg.unexpected()),
        }
    }
    Ok(args)
}

/// Load the file named on the command line into the app. A path that does not
/// exist yet opens as an empty document with that name.
fn open_path(app: &mut App, path: Option<&Path>) -> Result<(), String> {
    let Some(path) = path else {
        return Ok(());
    };
    if path.is_dir() {
        return Err(format!(
            "{} is a folder; opening folders is not built yet.",
            path.display()
        ));
    }
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(format!("Could not open {}: {e}", path.display())),
    };
    app.open_bytes(Some(path.to_path_buf()), &bytes);
    Ok(())
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{APP_NAME}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut app = App::new();
    if let Err(e) = open_path(&mut app, args.path.as_deref()) {
        eprintln!("{APP_NAME}: {e}");
        return ExitCode::FAILURE;
    }
    if let Some(out) = &args.snapshot {
        return match snapshot(app, out, args.size, &args.keys) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{APP_NAME}: {e}");
                ExitCode::FAILURE
            }
        };
    }
    // Snapshots use default settings so they look the same on every machine.
    let config = config::read();
    app.load_config(config.as_deref());
    match run_window(app) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{APP_NAME}: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Render to a PNG without opening a window, at a display scale of 1.
fn snapshot(mut app: App, out: &Path, (w, h): (u32, u32), keys: &str) -> Result<(), String> {
    let mut painter = Painter::new(FontFace::departure_mono(), app.text_size());
    let (cols, rows) = painter.grid_size(w, h);
    app.handle(Input::Resize { cols, rows });
    for input in nib_core::parse_keys(keys)? {
        for effect in app.handle(input) {
            if let Effect::SetTextSize(px) = effect {
                painter.set_cell_height(px);
                let (cols, rows) = painter.grid_size(w, h);
                app.handle(Input::Resize { cols, rows });
            }
        }
    }
    let (cols, rows) = painter.grid_size(w, h);
    let grid = app.view(cols, rows);
    let mut buf = vec![0u32; (w * h) as usize];
    painter.paint(&grid, &theme::SAND, &mut buf, w, h);
    let rgb: Vec<u8> = buf
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
        .collect();
    let file = std::fs::File::create(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .and_then(|mut wr| wr.write_image_data(&rgb))
        .map_err(|e| format!("{}: {e}", out.display()))
}

fn run_window(app: App) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    // Sleep until something happens: no redraws or timers while idle.
    event_loop.set_control_flow(ControlFlow::Wait);
    let painter = Painter::new(FontFace::departure_mono(), app.text_size());
    let mut gui = Gui {
        app,
        painter,
        theme: theme::SAND,
        window: None,
        surface: None,
        mods: ModifiersState::empty(),
        composing: false,
        grid: (0, 0),
        error: None,
    };
    event_loop.run_app(&mut gui).map_err(|e| e.to_string())?;
    gui.error.map_or(Ok(()), Err)
}

type Surface = softbuffer::Surface<Rc<Window>, Rc<Window>>;

struct Gui {
    app: App,
    painter: Painter,
    theme: Theme,
    window: Option<Rc<Window>>,
    surface: Option<Surface>,
    mods: ModifiersState,
    /// An IME composition is in progress; its keys are not typing.
    composing: bool,
    /// Grid size last sent to the app.
    grid: (usize, usize),
    error: Option<String>,
}

impl Gui {
    fn cell_height(&self, window: &Window) -> u32 {
        render::physical_cell_height(self.app.text_size(), window.scale_factor())
    }

    /// Recompute the grid from the window size and tell the app if it changed.
    fn sync_grid(&mut self) {
        let Some(window) = &self.window else { return };
        let size = window.inner_size();
        let grid = self.painter.grid_size(size.width, size.height);
        if grid != self.grid {
            self.grid = grid;
            self.app.handle(Input::Resize {
                cols: grid.0,
                rows: grid.1,
            });
        }
    }

    fn send(&mut self, input: Input, event_loop: &ActiveEventLoop) {
        let effects = self.app.handle(input);
        self.apply(effects, event_loop);
    }

    fn apply(&mut self, effects: Vec<Effect>, event_loop: &ActiveEventLoop) {
        let Some(window) = self.window.clone() else {
            return;
        };
        for effect in effects {
            match effect {
                Effect::Redraw => window.request_redraw(),
                Effect::Quit => event_loop.exit(),
                Effect::SetTitle(t) => window.set_title(&t),
                Effect::ToggleFullscreen => {
                    let fs = window
                        .fullscreen()
                        .is_none()
                        .then_some(Fullscreen::Borderless(None));
                    window.set_fullscreen(fs);
                }
                Effect::SetTextSize(_) => {
                    let h = self.cell_height(&window);
                    self.painter.set_cell_height(h);
                    self.sync_grid();
                    window.request_redraw();
                }
                Effect::WriteConfig {
                    text,
                    keep_broken_copy,
                } => {
                    if let Err(e) = config::write(&text, keep_broken_copy) {
                        eprintln!("{APP_NAME}: could not save settings: {e}");
                    }
                }
            }
        }
    }

    fn redraw(&mut self) -> Result<(), String> {
        let (Some(window), Some(surface)) = (&self.window, &mut self.surface) else {
            return Ok(());
        };
        let size = window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Ok(());
        };
        surface.resize(w, h).map_err(|e| e.to_string())?;
        self.sync_grid();
        let grid = self.app.view(self.grid.0, self.grid.1);
        let Some(surface) = &mut self.surface else {
            return Ok(());
        };
        let mut buffer = surface.buffer_mut().map_err(|e| e.to_string())?;
        self.painter
            .paint(&grid, &self.theme, &mut buffer, size.width, size.height);
        buffer.present().map_err(|e| e.to_string())
    }
}

impl ApplicationHandler for Gui {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(self.app.title())
            .with_inner_size(LogicalSize::new(DEFAULT_WINDOW.0, DEFAULT_WINDOW.1))
            .with_min_inner_size(LogicalSize::new(200.0, 120.0));
        let result = (|| {
            let window = Rc::new(event_loop.create_window(attrs).map_err(|e| e.to_string())?);
            let context = softbuffer::Context::new(window.clone()).map_err(|e| e.to_string())?;
            let surface = Surface::new(&context, window.clone()).map_err(|e| e.to_string())?;
            Ok::<_, String>((window, surface))
        })();
        match result {
            Ok((window, surface)) => {
                window.set_ime_allowed(true);
                let h = self.cell_height(&window);
                self.painter.set_cell_height(h);
                self.window = Some(window.clone());
                self.surface = Some(surface);
                self.sync_grid();
                window.request_redraw();
            }
            Err(e) => {
                self.error = Some(format!("Could not open a window: {e}"));
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) => {
                self.sync_grid();
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(w) = self.window.clone() {
                    let h = self.cell_height(&w);
                    self.painter.set_cell_height(h);
                    self.sync_grid();
                    w.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.redraw() {
                    self.error = Some(format!("Could not draw the window: {e}"));
                    event_loop.exit();
                }
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state != ElementState::Pressed || self.composing {
                    return;
                }
                let mods = Mods {
                    ctrl: self.mods.control_key(),
                    shift: self.mods.shift_key(),
                    alt: self.mods.alt_key(),
                    logo: self.mods.super_key(),
                };
                let mac = cfg!(target_os = "macos");
                if let Some(input) =
                    keys::translate(&event.logical_key, event.text.as_deref(), mods, mac)
                {
                    if let Some(w) = &self.window {
                        w.set_cursor_visible(false);
                    }
                    self.send(input, event_loop);
                }
            }
            WindowEvent::Ime(ime) => match ime {
                Ime::Preedit(text, _) => self.composing = !text.is_empty(),
                Ime::Commit(text) => {
                    self.composing = false;
                    self.send(Input::Text(text), event_loop);
                }
                Ime::Enabled | Ime::Disabled => self.composing = false,
            },
            WindowEvent::CursorMoved { .. } => {
                if let Some(w) = &self.window {
                    w.set_cursor_visible(true);
                }
            }
            _ => {}
        }
    }
}
