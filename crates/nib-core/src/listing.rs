//! Lists shown full-screen: the file browser and the menu. Every
//! list moves, filters and sorts the same way (SPEC.md section 4).

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::disk::Disk;
use crate::names;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    File,
    Folder,
    /// "New file..." or "New folder..." at the top of the browser (0 or 1).
    /// Hidden while filtering.
    Create(usize),
    /// A menu entry; the number says which.
    Action(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    pub path: Option<PathBuf>,
    pub kind: ItemKind,
    pub modified: Option<SystemTime>,
    /// Shown at the right (a shortcut in the menu).
    pub note: String,
}

impl Item {
    pub fn action(i: usize, label: &str, note: String) -> Self {
        Item {
            label: label.into(),
            path: None,
            kind: ItemKind::Action(i),
            modified: None,
            note,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Newest,
    Name,
}

impl Sort {
    pub fn label(self) -> &'static str {
        match self {
            Sort::Newest => "newest first",
            Sort::Name => "by name",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Sort::Newest => Sort::Name,
            Sort::Name => Sort::Newest,
        }
    }
}

/// The text files and subfolders in `dir`. Hidden names (starting with a
/// dot) and links are left out. Reads names and dates only.
pub fn folder_items(disk: &mut dyn Disk, dir: &Path) -> io::Result<Vec<Item>> {
    let mut out = Vec::new();
    for e in disk.list_dir(dir)? {
        if e.name.starts_with('.') || e.is_link {
            continue;
        }
        let (label, kind) = if e.is_dir {
            (e.name.clone(), ItemKind::Folder)
        } else if names::is_text_file(&e.name) {
            (names::display_name(&e.name).to_string(), ItemKind::File)
        } else {
            continue;
        };
        out.push(Item {
            label,
            path: Some(dir.join(&e.name)),
            kind,
            modified: e.modified,
            note: String::new(),
        });
    }
    Ok(out)
}

/// Sort files and folders together. "New file..." entries stay first and menu
/// entries keep their order.
pub fn sort_items(items: &mut [Item], sort: Sort) {
    let rank = |i: &Item| match i.kind {
        ItemKind::Create(_) => 0,
        ItemKind::File | ItemKind::Folder => 1,
        ItemKind::Action(_) => 2,
    };
    items.sort_by(|a, b| {
        rank(a).cmp(&rank(b)).then_with(|| {
            if rank(a) != 1 {
                return std::cmp::Ordering::Equal;
            }
            match sort {
                Sort::Newest => b
                    .modified
                    .cmp(&a.modified)
                    .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase())),
                Sort::Name => a
                    .label
                    .to_lowercase()
                    .cmp(&b.label.to_lowercase())
                    .then_with(|| a.label.cmp(&b.label)),
            }
        })
    });
}

/// A list on screen: its items, filter, selection and sort.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListView {
    pub items: Vec<Item>,
    pub filter: String,
    /// Index into [`ListView::visible`].
    pub selected: usize,
    pub sort: Sort,
}

impl ListView {
    pub fn new(mut items: Vec<Item>, sort: Sort) -> Self {
        sort_items(&mut items, sort);
        ListView {
            items,
            filter: String::new(),
            selected: 0,
            sort,
        }
    }

    /// Items matching the filter (case-insensitive, anywhere in the name).
    pub fn visible(&self) -> Vec<&Item> {
        let f = self.filter.to_lowercase();
        self.items
            .iter()
            .filter(|i| match i.kind {
                ItemKind::Create(_) => f.is_empty(),
                _ => f.is_empty() || i.label.to_lowercase().contains(&f),
            })
            .collect()
    }

    pub fn current(&self) -> Option<&Item> {
        self.visible().get(self.selected).copied()
    }

    /// Move the selection, stopping at the ends.
    pub fn move_by(&mut self, delta: isize) {
        let n = self.visible().len();
        if n == 0 {
            self.selected = 0;
            return;
        }
        self.selected = (self.selected as isize + delta).clamp(0, n as isize - 1) as usize;
    }

    pub fn to_end(&mut self) {
        self.selected = self.visible().len().saturating_sub(1);
    }

    pub fn type_filter(&mut self, s: &str) {
        self.filter.push_str(s);
        self.selected = 0;
    }

    pub fn backspace_filter(&mut self) {
        self.filter.pop();
        self.selected = 0;
    }

    pub fn toggle_sort(&mut self) {
        let path = self.current().and_then(|i| i.path.clone());
        self.sort = self.sort.toggle();
        sort_items(&mut self.items, self.sort);
        self.select_path(path.as_deref());
    }

    /// Select the item with this path, if it is visible.
    pub fn select_path(&mut self, path: Option<&Path>) {
        if let Some(p) = path
            && let Some(i) = self
                .visible()
                .iter()
                .position(|i| i.path.as_deref() == Some(p))
        {
            self.selected = i;
        }
    }

    /// Replace the items (after a change on disk), keeping the selection on
    /// the same path where possible.
    pub fn refresh(&mut self, mut items: Vec<Item>) {
        let path = self.current().and_then(|i| i.path.clone());
        sort_items(&mut items, self.sort);
        self.items = items;
        self.selected = self.selected.min(self.visible().len().saturating_sub(1));
        self.select_path(path.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn item(label: &str, age: u64) -> Item {
        Item {
            label: label.into(),
            path: Some(PathBuf::from(label)),
            kind: ItemKind::File,
            modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 - age)),
            note: String::new(),
        }
    }

    #[test]
    fn sorting_newest_first_or_by_name_keeps_extras_last() {
        let mut items = vec![item("b", 5), item("a", 1), item("C", 3)];
        items.push(Item::action(0, "Not sorted", String::new()));
        let mut v = ListView::new(items, Sort::Newest);
        let labels = |v: &ListView| {
            v.visible()
                .iter()
                .map(|i| i.label.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(&v), ["a", "C", "b", "Not sorted"]);
        v.toggle_sort();
        assert_eq!(labels(&v), ["a", "b", "C", "Not sorted"]);
    }

    #[test]
    fn filtering_is_case_insensitive_and_matches_anywhere() {
        let mut v = ListView::new(
            vec![
                item("Harbour-01", 1),
                item("outline", 2),
                item("harbour-02", 3),
            ],
            Sort::Name,
        );
        v.type_filter("ARB");
        assert_eq!(v.visible().len(), 2);
        v.move_by(5);
        assert_eq!(v.current().unwrap().label, "harbour-02");
        v.backspace_filter();
        v.backspace_filter();
        v.backspace_filter();
        assert_eq!(v.visible().len(), 3);
        assert_eq!(v.selected, 0);
    }

    #[test]
    fn sorting_keeps_the_selected_item() {
        let mut v = ListView::new(vec![item("a", 3), item("b", 1), item("c", 2)], Sort::Newest);
        v.move_by(1); // "c"
        v.toggle_sort();
        assert_eq!(v.current().unwrap().label, "c");
    }

    #[test]
    fn create_entries_stay_first_and_hide_while_filtering() {
        let new = |i, l: &str| Item {
            label: l.into(),
            path: None,
            kind: ItemKind::Create(i),
            modified: None,
            note: String::new(),
        };
        let items = vec![
            item("b", 1),
            new(0, "New file..."),
            item("a", 2),
            new(1, "New folder..."),
        ];
        let mut v = ListView::new(items, Sort::Name);
        let labels = |v: &ListView| {
            v.visible()
                .iter()
                .map(|i| i.label.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(&v), ["New file...", "New folder...", "a", "b"]);
        v.type_filter("new");
        assert!(labels(&v).is_empty());
    }
}
