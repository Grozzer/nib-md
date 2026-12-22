//! Milestone 4: folders and files (SPEC.md sections 3 and 4), on real
//! temporary folders.

use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use nib_core::app::{PromptKind, Screen};
use nib_core::disk::{DirEntry, Disk, RealDisk, Stamp};
use nib_core::time::Now;
use nib_core::{App, Effect, Input, parse_keys};

const COLS: usize = 60;
const ROWS: usize = 16;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "nib-files-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct Log {
    /// Files read (contents, not listings).
    reads: Vec<PathBuf>,
    trash_fails: bool,
    trashed: Vec<PathBuf>,
    bin: PathBuf,
}

#[derive(Clone)]
struct TestDisk(Rc<RefCell<Log>>);

impl Disk for TestDisk {
    fn read(&mut self, path: &Path) -> io::Result<Vec<u8>> {
        self.0.borrow_mut().reads.push(path.to_path_buf());
        RealDisk.read(path)
    }
    fn stamp(&mut self, path: &Path) -> io::Result<Option<Stamp>> {
        RealDisk.stamp(path)
    }
    fn write_in_place(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        RealDisk.write_in_place(path, bytes)
    }
    fn write_new(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        RealDisk.write_new(path, bytes)
    }
    fn write_private(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        RealDisk.write_private(path, bytes)
    }
    fn remove(&mut self, path: &Path) -> io::Result<()> {
        RealDisk.remove(path)
    }
    fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        RealDisk.rename(from, to)
    }
    fn list_dir(&mut self, dir: &Path) -> io::Result<Vec<DirEntry>> {
        RealDisk.list_dir(dir)
    }
    fn create_dir(&mut self, path: &Path) -> io::Result<()> {
        RealDisk.create_dir(path)
    }
    fn trash(&mut self, path: &Path) -> io::Result<()> {
        let mut log = self.0.borrow_mut();
        if log.trash_fails {
            return Err(io::Error::other("the bin is not available"));
        }
        let n = log.trashed.len();
        let to = log.bin.join(format!("{n}"));
        fs::create_dir_all(&log.bin)?;
        fs::rename(path, &to)?;
        log.trashed.push(path.to_path_buf());
        Ok(())
    }
}

struct Setup {
    t: TempDir,
    disk: TestDisk,
    /// The writing folder.
    writing: PathBuf,
}

/// When tests start: 2026-12-21 17:44 UTC.
fn test_now() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(Now::at(0).unix as u64)
}

fn set_age(p: &Path, days_ago: u64) {
    let when = test_now() - Duration::from_secs(days_ago * 86_400 + 60);
    fs::File::options()
        .write(true)
        .open(p)
        .unwrap()
        .set_modified(when)
        .unwrap();
}

impl Setup {
    /// A writing folder "Writing" holding a file, a folder "Stories" with some
    /// files and a subfolder, and things that must not be listed.
    fn new() -> Self {
        let t = TempDir::new();
        let writing = t.0.join("Writing");
        let stories = writing.join("Stories");
        fs::create_dir_all(stories.join("Drafts")).unwrap();
        fs::create_dir_all(writing.join(".obsidian")).unwrap();
        fs::create_dir_all(writing.join("Letters")).unwrap();
        let file = |dir: &Path, name: &str, text: &str, days_ago: u64| {
            let p = dir.join(name);
            fs::write(&p, text).unwrap();
            set_age(&p, days_ago);
        };
        file(&writing, "ideas.md", "Ideas.", 2);
        file(&stories, "harbour.md", "The harbour.", 0);
        file(&stories, "lighthouse.md", "The lighthouse.", 1);
        file(&stories, "plan.md", "Plan.", 9);
        file(&stories, "notes.txt", "Notes.", 30);
        file(&stories, "photo.jpg", "not text", 0);
        file(&stories, ".hidden.md", "hidden", 0);
        #[cfg(windows)]
        set_dir_age(&stories.join("Drafts"), 5);
        let disk = TestDisk(Rc::new(RefCell::new(Log {
            bin: t.0.join("bin"),
            ..Log::default()
        })));
        Setup { t, disk, writing }
    }

    fn data(&self) -> PathBuf {
        self.t.0.join("appdata")
    }

    fn stories(&self) -> PathBuf {
        self.writing.join("Stories")
    }

    /// A fresh app (a new run) that has not started yet.
    fn app(&self) -> App {
        let mut app = App::new(Box::new(self.disk.clone()), Some(self.data()));
        app.handle(
            Input::Resize {
                cols: COLS,
                rows: ROWS,
            },
            Now::at(0),
        );
        app
    }

    /// An app whose writing folder is already chosen, started with no
    /// arguments: it shows the writing folder.
    fn app_with_folder(&self) -> App {
        let mut app = self.app();
        app.start(None, Now::at(0));
        app.handle(Input::FolderPicked(Some(self.writing.clone())), Now::at(0));
        app
    }

    /// Started with the writing folder chosen, browsing Stories.
    fn in_stories(&self) -> App {
        let mut app = self.app_with_folder();
        keys(&mut app, "Stories<Enter>");
        app
    }
}

#[cfg(windows)]
fn set_dir_age(p: &Path, days_ago: u64) {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let when = test_now() - Duration::from_secs(days_ago * 86_400);
    let f = fs::OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(p)
        .unwrap();
    f.set_modified(when).unwrap();
}

fn keys(app: &mut App, k: &str) -> Vec<Effect> {
    let mut out = Vec::new();
    for i in parse_keys(k).unwrap() {
        out.extend(app.handle(i, Now::at(1_000)));
    }
    out
}

fn screen(app: &App) -> String {
    app.view(COLS, ROWS).to_text()
}

fn title(app: &App) -> String {
    screen(app).lines().nth(1).unwrap_or("").to_string()
}

/// The labels in the list on screen, in order, without markers or dates.
fn list(app: &App) -> Vec<String> {
    screen(app)
        .lines()
        .skip(3)
        .filter(|l| l.starts_with(" > ") || l.starts_with("   "))
        .map(|l| {
            let l = l[3..].trim_end();
            match l.rfind("   ") {
                Some(i) => l[..i].trim_end().to_string(),
                None => l.to_string(),
            }
        })
        .filter(|l| !l.is_empty() && l != "New file..." && l != "New folder...")
        .collect()
}

fn selected_line(app: &App) -> String {
    screen(app)
        .lines()
        .find(|l| l.starts_with(" > "))
        .unwrap_or("")
        .to_string()
}

// ----- first run and the writing folder -----

#[test]
fn first_run_welcomes_and_the_chosen_folder_is_browsed() {
    let s = Setup::new();
    let mut app = s.app();
    app.start(None, Now::at(0));
    assert!(screen(&app).contains("Welcome to Nib."));
    assert!(!screen(&app).to_lowercase().contains("project"));
    assert!(screen(&app).contains("> Choose your writing folder"));
    let effects = keys(&mut app, "<Enter>");
    assert!(effects.contains(&Effect::PickFolder));
    app.handle(Input::FolderPicked(Some(s.writing.clone())), Now::at(0));
    assert!(title(&app).contains("Writing"));
    let mut l = list(&app);
    l.sort();
    assert_eq!(l, ["Letters /", "Stories /", "ideas"]);
    let state = fs::read_to_string(s.data().join("state.toml")).unwrap();
    assert!(state.contains("Writing"), "{state}");
    // Next run: no welcome; the writing folder is shown.
    let mut app = s.app();
    app.start(None, Now::at(0));
    assert!(!screen(&app).contains("Welcome"));
    assert!(title(&app).contains("Writing"));
}

#[test]
fn cancelling_the_picker_or_not_now_changes_nothing() {
    let s = Setup::new();
    let mut app = s.app();
    app.start(None, Now::at(0));
    app.handle(Input::FolderPicked(None), Now::at(0));
    assert!(screen(&app).contains("Welcome"));
    keys(&mut app, "<Down><Enter>");
    assert!(!screen(&app).contains("Welcome"), "Not now goes to writing");
}

#[test]
fn change_writing_folder_from_the_menu() {
    let s = Setup::new();
    let other = s.t.0.join("Other");
    fs::create_dir_all(&other).unwrap();
    let mut app = s.app_with_folder();
    keys(&mut app, "<Esc><Esc>");
    assert!(matches!(app.screens(), [Screen::Menu(_)]));
    let effects = keys(&mut app, "change<Enter>");
    assert!(effects.contains(&Effect::PickFolder));
    app.handle(Input::FolderPicked(Some(other.clone())), Now::at(0));
    assert!(title(&app).contains("Other"));
    let state = fs::read_to_string(s.data().join("state.toml")).unwrap();
    assert!(state.contains("Other"), "{state}");
}

// ----- the browser -----

#[test]
fn files_newest_first_with_dates_hiding_other_files() {
    let s = Setup::new();
    let app = s.in_stories();
    assert!(title(&app).contains("Writing / Stories"));
    assert!(title(&app).contains("newest first"));
    let l = list(&app);
    assert_eq!(&l[..2], ["harbour", "lighthouse"]);
    assert_eq!(&l[l.len() - 2..], ["plan", "notes.txt"]);
    assert!(l.contains(&"Drafts /".to_string()));
    let text = screen(&app);
    assert!(text.contains("today") && text.contains("yesterday") && text.contains("12 Dec"));
    assert!(!text.contains("photo") && !text.contains("hidden"));
}

#[test]
fn listing_never_reads_file_contents() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<Tab><Tab><Left>");
    assert!(
        s.disk
            .0
            .borrow()
            .reads
            .iter()
            .all(|p| !p.starts_with(&s.writing))
    );
}

#[test]
fn tab_sorts_by_name_and_back() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<Tab>");
    assert!(title(&app).contains("by name"));
    assert_eq!(
        list(&app),
        ["Drafts /", "harbour", "lighthouse", "notes.txt", "plan"]
    );
    keys(&mut app, "<Tab>");
    assert_eq!(list(&app)[0], "harbour");
}

#[test]
fn typing_filters_and_esc_clears_then_goes_back() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "HAR");
    assert_eq!(list(&app), ["harbour"]);
    assert!(screen(&app).lines().last().unwrap().contains("Filter: HAR"));
    keys(&mut app, "<BS><BS><BS>zzz");
    assert!(screen(&app).contains("Nothing matches \"zzz\"."));
    keys(&mut app, "<Esc>");
    assert_eq!(list(&app).len(), 5);
    keys(&mut app, "<Esc>");
    assert!(app.screens().is_empty(), "back to writing");
}

#[test]
fn left_and_right_move_between_folders_never_above_the_writing_folder() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "Drafts<Right>");
    assert!(title(&app).contains("Writing / Stories / Drafts"));
    assert!(screen(&app).contains("No files here yet."));
    keys(&mut app, "<Left>");
    assert!(
        selected_line(&app).contains("Drafts /"),
        "back on the folder we left"
    );
    keys(&mut app, "<Left>");
    assert!(selected_line(&app).contains("Stories /"));
    keys(&mut app, "<Left>");
    assert!(
        title(&app).starts_with(" Writing "),
        "the top: {}",
        title(&app)
    );
    assert!(screen(&app).contains("ideas"));
}

#[test]
fn ctrl_o_opens_at_the_open_files_folder() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<Enter>"); // harbour
    assert!(app.screens().is_empty());
    keys(&mut app, "<C-o>");
    assert!(title(&app).contains("Writing / Stories"));
    assert!(selected_line(&app).contains("harbour"));
}

// ----- opening and switching -----

#[test]
fn opening_a_file_saves_the_last_one_and_remembers_the_cursor() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<Enter>"); // harbour
    assert_eq!(app.path(), Some(s.stories().join("harbour.md").as_path()));
    keys(&mut app, "<C-End> Boats.<Left><Left>");
    keys(&mut app, "<C-o><Down><Enter>"); // lighthouse
    assert_eq!(
        fs::read_to_string(s.stories().join("harbour.md")).unwrap(),
        "The harbour. Boats."
    );
    keys(&mut app, "<C-o><Up><Enter>");
    assert_eq!(app.editor().cursor(), "The harbour. Boat".len());
}

#[test]
fn starting_with_no_arguments_reopens_the_last_file_at_its_cursor() {
    let s = Setup::new();
    {
        let mut app = s.in_stories();
        keys(&mut app, "<Down><Enter><Right><Right><Right><C-q>");
    }
    let mut app = s.app();
    app.start(None, Now::at(0));
    assert_eq!(
        app.path(),
        Some(s.stories().join("lighthouse.md").as_path())
    );
    assert_eq!(app.editor().cursor(), 3);
}

#[test]
fn starting_with_a_folder_or_file_outside_the_writing_folder() {
    let s = Setup::new();
    let elsewhere = s.t.0.join("Elsewhere");
    fs::create_dir_all(elsewhere.join("Inner")).unwrap();
    fs::write(elsewhere.join("loose.md"), "Loose.").unwrap();
    {
        let _ = s.app_with_folder();
    }
    // A folder: browsed for this run, with it as the top.
    let mut app = s.app();
    app.start(Some(elsewhere.clone()), Now::at(0));
    assert!(title(&app).starts_with(" Elsewhere"));
    keys(&mut app, "<Left>");
    assert!(title(&app).starts_with(" Elsewhere"), "never above it");
    // A file: opens, and Ctrl+O still browses the writing folder.
    let mut app = s.app();
    app.start(Some(elsewhere.join("loose.md")), Now::at(0));
    assert_eq!(app.editor().text(), "Loose.");
    keys(&mut app, "<C-o>");
    assert!(title(&app).starts_with(" Writing"), "{}", title(&app));
    // The writing folder is unchanged.
    let state = fs::read_to_string(s.data().join("state.toml")).unwrap();
    assert!(state.contains("Writing") && !state.contains("library = \"Elsewhere"));
}

#[test]
fn files_load_off_the_ui_thread_and_esc_cancels() {
    let s = Setup::new();
    let mut app = s.in_stories();
    app.set_async_loading(true);
    let effects = keys(&mut app, "<Enter>");
    let (id, path) = effects
        .iter()
        .find_map(|e| match e {
            Effect::Load { id, path } => Some((*id, path.clone())),
            _ => None,
        })
        .expect("asked the desktop to load");
    assert!(screen(&app).contains("Opening harbour..."));
    assert!(screen(&app).contains("Esc to cancel"));
    keys(&mut app, "<Esc>");
    // The file arrives after cancelling: ignored.
    app.handle(
        Input::Loaded {
            id,
            path,
            result: Ok((b"late".to_vec(), None)),
        },
        Now::at(0),
    );
    assert_ne!(app.editor().text(), "late");
    assert!(title(&app).contains("Stories"), "still on the list");
    let effects = keys(&mut app, "<Enter>");
    let Some(Effect::Load { id, path }) = effects
        .iter()
        .find(|e| matches!(e, Effect::Load { .. }))
        .cloned()
    else {
        panic!("no load");
    };
    app.handle(
        Input::Loaded {
            id,
            path,
            result: Ok((b"The harbour.".to_vec(), None)),
        },
        Now::at(0),
    );
    assert_eq!(app.editor().text(), "The harbour.");
}

// ----- new files and folders -----

#[test]
fn new_file_is_named_today_selected_so_typing_replaces_it() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<C-n>");
    assert!(screen(&app).contains("New file: 2026-12-21"));
    keys(&mut app, "<Enter>");
    let made = s.stories().join("2026-12-21.md");
    assert_eq!(fs::read(&made).unwrap(), b"");
    assert_eq!(app.path(), Some(made.as_path()));
    // Without the browser open, new files go beside the open file.
    keys(&mut app, "<C-n>More notes<Enter>");
    assert!(s.stories().join("More notes.md").exists());
}

#[test]
fn new_folder_is_made_in_the_folder_on_screen_and_shown() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<C-S-n>");
    assert!(screen(&app).contains("New folder:"));
    keys(&mut app, "Poems<Enter>");
    assert!(s.stories().join("Poems").is_dir());
    assert!(title(&app).contains("Writing / Stories / Poems"));
    assert!(screen(&app).contains("No files here yet."));
    keys(&mut app, "<C-n>first<Enter>");
    assert!(s.stories().join("Poems").join("first.md").exists());
}

#[test]
fn bad_names_are_refused_with_a_reason_and_nothing_is_overwritten() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<C-n>what?<Enter>");
    assert!(screen(&app).contains("Names cannot contain ?"));
    keys(&mut app, "<BS><BS><BS><BS><BS>CON<Enter>");
    assert!(screen(&app).contains("CON is a name Windows keeps for itself."));
    keys(&mut app, "<BS><BS><BS>plan<Enter>");
    assert!(screen(&app).contains("There is already a file called plan.md."));
    assert_eq!(
        fs::read_to_string(s.stories().join("plan.md")).unwrap(),
        "Plan."
    );
    keys(&mut app, "<Esc><C-S-n>Drafts<Enter>");
    assert!(screen(&app).contains("There is already something called Drafts."));
}

// ----- rename and delete -----

#[test]
fn f2_renames_and_the_open_file_follows() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<Enter><C-End>!<C-o>");
    keys(&mut app, "<F2>");
    assert!(screen(&app).contains("Rename to: harbour"));
    keys(&mut app, "the-harbour<Enter>");
    let new = s.stories().join("the-harbour.md");
    assert!(new.exists() && !s.stories().join("harbour.md").exists());
    assert_eq!(app.path(), Some(new.as_path()));
    assert!(selected_line(&app).contains("the-harbour"));
    keys(&mut app, "<Esc><C-s>");
    assert_eq!(fs::read_to_string(&new).unwrap(), "The harbour.!");
}

#[test]
fn renaming_a_folder_moves_the_open_file_with_it() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<Enter><C-o><Left>");
    assert!(selected_line(&app).contains("Stories /"));
    keys(&mut app, "<F2>Tales<Enter>");
    let new = s.writing.join("Tales").join("harbour.md");
    assert_eq!(app.path(), Some(new.as_path()));
    keys(&mut app, "<Esc><C-End>?<C-s>");
    assert_eq!(fs::read_to_string(&new).unwrap(), "The harbour.?");
}

#[test]
fn renaming_keeps_other_extensions_and_allows_a_change_of_case() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<End><F2>jottings<Enter>");
    assert!(s.stories().join("jottings.txt").exists());
    keys(&mut app, "<Home><Down><Down><F2>Harbour<Enter>");
    let names: Vec<String> = fs::read_dir(s.stories())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.contains(&"Harbour.md".to_string()), "{names:?}");
}

#[test]
fn rename_never_overwrites() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<F2>plan<Enter>");
    assert!(screen(&app).contains("There is already something called plan.md."));
    assert_eq!(
        fs::read_to_string(s.stories().join("harbour.md")).unwrap(),
        "The harbour."
    );
}

#[test]
fn delete_asks_first_and_uses_the_bin() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<Delete>");
    let p = app.prompt().unwrap();
    assert!(matches!(p.kind, PromptKind::ConfirmDelete { .. }));
    assert!(p.message[0].contains("harbour"));
    keys(&mut app, "<Enter>");
    assert!(
        s.stories().join("harbour.md").exists(),
        "Cancel is the default"
    );
    keys(&mut app, "<Delete><Down><Enter>");
    assert!(!s.stories().join("harbour.md").exists());
    assert_eq!(s.disk.0.borrow().trashed, [s.stories().join("harbour.md")]);
    assert_eq!(list(&app)[0], "lighthouse");
}

#[test]
fn if_the_bin_fails_nothing_is_deleted() {
    let s = Setup::new();
    let mut app = s.in_stories();
    s.disk.0.borrow_mut().trash_fails = true;
    keys(&mut app, "<Delete><Down><Enter>");
    assert!(s.stories().join("harbour.md").exists());
    assert!(screen(&app).contains("Nothing was deleted"));
}

#[test]
fn deleting_the_open_file_closes_it() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<Enter><C-o><Delete><Down><Enter>");
    assert_eq!(app.path(), None);
}

// ----- the menu -----

#[test]
fn esc_opens_the_menu_with_shortcuts_and_no_projects() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<Enter><Esc>");
    let text = screen(&app);
    assert!(text.contains("> Keep writing"), "{text}");
    assert!(text.contains("Files") && text.contains("Ctrl+O"));
    assert!(text.contains("New folder") && text.contains("Ctrl+Shift+N"));
    assert!(text.contains("Open tabs") && text.contains("Ctrl+T"));
    assert!(text.contains("Change writing folder..."));
    assert!(!text.to_lowercase().contains("project"));
    keys(&mut app, "<Down><Enter>");
    assert!(title(&app).contains("Stories"), "files from the menu");
    keys(&mut app, "<Esc>");
    assert!(
        screen(&app).contains("Keep writing"),
        "Esc goes back to the menu"
    );
    keys(&mut app, "<Home><Enter>");
    assert!(app.screens().is_empty());
}

#[test]
fn esc_with_a_selection_clears_it_first() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<Enter><S-Right><Esc>");
    assert_eq!(app.editor().selection(), None);
    assert!(app.screens().is_empty());
    keys(&mut app, "<Esc>");
    assert!(matches!(app.screens(), [Screen::Menu(_)]));
}

#[test]
fn quitting_from_a_list_still_saves() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<Enter><C-End>?<C-o>");
    let effects = keys(&mut app, "<C-q>");
    assert!(effects.contains(&Effect::Quit));
    assert_eq!(
        fs::read_to_string(s.stories().join("harbour.md")).unwrap(),
        "The harbour.?"
    );
}

// ----- making files from the browser -----

#[test]
fn the_browser_offers_new_file_and_new_folder_at_the_top() {
    let s = Setup::new();
    let mut app = s.app();
    app.start(None, Now::at(0));
    app.handle(Input::FolderPicked(Some(s.writing.clone())), Now::at(0));
    let text = screen(&app);
    let rows: Vec<&str> = text.lines().collect();
    assert!(rows[3].contains("New file..."), "{text}");
    assert!(rows[4].contains("New folder..."));
    // The selection starts on the first real entry, so opening is one Enter.
    assert!(!selected_line(&app).contains("New "));
    assert!(text.lines().last().unwrap().contains("Ctrl+N new file"));
    keys(&mut app, "<Home><Enter>");
    assert!(screen(&app).contains("New file: 2026-12-21"));
    keys(&mut app, "first draft<Enter>");
    assert!(s.writing.join("first draft.md").exists());
    keys(&mut app, "<C-o><Home><Down><Enter>Notes<Enter>");
    assert!(s.writing.join("Notes").is_dir());
}

#[test]
fn an_empty_folder_says_so_under_the_new_entries() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "Drafts<Right>");
    let text = screen(&app);
    assert!(text.contains("New file..."));
    assert!(text.contains("No files here yet."));
    assert!(selected_line(&app).contains("New file..."));
    keys(&mut app, "<Enter><Enter>");
    assert!(s.stories().join("Drafts").join("2026-12-21.md").exists());
}

#[test]
fn filtering_hides_the_new_entries() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "new");
    assert!(!screen(&app).contains("New file..."));
}

// ----- remembering the writing folder, and copying paths -----

#[test]
fn the_writing_folder_is_remembered_and_browsed_whatever_file_is_open() {
    let s = Setup::new();
    let outside = s.t.0.join("outside.md");
    fs::write(&outside, "Elsewhere.").unwrap();
    {
        let _ = s.app_with_folder();
    }
    // Next run, opening a file that is not in the writing folder.
    let mut app = s.app();
    app.start(Some(outside), Now::at(0));
    keys(&mut app, "<C-o>");
    assert!(title(&app).starts_with(" Writing"), "{}", title(&app));
    // And with no file named at all.
    let mut app = s.app();
    app.start(None, Now::at(0));
    keys(&mut app, "<C-o>");
    assert!(title(&app).contains("Writing"));
}

#[test]
fn command_line_paths_are_remembered_in_full() {
    let s = Setup::new();
    let mut app = s.app();
    app.start(Some(PathBuf::from("not-there-yet.md")), Now::at(0));
    assert!(app.path().unwrap().is_absolute(), "{:?}", app.path());
}

#[test]
fn the_menu_and_a_click_on_the_path_line_copy_the_path() {
    let s = Setup::new();
    let mut app = s.in_stories();
    keys(&mut app, "<Enter><Esc>");
    let effects = keys(&mut app, "copy<Enter>");
    let want = s
        .stories()
        .join("harbour.md")
        .to_string_lossy()
        .into_owned();
    assert!(
        effects.contains(&Effect::SetClipboard(want.clone())),
        "{effects:?}"
    );
    assert!(screen(&app).contains("Copied the path."));
    keys(&mut app, "<C-S-Space><C-S-Space><C-S-Space>");
    let click = Input::Mouse {
        kind: nib_core::MouseKind::Down,
        col: 5,
        row: ROWS - 1,
        shift: false,
    };
    let effects = app.handle(click, Now::at(2_000));
    assert!(effects.contains(&Effect::SetClipboard(want)));
    assert_eq!(
        app.editor().cursor(),
        0,
        "the click did not move the cursor"
    );
}
