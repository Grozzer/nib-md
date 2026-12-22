//! Tabs (SPEC.md milestone 7): several documents open at once, each with its
//! own cursor, undo history, recovery copy and saving. There is no tab
//! strip: switching shows `2/3  chapter-02` on the bottom line.
//!
//! The document being written in is always `App::doc`, so the rest of the
//! app works on one document as before. Other tabs wait in `App::tabs`:
//! saved when they were left, still autosaving and retrying in the
//! background, and checked for changes made elsewhere when shown again.
//! Tabs reopened from last time are only read when first shown, so starting
//! does not download every file from OneDrive.

use std::path::{Path, PathBuf};

use super::{App, Screen, file_name};
use crate::document::{Document, SaveResult};
use crate::input::Effect;
use crate::listing::{Item, ListView, Sort};
use crate::names;
use crate::text::str_width;

/// One tab.
pub(super) enum Tab {
    /// The tab being written in: its document is `App::doc`.
    Current,
    /// Open in the background.
    Open(Box<Document>),
    /// Reopened from last time; read when first shown.
    Later(PathBuf),
}

/// Where a file being loaded goes when it arrives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadTarget {
    /// Replace the document in the current tab.
    Current,
    /// A new tab (Ctrl+Enter in a list).
    NewTab,
    /// The tab reopened from last time that holds this path.
    Existing(PathBuf),
}

impl App {
    /// How many tabs are open.
    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// The tab being written in, counting from 0.
    pub fn current_tab(&self) -> usize {
        self.current
    }

    /// Every tab's file, in order (`None` for text with no file yet).
    pub fn tab_paths(&self) -> Vec<Option<PathBuf>> {
        (0..self.tabs.len()).map(|i| self.tab_path(i)).collect()
    }

    fn tab_path(&self, i: usize) -> Option<PathBuf> {
        match &self.tabs[i] {
            Tab::Current => self.doc.path().map(Path::to_path_buf),
            Tab::Open(d) => d.path().map(Path::to_path_buf),
            Tab::Later(p) => Some(p.clone()),
        }
    }

    fn tab_name(&self, i: usize) -> String {
        match self.tab_path(i) {
            Some(p) => names::display_name(&file_name(&p)).to_string(),
            None => "Untitled".into(),
        }
    }

    /// The tab holding `path`, if one does.
    pub(super) fn find_tab(&self, path: &Path) -> Option<usize> {
        (0..self.tabs.len()).find(|&i| self.tab_path(i).as_deref() == Some(path))
    }

    /// `2/3  chapter-02`, shown for a moment after switching.
    /// Not while the tabs line is showing, which already says so.
    fn announce_tab(&mut self) {
        if self.tabs.len() > 1 && self.bottom_line != super::BottomLine::Tabs {
            self.notice = Some(format!(
                "{}/{}  {}",
                self.current + 1,
                self.tabs.len(),
                self.tab_name(self.current)
            ));
        }
    }

    /// The current tab holds nothing worth keeping: an empty, untouched
    /// text with no file. Opening "in a new tab" then uses it instead.
    pub(super) fn current_is_blank(&self) -> bool {
        self.doc.path().is_none() && !self.doc.is_dirty() && self.doc.editor.text().is_empty()
    }

    /// Save the current document and move it to the background, leaving an
    /// empty placeholder in `App::doc`. Anything that could not be saved
    /// keeps a recovery copy and is retried (or asked about) later.
    fn park(&mut self) {
        self.remember_cursor();
        self.find = None;
        self.doc.editor.end_undo_step();
        let result = self.save_now();
        match result {
            SaveResult::Saved | SaveResult::Clean | SaveResult::ReadOnly | SaveResult::NoFile => {}
            // Asked about when the tab is shown again.
            SaveResult::Changed(_) | SaveResult::Deleted => self.doc.paused = true,
            SaveResult::Failed(_) => {}
        }
        if self.doc.is_dirty() {
            let (doc, mut io) = self.io();
            doc.write_recovery(&mut io);
        }
        let doc = std::mem::replace(&mut self.doc, Document::untitled());
        self.tabs[self.current] = Tab::Open(Box::new(doc));
    }

    /// Make background tab `i` the current one.
    fn unpark(&mut self, i: usize) -> Vec<Effect> {
        let Tab::Open(doc) = std::mem::replace(&mut self.tabs[i], Tab::Current) else {
            return Vec::new();
        };
        self.doc = *doc;
        self.current = i;
        self.words = (u64::MAX, 0);
        self.screens.clear();
        self.layout();
        // It may have changed elsewhere while it waited.
        self.check_at = Some(self.now.ms);
        self.announce_tab();
        self.write_state();
        vec![
            Effect::SetTitle(self.title()),
            Effect::WatchFile(self.doc.path().map(Path::to_path_buf)),
            Effect::Redraw,
        ]
    }

    /// Go to tab `i` (Ctrl+1 to Ctrl+9, Ctrl+Tab, the Open tabs list).
    pub(super) fn switch_tab(&mut self, i: usize) -> Vec<Effect> {
        if i >= self.tabs.len() {
            return Vec::new();
        }
        if i == self.current {
            self.screens.clear();
            self.announce_tab();
            return vec![Effect::Redraw];
        }
        match &self.tabs[i] {
            Tab::Open(_) => {
                self.park();
                self.unpark(i)
            }
            Tab::Later(p) => {
                let p = p.clone();
                self.load(p.clone(), LoadTarget::Existing(p))
            }
            Tab::Current => Vec::new(),
        }
    }

    /// Ctrl+Tab and Ctrl+Shift+Tab: the next or previous tab, round the end.
    pub(super) fn step_tab(&mut self, delta: isize) -> Vec<Effect> {
        let n = self.tabs.len() as isize;
        if n < 2 {
            self.notice = Some(format!(
                "Only one tab is open. {} in Files opens another.",
                self.shortcut("Ctrl+Enter")
            ));
            return Vec::new();
        }
        let i = (self.current as isize + delta).rem_euclid(n) as usize;
        self.switch_tab(i)
    }

    /// Ctrl+1 to Ctrl+9: tab 1 to 9, with Ctrl+9 always the last.
    pub(super) fn number_tab(&mut self, n: usize) -> Vec<Effect> {
        let i = if n == 9 { self.tabs.len() - 1 } else { n - 1 };
        if i >= self.tabs.len() {
            self.notice = Some(format!(
                "There {} only {} tab{} open.",
                if self.tabs.len() == 1 { "is" } else { "are" },
                self.tabs.len(),
                if self.tabs.len() == 1 { "" } else { "s" }
            ));
            return Vec::new();
        }
        self.switch_tab(i)
    }

    /// Open `path` in a new tab (Ctrl+Enter in a list), or go to its tab if
    /// it is already open.
    pub(super) fn open_in_new_tab(&mut self, path: PathBuf) -> Vec<Effect> {
        if let Some(i) = self.find_tab(&path) {
            return self.switch_tab(i);
        }
        if self.current_is_blank() {
            return self.open_file(path);
        }
        self.load(path, LoadTarget::NewTab)
    }

    /// A file arrived for a tab other than the current one: put it there.
    pub(super) fn install_in_tab(&mut self, doc: Document, target: LoadTarget) -> Vec<Effect> {
        let slot = match &target {
            LoadTarget::Existing(p) => self
                .tabs
                .iter()
                .position(|t| matches!(t, Tab::Later(q) if q == p)),
            _ => None,
        };
        match target {
            LoadTarget::Current => return self.install(doc),
            LoadTarget::NewTab if self.current_is_blank() => return self.install(doc),
            _ => {}
        }
        self.park();
        let i = slot.unwrap_or_else(|| {
            self.tabs.push(Tab::Current);
            self.tabs.len() - 1
        });
        self.tabs[i] = Tab::Current;
        self.current = i;
        self.words = (u64::MAX, 0);
        let mut effects = self.install(doc);
        self.announce_tab();
        effects.push(Effect::Redraw);
        effects
    }

    /// A tab reopened from last time could not be read: drop it.
    pub(super) fn drop_later_tab(&mut self, path: &Path) {
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| matches!(t, Tab::Later(q) if q == path))
        {
            self.remove_background_tab(i);
            self.write_state();
        }
    }

    fn remove_background_tab(&mut self, i: usize) {
        if i == self.current {
            return;
        }
        self.tabs.remove(i);
        if i < self.current {
            self.current -= 1;
        }
    }

    /// Ctrl+W: close the current tab, saving first as when quitting. Asks
    /// before closing text that could not be saved.
    pub(super) fn close_tab(&mut self) -> Vec<Effect> {
        let reason = match self.save_now() {
            SaveResult::Saved | SaveResult::Clean | SaveResult::ReadOnly => None,
            SaveResult::NoFile if !self.doc.is_dirty() => None,
            SaveResult::NoFile => Some("This text has no file yet.".to_string()),
            SaveResult::Failed(e) => Some(format!("Saving failed: {e}.")),
            SaveResult::Changed(_) => Some("The file was changed outside Nib.".to_string()),
            SaveResult::Deleted => Some("The file was deleted outside Nib.".to_string()),
        };
        let Some(reason) = reason else {
            self.remember_cursor();
            return self.drop_current_tab();
        };
        let (doc, mut io) = self.io();
        doc.write_recovery(&mut io);
        let name = self.doc_name();
        self.prompt = Some(super::Prompt {
            kind: super::PromptKind::CloseUnsaved,
            message: vec![
                format!("Your changes to {name} are not saved. {reason}"),
                "A recovery copy is kept and offered when you open it again.".into(),
            ],
            options: vec![
                (super::Choice::KeepWriting, "Keep writing"),
                (super::Choice::CloseAnyway, "Close it anyway"),
            ],
            selected: 0,
            cancel: super::Choice::KeepWriting,
        });
        Vec::new()
    }

    /// Close the current tab without saving (already saved, or the user
    /// agreed) and show its neighbour: the next tab, or else the one before.
    /// Closing the last tab leaves an empty text and opens Files.
    pub(super) fn drop_current_tab(&mut self) -> Vec<Effect> {
        self.prompt = None;
        self.find = None;
        if self.tabs.len() == 1 {
            self.doc = Document::untitled();
            self.words = (u64::MAX, 0);
            self.layout();
            self.write_state();
            self.open_files();
            return vec![
                Effect::SetTitle(self.title()),
                Effect::WatchFile(None),
                Effect::Redraw,
            ];
        }
        self.tabs.remove(self.current);
        let i = self.current.min(self.tabs.len() - 1);
        match std::mem::replace(&mut self.tabs[i], Tab::Current) {
            Tab::Open(doc) => {
                // Straight in: the closed tab has nothing left to park.
                self.current = i;
                self.doc = *doc;
                self.words = (u64::MAX, 0);
                self.layout();
                self.check_at = Some(self.now.ms);
                self.announce_tab();
                self.write_state();
                vec![
                    Effect::SetTitle(self.title()),
                    Effect::WatchFile(self.doc.path().map(Path::to_path_buf)),
                    Effect::Redraw,
                ]
            }
            Tab::Later(p) => {
                // Read it into this tab, which holds an empty text meanwhile.
                self.current = i;
                self.doc = Document::untitled();
                self.words = (u64::MAX, 0);
                self.layout();
                self.load(p, LoadTarget::Current)
            }
            Tab::Current => Vec::new(),
        }
    }

    /// Run background tabs' timers: recovery copies, autosave and retries.
    /// Problems wait until the tab is shown again.
    pub(super) fn run_background_timers(&mut self) {
        let autosave_ms = self.autosave_ms();
        let mut io = crate::document::Io {
            disk: self.disk.as_mut(),
            recovery: self.recovery.as_ref(),
            now: self.now,
        };
        for tab in &mut self.tabs {
            if let Tab::Open(doc) = tab
                && let Some(SaveResult::Changed(_) | SaveResult::Deleted) =
                    doc.tick(&mut io, autosave_ms)
            {
                doc.paused = true;
            }
        }
    }

    /// The soonest time a background tab needs a tick.
    pub(super) fn background_deadline(&self) -> Option<u64> {
        let autosave_ms = self.autosave_ms();
        self.tabs
            .iter()
            .filter_map(|t| match t {
                Tab::Open(d) => d.next_deadline(autosave_ms),
                _ => None,
            })
            .min()
    }

    /// Save every background tab before quitting. Returns the names of
    /// those that could not be saved, after writing their recovery copies.
    pub(super) fn save_background_tabs(&mut self) -> Vec<String> {
        let mut io = crate::document::Io {
            disk: self.disk.as_mut(),
            recovery: self.recovery.as_ref(),
            now: self.now,
        };
        let mut unsaved = Vec::new();
        for tab in &mut self.tabs {
            let Tab::Open(doc) = tab else { continue };
            let ok = match doc.save(&mut io) {
                SaveResult::Saved | SaveResult::Clean | SaveResult::ReadOnly => true,
                SaveResult::NoFile => !doc.is_dirty(),
                _ => false,
            };
            if !ok {
                doc.write_recovery(&mut io);
                unsaved.push(match doc.path().and_then(Path::file_name) {
                    Some(n) => n.to_string_lossy().into_owned(),
                    None => "Untitled".into(),
                });
            }
        }
        unsaved
    }

    /// Remember every tab's cursor and the open tabs, for next time.
    pub(super) fn remember_tabs(&mut self) {
        for t in &self.tabs {
            if let Tab::Open(d) = t
                && let Some(p) = d.path()
            {
                self.state.remember_cursor(p, d.editor.cursor());
            }
        }
        let mut paths = Vec::new();
        let mut current = 0;
        for i in 0..self.tabs.len() {
            if let Some(p) = self.tab_path(i) {
                if i == self.current {
                    current = paths.len();
                }
                paths.push(p);
            }
        }
        self.state.tabs = paths;
        self.state.current_tab = current;
    }

    /// Bring back last time's tabs, unread. With `front`, that file is the
    /// current tab (added at the end if it was not open); otherwise last
    /// time's current tab is. Returns the file to open in the current tab.
    pub(super) fn restore_tabs(&mut self, front: Option<PathBuf>) -> Option<PathBuf> {
        let paths: Vec<PathBuf> = self
            .state
            .tabs
            .clone()
            .into_iter()
            .filter(|p| self.disk.stamp(p).ok().flatten().is_some())
            .collect();
        let mut current = match &front {
            Some(f) => paths.iter().position(|p| p == f),
            None if paths.is_empty() => None,
            None => Some(self.state.current_tab.min(paths.len() - 1)),
        };
        self.tabs = paths.iter().cloned().map(Tab::Later).collect();
        if current.is_none()
            && let Some(f) = &front
        {
            self.tabs.push(Tab::Later(f.clone()));
            current = Some(self.tabs.len() - 1);
        }
        let Some(i) = current else {
            self.tabs = vec![Tab::Current];
            self.current = 0;
            return None;
        };
        let Tab::Later(p) = std::mem::replace(&mut self.tabs[i], Tab::Current) else {
            return None;
        };
        self.current = i;
        Some(p)
    }

    /// A file or folder was renamed: background tabs follow it.
    pub(super) fn rename_in_tabs(&mut self, from: &Path, to: &Path) {
        for t in &mut self.tabs {
            match t {
                Tab::Open(d) => {
                    if let Some(old) = d.path().map(Path::to_path_buf)
                        && let Some(new) = names::rebase(&old, from, to)
                    {
                        if let Some(rec) = &self.recovery {
                            let old_copy = rec.file_for(Some(&old));
                            if self.disk.stamp(&old_copy).ok().flatten().is_some() {
                                let _ = self.disk.rename(&old_copy, &rec.file_for(Some(&new)));
                            }
                        }
                        d.set_path(new);
                    }
                }
                Tab::Later(p) => {
                    if let Some(new) = names::rebase(p, from, to) {
                        *p = new;
                    }
                }
                Tab::Current => {}
            }
        }
    }

    /// `path` was moved to the bin: close background tabs inside it.
    pub(super) fn delete_in_tabs(&mut self, path: &Path) {
        let mut i = 0;
        while i < self.tabs.len() {
            let gone = i != self.current && self.tab_path(i).is_some_and(|p| p.starts_with(path));
            if gone {
                if let (Tab::Open(d), Some(rec)) = (&self.tabs[i], &self.recovery) {
                    let _ = rec.remove(self.disk.as_mut(), d.path());
                }
                self.remove_background_tab(i);
            } else {
                i += 1;
            }
        }
    }

    /// The tab bar's labels for `width` columns, each with whether it is
    /// the current tab. Drawn as `| 1 | 2 - notes | 3 - plan | 4 |`.
    pub(super) fn tab_bar(&self, width: usize) -> Vec<(String, bool)> {
        let names: Vec<String> = (0..self.tabs.len()).map(|i| self.tab_name(i)).collect();
        fit_tab_bar(&names, self.current, width)
    }

    /// The menu's "Open tabs": every tab, Enter goes to it.
    pub(super) fn open_tab_list(&mut self) {
        let items: Vec<Item> = (0..self.tabs.len())
            .map(|i| {
                let key = match i {
                    0..8 => self.shortcut(&format!("Ctrl+{}", i + 1)),
                    _ if i + 1 == self.tabs.len() => self.shortcut("Ctrl+9"),
                    _ => String::new(),
                };
                let mark = if i == self.current { "  (current)" } else { "" };
                Item::action(i, &format!("{}  {}{mark}", i + 1, self.tab_name(i)), key)
            })
            .collect();
        let mut view = ListView::new(items, Sort::Name);
        view.selected = self.current;
        self.screens.push(Screen::Tabs(view));
    }
}

/// Fit the tab bar into `width` columns. Every tab is named if they fit;
/// otherwise only the current and next tabs are, then only the current one,
/// with the others as numbers. With too many tabs even for numbers, those
/// furthest from the current one become `…`, and last of all the current
/// name is shortened.
fn fit_tab_bar(names: &[String], current: usize, width: usize) -> Vec<(String, bool)> {
    let n = names.len();
    let full = |i: usize| format!("{} - {}", i + 1, names[i]);
    let label = |i: usize, named: bool| {
        let text = if named { full(i) } else { (i + 1).to_string() };
        (text, i == current)
    };
    // "| a | b |": each label takes its width plus three, and one more.
    let total =
        |labels: &[(String, bool)]| 1 + labels.iter().map(|(l, _)| str_width(l) + 3).sum::<usize>();
    let next = (current + 1) % n;
    let tries: [&dyn Fn(usize) -> bool; 3] =
        [&|_| true, &|i| i == current || i == next, &|i| i == current];
    for named in tries {
        let labels: Vec<_> = (0..n).map(|i| label(i, named(i))).collect();
        if total(&labels) <= width {
            return labels;
        }
    }
    // Show tabs lo..=hi, widening round the current one while they fit.
    let window = |lo: usize, hi: usize| {
        let mut v = Vec::new();
        if lo > 0 {
            v.push(("…".to_string(), false));
        }
        v.extend((lo..=hi).map(|i| label(i, i == current)));
        if hi + 1 < n {
            v.push(("…".to_string(), false));
        }
        v
    };
    let (mut lo, mut hi) = (current, current);
    loop {
        let mut grew = false;
        if hi + 1 < n && total(&window(lo, hi + 1)) <= width {
            hi += 1;
            grew = true;
        }
        if lo > 0 && total(&window(lo - 1, hi)) <= width {
            lo -= 1;
            grew = true;
        }
        if !grew {
            break;
        }
    }
    let mut labels = window(lo, hi);
    let over = total(&labels).saturating_sub(width);
    if over > 0
        && let Some((text, _)) = labels.iter_mut().find(|(_, cur)| *cur)
    {
        // Shorten the name, keeping the number.
        let keep = str_width(text).saturating_sub(over + 1).max(1);
        let mut short = String::new();
        for c in text.chars() {
            if str_width(&short) + str_width(&c.to_string()) > keep {
                break;
            }
            short.push(c);
        }
        short.push('…');
        *text = short;
    }
    labels
}

#[cfg(test)]
mod tests {
    use super::fit_tab_bar;

    fn bar(names: &[&str], current: usize, width: usize) -> String {
        let names: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        let labels = fit_tab_bar(&names, current, width);
        let mut s = String::from("|");
        for (l, cur) in labels {
            s += &if cur {
                format!(" [{l}] |")
            } else {
                format!(" {l} |")
            };
        }
        s
    }

    #[test]
    fn names_every_tab_that_fits() {
        assert_eq!(bar(&["a", "b", "c"], 1, 80), "| 1 - a | [2 - b] | 3 - c |");
        assert_eq!(bar(&["notes"], 0, 80), "| [1 - notes] |");
    }

    #[test]
    fn names_the_current_and_next_tabs_when_short_of_room() {
        let names = ["one", "two", "three", "four", "five"];
        assert_eq!(bar(&names, 1, 40), "| 1 | [2 - two] | 3 - three | 4 | 5 |");
        // The last tab's next is the first.
        assert_eq!(bar(&names, 4, 34), "| 1 - one | 2 | 3 | 4 | [5 - five] |");
        assert_eq!(bar(&names, 1, 28), "| 1 | [2 - two] | 3 | 4 | 5 |");
    }

    #[test]
    fn many_tabs_show_those_round_the_current_one() {
        let names: Vec<String> = (1..=30).map(|i| format!("t{i}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let s = bar(&names, 14, 40);
        assert!(s.starts_with("| … |") && s.ends_with("| … |"), "{s}");
        assert!(s.contains("[15 - t15]"), "{s}");
        // Two more for the brackets round the current tab.
        assert!(s.chars().count() <= 42, "{s}");
    }

    #[test]
    fn a_tight_fit_shortens_the_current_name() {
        let s = bar(&["a long chapter name", "b"], 0, 20);
        assert!(s.starts_with("| [1 - a long"), "{s}");
        assert!(s.contains("…]"), "{s}");
        assert!(s.chars().count() <= 22, "{s}");
    }
}
