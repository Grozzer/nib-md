//! Folders and files (SPEC.md sections 3 and 4): the welcome screen, the
//! menu, the file browser, new files and folders, rename and delete, and
//! switching files.

use std::io;
use std::path::{Path, PathBuf};

use super::LoadTarget;
use super::{App, Choice, Prompt, PromptKind, text_area};
use crate::disk::Stamp;
use crate::document::{Document, SaveResult};
use crate::grid::{Grid, Style};
use crate::input::{Effect, Key, KeyPress};
use crate::listing::{self, Item, ItemKind, ListView, Sort};
use crate::names;

/// A full-screen view on top of the writing screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Screen {
    Welcome {
        selected: usize,
    },
    Menu(ListView),
    Files(FileList),
    /// The menu's "Open tabs" list.
    Tabs(ListView),
    /// The Settings screen, with the selected row.
    Settings {
        selected: usize,
    },
    /// The keyboard shortcuts, scrolled this many rows.
    Shortcuts {
        scroll: usize,
    },
    /// Waiting for a file to load; Esc cancels.
    Opening {
        name: String,
        id: u64,
        /// Where the file goes when it arrives.
        target: super::LoadTarget,
    },
}

/// The file browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileList {
    /// The top folder: Left never goes above it.
    pub root: PathBuf,
    /// The folder shown.
    pub dir: PathBuf,
    pub view: ListView,
}

/// What a name typed into the name prompt is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamePurpose {
    /// `new_tab`: the file opens in a new tab (Ctrl+N while writing).
    NewFile {
        dir: PathBuf,
        new_tab: bool,
    },
    NewFolder {
        dir: PathBuf,
    },
    SaveAs {
        dir: PathBuf,
    },
    Rename {
        path: PathBuf,
        is_file: bool,
    },
    /// The writing folder, typed (in a terminal, which has no picker).
    WritingFolder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamePrompt {
    pub purpose: NamePurpose,
    pub label: String,
    pub input: LineInput,
    pub error: Option<String>,
}

/// One line of editable text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineInput {
    pub text: String,
    /// Byte offset.
    cursor: usize,
    /// Everything is selected: typing replaces it.
    pub all_selected: bool,
}

impl LineInput {
    pub fn new(text: &str, select_all: bool) -> Self {
        LineInput {
            text: text.into(),
            cursor: text.len(),
            all_selected: select_all && !text.is_empty(),
        }
    }

    fn take_selection(&mut self) -> bool {
        if self.all_selected {
            self.text.clear();
            self.cursor = 0;
            self.all_selected = false;
            return true;
        }
        false
    }

    pub fn insert(&mut self, s: &str) {
        self.take_selection();
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        self.text.insert_str(self.cursor, &s);
        self.cursor += s.len();
    }

    fn backspace(&mut self) {
        if self.take_selection() {
            return;
        }
        if let Some(c) = self.text[..self.cursor].chars().next_back() {
            self.cursor -= c.len_utf8();
            self.text.remove(self.cursor);
        }
    }

    fn delete(&mut self) {
        if self.take_selection() {
            return;
        }
        if self.cursor < self.text.len() {
            self.text.remove(self.cursor);
        }
    }

    fn key(&mut self, k: Key) {
        let selected = std::mem::replace(&mut self.all_selected, false);
        match k {
            Key::Left if selected => self.cursor = 0,
            Key::Left => {
                if let Some(c) = self.text[..self.cursor].chars().next_back() {
                    self.cursor -= c.len_utf8();
                }
            }
            Key::Right => {
                if let Some(c) = self.text[self.cursor..].chars().next() {
                    self.cursor += c.len_utf8();
                }
            }
            Key::Home => self.cursor = 0,
            Key::End => self.cursor = self.text.len(),
            _ => self.all_selected = selected,
        }
    }
}

/// The menu (Esc): label, shortcut.
const MENU: [(&str, &str); 12] = [
    ("Keep writing", ""),
    ("Files", "Ctrl+O"),
    ("Open tabs", "Ctrl+T"),
    ("New file", "Ctrl+N"),
    ("New folder", "Ctrl+Shift+N"),
    ("Save as new file...", "Ctrl+Shift+S"),
    ("Find", "Ctrl+F"),
    ("Copy file path", ""),
    ("Change writing folder...", ""),
    ("Settings", ""),
    ("Keyboard shortcuts", "F1"),
    ("Quit", "Ctrl+Q"),
];

fn bin_name() -> &'static str {
    if cfg!(windows) {
        "Recycle Bin"
    } else {
        "Trash"
    }
}

impl App {
    // ----- starting -----

    /// Start as the command line asks: a folder opens the browser there, a
    /// file opens, and nothing reopens the last file (or welcomes a new user).
    pub fn start(&mut self, arg: Option<PathBuf>, now: crate::time::Now) -> Vec<Effect> {
        self.now = now;
        // Remember full paths, not ones relative to where Nib was started.
        let arg = arg.map(|p| std::path::absolute(&p).unwrap_or(p));
        match arg {
            Some(p) if self.disk.list_dir(&p).is_ok() => {
                // Last time's tabs stay open behind the browser.
                if let Some(f) = self.restore_tabs(None) {
                    self.open(Some(f), now);
                }
                self.root = Some(self.root_for_folder(&p));
                self.screens.clear();
                let root = self.root.clone().unwrap_or_else(|| p.clone());
                self.push_files(root, p);
                vec![Effect::Redraw]
            }
            Some(p) => {
                let f = self.restore_tabs(Some(p.clone())).unwrap_or(p);
                self.open(Some(f), now)
            }
            None => {
                if let Some(f) = self.restore_tabs(None) {
                    return self.open(Some(f), now);
                }
                let last = self.state.last_file.clone();
                if let Some(f) = last.filter(|f| self.disk.stamp(f).ok().flatten().is_some()) {
                    self.open(Some(f), now)
                } else if self.state.library.is_none() {
                    self.screens = vec![Screen::Welcome { selected: 0 }];
                    vec![Effect::Redraw]
                } else {
                    self.open_files();
                    vec![Effect::Redraw]
                }
            }
        }
    }

    /// The top folder for browsing `dir`: the writing folder if `dir` is in
    /// it, otherwise `dir` itself (for this run only).
    fn root_for_folder(&self, dir: &Path) -> PathBuf {
        match &self.state.library {
            Some(lib) if dir.starts_with(lib) => lib.clone(),
            _ => dir.to_path_buf(),
        }
    }

    /// The top folder for browsing while a file is open: the current one if it
    /// holds the file, else the writing folder, else the file's own folder.
    pub(super) fn root_for_file(&self, file: &Path) -> Option<PathBuf> {
        if let Some(r) = &self.root
            && file.starts_with(r)
        {
            return Some(r.clone());
        }
        // The writing folder is remembered between runs and always browsed,
        // even when the open file is somewhere else.
        match &self.state.library {
            Some(lib) => Some(lib.clone()),
            None => file.parent().map(Path::to_path_buf),
        }
    }

    pub(super) fn write_state(&mut self) {
        self.remember_tabs();
        if let Some(p) = &self.state_path {
            let _ = self.disk.write_private(p, self.state.to_text().as_bytes());
        }
    }

    /// Remember where the cursor is in the open file.
    pub(super) fn remember_cursor(&mut self) {
        if let Some(p) = self.doc.path().map(Path::to_path_buf) {
            self.state.remember_cursor(&p, self.doc.editor.cursor());
        }
    }

    // ----- switching files -----

    /// Open a file from the browser: save the current one, then load the new
    /// one (off the UI thread when the desktop asks for that).
    pub(super) fn open_file(&mut self, path: PathBuf) -> Vec<Effect> {
        if self.doc.path() == Some(path.as_path()) {
            self.screens.clear();
            return vec![Effect::Redraw];
        }
        // Already open in another tab: go there.
        if let Some(i) = self.find_tab(&path) {
            return self.switch_tab(i);
        }
        self.leave_document();
        self.load(path, LoadTarget::Current)
    }

    /// Read `path` for `target`, off the UI thread when the desktop asks for
    /// that.
    pub(super) fn load(&mut self, path: PathBuf, target: LoadTarget) -> Vec<Effect> {
        let name = names::display_name(&file_name(&path)).to_string();
        if self.async_loading {
            self.load_id += 1;
            let id = self.load_id;
            self.screens.push(Screen::Opening { name, id, target });
            return vec![Effect::Load { id, path }];
        }
        let result = match self.disk.read(&path) {
            Ok(b) => Ok((b, self.disk.stamp(&path).ok().flatten())),
            Err(e) => Err(e.to_string()),
        };
        self.loaded(path, result, target)
    }

    /// A file arrived from [`Effect::Load`] (or was read directly).
    pub(super) fn loaded(
        &mut self,
        path: PathBuf,
        result: Result<(Vec<u8>, Option<Stamp>), String>,
        target: LoadTarget,
    ) -> Vec<Effect> {
        if let Some(Screen::Opening { .. }) = self.screens.last() {
            self.screens.pop();
        }
        match result {
            Ok((bytes, stamp)) => {
                let doc = Document::from_bytes(Some(path), bytes, stamp);
                self.install_in_tab(doc, target)
            }
            Err(e) => {
                self.notice = Some(format!("Could not open {}: {e}", file_name(&path)));
                if let LoadTarget::Existing(p) = &target {
                    self.drop_later_tab(p);
                }
                vec![Effect::Redraw]
            }
        }
    }

    /// Save (and remember the cursor of) the open file before another
    /// replaces it. If it cannot be saved, its recovery copy is kept and
    /// offered when it is next opened.
    pub(super) fn leave_document(&mut self) {
        self.remember_cursor();
        self.prompt = None;
        self.find = None;
        let result = self.save_now();
        let ok = matches!(
            result,
            SaveResult::Saved | SaveResult::Clean | SaveResult::ReadOnly
        ) || (result == SaveResult::NoFile && !self.doc.is_dirty());
        if !ok {
            let (doc, mut io) = self.io();
            doc.write_recovery(&mut io);
            let name = self.doc_name();
            self.notice = Some(format!(
                "{name} was not saved; a recovery copy is kept and offered when you open it."
            ));
        }
        self.doc.paused = false;
        self.write_state();
    }

    // ----- screens -----

    pub(super) fn open_menu(&mut self) {
        let items = MENU
            .iter()
            .enumerate()
            .map(|(i, (label, key))| Item::action(i, label, self.shortcut(key)))
            .collect();
        self.screens
            .push(Screen::Menu(ListView::new(items, Sort::Name)));
    }

    /// Ctrl+O: the file browser, at the open file's folder (or the top).
    pub(super) fn open_files(&mut self) {
        if matches!(self.screens.last(), Some(Screen::Files(_))) {
            return;
        }
        let root = self
            .root
            .clone()
            .or_else(|| self.state.library.clone())
            .or_else(|| self.doc.path().and_then(|p| self.root_for_file(p)));
        let Some(root) = root else {
            // Nothing to browse yet.
            self.screens = vec![Screen::Welcome { selected: 0 }];
            return;
        };
        let dir = self
            .doc
            .path()
            .and_then(Path::parent)
            .filter(|d| d.starts_with(&root))
            .map_or_else(|| root.clone(), Path::to_path_buf);
        self.root = Some(root.clone());
        self.push_files(root, dir);
    }

    fn push_files(&mut self, root: PathBuf, dir: PathBuf) {
        match browser_items(self.disk.as_mut(), &dir) {
            Ok(items) => {
                let mut view = ListView::new(items, self.sort);
                // Start on the open file, else the first file or folder; the
                // "New file..." entries sit just above.
                let first_real = view
                    .visible()
                    .iter()
                    .position(|i| !matches!(i.kind, ItemKind::Create(_)));
                view.selected = first_real.unwrap_or(0);
                view.select_path(self.doc.path());
                self.screens
                    .push(Screen::Files(FileList { root, dir, view }));
            }
            Err(e) => self.notice = Some(format!("Could not open {}: {e}", file_name(&dir))),
        }
    }

    /// Show `dir` in the browser on top (or open the browser there).
    fn show_folder(&mut self, dir: PathBuf) {
        let root = match self.screens.last() {
            Some(Screen::Files(f)) => {
                let root = f.root.clone();
                self.screens.pop();
                root
            }
            _ => self.root.clone().unwrap_or_else(|| dir.clone()),
        };
        self.push_files(root, dir);
    }

    /// Rebuild the browser after files changed.
    pub(super) fn refresh_lists(&mut self) {
        for i in 0..self.screens.len() {
            if let Screen::Files(f) = &self.screens[i] {
                let dir = f.dir.clone();
                let items = browser_items(self.disk.as_mut(), &dir).unwrap_or_default();
                if let Screen::Files(f) = &mut self.screens[i] {
                    f.view.refresh(items);
                }
            }
        }
    }

    /// Keys while a screen is showing.
    pub(super) fn screen_key(&mut self, k: KeyPress) -> Vec<Effect> {
        let page = self.rows.saturating_sub(5).max(1) as isize;
        let Some(top) = self.screens.last_mut() else {
            return Vec::new();
        };
        match top {
            Screen::Opening { .. } => {
                if k.key == Key::Escape {
                    self.screens.pop();
                }
                Vec::new()
            }
            Screen::Settings { selected } => {
                let selected = *selected;
                self.settings_key(selected, k)
            }
            Screen::Shortcuts { scroll } => {
                let scroll = *scroll;
                self.shortcuts_key(scroll, k)
            }
            Screen::Welcome { selected } => match k.key {
                Key::Up | Key::Down => {
                    *selected = 1 - *selected;
                    Vec::new()
                }
                Key::Enter if *selected == 0 => self.pick_folder(),
                Key::Enter | Key::Escape => {
                    self.screens.clear();
                    Vec::new()
                }
                _ => Vec::new(),
            },
            Screen::Menu(view) | Screen::Tabs(view) => {
                if !list_nav(view, k, page) {
                    return self.list_action(k);
                }
                Vec::new()
            }
            Screen::Files(f) => {
                if !list_nav(&mut f.view, k, page) {
                    return self.list_action(k);
                }
                Vec::new()
            }
        }
    }

    fn top_view(&mut self) -> Option<&mut ListView> {
        match self.screens.last_mut() {
            Some(Screen::Menu(v) | Screen::Tabs(v)) => Some(v),
            Some(Screen::Files(f)) => Some(&mut f.view),
            _ => None,
        }
    }

    /// Typing in a list filters it.
    pub(super) fn screen_text(&mut self, s: &str) {
        if let Some(v) = self.top_view() {
            v.type_filter(s);
        }
    }

    /// List keys that act on the selected item.
    fn list_action(&mut self, k: KeyPress) -> Vec<Effect> {
        let item = self.top_view().and_then(|v| v.current().cloned());
        match k.key {
            Key::Escape => {
                // Esc clears the filter if there is one, otherwise goes back.
                match self.top_view() {
                    Some(v) if !v.filter.is_empty() => v.filter.clear(),
                    _ => {
                        self.screens.pop();
                    }
                }
            }
            Key::Backspace => {
                if let Some(v) = self.top_view() {
                    v.backspace_filter();
                }
            }
            Key::Tab => {
                if let Some(Screen::Files(f)) = self.screens.last_mut() {
                    f.view.toggle_sort();
                    self.sort = f.view.sort;
                }
            }
            Key::Left => {
                if let Some(Screen::Files(f)) = self.screens.last()
                    && f.dir != f.root
                    && let Some(parent) = f.dir.parent().map(Path::to_path_buf)
                {
                    let came_from = f.dir.clone();
                    self.show_folder(parent);
                    if let Some(Screen::Files(f)) = self.screens.last_mut() {
                        f.view.select_path(Some(&came_from));
                    }
                }
            }
            Key::Enter | Key::Right => {
                if let Some(item) = item {
                    return self.choose_item(item, k.key == Key::Right, k.ctrl);
                }
            }
            Key::F(2) => {
                if let Some(item) = item {
                    self.ask_rename(&item);
                }
            }
            Key::Delete => {
                if let Some(item) = item {
                    self.ask_delete(&item);
                }
            }
            _ => {}
        }
        Vec::new()
    }

    fn choose_item(&mut self, item: Item, right: bool, ctrl: bool) -> Vec<Effect> {
        if let (Some(Screen::Tabs(_)), ItemKind::Action(i)) = (self.screens.last(), item.kind) {
            return self.switch_tab(i);
        }
        match (item.kind, item.path) {
            (ItemKind::Action(i), _) if !right => self.menu_action(i),
            (ItemKind::Create(0), _) if !right => {
                self.ask_new_file();
                Vec::new()
            }
            (ItemKind::Create(_), _) if !right => {
                self.ask_new_folder();
                Vec::new()
            }
            (ItemKind::File, Some(p)) if ctrl => self.open_in_new_tab(p),
            (ItemKind::File, Some(p)) if !right => self.open_file(p),
            (ItemKind::Folder, Some(p)) => {
                self.show_folder(p);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn menu_action(&mut self, i: usize) -> Vec<Effect> {
        let Some((label, _)) = MENU.get(i) else {
            return Vec::new();
        };
        // Lists open on top of the menu, so Esc comes back to it; other
        // actions leave the menu.
        let list = matches!(*label, "Files" | "Open tabs");
        if !list && matches!(self.screens.last(), Some(Screen::Menu(_))) {
            self.screens.pop();
        }
        match *label {
            "Keep writing" => self.screens.clear(),
            "Files" => self.open_files(),
            "Open tabs" => self.open_tab_list(),
            "New file" => self.ask_new_file(),
            "New folder" => self.ask_new_folder(),
            "Save as new file..." => self.ask_save_as(),
            "Find" => {
                self.screens.clear();
                self.start_find();
            }
            "Copy file path" => {
                self.screens.clear();
                return self.copy_path();
            }
            "Change writing folder..." => return self.pick_folder(),
            "Settings" => self.screens.push(Screen::Settings { selected: 0 }),
            "Keyboard shortcuts" => self.screens.push(Screen::Shortcuts { scroll: 0 }),
            "Quit" => return self.quit(),
            other => debug_assert!(false, "menu entry {other} does nothing"),
        }
        Vec::new()
    }

    /// Put the open file's full path (or the writing folder's) on the
    /// clipboard.
    pub(super) fn copy_path(&mut self) -> Vec<Effect> {
        let path = self
            .doc
            .path()
            .map(Path::to_path_buf)
            .or_else(|| self.root.clone())
            .or_else(|| self.state.library.clone());
        match path {
            Some(p) => {
                self.notice = Some("Copied the path.".into());
                vec![Effect::SetClipboard(p.to_string_lossy().into_owned())]
            }
            None => {
                self.notice = Some("There is no file or folder to copy yet.".into());
                Vec::new()
            }
        }
    }

    /// The folder picker answered: this is the writing folder now.
    /// Choose the writing folder: the system picker, or in a terminal a
    /// typed path.
    pub(super) fn pick_folder(&mut self) -> Vec<Effect> {
        if !self.terminal {
            return vec![Effect::PickFolder];
        }
        let start = self
            .state
            .library
            .clone()
            .or_else(|| self.home.clone())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.name_prompt = Some(NamePrompt {
            purpose: NamePurpose::WritingFolder,
            label: "Writing folder:".into(),
            // Selected: typing replaces it, arrows keep it to edit.
            input: LineInput::new(&start, true),
            error: None,
        });
        Vec::new()
    }

    /// A writing folder typed in a terminal. `~` is the home folder.
    fn typed_folder(&mut self, typed: &str) -> Result<Vec<Effect>, String> {
        let typed = typed.trim();
        if typed.is_empty() {
            return Err("Type the path of a folder.".into());
        }
        let path = match (typed.strip_prefix('~'), &self.home) {
            (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
                home.join(rest.trim_start_matches(['/', '\\']))
            }
            _ => PathBuf::from(typed),
        };
        if self.disk.list_dir(&path).is_err() {
            return Err(format!("There is no folder at {}.", path.display()));
        }
        Ok(self.folder_picked(Some(path)))
    }

    pub(super) fn folder_picked(&mut self, path: Option<PathBuf>) -> Vec<Effect> {
        let Some(path) = path else {
            return Vec::new();
        };
        self.state.library = Some(path.clone());
        self.write_state();
        self.root = Some(path.clone());
        self.screens.clear();
        self.push_files(path.clone(), path);
        Vec::new()
    }

    // ----- new, rename, delete -----

    /// The folder new files and folders go in: the browser's, else the open
    /// file's, else the writing folder.
    fn new_item_dir(&self) -> Option<PathBuf> {
        for s in self.screens.iter().rev() {
            if let Screen::Files(f) = s {
                return Some(f.dir.clone());
            }
        }
        self.doc
            .path()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| self.root.clone())
            .or_else(|| self.state.library.clone())
    }

    pub(super) fn ask_new_file(&mut self) {
        let Some(dir) = self.new_item_dir() else {
            self.notice = Some("Choose your writing folder first.".into());
            self.screens = vec![Screen::Welcome { selected: 0 }];
            return;
        };
        let today = self.now.local.date();
        // While writing, the new file gets its own tab (unless the setting
        // says otherwise), shown as a blank page behind the prompt; Esc goes
        // back. From Files it opens in this tab, as Enter does there.
        let new_tab = self.settings.new_file_in_new_tab
            && self.screens.is_empty()
            && !self.current_is_blank();
        self.name_prompt = Some(NamePrompt {
            purpose: NamePurpose::NewFile { dir, new_tab },
            label: "New file:".into(),
            input: LineInput::new(&today, true),
            error: None,
        });
    }

    /// Ctrl+Shift+S: ask for a name to save this text under, in the open
    /// file's folder (or the browser's, or the writing folder).
    pub(super) fn ask_save_as(&mut self) {
        if self.doc.is_read_only() {
            self.notice = Some(
                "This file is not UTF-8 text, so Nib cannot save a copy without changing it."
                    .into(),
            );
            return;
        }
        let Some(dir) = self.new_item_dir() else {
            self.notice = Some("Choose your writing folder first.".into());
            self.screens = vec![Screen::Welcome { selected: 0 }];
            return;
        };
        let suggestion = match self.doc.path().and_then(Path::file_stem) {
            Some(stem) => format!("{} copy", stem.to_string_lossy()),
            None => self.now.local.date(),
        };
        self.name_prompt = Some(NamePrompt {
            purpose: NamePurpose::SaveAs { dir },
            label: "Save as new file:".into(),
            input: LineInput::new(&suggestion, true),
            error: None,
        });
    }

    fn save_as(&mut self, dir: &Path, typed: &str) -> Result<Vec<Effect>, String> {
        let name = names::new_file_name(typed)?;
        let path = dir.join(&name);
        // Write first, so the old file is only left once the new one holds
        // the text.
        self.remember_cursor();
        let (doc, mut io) = self.io();
        doc.save_as(&mut io, path.clone())?;
        if self.root.as_deref().is_none_or(|r| !path.starts_with(r)) {
            self.root = self.root_for_file(&path);
        }
        self.state.remember_cursor(&path, self.doc.editor.cursor());
        self.state.last_file = Some(path.clone());
        self.write_state();
        self.screens.clear();
        self.refresh_lists();
        self.notice = Some(format!("Saved as {name}."));
        Ok(vec![
            Effect::SetTitle(self.title()),
            Effect::WatchFile(Some(path)),
            Effect::Redraw,
        ])
    }

    pub(super) fn ask_new_folder(&mut self) {
        let Some(dir) = self.new_item_dir() else {
            self.notice = Some("Choose your writing folder first.".into());
            self.screens = vec![Screen::Welcome { selected: 0 }];
            return;
        };
        self.name_prompt = Some(NamePrompt {
            purpose: NamePurpose::NewFolder { dir },
            label: "New folder:".into(),
            input: LineInput::new("", false),
            error: None,
        });
    }

    fn ask_rename(&mut self, item: &Item) {
        let (Some(path), ItemKind::File | ItemKind::Folder) = (&item.path, item.kind) else {
            return;
        };
        let is_file = item.kind == ItemKind::File;
        self.name_prompt = Some(NamePrompt {
            purpose: NamePurpose::Rename {
                path: path.clone(),
                is_file,
            },
            label: "Rename to:".into(),
            input: LineInput::new(&item.label, true),
            error: None,
        });
    }

    fn ask_delete(&mut self, item: &Item) {
        let (Some(p), ItemKind::File | ItemKind::Folder) = (&item.path, item.kind) else {
            return;
        };
        let what = if item.kind == ItemKind::Folder {
            format!("the folder {} and everything in it", item.label)
        } else {
            item.label.clone()
        };
        self.prompt = Some(Prompt {
            kind: PromptKind::ConfirmDelete { path: p.clone() },
            message: vec![format!("Move {what} to the {}?", bin_name())],
            options: vec![
                (Choice::Cancel, "Cancel"),
                (Choice::Delete, "Move it to the bin"),
            ],
            selected: 0,
            cancel: Choice::Cancel,
        });
    }

    /// The user confirmed moving `path` to the bin.
    pub(super) fn delete(&mut self, path: &Path) {
        let name = file_name(path);
        if let Err(e) = self.disk.trash(path) {
            // Never fall back to deleting for good.
            self.notice = Some(format!(
                "Nothing was deleted: could not use the {} ({e}).",
                bin_name()
            ));
            return;
        }
        if self.doc.path().is_some_and(|d| d.starts_with(path)) {
            let old = self.doc.path().map(Path::to_path_buf);
            if let Some(rec) = &self.recovery {
                let _ = rec.remove(self.disk.as_mut(), old.as_deref());
            }
            if self.tab_count() > 1 {
                // Its tab closes, showing the next one.
                let effects = self.drop_current_tab();
                self.pending.extend(effects);
            } else {
                self.doc = Document::untitled();
                self.layout();
                self.write_state();
                self.pending.push(Effect::SetTitle(self.title()));
                self.pending.push(Effect::WatchFile(None));
            }
        }
        self.delete_in_tabs(path);
        self.write_state();
        self.notice = Some(format!("Moved {name} to the {}.", bin_name()));
        self.refresh_lists();
    }

    /// Keys while the name prompt is open.
    pub(super) fn name_key(&mut self, k: KeyPress) -> Vec<Effect> {
        let Some(p) = &mut self.name_prompt else {
            return Vec::new();
        };
        match k.key {
            Key::Escape => self.name_prompt = None,
            Key::Enter => return self.confirm_name(),
            Key::Backspace => p.input.backspace(),
            Key::Delete => p.input.delete(),
            other => p.input.key(other),
        }
        Vec::new()
    }

    fn confirm_name(&mut self) -> Vec<Effect> {
        let Some(p) = self.name_prompt.clone() else {
            return Vec::new();
        };
        let typed = p.input.text.trim_end().to_string();
        let result = match &p.purpose {
            NamePurpose::NewFile { dir, new_tab } => self.create_file(dir, &typed, *new_tab),
            NamePurpose::NewFolder { dir } => self.create_folder(dir, &typed),
            NamePurpose::SaveAs { dir } => self.save_as(dir, &typed),
            NamePurpose::Rename { path, is_file } => self.rename(path, *is_file, &typed),
            NamePurpose::WritingFolder => self.typed_folder(&typed),
        };
        match result {
            Ok(effects) => {
                self.name_prompt = None;
                effects
            }
            Err(msg) => {
                if let Some(p) = &mut self.name_prompt {
                    p.error = Some(msg);
                }
                Vec::new()
            }
        }
    }

    fn exists(&mut self, p: &Path) -> bool {
        self.disk.stamp(p).ok().flatten().is_some()
    }

    fn create_file(
        &mut self,
        dir: &Path,
        typed: &str,
        new_tab: bool,
    ) -> Result<Vec<Effect>, String> {
        let name = names::new_file_name(typed)?;
        let path = dir.join(&name);
        if self.exists(&path) {
            return Err(format!("There is already a file called {name}."));
        }
        self.disk
            .write_new(&path, b"")
            .map_err(|e| format!("Could not make {name}: {e}"))?;
        let stamp = self.disk.stamp(&path).ok().flatten();
        let doc = Document::from_bytes(Some(path), Vec::new(), stamp);
        if new_tab {
            return Ok(self.install_in_tab(doc, super::LoadTarget::NewTab));
        }
        self.leave_document();
        Ok(self.install(doc))
    }

    fn create_folder(&mut self, dir: &Path, typed: &str) -> Result<Vec<Effect>, String> {
        names::check(typed)?;
        let path = dir.join(typed);
        if self.exists(&path) {
            return Err(format!("There is already something called {typed}."));
        }
        self.disk
            .create_dir(&path)
            .map_err(|e| format!("Could not make {typed}: {e}"))?;
        // Show the new, empty folder, ready for Ctrl+N.
        if !matches!(self.screens.last(), Some(Screen::Files(_))) {
            self.screens.clear();
            if self.root.is_none() {
                self.root = Some(self.root_for_folder(dir));
            }
        }
        self.show_folder(path);
        Ok(vec![Effect::Redraw])
    }

    fn rename(&mut self, from: &Path, is_file: bool, typed: &str) -> Result<Vec<Effect>, String> {
        let name = if is_file {
            // Keep a non-Markdown extension the user did not type.
            let old_ext = from.extension().map(|e| e.to_string_lossy().to_lowercase());
            match old_ext.as_deref() {
                Some(ext) if ext != "md" && !names::is_text_file(typed) => {
                    names::check(typed)?;
                    format!("{typed}.{ext}")
                }
                _ => names::new_file_name(typed)?,
            }
        } else {
            names::check(typed)?;
            typed.to_string()
        };
        let to = from.with_file_name(&name);
        if to == from {
            return Ok(Vec::new());
        }
        // A change of case only is the same file on Windows and macOS.
        let same_file = from
            .file_name()
            .is_some_and(|f| f.to_string_lossy().to_lowercase() == name.to_lowercase());
        if !same_file && self.exists(&to) {
            return Err(format!("There is already something called {name}."));
        }
        self.disk
            .rename(from, &to)
            .map_err(|e| format!("Could not rename: {e}"))?;
        let mut effects = Vec::new();
        if let Some(doc_path) = self.doc.path().map(Path::to_path_buf)
            && let Some(new_path) = names::rebase(&doc_path, from, &to)
        {
            if let Some(rec) = &self.recovery {
                let old_copy = rec.file_for(Some(&doc_path));
                if self.disk.stamp(&old_copy).ok().flatten().is_some() {
                    let _ = self.disk.rename(&old_copy, &rec.file_for(Some(&new_path)));
                }
            }
            self.doc.set_path(new_path.clone());
            effects.push(Effect::SetTitle(self.title()));
            effects.push(Effect::WatchFile(Some(new_path)));
        }
        for s in &mut self.screens {
            if let Screen::Files(f) = s
                && let Some(new) = names::rebase(&f.dir, from, &to)
            {
                f.dir = new;
            }
        }
        self.state.renamed(from, &to);
        self.rename_in_tabs(from, &to);
        self.write_state();
        self.refresh_lists();
        if let Some(Screen::Files(f)) = self.screens.last_mut() {
            f.view.select_path(Some(&to));
        }
        Ok(effects)
    }

    // ----- drawing -----

    pub(super) fn draw_screen(&self, grid: &mut Grid, screen: &Screen) {
        let area = text_area(grid.cols, grid.rows, self.column_limit().min(72));
        let (left, right) = (area.left, area.left + area.width);
        match screen {
            Screen::Welcome { selected } => {
                let lines = [
                    "Welcome to Nib.",
                    "",
                    "Nib keeps your writing as ordinary Markdown files in a folder",
                    "you choose, such as OneDrive\\Writing.",
                    "",
                ];
                let mut row = 1;
                for l in lines {
                    grid.put_str(left, row, l, right, Style::default());
                    row += 1;
                }
                for (i, opt) in ["Choose your writing folder", "Not now"].iter().enumerate() {
                    let mark = if i == *selected { "> " } else { "  " };
                    grid.put_str(left, row, &format!("{mark}{opt}"), right, Style::default());
                    row += 1;
                }
            }
            Screen::Settings { selected } => self.draw_settings(grid, *selected),
            Screen::Shortcuts { scroll } => self.draw_shortcuts(grid, *scroll),
            Screen::Opening { name, .. } => {
                grid.put_str(
                    left,
                    1,
                    &format!("Opening {name}..."),
                    right,
                    Style::default(),
                );
                grid.put_str(left, 3, "Esc to cancel", right, Style::DIM);
            }
            Screen::Menu(v) => self.draw_list(grid, None, v, "", (left, right), 1),
            Screen::Tabs(v) => {
                grid.put_str(left, 1, "Open tabs", right, Style::default());
                self.draw_list(grid, None, v, "", (left, right), 3);
            }
            Screen::Files(f) => {
                // The folder's path from the top folder: `Writing / Stories`.
                let mut title = file_name(&f.root);
                if let Ok(rest) = f.dir.strip_prefix(&f.root) {
                    for c in rest.components() {
                        title.push_str(" / ");
                        title.push_str(&c.as_os_str().to_string_lossy());
                    }
                }
                let empty = "No files here yet.".to_string();
                self.draw_list(
                    grid,
                    Some((&title, f.view.sort)),
                    &f.view,
                    &empty,
                    (left, right),
                    3,
                );
            }
        }
    }

    fn draw_list(
        &self,
        grid: &mut Grid,
        header: Option<(&str, Sort)>,
        view: &ListView,
        empty: &str,
        (left, right): (usize, usize),
        first_row: usize,
    ) {
        if let Some((title, sort)) = header {
            grid.put_str(left, 1, title, right, Style::default());
            let label = sort.label();
            let x = right.saturating_sub(label.len());
            grid.put_str(x, 1, label, right, Style::DIM);
        }
        let items = view.visible();
        let bottom = grid.rows.saturating_sub(1);
        let space = bottom.saturating_sub(first_row + 1).max(1);
        if items.is_empty() && !view.filter.is_empty() {
            let msg = if view.filter.is_empty() {
                empty.to_string()
            } else {
                format!("Nothing matches \"{}\".", view.filter)
            };
            grid.put_str(left, first_row, &msg, right, Style::DIM);
        }
        let start = (view.selected + 1).saturating_sub(space);
        for (n, item) in items.iter().enumerate().skip(start).take(space) {
            let row = first_row + n - start;
            let mark = if n == view.selected { "> " } else { "  " };
            let label = match item.kind {
                ItemKind::Folder => format!("{mark}{} /", item.label),
                _ => format!("{mark}{}", item.label),
            };
            let note = if item.note.is_empty() {
                self.now.age_label(item.modified)
            } else {
                item.note.clone()
            };
            let note_x = right.saturating_sub(crate::text::str_width(&note));
            grid.put_str(
                left,
                row,
                &label,
                note_x.saturating_sub(1),
                Style::default(),
            );
            grid.put_str(note_x, row, &note, right, Style::DIM);
        }
        // A folder with nothing in it yet says so under the "New file..."
        // entries.
        let only_create =
            !items.is_empty() && items.iter().all(|i| matches!(i.kind, ItemKind::Create(_)));
        if only_create && items.len() < space {
            grid.put_str(left, first_row + items.len() + 1, empty, right, Style::DIM);
        }
        if !view.filter.is_empty() {
            grid.put_str(
                left,
                bottom,
                &format!("Filter: {}", view.filter),
                right,
                Style::DIM,
            );
        } else if header.is_some() {
            // The browser: say what the keys do, most useful first, as many
            // as fit.
            let parts = [
                format!("{} new file", self.shortcut("Ctrl+N")),
                format!("{} new folder", self.shortcut("Ctrl+Shift+N")),
                "F2 rename".to_string(),
                "Delete to bin".to_string(),
                "Type to filter".to_string(),
            ];
            let mut hint = String::new();
            for p in parts {
                let next = if hint.is_empty() {
                    p
                } else {
                    format!("{hint}   {p}")
                };
                if crate::text::str_width(&next) > right - left {
                    break;
                }
                hint = next;
            }
            grid.put_str(left, bottom, &hint, right, Style::DIM);
        }
    }

    pub(super) fn draw_name_prompt(&self, grid: &mut Grid, p: &NamePrompt) {
        // Line up with the list on screen, or with the text while writing.
        let limit = if self.screens.is_empty() {
            self.column_limit()
        } else {
            self.column_limit().min(72)
        };
        let area = text_area(grid.cols, grid.rows, limit);
        let (left, right) = (area.left, area.left + area.width);
        let rows = grid.rows;
        if rows < 3 {
            return;
        }
        let (row, hint_row) = (rows - 2, rows - 1);
        grid.clear_row(row - 1);
        grid.clear_row(row);
        grid.clear_row(hint_row);
        let x = grid.put_str(left, row, &p.label, right, Style::DIM) + 1;
        let end = grid.put_str(x, row, &p.input.text, right, Style::default());
        if p.input.all_selected {
            for c in x..end {
                grid.set_selected(c, row);
            }
        }
        let cursor_x = x + crate::text::str_width(&p.input.text[..p.input.cursor]);
        grid.cursor = Some((cursor_x.min(right), row));
        let hint = match &p.error {
            Some(e) => e.clone(),
            None => "Enter to confirm, Esc to cancel".into(),
        };
        let style = if p.error.is_some() {
            Style::default()
        } else {
            Style::DIM
        };
        grid.put_str(left, hint_row, &hint, right, style);
    }
}

/// Movement keys shared by every list. Returns false for keys it does not
/// handle.
fn list_nav(view: &mut ListView, k: KeyPress, page: isize) -> bool {
    match k.key {
        Key::Up => view.move_by(-1),
        Key::Down => view.move_by(1),
        Key::Home => view.selected = 0,
        Key::End => view.to_end(),
        Key::PageUp => view.move_by(-page),
        Key::PageDown => view.move_by(page),
        _ => return false,
    }
    true
}

/// "New file..." and "New folder..." first, then the folder's files and
/// subfolders.
fn browser_items(disk: &mut dyn crate::disk::Disk, dir: &Path) -> io::Result<Vec<Item>> {
    let mut items = listing::folder_items(disk, dir)?;
    for (i, label) in ["New file...", "New folder..."].iter().enumerate() {
        items.push(Item {
            label: (*label).into(),
            path: None,
            kind: ItemKind::Create(i),
            modified: None,
            note: String::new(),
        });
    }
    Ok(items)
}

pub(super) fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string_lossy().into_owned())
}

/// Read a whole file and its stamp, for loading off the UI thread.
pub fn load_file(path: &Path) -> Result<(Vec<u8>, Option<Stamp>), String> {
    use crate::disk::{Disk, RealDisk};
    let mut d = RealDisk;
    let bytes = d.read(path).map_err(|e: io::Error| e.to_string())?;
    Ok((bytes, d.stamp(path).ok().flatten()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_entry_does_something() {
        for i in 0..MENU.len() {
            let mut app = App::new(Box::new(crate::disk::ReadOnlyDisk), None);
            app.open_menu();
            // Panics (in tests) on an entry with no action.
            app.menu_action(i);
        }
    }
}
