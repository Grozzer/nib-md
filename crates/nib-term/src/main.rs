//! Nib in a terminal: the same editor as the window (`nib-core`), drawn with
//! escape codes. For a Raspberry Pi with no desktop, or writing over SSH.
//!
//! One thread reads the terminal; file loads and the file watcher run on
//! others. Everything arrives on one channel, and the main loop sleeps on it
//! until the next event or the core's next deadline, so an idle Nib uses no
//! CPU.

mod keys;
mod paint;

use std::io::{self, BufWriter, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};

use crossterm::event::{
    self, DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableFocusChange, EnableMouseCapture, Event, KeyboardEnhancementFlags, MouseButton,
    MouseEventKind, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::style::{Attribute, SetAttribute};
use crossterm::{cursor, execute, queue, terminal};
use nib_core::disk::RealDisk;
use nib_core::{APP_NAME, App, Effect, Input, MouseKind};
use nib_host::clock::Clock;
use nib_host::watch::FileWatcher;
use nib_host::{config, theme};

use crate::paint::{Colours, Painter};

/// Something for the main loop.
enum Msg {
    Term(Event),
    /// The terminal went away (the SSH connection dropped, say).
    TermGone,
    FileChanged,
    Loaded(Input),
}

fn main() -> ExitCode {
    let path = match parse_args() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{APP_NAME}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let clock = Clock::new();
    let mut app = App::new(Box::new(RealDisk), nib_host::data_dir());
    app.set_terminal(nib_host::home_dir());
    app.set_async_loading(true);
    app.load_config(config::read().as_deref());
    let pending = app.start(path, clock.now());
    if let Err(e) = Screen::enter() {
        Screen::leave();
        eprintln!("{APP_NAME}: this terminal cannot be used: {e}");
        return ExitCode::FAILURE;
    }
    // Put the terminal back even if something panics.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        Screen::leave();
        hook(info);
    }));
    let result = run(app, clock, pending).and_then(|(r, errors)| {
        Screen::leave();
        for e in errors {
            eprintln!("{APP_NAME}: {e}");
        }
        r
    });
    Screen::leave();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{APP_NAME}: {e}");
            ExitCode::FAILURE
        }
    }
}

fn parse_args() -> Result<Option<PathBuf>, lexopt::Error> {
    use lexopt::prelude::*;
    let mut path = None;
    let mut parser = lexopt::Parser::from_env();
    while let Some(arg) = parser.next()? {
        match arg {
            Long("help") | Short('h') => {
                println!(
                    "Usage: nib-term [FILE or FOLDER]\n\n{APP_NAME} in a terminal. F1 lists the keys; where a terminal cannot send\nCtrl+Shift+letter, Ctrl+Enter or Ctrl+1 to 9, Alt stands in."
                );
                std::process::exit(0);
            }
            Value(v) if path.is_none() => path = Some(v.into()),
            _ => return Err(arg.unexpected()),
        }
    }
    Ok(path)
}

/// Setting the terminal up for the editor and back again.
struct Screen;

impl Screen {
    /// Raw mode, the alternate screen, mouse, paste and focus reports, and
    /// the kitty keyboard protocol where the terminal has it.
    fn enter() -> io::Result<()> {
        terminal::enable_raw_mode()?;
        let mut out = io::stdout();
        execute!(
            out,
            terminal::EnterAlternateScreen,
            EnableBracketedPaste,
            EnableFocusChange,
            EnableMouseCapture,
        )?;
        let enhanced = terminal::supports_keyboard_enhancement().unwrap_or(false);
        if enhanced {
            execute!(
                out,
                PushKeyboardEnhancementFlags(
                    KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                        | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS
                )
            )?;
        }
        Ok(())
    }

    /// Undo [`Screen::enter`]. Safe to call more than once.
    fn leave() {
        let mut out = io::stdout();
        if terminal::supports_keyboard_enhancement().unwrap_or(false) {
            let _ = execute!(out, PopKeyboardEnhancementFlags);
        }
        let _ = execute!(
            out,
            SetAttribute(Attribute::Reset),
            cursor::SetCursorStyle::DefaultUserShape,
            cursor::Show,
            DisableMouseCapture,
            DisableFocusChange,
            DisableBracketedPaste,
            terminal::LeaveAlternateScreen,
        );
        let _ = terminal::disable_raw_mode();
    }
}

struct Tui {
    app: App,
    clock: Clock,
    tx: Sender<Msg>,
    painter: Painter,
    out: BufWriter<io::Stdout>,
    watcher: Option<FileWatcher>,
    clipboard: Clipboard,
    /// The grid size last sent to the app.
    size: (usize, usize),
    dirty: bool,
    quit: bool,
    /// Problems to print once the terminal is back to normal.
    errors: Vec<String>,
}

/// Run the editor. Returns how it ended and problems to report afterwards.
fn run(app: App, clock: Clock, pending: Vec<Effect>) -> io::Result<(io::Result<()>, Vec<String>)> {
    let (tx, rx) = mpsc::channel();
    let reader = tx.clone();
    std::thread::spawn(move || {
        loop {
            match event::read() {
                Ok(e) => {
                    if reader.send(Msg::Term(e)).is_err() {
                        return;
                    }
                }
                Err(_) => {
                    let _ = reader.send(Msg::TermGone);
                    return;
                }
            }
        }
    });
    let painter = Painter::new(
        Colours::detect(),
        theme::for_choice(app.theme()),
        app.italic(),
    );
    let blink = app.cursor_blink();
    let mut tui = Tui {
        app,
        clock,
        tx,
        painter,
        out: BufWriter::with_capacity(1 << 16, io::stdout()),
        watcher: None,
        clipboard: Clipboard::new(),
        size: (0, 0),
        dirty: true,
        quit: false,
        errors: Vec::new(),
    };
    tui.set_blink(blink)?;
    tui.sync_size()?;
    tui.apply(pending);
    let result = tui.main_loop(&rx);
    Ok((result, tui.errors))
}

impl Tui {
    fn main_loop(&mut self, rx: &Receiver<Msg>) -> io::Result<()> {
        while !self.quit {
            if self.dirty {
                self.dirty = false;
                let grid = self.app.view(self.size.0, self.size.1);
                self.painter.frame(&grid, &mut self.out)?;
            }
            let wait = self.app.next_deadline().map(|ms| {
                self.clock
                    .instant(ms)
                    .saturating_duration_since(std::time::Instant::now())
            });
            let msg = match wait {
                Some(t) => rx.recv_timeout(t),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match msg {
                Ok(m) => self.handle(m)?,
                Err(RecvTimeoutError::Timeout) => self.send(Input::Tick),
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        Ok(())
    }

    fn handle(&mut self, msg: Msg) -> io::Result<()> {
        match msg {
            Msg::Term(Event::Key(k)) => {
                if let Some(input) = keys::translate(&k) {
                    self.send(input);
                }
            }
            Msg::Term(Event::Paste(text)) => {
                // Terminals send line breaks in a paste as carriage returns.
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                self.send(Input::Paste(text));
            }
            Msg::Term(Event::Resize(..)) => {
                self.painter.invalidate();
                self.sync_size()?;
            }
            Msg::Term(Event::FocusGained) => self.send(Input::Focus(true)),
            Msg::Term(Event::FocusLost) => self.send(Input::Focus(false)),
            Msg::Term(Event::Mouse(m)) => {
                let (col, row) = (m.column as usize, m.row as usize);
                let shift = m.modifiers.contains(event::KeyModifiers::SHIFT);
                let mouse = |kind| Input::Mouse {
                    kind,
                    col,
                    row,
                    shift,
                };
                match m.kind {
                    MouseEventKind::Down(MouseButton::Left) => self.send(mouse(MouseKind::Down)),
                    MouseEventKind::Drag(MouseButton::Left) => self.send(mouse(MouseKind::Drag)),
                    MouseEventKind::Up(MouseButton::Left) => self.send(mouse(MouseKind::Up)),
                    MouseEventKind::ScrollDown => self.send(Input::Scroll(3)),
                    MouseEventKind::ScrollUp => self.send(Input::Scroll(-3)),
                    _ => {}
                }
            }
            Msg::TermGone => {
                // Save everything, then go: there is no one to ask.
                self.send(Input::CloseRequested);
                self.quit = true;
            }
            Msg::FileChanged => self.send(Input::FileChanged),
            Msg::Loaded(input) => self.send(input),
        }
        Ok(())
    }

    fn sync_size(&mut self) -> io::Result<()> {
        let (cols, rows) = terminal::size()?;
        let size = (cols as usize, rows as usize);
        if size != self.size {
            self.size = size;
            self.send(Input::Resize {
                cols: size.0,
                rows: size.1,
            });
        }
        self.dirty = true;
        Ok(())
    }

    fn send(&mut self, input: Input) {
        let effects = self.app.handle(input, self.clock.now());
        self.apply(effects);
    }

    fn set_blink(&mut self, on: bool) -> io::Result<()> {
        let style = if on {
            cursor::SetCursorStyle::BlinkingBar
        } else {
            cursor::SetCursorStyle::SteadyBar
        };
        // The Linux console has one cursor shape and ignores this.
        execute!(self.out, style)
    }

    fn apply(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Redraw => self.dirty = true,
                Effect::Quit => self.quit = true,
                Effect::SetTitle(t) => {
                    let _ = queue!(self.out, terminal::SetTitle(t));
                }
                Effect::WatchFile(p) => {
                    self.watcher = None;
                    if let Some(p) = p {
                        let tx = self.tx.clone();
                        self.watcher = nib_host::watch::watch_file(&p, move || {
                            let _ = tx.send(Msg::FileChanged);
                        });
                    }
                }
                Effect::SetClipboard(text) => {
                    let osc = self.clipboard.set(text);
                    if let Some(seq) = osc {
                        let _ = self.out.write_all(seq.as_bytes());
                        let _ = self.out.flush();
                    }
                }
                Effect::ReadClipboard => {
                    if let Some(t) = self.clipboard.get().filter(|t| !t.is_empty()) {
                        self.send(Input::Paste(t));
                    }
                }
                Effect::Load { id, path } => {
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let result = nib_core::app::load_file(&path);
                        let _ = tx.send(Msg::Loaded(Input::Loaded { id, path, result }));
                    });
                }
                Effect::WriteConfig {
                    text,
                    keep_broken_copy,
                } => {
                    if let Err(e) = config::write(&text, keep_broken_copy) {
                        self.errors.push(format!("could not save settings: {e}"));
                    }
                }
                Effect::SetTheme(t) => {
                    self.painter.set_theme(theme::for_choice(t));
                    self.dirty = true;
                }
                Effect::SetItalic(style) => {
                    self.painter.set_italic(style);
                    self.dirty = true;
                }
                Effect::SetCursorBlink(on) => {
                    let _ = self.set_blink(on);
                }
                // The core asks for a typed path in a terminal; just in case.
                Effect::PickFolder => self.send(Input::FolderPicked(None)),
                // The terminal owns its font, text size and window.
                Effect::ToggleFullscreen
                | Effect::SetTextSize(_)
                | Effect::SetFont(_)
                | Effect::SetOpacity(_)
                | Effect::SetAlwaysOnTop(_) => {}
            }
        }
    }
}

/// The clipboard: the system's when there is one (a desktop session), and
/// otherwise Nib's own, so copy and paste still work within Nib. Copies also
/// go to the terminal itself with OSC 52, which most terminals pass on to the
/// computer they run on, so copying over SSH reaches your own clipboard.
struct Clipboard {
    system: Option<arboard::Clipboard>,
    tried: bool,
    own: String,
}

impl Clipboard {
    fn new() -> Self {
        Clipboard {
            system: None,
            tried: false,
            own: String::new(),
        }
    }

    fn system(&mut self) -> Option<&mut arboard::Clipboard> {
        if !self.tried {
            self.tried = true;
            self.system = arboard::Clipboard::new().ok();
        }
        self.system.as_mut()
    }

    /// Copy `text`. Returns the OSC 52 sequence to send to the terminal, if
    /// it should get one.
    fn set(&mut self, text: String) -> Option<String> {
        let system = self
            .system()
            .is_some_and(|c| c.set_text(text.clone()).is_ok());
        let over_ssh =
            std::env::var_os("SSH_TTY").is_some() || std::env::var_os("SSH_CONNECTION").is_some();
        // The Linux console does not understand OSC 52 and would print it.
        let console = std::env::var("TERM").is_ok_and(|t| t == "linux");
        let osc = ((over_ssh || !system) && !console).then(|| osc52(&text));
        self.own = text;
        osc
    }

    /// The text to paste: the system clipboard's, or what was last copied
    /// in Nib.
    fn get(&mut self) -> Option<String> {
        match self.system().and_then(|c| c.get_text().ok()) {
            Some(t) => Some(t),
            None => Some(self.own.clone()),
        }
    }
}

/// The OSC 52 sequence that puts `text` on the terminal's clipboard.
fn osc52(text: &str) -> String {
    format!("\u{1b}]52;c;{}\u{7}", base64(text.as_bytes()))
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64("héllo".as_bytes()), "aMOpbGxv");
        assert_eq!(osc52("hi"), "\u{1b}]52;c;aGk=\u{7}");
    }
}
