//! Projects and files (SPEC.md sections 3 and 4): the welcome screen, the
//! menu, file and project lists, new files and projects, rename and delete,
//! and switching files.

use std::io;
use std::path::{Path, PathBuf};

use super::{App, Choice, Prompt, PromptKind, text_area};
use crate::disk::Stamp;
use crate::document::{Document, SaveResult};
use crate::grid::{Grid, Style};
use crate::input::{Effect, FolderPurpose, Key, KeyPress};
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
    Projects(ListView),
    /// Waiting for a file to load; Esc cancels.
    Opening {
        name: String,
        id: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileList {
    /// The project folder: Left never goes above it.
    pub root: PathBuf,
    /// The folder shown.
    pub dir: PathBuf,
    pub view: ListView,
}

/// What a name typed into the name prompt is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamePurpose {
    NewFile { dir: PathBuf },
    NewProject,
    Rename { path: PathBuf, is_file: bool },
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
const MENU: [(&str, &str); 8] = [
    ("Keep writing", ""),
    ("Files in this project", "Ctrl+O"),
    ("All projects", "Ctrl+Shift+O"),
    ("New file", "Ctrl+N"),
    ("New project", "Ctrl+T"),
    ("Find", "Ctrl+F"),
    ("Settings", ""),
    ("Quit", "Ctrl+Q"),
];

/// The projects list's entry for choosing the library.
const CHOOSE_LIBRARY: usize = 100;

fn bin_name() -> &'static str {
    if cfg!(windows) {
        "Recycle Bin"
    } else {
        "Trash"
    }
}

impl App {
    // ----- starting -----

    /// Start as the command line asks: a folder opens its file list, a file
    /// opens, and nothing reopens the last file (or welcomes a new user).
    pub fn start(&mut self, arg: Option<PathBuf>, now: crate::time::Now) -> Vec<Effect> {
        self.now = now;
        match arg {
            Some(p) if self.disk.list_dir(&p).is_ok() => self.open_folder(p),
            Some(p) => self.open(Some(p), now),
            None => {
                let last = self.state.last_file.clone();
                if let Some(f) = last.filter(|f| self.disk.stamp(f).ok().flatten().is_some()) {
                    self.open(Some(f), now)
                } else if self.state.library.is_none() {
                    self.screens = vec![Screen::Welcome { selected: 0 }];
                    vec![Effect::Redraw]
                } else {
                    self.open_projects();
                    vec![Effect::Redraw]
                }
            }
        }
    }

    /// Open a folder as a project (from the command line or the picker).
    pub fn open_folder(&mut self, dir: PathBuf) -> Vec<Effect> {
        if !self.in_library(&dir) {
            self.state.add_recent(&dir);
            self.write_state();
        }
        self.project = Some(dir.clone());
        self.screens.clear();
        self.push_files(dir.clone(), dir);
        vec![Effect::Redraw]
    }

    fn in_library(&self, p: &Path) -> bool {
        self.state
            .library
            .as_deref()
            .is_some_and(|l| p.starts_with(l))
    }

    /// The project a file belongs to: its folder in the library, or the folder
    /// it is in.
    pub(super) fn project_for(&self, file: &Path) -> Option<PathBuf> {
        if let Some(cur) = &self.project
            && file.starts_with(cur)
        {
            return Some(cur.clone());
        }
        if let Some(lib) = &self.state.library
            && let Ok(rest) = file.strip_prefix(lib)
            && rest.components().count() > 1
            && let Some(first) = rest.components().next()
        {
            return Some(lib.join(first));
        }
        file.parent().map(Path::to_path_buf)
    }

    pub(super) fn write_state(&mut self) {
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

    /// Open a file from a list: save the current one, then load the new one
    /// (off the UI thread when the desktop asks for that).
    pub(super) fn open_file(&mut self, path: PathBuf) -> Vec<Effect> {
        if self.doc.path() == Some(path.as_path()) {
            self.screens.clear();
            return vec![Effect::Redraw];
        }
        self.leave_document();
        let name = names::display_name(&file_name(&path)).to_string();
        if self.async_loading {
            self.load_id += 1;
            let id = self.load_id;
            self.screens.push(Screen::Opening { name, id });
            return vec![Effect::Load { id, path }];
        }
        let result = match self.disk.read(&path) {
            Ok(b) => Ok((b, self.disk.stamp(&path).ok().flatten())),
            Err(e) => Err(e.to_string()),
        };
        self.loaded(path, result)
    }

    /// A file arrived from [`Effect::Load`] (or was read directly).
    pub(super) fn loaded(
        &mut self,
        path: PathBuf,
        result: Result<(Vec<u8>, Option<Stamp>), String>,
    ) -> Vec<Effect> {
        if let Some(Screen::Opening { .. }) = self.screens.last() {
            self.screens.pop();
        }
        match result {
            Ok((bytes, stamp)) => {
                let doc = Document::from_bytes(Some(path), bytes, stamp);
                self.install(doc)
            }
            Err(e) => {
                self.notice = Some(format!("Could not open {}: {e}", file_name(&path)));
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

    /// Ctrl+O: the open project's files (or the projects list if there is no
    /// project yet).
    pub(super) fn open_files(&mut self) {
        let root = self
            .project
            .clone()
            .or_else(|| self.doc.path().and_then(|p| self.project_for(p)));
        match root {
            Some(root) => {
                if matches!(self.screens.last(), Some(Screen::Files(f)) if f.root == root) {
                    return;
                }
                self.project = Some(root.clone());
                self.push_files(root.clone(), root);
            }
            None => self.open_projects(),
        }
    }

    fn push_files(&mut self, root: PathBuf, dir: PathBuf) {
        match listing::folder_items(self.disk.as_mut(), &dir, false) {
            Ok(items) => {
                let mut view = ListView::new(items, self.sort);
                view.select_path(self.doc.path());
                self.screens
                    .push(Screen::Files(FileList { root, dir, view }));
            }
            Err(e) => self.notice = Some(format!("Could not open {}: {e}", file_name(&dir))),
        }
    }

    /// Ctrl+Shift+O: library projects, then recent folders, then "Open another
    /// folder...".
    pub(super) fn open_projects(&mut self) {
        if matches!(self.screens.last(), Some(Screen::Projects(_))) {
            return;
        }
        let items = self.project_items();
        let mut view = ListView::new(items, self.sort);
        view.select_path(self.project.as_deref());
        self.screens.push(Screen::Projects(view));
    }

    fn project_items(&mut self) -> Vec<Item> {
        let mut items = match self.state.library.clone() {
            Some(lib) => listing::folder_items(self.disk.as_mut(), &lib, true).unwrap_or_default(),
            None => Vec::new(),
        };
        for dir in self.state.recent.clone() {
            if self.in_library(&dir) || self.disk.list_dir(&dir).is_err() {
                continue;
            }
            items.push(Item {
                label: file_name(&dir),
                path: Some(dir.clone()),
                kind: ItemKind::Recent,
                modified: None,
                note: "recent".into(),
            });
        }
        if self.state.library.is_none() {
            items.push(Item::action(
                CHOOSE_LIBRARY,
                "Choose your writing folder...",
                String::new(),
            ));
        }
        items.push(Item {
            label: "Open another folder...".into(),
            path: None,
            kind: ItemKind::OpenOther,
            modified: None,
            note: String::new(),
        });
        items
    }

    /// Rebuild the lists on screen after files changed.
    pub(super) fn refresh_lists(&mut self) {
        for i in 0..self.screens.len() {
            match &self.screens[i] {
                Screen::Files(f) => {
                    let dir = f.dir.clone();
                    let items =
                        listing::folder_items(self.disk.as_mut(), &dir, false).unwrap_or_default();
                    if let Screen::Files(f) = &mut self.screens[i] {
                        f.view.refresh(items);
                    }
                }
                Screen::Projects(_) => {
                    let items = self.project_items();
                    if let Screen::Projects(v) = &mut self.screens[i] {
                        v.refresh(items);
                    }
                }
                _ => {}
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
            Screen::Welcome { selected } => match k.key {
                Key::Up | Key::Down => {
                    *selected = 1 - *selected;
                    Vec::new()
                }
                Key::Enter if *selected == 0 => vec![Effect::PickFolder(FolderPurpose::Library)],
                Key::Enter | Key::Escape => {
                    self.screens.clear();
                    Vec::new()
                }
                _ => Vec::new(),
            },
            Screen::Menu(view) | Screen::Projects(view) => {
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

    /// Typing in a list filters it.
    pub(super) fn screen_text(&mut self, s: &str) {
        match self.screens.last_mut() {
            Some(Screen::Menu(v) | Screen::Projects(v)) => v.type_filter(s),
            Some(Screen::Files(f)) => f.view.type_filter(s),
            _ => {}
        }
    }

    /// List keys that act on the selected item.
    fn list_action(&mut self, k: KeyPress) -> Vec<Effect> {
        let item = match self.screens.last() {
            Some(Screen::Menu(v) | Screen::Projects(v)) => v.current().cloned(),
            Some(Screen::Files(f)) => f.view.current().cloned(),
            _ => None,
        };
        match k.key {
            Key::Escape => {
                // Esc clears the filter if there is one, otherwise goes back.
                let cleared = match self.screens.last_mut() {
                    Some(Screen::Menu(v) | Screen::Projects(v)) if !v.filter.is_empty() => {
                        v.filter.clear();
                        true
                    }
                    Some(Screen::Files(f)) if !f.view.filter.is_empty() => {
                        f.view.filter.clear();
                        true
                    }
                    _ => false,
                };
                if !cleared {
                    self.screens.pop();
                }
                Vec::new()
            }
            Key::Backspace => {
                match self.screens.last_mut() {
                    Some(Screen::Menu(v) | Screen::Projects(v)) => v.backspace_filter(),
                    Some(Screen::Files(f)) => f.view.backspace_filter(),
                    _ => {}
                }
                Vec::new()
            }
            Key::Tab => {
                match self.screens.last_mut() {
                    Some(Screen::Projects(v)) => {
                        v.toggle_sort();
                        self.sort = v.sort;
                    }
                    Some(Screen::Files(f)) => {
                        f.view.toggle_sort();
                        self.sort = f.view.sort;
                    }
                    _ => {}
                }
                Vec::new()
            }
            Key::Left => {
                if let Some(Screen::Files(f)) = self.screens.last()
                    && f.dir != f.root
                    && let Some(parent) = f.dir.parent().map(Path::to_path_buf)
                {
                    let (root, came_from) = (f.root.clone(), f.dir.clone());
                    self.screens.pop();
                    self.push_files(root, parent);
                    if let Some(Screen::Files(f)) = self.screens.last_mut() {
                        f.view.select_path(Some(&came_from));
                    }
                }
                Vec::new()
            }
            Key::Enter | Key::Right => match item {
                Some(item) => self.choose_item(item, k.key == Key::Right),
                None => Vec::new(),
            },
            Key::F(2) => {
                if let Some(item) = item {
                    self.ask_rename(&item);
                }
                Vec::new()
            }
            Key::Delete => {
                if let Some(item) = item {
                    self.ask_delete(&item);
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn choose_item(&mut self, item: Item, right: bool) -> Vec<Effect> {
        let in_projects = matches!(self.screens.last(), Some(Screen::Projects(_)));
        match (item.kind, item.path) {
            (ItemKind::Action(i), _) if !right => self.menu_action(i),
            (ItemKind::File, Some(p)) if !right => self.open_file(p),
            (ItemKind::Folder | ItemKind::Recent, Some(p)) if in_projects => {
                self.project = Some(p.clone());
                self.push_files(p.clone(), p);
                Vec::new()
            }
            (ItemKind::Folder, Some(p)) => {
                if let Some(Screen::Files(f)) = self.screens.last() {
                    let root = f.root.clone();
                    self.screens.pop();
                    self.push_files(root, p);
                }
                Vec::new()
            }
            (ItemKind::OpenOther, _) if !right => vec![Effect::PickFolder(FolderPurpose::Project)],
            _ => Vec::new(),
        }
    }

    fn menu_action(&mut self, i: usize) -> Vec<Effect> {
        if i == CHOOSE_LIBRARY {
            return vec![Effect::PickFolder(FolderPurpose::Library)];
        }
        // Lists open on top of the menu, so Esc comes back to it; other
        // actions leave the menu.
        if !matches!(i, 1 | 2) && matches!(self.screens.last(), Some(Screen::Menu(_))) {
            self.screens.pop();
        }
        match i {
            0 => self.screens.clear(),
            1 => self.open_files(),
            2 => self.open_projects(),
            3 => self.ask_new_file(),
            4 => self.ask_new_project(),
            5 => {
                self.screens.clear();
                self.start_find();
            }
            6 => self.notice = Some("The Settings screen arrives in milestone 6.".into()),
            7 => return self.quit(),
            _ => {}
        }
        Vec::new()
    }

    /// The folder picker answered.
    pub(super) fn folder_picked(
        &mut self,
        purpose: FolderPurpose,
        path: Option<PathBuf>,
    ) -> Vec<Effect> {
        let Some(path) = path else {
            return Vec::new();
        };
        match purpose {
            FolderPurpose::Library => {
                self.state.library = Some(path);
                self.write_state();
                self.screens.clear();
                self.open_projects();
                Vec::new()
            }
            FolderPurpose::Project => self.open_folder(path),
        }
    }

    // ----- new, rename, delete -----

    /// The folder new files go in: the file list on screen, else the project.
    fn new_file_dir(&self) -> Option<PathBuf> {
        for s in self.screens.iter().rev() {
            if let Screen::Files(f) = s {
                return Some(f.dir.clone());
            }
        }
        self.project
            .clone()
            .or_else(|| self.doc.path().and_then(|p| self.project_for(p)))
    }

    pub(super) fn ask_new_file(&mut self) {
        let Some(dir) = self.new_file_dir() else {
            self.notice = Some("Choose a project first.".into());
            self.open_projects();
            return;
        };
        let today = self.now.local.date();
        self.name_prompt = Some(NamePrompt {
            purpose: NamePurpose::NewFile { dir },
            label: "New file:".into(),
            input: LineInput::new(&today, true),
            error: None,
        });
    }

    pub(super) fn ask_new_project(&mut self) {
        if self.state.library.is_none() {
            self.notice = Some("Choose your writing folder first.".into());
            self.screens = vec![Screen::Welcome { selected: 0 }];
            return;
        }
        self.name_prompt = Some(NamePrompt {
            purpose: NamePurpose::NewProject,
            label: "New project:".into(),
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
        match (item.kind, &item.path) {
            (ItemKind::Recent, Some(p)) => {
                let p = p.clone();
                self.state.recent.retain(|r| *r != p);
                self.write_state();
                self.notice = Some(format!("{} is no longer in recent folders.", item.label));
                self.refresh_lists();
            }
            (ItemKind::File | ItemKind::Folder, Some(p)) => {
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
            _ => {}
        }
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
            self.doc = Document::untitled();
            self.layout();
            self.pending.push(Effect::SetTitle(self.title()));
            self.pending.push(Effect::WatchFile(None));
        }
        if self.project.as_deref().is_some_and(|p| p.starts_with(path)) {
            self.project = None;
            self.screens
                .retain(|s| !matches!(s, Screen::Files(f) if f.root.starts_with(path)));
        }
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
            NamePurpose::NewFile { dir } => self.create_file(dir, &typed),
            NamePurpose::NewProject => self.create_project(&typed),
            NamePurpose::Rename { path, is_file } => self.rename(path, *is_file, &typed),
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

    fn create_file(&mut self, dir: &Path, typed: &str) -> Result<Vec<Effect>, String> {
        let name = names::new_file_name(typed)?;
        let path = dir.join(&name);
        if self.exists(&path) {
            return Err(format!("There is already a file called {name}."));
        }
        self.disk
            .write_new(&path, b"")
            .map_err(|e| format!("Could not make {name}: {e}"))?;
        let stamp = self.disk.stamp(&path).ok().flatten();
        self.leave_document();
        if self.project.is_none() {
            self.project = self.project_for(&path);
        }
        Ok(self.install(Document::from_bytes(Some(path), Vec::new(), stamp)))
    }

    fn create_project(&mut self, typed: &str) -> Result<Vec<Effect>, String> {
        names::check(typed)?;
        let lib = self
            .state
            .library
            .clone()
            .ok_or("Choose your writing folder first.")?;
        let path = lib.join(typed);
        if self.exists(&path) {
            return Err(format!("There is already a project called {typed}."));
        }
        self.disk
            .create_dir(&path)
            .map_err(|e| format!("Could not make {typed}: {e}"))?;
        self.project = Some(path.clone());
        self.screens.clear();
        self.push_files(path.clone(), path);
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
        if let Some(p) = self
            .project
            .as_deref()
            .and_then(|p| names::rebase(p, from, &to))
        {
            self.project = Some(p);
        }
        for s in &mut self.screens {
            if let Screen::Files(f) = s {
                for p in [&mut f.root, &mut f.dir] {
                    if let Some(new) = names::rebase(p, from, &to) {
                        *p = new;
                    }
                }
            }
        }
        self.state.renamed(from, &to);
        self.write_state();
        self.refresh_lists();
        for s in &mut self.screens {
            match s {
                Screen::Files(f) => f.view.select_path(Some(&to)),
                Screen::Projects(v) => v.select_path(Some(&to)),
                _ => {}
            }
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
                    "you choose, such as OneDrive\\Writing. Each folder inside it",
                    "is a project.",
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
            Screen::Projects(v) => {
                let title = self
                    .state
                    .library
                    .as_deref()
                    .map_or("All projects".to_string(), file_name);
                self.draw_list(
                    grid,
                    Some((&title, v.sort)),
                    v,
                    "No projects yet. Ctrl+T makes one.",
                    (left, right),
                    3,
                );
            }
            Screen::Files(f) => {
                let mut title = file_name(&f.root);
                if let Ok(rest) = f.dir.strip_prefix(&f.root) {
                    for c in rest.components() {
                        title.push_str(" / ");
                        title.push_str(&c.as_os_str().to_string_lossy());
                    }
                }
                let empty = format!("No files yet. {} makes one.", self.shortcut("Ctrl+N"));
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
        // Subfolders in a project end with " /"; projects themselves do not.
        let slash_folders = matches!(self.screens.last(), Some(Screen::Files(_)));
        if let Some((title, sort)) = header {
            grid.put_str(left, 1, title, right, Style::default());
            let label = sort.label();
            let x = right.saturating_sub(label.len());
            grid.put_str(x, 1, label, right, Style::DIM);
        }
        let items = view.visible();
        let bottom = grid.rows.saturating_sub(1);
        let space = bottom.saturating_sub(first_row + 1).max(1);
        if items.is_empty() {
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
                ItemKind::Folder if slash_folders => format!("{mark}{} /", item.label),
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
        if !view.filter.is_empty() {
            grid.put_str(
                left,
                bottom,
                &format!("Filter: {}", view.filter),
                right,
                Style::DIM,
            );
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

/// Movement and filtering keys shared by every list. Returns false for keys
/// it does not handle.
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

fn file_name(p: &Path) -> String {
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
