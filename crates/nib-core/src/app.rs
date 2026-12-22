//! All app state, and the single entry point for input and drawing.

use std::path::{Path, PathBuf};

use crate::APP_NAME;
use crate::config::{self, ConfigFile, Settings};
use crate::disk::Disk;
use crate::document::{DiskChange, Document, Io, SaveResult, SaveState};
use crate::editor::Motion;
use crate::grid::{Grid, Style};
use crate::input::{Effect, Input, Key, KeyPress, MouseKind};
use crate::listing::Sort;
use crate::recovery::{RecoveryCopy, RecoveryDir};
use crate::state::State;
use crate::time::Now;

mod files;
mod settings;
mod shortcuts;
mod tabs;
use files::file_name;
pub use files::{FileList, LineInput, NamePrompt, NamePurpose, Screen, load_file};
pub use tabs::LoadTarget;
use tabs::Tab;

/// Files larger than this open with a warning.
pub const LARGE_FILE_BYTES: usize = 5 * 1024 * 1024;
/// Wait this long after a change in the file's folder before looking, so a
/// burst of events (an editor's delete-and-rename save) is seen as one.
pub const FILE_CHECK_DELAY_MS: u64 = 300;

/// Placement of the text area inside the grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextArea {
    pub left: usize,
    pub top: usize,
    pub width: usize,
    pub height: usize,
}

/// Where the text goes in a window of `cols` x `rows` cells: a centred column
/// no wider than `limit`, with at least one cell of margin, and the last row
/// kept for the status line.
pub fn text_area(cols: usize, rows: usize, limit: usize) -> TextArea {
    let width = limit.min(cols.saturating_sub(2)).max(1);
    let left = cols.saturating_sub(width) / 2;
    let (top, height) = if rows >= 3 { (1, rows - 2) } else { (0, rows) };
    TextArea {
        left,
        top,
        width,
        height,
    }
}

/// A question that must be answered before carrying on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptKind {
    /// The file changed elsewhere while there are unsaved changes here.
    Conflict { other: Vec<u8> },
    /// The file was deleted elsewhere.
    Deleted,
    /// A recovery copy differs from the file.
    Restore { copy: RecoveryCopy },
    /// Quitting would leave changes unsaved.
    QuitUnsaved,
    /// Closing the tab would leave changes unsaved.
    CloseUnsaved,
    /// Move a file or folder to the bin?
    ConfirmDelete { path: PathBuf },
}

/// The answers a prompt can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    KeepBoth,
    LoadLatest,
    SaveOverWithMine,
    SaveAgain,
    KeepOpenUnsaved,
    Restore,
    OpenFileAsItIs,
    KeepWriting,
    QuitAnyway,
    CloseAnyway,
    Delete,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    pub kind: PromptKind,
    pub message: Vec<String>,
    pub options: Vec<(Choice, &'static str)>,
    pub selected: usize,
    /// What Esc means.
    pub cancel: Choice,
}

/// What the bottom line shows while writing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomLine {
    Hidden,
    /// Folder / file, words, save state, time.
    Status,
    /// The open tabs: `| 1 | 2 - notes | 3 - plan | 4 |`.
    Tabs,
    /// The open file's full path (or the writing folder's).
    Path,
}

impl BottomLine {
    /// Ctrl+Shift+Space: status bar, then tabs, then path, then nothing.
    fn next(self) -> Self {
        match self {
            BottomLine::Hidden => BottomLine::Status,
            BottomLine::Status => BottomLine::Tabs,
            BottomLine::Tabs => BottomLine::Path,
            BottomLine::Path => BottomLine::Hidden,
        }
    }
}

/// The find prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Find {
    pub query: String,
    /// Cursor and selection when find opened, to return to on Esc.
    origin: (usize, Option<usize>),
    /// The query has a match.
    pub found: bool,
}

pub struct App {
    /// The document being written in (the current tab's).
    doc: Document,
    /// Every open tab, in order; the current one is `Tab::Current`.
    tabs: Vec<Tab>,
    current: usize,
    disk: Box<dyn Disk>,
    recovery: Option<RecoveryDir>,
    now: Now,
    cols: usize,
    rows: usize,
    settings: Settings,
    config: ConfigFile,
    /// What the bottom line shows while writing (Ctrl+Shift+Space cycles).
    bottom_line: BottomLine,
    prompt: Option<Prompt>,
    /// Look at the file on disk at this time (after a change notification).
    check_at: Option<u64>,
    /// Word count and the editor version it was counted at.
    words: (u64, usize),
    /// One-line message shown at the bottom until the next key.
    notice: Option<String>,
    /// The find prompt, while open.
    find: Option<Find>,
    /// The last search, for Ctrl+G after the prompt has closed.
    last_query: String,
    /// Name shortcuts the macOS way.
    mac: bool,
    /// Running in a terminal: no folder picker, font, text size or window.
    terminal: bool,
    /// The home folder, for `~` in a typed folder path.
    home: Option<PathBuf>,
    /// Full-screen views over the writing screen; empty while writing.
    screens: Vec<Screen>,
    /// The name prompt (new file, new folder, rename), while open.
    name_prompt: Option<NamePrompt>,
    /// What is remembered between runs, and where.
    state: State,
    state_path: Option<PathBuf>,
    /// The top folder of the browser: the writing folder, or for this run a
    /// folder outside it given on the command line.
    root: Option<PathBuf>,
    /// How lists are sorted (Tab changes it).
    sort: Sort,
    /// Ask the desktop to load files off the UI thread.
    async_loading: bool,
    /// Numbers loads so a cancelled one is ignored when it arrives.
    load_id: u64,
    /// Effects made where they cannot be returned directly.
    pending: Vec<Effect>,
}

impl App {
    /// `data` is the app's local data folder, which holds recovery copies and
    /// `state.toml`; `None` keeps nothing (snapshots).
    pub fn new(mut disk: Box<dyn Disk>, data: Option<PathBuf>) -> Self {
        let state_path = data.as_ref().map(|d| d.join("state.toml"));
        let state = state_path
            .as_deref()
            .and_then(|p| disk.read(p).ok())
            .map(|b| State::parse(&String::from_utf8_lossy(&b)))
            .unwrap_or_default();
        App {
            doc: Document::untitled(),
            tabs: vec![Tab::Current],
            current: 0,
            disk,
            recovery: data.map(|d| RecoveryDir::new(d.join("recovery"))),
            now: Now::default(),
            cols: 80,
            rows: 24,
            settings: Settings::default(),
            config: ConfigFile::default(),
            bottom_line: BottomLine::Hidden,
            prompt: None,
            check_at: None,
            words: (u64::MAX, 0),
            notice: None,
            find: None,
            last_query: String::new(),
            mac: false,
            terminal: false,
            home: None,
            screens: Vec::new(),
            name_prompt: None,
            state,
            state_path,
            root: None,
            sort: Sort::default(),
            async_loading: false,
            load_id: 0,
            pending: Vec::new(),
        }
    }

    /// Running in a terminal: the writing folder is typed rather than
    /// picked, `~` meaning `home`; Settings leaves out the font, text size
    /// and opacity, which the terminal decides; and the shortcuts page adds
    /// the keys terminals cannot send.
    pub fn set_terminal(&mut self, home: Option<PathBuf>) {
        self.terminal = true;
        self.home = home;
    }

    /// Load files off the UI thread with [`Effect::Load`] (the desktop app);
    /// without this they are read straight away (tests).
    pub fn set_async_loading(&mut self, on: bool) {
        self.async_loading = on;
    }

    /// Open a file (or, with `None`, an empty untitled text). If a recovery copy
    /// differs from the file, ask whether to restore it.
    pub fn open(&mut self, path: Option<PathBuf>, now: Now) -> Vec<Effect> {
        self.now = now;
        let doc = match path {
            None => Document::untitled(),
            Some(p) => match Document::open(self.disk.as_mut(), p) {
                Ok(d) => d,
                Err(msg) => {
                    self.notice = Some(msg);
                    Document::untitled()
                }
            },
        };
        self.install(doc)
    }

    /// Make `doc` the open document: go back to writing, put the cursor where
    /// it was last time, and offer any recovery copy.
    fn install(&mut self, doc: Document) -> Vec<Effect> {
        self.doc = doc;
        if self.doc.is_read_only() {
            self.notice = Some("This file is not UTF-8 text, so it is open read-only.".into());
        } else if self.doc.disk_len() > LARGE_FILE_BYTES {
            self.notice = Some("This file is over 5 MB and may be slow to edit.".into());
        }
        self.screens.clear();
        self.prompt = None;
        self.find = None;
        self.check_at = None;
        self.layout();
        if let Some(path) = self.doc.path().map(Path::to_path_buf) {
            if let Some(pos) = self.state.cursor_for(&path) {
                self.doc.editor.set_cursor(pos);
            }
            if self.root.as_deref().is_none_or(|r| !path.starts_with(r)) {
                self.root = self.root_for_file(&path);
            }
            self.state.last_file = Some(path);
            self.write_state();
        }
        self.offer_recovery();
        vec![
            Effect::SetTitle(self.title()),
            Effect::WatchFile(self.doc.path().map(Path::to_path_buf)),
            Effect::Redraw,
        ]
    }

    /// Show shortcuts with Cmd instead of Ctrl (macOS).
    pub fn set_mac(&mut self, mac: bool) {
        self.mac = mac;
    }

    /// A shortcut as this platform names it: `Ctrl+G` or `Cmd+G`.
    pub fn shortcut(&self, pc: &str) -> String {
        if self.mac {
            pc.replace("Ctrl+", "Cmd+")
        } else {
            pc.to_string()
        }
    }

    /// Use a document that is already loaded (tests, and later loading files
    /// off the UI thread).
    pub fn set_document(&mut self, doc: Document) {
        self.doc = doc;
        self.prompt = None;
        self.find = None;
        self.layout();
    }

    fn offer_recovery(&mut self) {
        let Some(rec) = &self.recovery else { return };
        if self.doc.is_read_only() {
            return;
        }
        let path = self.doc.path().map(Path::to_path_buf);
        let Some(copy) = rec.read(self.disk.as_mut(), path.as_deref()) else {
            return;
        };
        if copy.bytes == self.doc.disk_bytes() {
            // Nothing the file does not already have.
            let _ = rec.remove(self.disk.as_mut(), path.as_deref());
            return;
        }
        let name = self.doc_name();
        self.prompt = Some(Prompt {
            message: vec![
                format!("A recovery copy of {name} from {} has text", copy.written),
                "that is not in the file. It may be from a crash or a".into(),
                "save that failed.".into(),
            ],
            kind: PromptKind::Restore { copy },
            options: vec![
                (Choice::Restore, "Restore the recovery copy"),
                (
                    Choice::OpenFileAsItIs,
                    "Open the file as it is (the copy is kept aside)",
                ),
            ],
            selected: 0,
            cancel: Choice::OpenFileAsItIs,
        });
    }

    /// Apply settings from the text of `config.toml` (`None` if there is none).
    pub fn load_config(&mut self, text: Option<&str>) {
        let (settings, file, problem) = config::load(text);
        self.settings = settings;
        self.config = file;
        self.bottom_line = if settings.status_bar {
            BottomLine::Status
        } else {
            BottomLine::Hidden
        };
        if problem.is_some() {
            self.notice = problem;
        }
        self.layout();
    }

    // ----- read access -----

    pub fn editor(&self) -> &crate::editor::Editor {
        &self.doc.editor
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    pub fn path(&self) -> Option<&Path> {
        self.doc.path()
    }

    /// The whole text as it would be written (with the BOM if it had one).
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.doc.bytes()).into_owned()
    }

    pub fn save_state(&self) -> SaveState {
        self.doc.save_state()
    }

    /// The full-screen views open over the writing screen, innermost last.
    pub fn screens(&self) -> &[Screen] {
        &self.screens
    }

    pub fn prompt(&self) -> Option<&Prompt> {
        self.prompt.as_ref()
    }

    /// Where the window was last time.
    pub fn window_place(&self) -> Option<crate::state::WindowPlace> {
        self.state.window
    }

    /// The window moved or changed size; saved with the rest of the state.
    pub fn set_window_place(&mut self, place: crate::state::WindowPlace) {
        self.state.window = Some(place);
    }

    pub fn theme(&self) -> config::ThemeChoice {
        self.settings.theme
    }

    pub fn italic(&self) -> config::ItalicStyle {
        self.settings.italic
    }

    pub fn cursor_blink(&self) -> bool {
        self.settings.cursor_blink
    }

    /// Window opacity in percent.
    pub fn opacity(&self) -> u8 {
        self.settings.opacity
    }

    /// Keep the window above other windows.
    pub fn always_on_top(&self) -> bool {
        self.settings.always_on_top
    }

    pub fn font(&self) -> config::FontChoice {
        self.settings.font
    }

    /// Cell height in logical pixels.
    pub fn text_size(&self) -> u32 {
        config::cell_height(self.settings.text_size)
    }

    pub fn title(&self) -> String {
        match self.doc.path().and_then(Path::file_stem) {
            Some(name) => format!("{} - {APP_NAME}", name.to_string_lossy()),
            None => APP_NAME.to_string(),
        }
    }

    fn doc_name(&self) -> String {
        match self.doc.path().and_then(Path::file_name) {
            Some(n) => n.to_string_lossy().into_owned(),
            None => "Untitled".into(),
        }
    }

    fn autosave_ms(&self) -> u64 {
        self.settings.autosave_seconds * 1000
    }

    /// When the app next needs an [`Input::Tick`], if ever. Nothing is pending
    /// while idle, so the app uses no CPU.
    pub fn next_deadline(&self) -> Option<u64> {
        let mut next = self.doc.next_deadline(self.autosave_ms());
        let mut consider = |t: u64| next = Some(next.map_or(t, |n| n.min(t)));
        if let Some(t) = self.background_deadline() {
            consider(t);
        }
        if let Some(t) = self.check_at {
            consider(t);
        }
        if self.bottom_line == BottomLine::Status {
            // Keep the clock right: wake at the next minute.
            let s = self.now.local.second as u64;
            consider(self.now.ms + (60 - s.min(59)) * 1000);
        }
        next
    }

    fn layout(&mut self) {
        self.doc.editor.set_typewriter(self.settings.typewriter);
        let area = text_area(self.cols, self.rows, self.column_limit());
        self.doc.editor.set_size(area.width, area.height);
    }

    /// Widest the text column may be: the setting, or the whole window.
    fn column_limit(&self) -> usize {
        self.settings.column_width.unwrap_or(usize::MAX)
    }

    fn io(&mut self) -> (&mut Document, Io<'_>) {
        (
            &mut self.doc,
            Io {
                disk: self.disk.as_mut(),
                recovery: self.recovery.as_ref(),
                now: self.now,
            },
        )
    }

    // ----- input -----

    pub fn handle(&mut self, input: Input, now: Now) -> Vec<Effect> {
        self.now = now;
        self.doc.editor.set_now(now.ms);
        let writing = self.screens.is_empty();
        let mut effects = match input {
            Input::Resize { cols, rows } => {
                if (cols, rows) != (self.cols, self.rows) {
                    self.cols = cols;
                    self.rows = rows;
                    self.layout();
                }
                Vec::new()
            }
            Input::Text(s) | Input::Paste(s) if self.prompt.is_none() => {
                self.notice = None;
                let line = s.lines().next().unwrap_or("").to_string();
                if let Some(p) = &mut self.name_prompt {
                    p.input.insert(&line);
                    p.error = None;
                } else if let Some(f) = &mut self.find {
                    f.query.push_str(&line);
                    self.find_from_origin();
                } else if !writing {
                    self.screen_text(&line);
                } else if self.doc.is_read_only() {
                    self.notice = Some("Read-only: this file is not UTF-8 text.".into());
                } else if s.chars().count() > 1 || s.contains('\n') {
                    // A paste, or an IME commit: one undo step.
                    self.doc.editor.paste(&s);
                } else {
                    self.doc.editor.insert(&s);
                }
                Vec::new()
            }
            Input::Text(_) | Input::Paste(_) => Vec::new(),
            Input::Key(k) => {
                self.notice = None;
                if self.prompt.is_some() {
                    self.prompt_key(k)
                } else if self.name_prompt.is_some() {
                    self.name_key(k)
                } else if let Some(e) = self.global_key(k) {
                    e
                } else if self.find.is_some() {
                    self.find_key(k)
                } else if !writing {
                    self.screen_key(k)
                } else {
                    self.key(k)
                }
            }
            Input::Mouse {
                kind,
                col,
                row,
                shift,
            } if writing => self.mouse(kind, col, row, shift),
            Input::Scroll(rows) if writing => {
                self.doc.editor.scroll(rows);
                Vec::new()
            }
            Input::Mouse { .. } | Input::Scroll(_) => Vec::new(),
            Input::Tick => Vec::new(),
            Input::Focus(false) if self.prompt.is_none() => {
                // Save when the user switches away.
                let r = self.save_now();
                self.after_save(r, false)
            }
            Input::Focus(false) => Vec::new(),
            Input::Focus(true) => {
                self.check_at = Some(now.ms);
                Vec::new()
            }
            Input::FileChanged => {
                self.check_at = Some(now.ms + FILE_CHECK_DELAY_MS);
                Vec::new()
            }
            Input::CloseRequested => self.quit(),
            Input::Loaded { id, path, result } => {
                // Ignore a load that was cancelled (Esc) or replaced.
                match self.screens.last() {
                    Some(Screen::Opening {
                        id: want, target, ..
                    }) if *want == id => {
                        let target = target.clone();
                        self.loaded(path, result, target)
                    }
                    _ => Vec::new(),
                }
            }
            Input::FolderPicked(path) => self.folder_picked(path),
        };
        effects.append(&mut self.pending);
        effects.extend(self.run_timers());
        self.count_words();
        effects.push(Effect::Redraw);
        effects
    }

    /// Shortcuts that work on every screen.
    fn global_key(&mut self, k: KeyPress) -> Option<Vec<Effect>> {
        use Key::*;
        if !k.ctrl {
            return match k.key {
                F(11) => Some(vec![Effect::ToggleFullscreen]),
                F(1) => {
                    self.find = None;
                    // F1 again goes back.
                    if matches!(self.screens.last(), Some(Screen::Shortcuts { .. })) {
                        self.screens.pop();
                    } else {
                        self.screens.push(Screen::Shortcuts { scroll: 0 });
                    }
                    Some(Vec::new())
                }
                _ => None,
            };
        }
        // Tabs wait while a file is being opened.
        let opening = matches!(self.screens.last(), Some(Screen::Opening { .. }));
        let effects = match (k.key, k.shift) {
            (Key::Tab, shift) if !opening => self.step_tab(if shift { -1 } else { 1 }),
            // Ctrl+Page Up / Down too, as in browsers.
            (PageUp, false) if !opening => self.step_tab(-1),
            (PageDown, false) if !opening => self.step_tab(1),
            // Ctrl+Shift+< and > too: Windows Terminal keeps Ctrl+Tab.
            (Char(',' | '<'), true) if !opening => self.step_tab(-1),
            (Char('.' | '>'), true) if !opening => self.step_tab(1),
            (Char('w'), _) if !opening => {
                self.screens.clear();
                self.close_tab()
            }
            (Char(c @ '1'..='9'), false) if !opening => self.number_tab(c as usize - '0' as usize),
            (Char('o'), _) => {
                self.find = None;
                self.open_files();
                Vec::new()
            }
            (Char('n'), true) => {
                self.find = None;
                self.ask_new_folder();
                Vec::new()
            }
            (Char('n'), _) => {
                self.find = None;
                self.ask_new_file();
                Vec::new()
            }
            (Char('t'), _) if !opening => {
                self.find = None;
                // Ctrl+T again goes back.
                if matches!(self.screens.last(), Some(Screen::Tabs(_))) {
                    self.screens.pop();
                } else {
                    self.screens.clear();
                    self.open_tab_list();
                }
                Vec::new()
            }
            (Char('s'), true) => {
                self.find = None;
                self.ask_save_as();
                Vec::new()
            }
            (Char('s'), _) => {
                let r = self.save_now();
                self.after_save(r, true)
            }
            (Char('q'), _) => self.quit(),
            // Ctrl+Shift+/ too: some terminals keep Ctrl+Shift+Space for
            // themselves. Shift+/ arrives as '?' on most layouts.
            (Space, true) | (Char('/' | '?'), true) => {
                self.bottom_line = self.bottom_line.next();
                Vec::new()
            }
            (Char('=') | Char('+'), _) => self.change_text_size(1),
            (Char('-'), _) => self.change_text_size(-1),
            (Char('l'), _) => {
                // Ctrl+L: the next colour theme.
                self.settings.theme = self.settings.theme.next();
                self.notice = Some(format!("Theme: {}", self.settings.theme.name()));
                vec![Effect::SetTheme(self.settings.theme), self.config_write()]
            }
            _ => return None,
        };
        Some(effects)
    }

    /// Open the find prompt at the cursor.
    fn start_find(&mut self) {
        let ed = &self.doc.editor;
        self.find = Some(Find {
            query: String::new(),
            origin: (ed.cursor(), ed.anchor()),
            found: true,
        });
    }

    /// Recovery copies, autosave and delayed disk checks.
    fn run_timers(&mut self) -> Vec<Effect> {
        let mut effects = Vec::new();
        let autosave_ms = self.autosave_ms();
        let (doc, mut io) = self.io();
        doc.note_edits(io.now);
        if let Some(r) = doc.tick(&mut io, autosave_ms) {
            effects.extend(self.after_save(r, false));
        }
        self.run_background_timers();
        if self.check_at.is_some_and(|t| self.now.ms >= t) {
            self.check_at = None;
            effects.extend(self.check_disk());
        }
        effects
    }

    /// React to the file changing (or vanishing) elsewhere.
    fn check_disk(&mut self) -> Vec<Effect> {
        if self.prompt.is_some() {
            return Vec::new();
        }
        match self.doc.check_disk(self.disk.as_mut()) {
            DiskChange::Same => {}
            DiskChange::Changed(bytes) if !self.doc.is_dirty() => {
                let (doc, mut io) = self.io();
                doc.reload(&mut io, bytes);
                self.notice = Some("Reloaded: the file was changed outside Nib.".into());
            }
            DiskChange::Changed(other) => self.ask_conflict(other),
            DiskChange::Deleted => self.ask_deleted(),
        }
        Vec::new()
    }

    fn save_now(&mut self) -> SaveResult {
        let (doc, mut io) = self.io();
        doc.save(&mut io)
    }

    /// Show the outcome of a save. `explicit` is true for Ctrl+S, which also
    /// reports success.
    fn after_save(&mut self, r: SaveResult, explicit: bool) -> Vec<Effect> {
        match r {
            SaveResult::Saved | SaveResult::Clean if explicit => {
                self.notice = Some("Saved.".into());
            }
            SaveResult::Saved | SaveResult::Clean => {}
            SaveResult::Changed(other) => self.ask_conflict(other),
            SaveResult::Deleted => self.ask_deleted(),
            SaveResult::Failed(e) => {
                self.notice = Some(format!("Not saved: {e}. Trying again shortly."));
            }
            SaveResult::NoFile if explicit => {
                self.notice = Some("This text has no file yet.".into());
            }
            SaveResult::ReadOnly if explicit => {
                self.notice = Some("Read-only: this file is not UTF-8 text.".into());
            }
            SaveResult::NoFile | SaveResult::ReadOnly => {}
        }
        Vec::new()
    }

    fn ask_conflict(&mut self, other: Vec<u8>) {
        self.doc.paused = true;
        let name = self.doc_name();
        self.prompt = Some(Prompt {
            kind: PromptKind::Conflict { other },
            message: vec![
                format!("{name} was changed outside Nib, and you have"),
                "unsaved changes here. Autosave is paused.".into(),
            ],
            options: vec![
                (
                    Choice::KeepBoth,
                    "Save mine as a new copy and load the latest",
                ),
                (
                    Choice::LoadLatest,
                    "Load the latest version (mine is kept aside)",
                ),
                (Choice::SaveOverWithMine, "Save over it with mine"),
            ],
            selected: 0,
            cancel: Choice::KeepOpenUnsaved,
        });
    }

    fn ask_deleted(&mut self) {
        self.doc.paused = true;
        let name = self.doc_name();
        self.prompt = Some(Prompt {
            kind: PromptKind::Deleted,
            message: vec![format!(
                "{name} was deleted or moved outside Nib. The text is still here."
            )],
            options: vec![
                (Choice::SaveAgain, "Save it again"),
                (Choice::KeepOpenUnsaved, "Keep it open without saving"),
            ],
            selected: 0,
            cancel: Choice::KeepOpenUnsaved,
        });
    }

    /// Ctrl+Q or the close button: save, and ask before quitting with
    /// changes that could not be saved.
    fn quit(&mut self) -> Vec<Effect> {
        match &self.prompt {
            Some(p) if p.kind == PromptKind::QuitUnsaved => return Vec::new(),
            // Any other question can wait: an unanswered recovery offer is
            // made again next time, and an unresolved conflict leaves the text
            // unsaved, which is asked about below.
            Some(_) => self.prompt = None,
            None => {}
        }
        let reason = match self.save_now() {
            SaveResult::Saved | SaveResult::Clean | SaveResult::ReadOnly => None,
            SaveResult::NoFile if !self.doc.is_dirty() => None,
            SaveResult::NoFile => Some("This text has no file yet.".to_string()),
            SaveResult::Failed(e) => Some(format!("Saving failed: {e}.")),
            SaveResult::Changed(_) => Some("The file was changed outside Nib.".to_string()),
            SaveResult::Deleted => Some("The file was deleted outside Nib.".to_string()),
        };
        // Every other tab too.
        let mut unsaved = self.save_background_tabs();
        if reason.is_none() && unsaved.is_empty() {
            return self.quit_now();
        }
        if reason.is_some() {
            let (doc, mut io) = self.io();
            doc.write_recovery(&mut io);
            unsaved.insert(0, self.doc_name());
        }
        let first = match (&reason, unsaved.len()) {
            (Some(reason), 1) => format!("Your changes to {} are not saved. {reason}", unsaved[0]),
            (_, 1) => format!("Your changes to {} are not saved.", unsaved[0]),
            _ => {
                let last = unsaved.pop().unwrap_or_default();
                format!(
                    "Your changes to {} and {last} are not saved.",
                    unsaved.join(", ")
                )
            }
        };
        self.prompt = Some(Prompt {
            kind: PromptKind::QuitUnsaved,
            message: vec![
                first,
                "A recovery copy is kept and offered next time.".into(),
            ],
            options: vec![
                (Choice::KeepWriting, "Keep writing"),
                (Choice::QuitAnyway, "Quit anyway"),
            ],
            selected: 0,
            cancel: Choice::KeepWriting,
        });
        Vec::new()
    }

    /// Remember where things were, then quit.
    fn quit_now(&mut self) -> Vec<Effect> {
        self.remember_cursor();
        self.write_state();
        vec![Effect::Quit]
    }

    fn prompt_key(&mut self, k: KeyPress) -> Vec<Effect> {
        let Some(p) = &mut self.prompt else {
            return Vec::new();
        };
        let n = p.options.len();
        match k.key {
            Key::Up => p.selected = (p.selected + n - 1) % n,
            Key::Down | Key::Tab => p.selected = (p.selected + 1) % n,
            Key::Enter => {
                let choice = p.options[p.selected].0;
                return self.choose(choice);
            }
            Key::Escape => {
                let choice = p.cancel;
                return self.choose(choice);
            }
            _ => {}
        }
        Vec::new()
    }

    /// Act on a prompt's answer.
    pub fn choose(&mut self, choice: Choice) -> Vec<Effect> {
        let Some(prompt) = self.prompt.take() else {
            return Vec::new();
        };
        if let PromptKind::ConfirmDelete { path } = &prompt.kind {
            if choice == Choice::Delete {
                let path = path.clone();
                self.delete(&path);
            }
            return Vec::new();
        }
        let (doc, mut io) = self.io();
        match (prompt.kind, choice) {
            (PromptKind::Conflict { other }, Choice::KeepBoth) => {
                match doc.keep_both(&mut io, other) {
                    Ok(copy) => {
                        let name = copy.file_name().unwrap_or_default().to_string_lossy();
                        self.notice = Some(format!("Your version is saved as {name}."));
                    }
                    Err(e) => self.notice = Some(e),
                }
            }
            (PromptKind::Conflict { other }, Choice::LoadLatest) => {
                doc.use_other(&mut io, other);
                self.notice = Some("Loaded the latest version.".into());
            }
            (PromptKind::Conflict { .. } | PromptKind::Deleted, Choice::SaveOverWithMine)
            | (PromptKind::Deleted, Choice::SaveAgain) => {
                let r = doc.write(&mut io);
                return self.after_save(r, true);
            }
            (PromptKind::Conflict { .. } | PromptKind::Deleted, _) => {
                self.notice = Some("Autosave is paused. Ctrl+S to choose again.".into());
            }
            (PromptKind::Restore { copy }, Choice::Restore) => {
                doc.restore(&copy.bytes);
                self.notice = Some("Restored. Ctrl+S saves it to the file.".into());
            }
            (PromptKind::Restore { .. }, _) => {
                if let Some(rec) = io.recovery {
                    let _ = rec.set_aside(io.disk, doc.path(), io.now.local);
                }
            }
            (PromptKind::QuitUnsaved, Choice::QuitAnyway) => return self.quit_now(),
            (PromptKind::QuitUnsaved, _) => {}
            (PromptKind::CloseUnsaved, Choice::CloseAnyway) => return self.drop_current_tab(),
            (PromptKind::CloseUnsaved, _) => {}
            (PromptKind::ConfirmDelete { .. }, _) => {}
        }
        Vec::new()
    }

    fn key(&mut self, k: KeyPress) -> Vec<Effect> {
        use Key::*;
        let writable = !self.doc.is_read_only();
        let ed = &mut self.doc.editor;
        let motion = match (k.key, k.ctrl) {
            (Left, false) => Some(Motion::Left),
            (Right, false) => Some(Motion::Right),
            (Left, true) => Some(Motion::WordLeft),
            (Right, true) => Some(Motion::WordRight),
            (Up, _) => Some(Motion::Up),
            (Down, _) => Some(Motion::Down),
            (Home, false) => Some(Motion::RowStart),
            (End, false) => Some(Motion::RowEnd),
            (Home, true) => Some(Motion::DocStart),
            (End, true) => Some(Motion::DocEnd),
            (PageUp, _) => Some(Motion::PageUp),
            (PageDown, _) => Some(Motion::PageDown),
            _ => None,
        };
        if let Some(m) = motion {
            // Shift with any movement selects.
            ed.move_cursor(m, k.shift);
            return Vec::new();
        }
        match (k.key, k.ctrl, k.shift) {
            (Enter, false, _) if writable => {
                // In a list, Enter starts the next item or ends the list.
                if !ed.enter_in_list() {
                    ed.insert_newline();
                }
            }
            (Backspace, false, _) if writable => ed.backspace(),
            (Backspace, true, _) if writable => ed.delete_word_left(),
            (Delete, false, _) if writable => ed.delete(),
            (Delete, true, _) if writable => ed.delete_word_right(),
            (Tab, false, false) if writable => {
                // Tab indents a list item; elsewhere it inserts four spaces.
                if !ed.indent_list(false) {
                    ed.insert("    ");
                }
            }
            (Tab, false, true) if writable => {
                ed.indent_list(true);
            }
            (Char('b'), true, _) if writable => ed.toggle_wrap("**"),
            (Char('i'), true, _) if writable => ed.toggle_wrap("*"),
            (Enter, true, _) if writable => {
                ed.toggle_task();
            }
            (Escape, ..) => {
                // Esc clears a selection first, then opens the menu.
                if ed.selection().is_some() {
                    let c = ed.cursor();
                    ed.set_cursor(c);
                } else {
                    self.open_menu();
                }
            }
            (Char('a'), true, _) => ed.select_all(),
            (Char('c'), true, _) => {
                if let Some(t) = ed.selected_text() {
                    return vec![Effect::SetClipboard(t)];
                }
            }
            (Char('x'), true, _) if writable => {
                if let Some(t) = ed.cut() {
                    return vec![Effect::SetClipboard(t)];
                }
            }
            (Char('v'), true, _) if writable => return vec![Effect::ReadClipboard],
            (Char('z'), true, false) if writable => {
                if !ed.undo() {
                    self.notice = Some("Nothing to undo.".into());
                }
            }
            (Char('z'), true, true) | (Char('y'), true, _) if writable => {
                if !ed.redo() {
                    self.notice = Some("Nothing to redo.".into());
                }
            }
            (Char('f'), true, _) => self.start_find(),
            (Char('g'), true, shift) => self.find_next(!shift),
            _ => {}
        }
        Vec::new()
    }

    // ----- find -----

    /// Search from where find was opened, as the query changes.
    fn find_from_origin(&mut self) {
        let Some(f) = &mut self.find else { return };
        let ed = &mut self.doc.editor;
        let (c, a) = f.origin;
        let from = a.map_or(c, |a| a.min(c));
        match ed.find(&f.query, from, true) {
            Some(r) => {
                f.found = true;
                ed.select(r);
            }
            None => {
                f.found = f.query.is_empty();
                restore_selection(ed, f.origin);
            }
        }
    }

    fn find_key(&mut self, k: KeyPress) -> Vec<Effect> {
        let Some(f) = &mut self.find else {
            return Vec::new();
        };
        match (k.key, k.ctrl) {
            (Key::Escape, _) => {
                restore_selection(&mut self.doc.editor, f.origin);
                self.find = None;
            }
            (Key::Enter, _) => {
                if !f.query.is_empty() {
                    self.last_query = f.query.clone();
                }
                self.find = None;
            }
            (Key::Backspace, _) => {
                f.query.pop();
                self.find_from_origin();
            }
            (Key::Char('g'), true) => {
                if !f.query.is_empty() {
                    self.last_query = f.query.clone();
                }
                self.find_next(!k.shift);
            }
            (Key::Char('v'), true) => return vec![Effect::ReadClipboard],
            _ => {
                // Any other key closes find at the match and acts as usual.
                if !f.query.is_empty() {
                    self.last_query = f.query.clone();
                }
                self.find = None;
                return self.key(k);
            }
        }
        Vec::new()
    }

    /// Ctrl+G (forward) and Ctrl+Shift+G (back): the next match of the last
    /// search, wrapping around.
    fn find_next(&mut self, forward: bool) {
        let query = self.last_query.clone();
        if query.is_empty() {
            self.notice = Some("Nothing to find yet: Ctrl+F searches.".into());
            return;
        }
        let ed = &mut self.doc.editor;
        let sel = ed.selection().unwrap_or(ed.cursor()..ed.cursor());
        let from = if forward { sel.end } else { sel.start };
        match ed.find(&query, from, forward) {
            Some(r) => ed.select(r),
            None => self.notice = Some(format!("No matches for \"{query}\".")),
        }
    }

    // ----- mouse -----

    fn mouse(&mut self, kind: MouseKind, col: usize, row: usize, shift: bool) -> Vec<Effect> {
        if self.prompt.is_some() || kind == MouseKind::Up {
            return Vec::new();
        }
        // Clicking the path line copies the path.
        if kind == MouseKind::Down && self.bottom_line == BottomLine::Path && row + 1 == self.rows {
            return self.copy_path();
        }
        if self.find.is_some() {
            self.find = None;
        }
        let area = text_area(self.cols, self.rows, self.column_limit());
        let r = row.clamp(area.top, (area.top + area.height).max(1) - 1) - area.top;
        let x = col.saturating_sub(area.left);
        let extend = shift || kind == MouseKind::Drag;
        self.doc.editor.click(r, x, extend);
        Vec::new()
    }

    fn change_text_size(&mut self, delta: isize) -> Vec<Effect> {
        if self.terminal {
            self.notice = Some("The terminal sets the text size.".into());
            return Vec::new();
        }
        let last = config::TEXT_SIZES.len() as isize - 1;
        let i = (self.settings.text_size as isize + delta).clamp(0, last) as usize;
        if i == self.settings.text_size {
            let end = if delta > 0 { "largest" } else { "smallest" };
            self.notice = Some(format!("Text size {} is the {end}.", config::size_label(i)));
            return Vec::new();
        }
        self.settings.text_size = i;
        self.notice = Some(format!("Text size {}", config::size_label(i)));
        vec![
            Effect::SetTextSize(config::cell_height(i)),
            self.config_write(),
        ]
    }

    /// An effect that saves the current settings to `config.toml`.
    fn config_write(&mut self) -> Effect {
        let keep_broken_copy = self.config.is_broken();
        Effect::WriteConfig {
            text: self.config.write(&self.settings),
            keep_broken_copy,
        }
    }

    fn count_words(&mut self) {
        let v = self.doc.editor.version();
        if self.bottom_line == BottomLine::Status && self.words.0 != v {
            self.words = (v, count_words(self.doc.editor.rope()));
        }
    }

    // ----- drawing -----

    /// The status bar: `Stories / harbour    1,204 words    Saved    17:44`.
    pub fn status_line(&self) -> String {
        let place = match self.doc.path() {
            Some(p) => {
                let stem = p.file_stem().unwrap_or_default().to_string_lossy();
                match p.parent().and_then(Path::file_name) {
                    Some(dir) => format!("{} / {stem}", dir.to_string_lossy()),
                    None => stem.into_owned(),
                }
            }
            None => "Untitled".into(),
        };
        let n = self.words.1;
        let words = format!(
            "{} word{}",
            group_thousands(n),
            if n == 1 { "" } else { "s" }
        );
        let tab = if self.tabs.len() > 1 {
            format!("{}/{}  ", self.current + 1, self.tabs.len())
        } else {
            String::new()
        };
        format!(
            "{tab}{place}    {words}    {}    {}",
            self.save_state().label(),
            self.now.local.clock()
        )
    }

    /// The open file's full path, or the writing folder's, shortened from the
    /// left to fit `width` so the name stays visible.
    pub fn path_line(&self, width: usize) -> String {
        let path = self
            .doc
            .path()
            .map(Path::to_path_buf)
            .or_else(|| self.root.clone())
            .or_else(|| self.state.library.clone());
        let Some(path) = path else {
            return "No file and no writing folder yet.".into();
        };
        let full = path.to_string_lossy().into_owned();
        let chars: Vec<char> = full.chars().collect();
        if chars.len() <= width || width < 2 {
            return full;
        }
        let tail: String = chars[chars.len() - (width - 1)..].iter().collect();
        format!("…{tail}")
    }

    /// Draw the current screen into a grid of `cols` x `rows` cells. Call after
    /// sending [`Input::Resize`] with the same size.
    pub fn view(&self, cols: usize, rows: usize) -> Grid {
        let mut grid = Grid::new(cols, rows);
        if cols == 0 || rows == 0 {
            return grid;
        }
        let area = text_area(cols, rows, self.column_limit());
        let right = area.left + area.width;
        match self.screens.last() {
            Some(screen) => self.draw_screen(&mut grid, screen),
            // Naming a file for a new tab: show the new, blank page.
            None if matches!(
                &self.name_prompt,
                Some(files::NamePrompt {
                    purpose: files::NamePurpose::NewFile { new_tab: true, .. },
                    ..
                })
            ) => {}
            None => self.doc.editor.draw(&mut grid, area.left, area.top),
        }
        if let Some(p) = &self.prompt {
            draw_prompt(&mut grid, p, area.left, right);
            return grid;
        }
        if let Some(p) = &self.name_prompt {
            self.draw_name_prompt(&mut grid, p);
            return grid;
        }
        if rows < 3 {
            return grid;
        }
        let bottom = rows - 1;
        if !self.screens.is_empty() {
            // Lists use the bottom row for their filter; a notice wins.
            if let Some(n) = &self.notice {
                grid.clear_row(bottom);
                grid.put_str(area.left, bottom, n, right, Style::DIM);
            }
            return grid;
        }
        if let Some(f) = &self.find {
            let x = grid.put_str(area.left, bottom, "Find: ", right, Style::DIM);
            let end = grid.put_str(x, bottom, &f.query, right, Style::default());
            grid.cursor = Some((end.min(right), bottom));
            let hint = if f.found {
                format!("({} for the next match)", self.shortcut("Ctrl+G"))
            } else {
                "no matches".to_string()
            };
            // Show the hint whole or not at all.
            if end + 2 + crate::text::str_width(&hint) <= right {
                grid.put_str(end + 2, bottom, &hint, right, Style::DIM);
            }
            return grid;
        }
        let state = self.save_state();
        if self.notice.is_none() && self.bottom_line == BottomLine::Tabs {
            // Leave room for "Not saved" on the right.
            let room = match state {
                SaveState::NotSaved => area.width.saturating_sub(state.label().len() + 1),
                _ => area.width,
            };
            let mut x = area.left;
            for (i, (label, current)) in self.tab_bar(room).iter().enumerate() {
                let bar = if i == 0 { "| " } else { " | " };
                x = grid.put_str(x, bottom, bar, right, Style::DIM);
                let style = if *current {
                    Style {
                        code: true,
                        bold: true,
                        ..Style::default()
                    }
                } else {
                    Style::DIM
                };
                x = grid.put_str(x, bottom, label, right, style);
            }
            x = grid.put_str(x, bottom, " |", right, Style::DIM);
            if state == SaveState::NotSaved {
                let label = state.label();
                let at = right.saturating_sub(label.len()).max(x + 1);
                grid.put_str(at, bottom, label, right, Style::default());
            }
            return grid;
        }
        let left = if let Some(n) = &self.notice {
            Some(n.clone())
        } else if self.bottom_line == BottomLine::Status {
            Some(self.status_line())
        } else if self.bottom_line == BottomLine::Path {
            Some(self.path_line(area.width))
        } else if state == SaveState::ReadOnly {
            Some("Read-only: this file is not UTF-8 text.".into())
        } else {
            None
        };
        let end = match &left {
            Some(s) => grid.put_str(area.left, bottom, s, right, Style::DIM),
            None => area.left,
        };
        // "Not saved" is always on screen while it is true.
        let shown = left.as_deref().is_some_and(|s| s.contains(state.label()));
        if state == SaveState::NotSaved && !shown {
            let label = state.label();
            let x = right.saturating_sub(label.len()).max(end + 1);
            grid.put_str(x, bottom, label, right, Style::default());
        }
        grid
    }
}

/// Put the cursor and selection back as they were.
fn restore_selection(ed: &mut crate::editor::Editor, (cursor, anchor): (usize, Option<usize>)) {
    match anchor {
        Some(a) => ed.select(a..cursor),
        None => ed.set_cursor(cursor),
    }
}

fn draw_prompt(grid: &mut Grid, p: &Prompt, left: usize, right: usize) {
    let mut lines: Vec<(String, Style)> = Vec::new();
    lines.push((String::new(), Style::default()));
    for m in &p.message {
        lines.push((m.clone(), Style::default()));
    }
    lines.push((String::new(), Style::default()));
    for (i, (_, label)) in p.options.iter().enumerate() {
        let mark = if i == p.selected { "> " } else { "  " };
        lines.push((format!("{mark}{label}"), Style::default()));
    }
    let first = grid.rows.saturating_sub(lines.len());
    for (i, (text, style)) in lines.iter().enumerate() {
        let row = first + i;
        grid.clear_row(row);
        grid.put_str(left, row, text, right, *style);
    }
    grid.cursor = None;
}

/// Words: runs of characters that are not whitespace.
fn count_words(rope: &ropey::Rope) -> usize {
    let mut n = 0;
    let mut in_word = false;
    for chunk in rope.chunks() {
        // Bytes, not chars: much faster on big files. Multi-byte characters
        // are never ASCII whitespace, so they count as parts of words.
        for &b in chunk.as_bytes() {
            if b.is_ascii_whitespace() {
                in_word = false;
            } else if !in_word {
                in_word = true;
                n += 1;
            }
        }
    }
    n
}

/// `1204` as `1,204`.
fn group_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::parse_keys;

    fn app_with(text: &str, cols: usize, rows: usize) -> App {
        let mut app = App::new(Box::new(crate::disk::ReadOnlyDisk), None);
        app.doc = Document::from_bytes(None, text.as_bytes().to_vec(), None);
        app.layout();
        app.handle(Input::Resize { cols, rows }, Now::default());
        app
    }

    fn send(app: &mut App, keys: &str) {
        for i in parse_keys(keys).unwrap() {
            app.handle(i, Now::default());
        }
    }

    #[test]
    fn text_area_is_centred_with_margins() {
        assert_eq!(
            text_area(100, 20, 64),
            TextArea {
                left: 18,
                top: 1,
                width: 64,
                height: 18
            }
        );
        let narrow = text_area(30, 10, 64);
        assert_eq!((narrow.left, narrow.width), (1, 28));
    }

    #[test]
    fn typing_shows_in_the_grid() {
        let mut app = app_with("", 24, 6);
        send(&mut app, "The harbour was quiet when she came down");
        let grid = app.view(24, 6);
        let text = grid.to_text();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "");
        assert_eq!(lines[1], " The harbour was quiet");
        assert_eq!(lines[2], " when she came down");
        assert_eq!(grid.cursor, Some((19, 2)));
    }

    #[test]
    fn bom_is_kept_out_of_the_text_and_restored() {
        let mut app = app_with("\u{FEFF}hello", 20, 5);
        assert_eq!(app.editor().text(), "hello");
        send(&mut app, "<C-End>!");
        assert_eq!(app.text(), "\u{FEFF}hello!");
    }

    #[test]
    fn invalid_utf8_is_read_only() {
        let mut app = App::new(Box::new(crate::disk::ReadOnlyDisk), None);
        app.doc = Document::from_bytes(None, b"ab\xFFcd".to_vec(), None);
        app.layout();
        app.handle(Input::Resize { cols: 40, rows: 5 }, Now::default());
        send(&mut app, "x<BS>");
        assert_eq!(app.editor().text(), "ab\u{FFFD}cd");
        assert!(app.view(40, 5).to_text().contains("Read-only"));
    }

    #[test]
    fn text_size_steps_stops_and_is_remembered() {
        let mut app = app_with("", 40, 5);
        assert_eq!(app.text_size(), 21);
        assert_eq!(
            app.handle(Input::Key(KeyPress::ctrl(Key::Char('='))), Now::default()),
            vec![
                Effect::SetTextSize(28),
                Effect::WriteConfig {
                    text: "text_size = 2\ncolumn_width = \"full\"\nfont = \"Departure Mono\"\nautosave_seconds = 30\nstatus_bar = false\ntheme = \"Sand\"\nitalic = \"underline\"\ncursor_blink = false\ntypewriter = false\nopacity = 100\nnew_file_in_new_tab = true\nalways_on_top = false\n"
                        .into(),
                    keep_broken_copy: false
                },
                Effect::Redraw
            ]
        );
        assert!(app.view(40, 5).to_text().contains("Text size 2x"));
        send(&mut app, "<C-=><C-=><C-=>");
        assert_eq!(app.text_size(), 56);
        let effects = app.handle(Input::Key(KeyPress::ctrl(Key::Char('='))), Now::default());
        assert_eq!(effects, vec![Effect::Redraw]);
        assert!(app.view(40, 5).to_text().contains("largest"));
        send(&mut app, "<C--><C--><C--><C--><C-->");
        assert_eq!(app.text_size(), 14);
    }

    #[test]
    fn config_sets_the_starting_size_and_problems_are_shown_once() {
        let mut app = App::new(Box::new(crate::disk::ReadOnlyDisk), None);
        app.load_config(Some(
            "text_size = 1\nfont = \"JetBrains Mono\"\nother = true\n",
        ));
        assert_eq!(app.text_size(), 14);
        assert_eq!(app.font(), config::FontChoice::JetBrainsMono);
        app.load_config(Some("[[[ not toml"));
        app.handle(Input::Resize { cols: 80, rows: 5 }, Now::default());
        assert_eq!(app.text_size(), 21);
        assert!(
            app.view(80, 5)
                .to_text()
                .contains("config.toml could not be read")
        );
        send(&mut app, "<Right>");
        assert!(!app.view(80, 5).to_text().contains("config.toml"));
        // Changing a setting replaces the broken file, keeping a copy first.
        let effects = app.handle(Input::Key(KeyPress::ctrl(Key::Char('-'))), Now::default());
        assert!(effects.contains(&Effect::WriteConfig {
            text: "text_size = 1\ncolumn_width = \"full\"\nfont = \"Departure Mono\"\nautosave_seconds = 30\nstatus_bar = false\ntheme = \"Sand\"\nitalic = \"underline\"\ncursor_blink = false\ntypewriter = false\nopacity = 100\nnew_file_in_new_tab = true\nalways_on_top = false\n".into(),
            keep_broken_copy: true
        }));
    }

    #[test]
    fn text_uses_the_full_width_unless_a_column_width_is_set() {
        let line = "word ".repeat(30);
        let mut app = app_with(&line, 100, 6);
        let text = app.view(100, 6).to_text();
        // One cell of margin each side: rows hold up to 98 characters.
        assert!(text.lines().nth(1).unwrap().starts_with(" word"));
        // 19 words ("word " x 19, less the trailing space) plus the margin.
        assert_eq!(text.lines().nth(1).unwrap().trim_end().len(), 1 + 94);
        app.load_config(Some("column_width = 40"));
        let text = app.view(100, 6).to_text();
        let row = text.lines().nth(1).unwrap();
        assert_eq!(row.len() - row.trim_start().len(), 30);
        assert!(row.trim().len() <= 40);
    }

    #[test]
    fn wide_graphemes_fill_two_cells() {
        let mut app = app_with("a👩\u{200d}🚀b", 20, 5);
        send(&mut app, "<End>");
        let grid = app.view(20, 5);
        assert_eq!(grid.cell(2, 1).width, 2);
        assert_eq!(grid.cell(3, 1).width, 0);
        assert_eq!(grid.cell(4, 1).text, "b");
        assert_eq!(grid.cursor, Some((5, 1)));
    }
}
