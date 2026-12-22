// No console window for release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod keys;
mod measure;
mod opacity;
mod render;

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;

use nib_core::disk::{ReadOnlyDisk, RealDisk};
use nib_core::time::Now;
use nib_core::{APP_NAME, App, Effect, Input, MouseKind};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::window::{Fullscreen, Window, WindowId};

use crate::keys::Mods;
use crate::render::{FontFace, Painter};
use nib_host::clock::Clock;
use nib_host::theme::Theme;
use nib_host::{config, theme};

const DEFAULT_WINDOW: (f64, f64) = (800.0, 480.0);

/// Events from other threads.
#[derive(Debug)]
enum UserEvent {
    /// The folder watcher saw a change to the open file.
    FileChanged,
    /// A file finished loading on a background thread.
    Loaded(Input),
}

struct Args {
    path: Option<PathBuf>,
    snapshot: Option<PathBuf>,
    size: (u32, u32),
    keys: String,
    /// Time typing in FILE without a window, and print the results.
    measure: bool,
}

fn parse_args() -> Result<Args, lexopt::Error> {
    use lexopt::prelude::*;
    let mut args = Args {
        path: None,
        snapshot: None,
        size: (DEFAULT_WINDOW.0 as u32, DEFAULT_WINDOW.1 as u32),
        keys: String::new(),
        measure: false,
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
            Long("measure") => args.measure = true,
            Long("help") | Short('h') => {
                println!(
                    "Usage: nib [FILE or FOLDER]\n       nib --snapshot OUT.png [--size 800x480] [--keys KEYS] [FILE]\n       nib --measure FILE"
                );
                std::process::exit(0);
            }
            Value(v) if args.path.is_none() => args.path = Some(v.into()),
            _ => return Err(arg.unexpected()),
        }
    }
    Ok(args)
}

fn main() -> ExitCode {
    attach_console();
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{APP_NAME}: {e}");
            return ExitCode::FAILURE;
        }
    };
    if args.measure {
        return match args.path.as_deref().map(measure::run) {
            Some(Ok(report)) => {
                println!("{report}");
                ExitCode::SUCCESS
            }
            Some(Err(e)) => {
                eprintln!("{APP_NAME}: {e}");
                ExitCode::FAILURE
            }
            None => {
                eprintln!("{APP_NAME}: --measure needs a file");
                ExitCode::FAILURE
            }
        };
    }
    if let Some(out) = &args.snapshot {
        // Snapshots never write anything and use default settings, so they
        // look the same on every machine.
        let mut app = App::new(Box::new(ReadOnlyDisk), None);
        app.start(args.path.clone(), Now::at(0));
        return match snapshot(app, out, args.size, &args.keys) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{APP_NAME}: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let clock = Clock::new();
    let mut app = App::new(Box::new(RealDisk), nib_host::data_dir());
    app.set_mac(cfg!(target_os = "macos"));
    app.set_async_loading(true);
    app.load_config(config::read().as_deref());
    let pending = app.start(args.path.clone(), clock.now());
    match run_window(app, clock, pending) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{APP_NAME}: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Render to a PNG without opening a window, at a display scale of 1.
fn snapshot(mut app: App, out: &Path, (w, h): (u32, u32), keys: &str) -> Result<(), String> {
    let now = Now::at(0);
    let mut painter = Painter::new(FontFace::departure_mono(), app.text_size());
    let mut colours = theme::SAND;
    let (cols, rows) = painter.grid_size(w, h);
    app.handle(Input::Resize { cols, rows }, now);
    for input in nib_core::parse_keys(keys)? {
        for effect in app.handle(input, now) {
            match effect {
                Effect::SetTextSize(px) => {
                    painter.set_cell_height(px);
                    let (cols, rows) = painter.grid_size(w, h);
                    app.handle(Input::Resize { cols, rows }, now);
                }
                Effect::SetFont(font) => {
                    painter = Painter::new(FontFace::new(font), app.text_size());
                    painter.set_italic(app.italic());
                    let (cols, rows) = painter.grid_size(w, h);
                    app.handle(Input::Resize { cols, rows }, now);
                }
                Effect::SetTheme(t) => colours = theme::for_choice(t),
                Effect::SetItalic(style) => painter.set_italic(style),
                _ => {}
            }
        }
    }
    let (cols, rows) = painter.grid_size(w, h);
    let grid = app.view(cols, rows);
    let mut buf = vec![0u32; (w * h) as usize];
    painter.paint(&grid, &colours, &mut buf, w, h);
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

fn run_window(app: App, clock: Clock, pending: Vec<Effect>) -> Result<(), String> {
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|e| e.to_string())?;
    // Sleep until something happens: no redraws or timers while idle.
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut painter = Painter::new(FontFace::new(app.font()), app.text_size());
    painter.set_italic(app.italic());
    let theme = theme::for_choice(app.theme());
    let blink = app.cursor_blink();
    let mut gui = Gui {
        app,
        clock,
        proxy: event_loop.create_proxy(),
        watcher: None,
        pending,
        painter,
        theme,
        window: None,
        surface: None,
        mods: ModifiersState::empty(),
        composing: false,
        clipboard: None,
        pointer: (0.0, 0.0),
        dragging: false,
        scroll_rest: 0.0,
        grid: (0, 0),
        error: None,
        blink,
        cursor_on: true,
        blink_from: std::time::Instant::now(),
        focused: true,
    };
    event_loop.run_app(&mut gui).map_err(|e| e.to_string())?;
    gui.error.map_or(Ok(()), Err)
}

type Surface = softbuffer::Surface<Rc<Window>, Rc<Window>>;

struct Gui {
    app: App,
    clock: Clock,
    proxy: EventLoopProxy<UserEvent>,
    watcher: Option<nib_host::watch::FileWatcher>,
    /// Effects from before the window existed.
    pending: Vec<Effect>,
    painter: Painter,
    theme: Theme,
    window: Option<Rc<Window>>,
    surface: Option<Surface>,
    mods: ModifiersState,
    /// The system clipboard, opened on first use.
    clipboard: Option<arboard::Clipboard>,
    /// Mouse position in physical pixels, and whether the left button is down.
    pointer: (f64, f64),
    dragging: bool,
    /// Part of a row scrolled by a touchpad, not yet sent.
    scroll_rest: f64,
    /// An IME composition is in progress; its keys are not typing.
    composing: bool,
    /// Grid size last sent to the app.
    grid: (usize, usize),
    error: Option<String>,
    /// The cursor blinks (a setting), is showing now, and when it last
    /// started showing.
    blink: bool,
    cursor_on: bool,
    blink_from: std::time::Instant,
    focused: bool,
}

impl Gui {
    /// Blinking: the cursor shows for half a second, then hides for half a
    /// second, starting over after each key.
    const BLINK: std::time::Duration = std::time::Duration::from_millis(530);

    fn blinking(&self) -> bool {
        self.blink && self.focused
    }

    fn restart_blink(&mut self) {
        self.cursor_on = true;
        self.blink_from = std::time::Instant::now();
    }

    /// When the cursor next shows or hides.
    fn next_blink(&self) -> Option<std::time::Instant> {
        if !self.blinking() {
            return None;
        }
        let since = self.blink_from.elapsed().as_millis() / Self::BLINK.as_millis();
        Some(self.blink_from + Self::BLINK * (since as u32 + 1))
    }

    /// Remember the window's place (not while maximised or full screen,
    /// which keep the last normal place).
    fn save_place(&mut self) {
        let Some(w) = &self.window else { return };
        let maximized = w.is_maximized();
        let mut place = self
            .app
            .window_place()
            .unwrap_or(nib_core::state::WindowPlace {
                x: 0,
                y: 0,
                width: DEFAULT_WINDOW.0,
                height: DEFAULT_WINDOW.1,
                maximized,
            });
        place.maximized = maximized;
        if !maximized && w.fullscreen().is_none() {
            if let Ok(pos) = w.outer_position() {
                place.x = pos.x;
                place.y = pos.y;
            }
            let size = w.inner_size().to_logical::<f64>(w.scale_factor());
            place.width = size.width;
            place.height = size.height;
        }
        self.app.set_window_place(place);
    }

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
            let now = self.clock.now();
            self.app.handle(
                Input::Resize {
                    cols: grid.0,
                    rows: grid.1,
                },
                now,
            );
        }
    }

    fn clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            match arboard::Clipboard::new() {
                Ok(c) => self.clipboard = Some(c),
                Err(e) => eprintln!("{APP_NAME}: no clipboard: {e}"),
            }
        }
        self.clipboard.as_mut()
    }

    fn send_mouse(&mut self, kind: MouseKind, event_loop: &ActiveEventLoop) {
        let Some(window) = &self.window else { return };
        let size = window.inner_size();
        let (col, row) = self
            .painter
            .cell_at(self.pointer, self.grid, (size.width, size.height));
        let shift = self.mods.shift_key();
        self.send(
            Input::Mouse {
                kind,
                col,
                row,
                shift,
            },
            event_loop,
        );
    }

    fn send(&mut self, input: Input, event_loop: &ActiveEventLoop) {
        let effects = self.app.handle(input, self.clock.now());
        self.apply(effects, event_loop);
    }

    /// Watch the folder holding `path` (not following links), reporting
    /// changes to that one file.
    fn watch(&mut self, path: Option<PathBuf>) {
        self.watcher = None;
        let Some(path) = path else { return };
        let proxy = self.proxy.clone();
        self.watcher = nib_host::watch::watch_file(&path, move || {
            let _ = proxy.send_event(UserEvent::FileChanged);
        });
    }

    fn apply(&mut self, effects: Vec<Effect>, event_loop: &ActiveEventLoop) {
        for effect in effects {
            match effect {
                Effect::Quit => event_loop.exit(),
                Effect::WatchFile(p) => self.watch(p),
                Effect::SetClipboard(text) => {
                    if let Some(c) = self.clipboard() {
                        let _ = c.set_text(text);
                    }
                }
                Effect::Load { id, path } => {
                    // Read off the UI thread: online-only OneDrive files may
                    // need downloading first.
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let result = nib_core::app::load_file(&path);
                        let _ =
                            proxy.send_event(UserEvent::Loaded(Input::Loaded { id, path, result }));
                    });
                }
                Effect::PickFolder => {
                    let mut dialog = rfd::FileDialog::new().set_title("Choose your writing folder");
                    if let Some(p) = self.app.path().and_then(Path::parent) {
                        dialog = dialog.set_directory(p);
                    }
                    let path = dialog.pick_folder();
                    self.send(Input::FolderPicked(path), event_loop);
                }
                Effect::ReadClipboard => {
                    let text = self.clipboard().and_then(|c| c.get_text().ok());
                    if let Some(t) = text.filter(|t| !t.is_empty()) {
                        self.send(Input::Paste(t), event_loop);
                    }
                }
                Effect::WriteConfig {
                    text,
                    keep_broken_copy,
                } => {
                    if let Err(e) = config::write(&text, keep_broken_copy) {
                        eprintln!("{APP_NAME}: could not save settings: {e}");
                    }
                }
                window_effect => {
                    let Some(window) = self.window.clone() else {
                        continue;
                    };
                    match window_effect {
                        Effect::Redraw => window.request_redraw(),
                        Effect::SetTitle(t) => window.set_title(&t),
                        Effect::ToggleFullscreen => {
                            let fs = window
                                .fullscreen()
                                .is_none()
                                .then_some(Fullscreen::Borderless(None));
                            window.set_fullscreen(fs);
                            opacity::after_style_change(&window, self.app.opacity());
                        }
                        Effect::SetTheme(t) => {
                            self.theme = theme::for_choice(t);
                            window.request_redraw();
                        }
                        Effect::SetFont(font) => {
                            let h = self.cell_height(&window);
                            self.painter = Painter::new(FontFace::new(font), h);
                            self.painter.set_italic(self.app.italic());
                            self.sync_grid();
                            window.request_redraw();
                        }
                        Effect::SetItalic(style) => {
                            self.painter.set_italic(style);
                            window.request_redraw();
                        }
                        Effect::SetOpacity(percent) => opacity::set(&window, percent),
                        Effect::SetAlwaysOnTop(on) => {
                            window.set_window_level(window_level(on));
                            opacity::after_style_change(&window, self.app.opacity());
                        }
                        Effect::SetCursorBlink(on) => {
                            self.blink = on;
                            self.restart_blink();
                            window.request_redraw();
                        }
                        Effect::SetTextSize(_) => {
                            let h = self.cell_height(&window);
                            self.painter.set_cell_height(h);
                            self.sync_grid();
                            window.request_redraw();
                        }
                        _ => {}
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
        let mut grid = self.app.view(self.grid.0, self.grid.1);
        if !self.cursor_on {
            grid.cursor = None;
        }
        let Some(surface) = &mut self.surface else {
            return Ok(());
        };
        let mut buffer = surface.buffer_mut().map_err(|e| e.to_string())?;
        self.painter
            .paint(&grid, &self.theme, &mut buffer, size.width, size.height);
        buffer.present().map_err(|e| e.to_string())
    }
}

impl ApplicationHandler<UserEvent> for Gui {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mut attrs = Window::default_attributes()
            .with_title(self.app.title())
            .with_inner_size(LogicalSize::new(DEFAULT_WINDOW.0, DEFAULT_WINDOW.1))
            .with_min_inner_size(LogicalSize::new(200.0, 120.0))
            .with_window_icon(window_icon())
            .with_window_level(window_level(self.app.always_on_top()));
        // Reopen where it was, if that place is still on a connected screen.
        if let Some(p) = self.app.window_place() {
            attrs = attrs
                .with_inner_size(LogicalSize::new(p.width.max(200.0), p.height.max(120.0)))
                .with_maximized(p.maximized);
            let visible = event_loop.available_monitors().any(|m| {
                let (mp, ms) = (m.position(), m.size());
                // At least the top-left corner and some of the title bar.
                p.x + 40 >= mp.x
                    && p.y >= mp.y
                    && p.x + 40 < mp.x + ms.width as i32
                    && p.y + 20 < mp.y + ms.height as i32
            });
            if visible {
                attrs = attrs.with_position(winit::dpi::PhysicalPosition::new(p.x, p.y));
            }
        }
        let result = (|| {
            let window = Rc::new(event_loop.create_window(attrs).map_err(|e| e.to_string())?);
            let context = softbuffer::Context::new(window.clone()).map_err(|e| e.to_string())?;
            let surface = Surface::new(&context, window.clone()).map_err(|e| e.to_string())?;
            Ok::<_, String>((window, surface))
        })();
        match result {
            Ok((window, surface)) => {
                window.set_ime_allowed(true);
                if self.app.opacity() < 100 {
                    opacity::set(&window, self.app.opacity());
                }
                let h = self.cell_height(&window);
                self.painter.set_cell_height(h);
                self.window = Some(window.clone());
                self.surface = Some(surface);
                self.sync_grid();
                let pending = std::mem::take(&mut self.pending);
                self.apply(pending, event_loop);
                window.request_redraw();
            }
            Err(e) => {
                self.error = Some(format!("Could not open a window: {e}"));
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::FileChanged => self.send(Input::FileChanged, event_loop),
            UserEvent::Loaded(input) => self.send(input, event_loop),
        }
    }

    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause {
            if self.blinking() {
                let phase = self.blink_from.elapsed().as_millis() / Self::BLINK.as_millis();
                let on = phase.is_multiple_of(2);
                if on != self.cursor_on {
                    self.cursor_on = on;
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            if self
                .app
                .next_deadline()
                .is_some_and(|ms| std::time::Instant::now() >= self.clock.instant(ms))
            {
                self.send(Input::Tick, event_loop);
            }
        }
    }

    /// Sleep until the app's next deadline (autosave, recovery copy, clock)
    /// or the cursor's next blink, or until an event if there is neither.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let app = self.app.next_deadline().map(|ms| self.clock.instant(ms));
        let next = match (app, self.next_blink()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let flow = match next {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        };
        event_loop.set_control_flow(flow);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.send(Input::CloseRequested, event_loop),
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                self.restart_blink();
                self.send(Input::Focus(focused), event_loop);
            }
            WindowEvent::Moved(_) => self.save_place(),
            WindowEvent::Resized(_) => {
                self.save_place();
                self.sync_grid();
                if let Some(w) = &self.window {
                    opacity::after_style_change(w, self.app.opacity());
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
                    self.restart_blink();
                    self.send(input, event_loop);
                }
            }
            WindowEvent::Ime(ime) => match ime {
                Ime::Preedit(text, _) => self.composing = !text.is_empty(),
                Ime::Commit(text) => {
                    self.restart_blink();
                    self.composing = false;
                    self.send(Input::Text(text), event_loop);
                }
                Ime::Enabled | Ime::Disabled => self.composing = false,
            },
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(w) = &self.window {
                    w.set_cursor_visible(true);
                }
                self.pointer = (position.x, position.y);
                if self.dragging {
                    self.send_mouse(MouseKind::Drag, event_loop);
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let kind = if state == ElementState::Pressed {
                    MouseKind::Down
                } else {
                    MouseKind::Up
                };
                self.dragging = kind == MouseKind::Down;
                self.send_mouse(kind, event_loop);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let rows = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y as f64 * 3.0,
                    MouseScrollDelta::PixelDelta(p) => -p.y / self.painter.cell_height() as f64,
                };
                // Keep fractions from touchpads until they add up to a row.
                self.scroll_rest += rows;
                let whole = self.scroll_rest.trunc();
                self.scroll_rest -= whole;
                if whole != 0.0 {
                    self.send(Input::Scroll(whole as isize), event_loop);
                }
            }
            _ => {}
        }
    }
}

/// Above other windows, or not (the "Always on top" setting).
fn window_level(on_top: bool) -> winit::window::WindowLevel {
    if on_top {
        winit::window::WindowLevel::AlwaysOnTop
    } else {
        winit::window::WindowLevel::Normal
    }
}

/// The icon for the title bar and taskbar (Windows and Linux; macOS takes
/// it from the app bundle).
fn window_icon() -> Option<winit::window::Icon> {
    const PNG: &[u8] = include_bytes!("../../../packaging/icons/nib-64.png");
    let mut reader = png::Decoder::new(std::io::Cursor::new(PNG))
        .read_info()
        .ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba {
        return None;
    }
    buf.truncate(info.buffer_size());
    winit::window::Icon::from_rgba(buf, info.width, info.height).ok()
}

/// Release builds on Windows have no console of their own. When started from
/// one (for --help, --snapshot or --measure), write to it.
#[cfg(all(windows, not(debug_assertions)))]
fn attach_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    // SAFETY: AttachConsole has no preconditions; failure (no parent console,
    // as when started from Explorer) is harmless.
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(all(windows, not(debug_assertions))))]
fn attach_console() {}

#[cfg(test)]
mod tests {
    #[test]
    fn the_window_icon_decodes() {
        let icon = super::window_icon();
        assert!(icon.is_some());
    }
}
