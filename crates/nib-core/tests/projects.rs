//! Milestone 4: projects and files (SPEC.md sections 3 and 4), on real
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
use nib_core::{App, Effect, FolderPurpose, Input, parse_keys};

const COLS: usize = 60;
const ROWS: usize = 16;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "nib-proj-{}-{}",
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
    lib: PathBuf,
}

/// When tests start: 2026-12-21 17:44 UTC.
fn test_now() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(Now::at(0).unix as u64)
}

impl Setup {
    /// A library "Writing" with a project "Novel" holding some files.
    fn new() -> Self {
        let t = TempDir::new();
        let lib = t.0.join("Writing");
        let novel = lib.join("Novel");
        fs::create_dir_all(novel.join("Research")).unwrap();
        fs::create_dir_all(lib.join(".obsidian")).unwrap();
        fs::create_dir_all(lib.join("Poems")).unwrap();
        let file = |name: &str, text: &str, days_ago: u64| {
            let p = novel.join(name);
            fs::write(&p, text).unwrap();
            let when = test_now() - Duration::from_secs(days_ago * 86_400 + 60);
            fs::File::options()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(when)
                .unwrap();
        };
        file("chapter-03.md", "Chapter three.", 0);
        file("chapter-02.md", "Chapter two.", 1);
        file("outline.md", "Outline.", 9);
        file("notes.txt", "Notes.", 30);
        file("photo.jpg", "not text", 0);
        file(".hidden.md", "hidden", 0);
        let when = test_now() - Duration::from_secs(5 * 86_400);
        fs::File::open(novel.join("Research")).ok();
        let _ = filetime_dir(&novel.join("Research"), when);
        let disk = TestDisk(Rc::new(RefCell::new(Log {
            bin: t.0.join("bin"),
            ..Log::default()
        })));
        Setup { t, disk, lib }
    }

    fn data(&self) -> PathBuf {
        self.t.0.join("appdata")
    }

    fn novel(&self) -> PathBuf {
        self.lib.join("Novel")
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

    /// An app whose library is already chosen, started with no arguments.
    fn app_with_library(&self) -> App {
        let mut app = self.app();
        app.start(None, Now::at(0));
        app.handle(
            Input::FolderPicked {
                purpose: FolderPurpose::Library,
                path: Some(self.lib.clone()),
            },
            Now::at(0),
        );
        app
    }
}

/// Folders' times cannot be set through std on every platform; best effort.
fn filetime_dir(p: &Path, when: SystemTime) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let f = fs::OpenOptions::new()
            .write(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(p)?;
        f.set_modified(when)
    }
    #[cfg(not(windows))]
    {
        fs::File::open(p)?.set_modified(when)
    }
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

/// The labels in the list on screen, in order, without markers or dates.
fn list(app: &App) -> Vec<String> {
    screen(app)
        .lines()
        .skip(3)
        .filter(|l| l.starts_with(" > ") || l.starts_with("   "))
        .map(|l| {
            let l = l[3..].trim_end();
            // Drop the date or note at the right.
            match l.rfind("   ") {
                Some(i) => l[..i].trim_end().to_string(),
                None => l.to_string(),
            }
        })
        .filter(|l| !l.is_empty())
        .collect()
}

fn selected_line(app: &App) -> String {
    screen(app)
        .lines()
        .find(|l| l.starts_with(" > "))
        .unwrap_or("")
        .to_string()
}

// ----- first run -----

#[test]
fn first_run_welcomes_and_the_chosen_folder_becomes_the_library() {
    let s = Setup::new();
    let mut app = s.app();
    app.start(None, Now::at(0));
    assert!(screen(&app).contains("Welcome to Nib."));
    assert!(screen(&app).contains("> Choose your writing folder"));
    let effects = keys(&mut app, "<Enter>");
    assert!(effects.contains(&Effect::PickFolder(FolderPurpose::Library)));
    app.handle(
        Input::FolderPicked {
            purpose: FolderPurpose::Library,
            path: Some(s.lib.clone()),
        },
        Now::at(0),
    );
    assert_eq!(list(&app), ["Novel", "Poems", "Open another folder..."]);
    let state = fs::read_to_string(s.data().join("state.toml")).unwrap();
    assert!(state.contains("Writing"), "{state}");
    // Next run: no welcome.
    let mut app = s.app();
    app.start(None, Now::at(0));
    assert!(!screen(&app).contains("Welcome"));
}

#[test]
fn cancelling_the_picker_or_not_now_changes_nothing() {
    let s = Setup::new();
    let mut app = s.app();
    app.start(None, Now::at(0));
    app.handle(
        Input::FolderPicked {
            purpose: FolderPurpose::Library,
            path: None,
        },
        Now::at(0),
    );
    assert!(screen(&app).contains("Welcome"));
    keys(&mut app, "<Down><Enter>");
    assert!(!screen(&app).contains("Welcome"), "Not now goes to writing");
}

// ----- lists -----

#[test]
fn project_files_newest_first_with_dates_hiding_other_files() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter>"); // Novel
    let text = screen(&app);
    assert!(text.lines().nth(1).unwrap().contains("Novel"));
    assert!(text.lines().nth(1).unwrap().contains("newest first"));
    assert_eq!(
        list(&app),
        [
            "chapter-03",
            "chapter-02",
            "Research /",
            "outline",
            "notes.txt"
        ]
    );
    assert!(text.contains("today") && text.contains("yesterday") && text.contains("12 Dec"));
    assert!(!text.contains("photo") && !text.contains("hidden"));
}

#[test]
fn listing_never_reads_file_contents() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter><Tab><Tab>");
    assert!(
        s.disk
            .0
            .borrow()
            .reads
            .iter()
            .all(|p| !p.starts_with(s.novel()))
    );
}

#[test]
fn tab_sorts_by_name_and_back() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter><Tab>");
    assert!(screen(&app).lines().nth(1).unwrap().contains("by name"));
    assert_eq!(
        list(&app),
        [
            "chapter-02",
            "chapter-03",
            "notes.txt",
            "outline",
            "Research /"
        ]
    );
    keys(&mut app, "<Tab>");
    assert_eq!(list(&app)[0], "chapter-03");
}

#[test]
fn typing_filters_and_esc_clears_then_goes_back() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter>CHAP");
    assert_eq!(list(&app), ["chapter-03", "chapter-02"]);
    assert!(
        screen(&app)
            .lines()
            .last()
            .unwrap()
            .contains("Filter: CHAP")
    );
    keys(&mut app, "<BS><BS><BS><BS>zzz");
    assert!(screen(&app).contains("Nothing matches \"zzz\"."));
    keys(&mut app, "<Esc>");
    assert_eq!(list(&app).len(), 5);
    keys(&mut app, "<Esc>");
    assert_eq!(list(&app)[0], "Novel", "back to the projects list");
    keys(&mut app, "<Esc>");
    assert!(!screen(&app).contains("Novel"), "back to writing");
}

#[test]
fn movement_keys_and_folders() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter><End>");
    assert!(selected_line(&app).contains("notes.txt"));
    keys(&mut app, "<Home><Down><Down>");
    assert!(selected_line(&app).contains("Research /"));
    keys(&mut app, "<Right>");
    assert!(
        screen(&app)
            .lines()
            .nth(1)
            .unwrap()
            .contains("Novel / Research")
    );
    assert!(screen(&app).contains("No files yet. Ctrl+N makes one."));
    keys(&mut app, "<Left>");
    assert!(
        selected_line(&app).contains("Research /"),
        "back on the folder we left"
    );
    keys(&mut app, "<Left>");
    assert!(
        screen(&app).lines().nth(1).unwrap().contains("Novel"),
        "never above the project"
    );
    assert!(!screen(&app).contains("Writing"));
}

#[test]
fn projects_list_has_library_then_recent_then_open_another() {
    let s = Setup::new();
    let elsewhere = s.t.0.join("Elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let mut app = s.app_with_library();
    let effects = keys(&mut app, "<End><Enter>");
    assert!(effects.contains(&Effect::PickFolder(FolderPurpose::Project)));
    app.handle(
        Input::FolderPicked {
            purpose: FolderPurpose::Project,
            path: Some(elsewhere.clone()),
        },
        Now::at(0),
    );
    assert!(screen(&app).lines().nth(1).unwrap().contains("Elsewhere"));
    keys(&mut app, "<C-S-o>");
    assert_eq!(
        list(&app),
        ["Novel", "Poems", "Elsewhere", "Open another folder..."]
    );
    assert!(screen(&app).contains("recent"));
}

#[test]
fn recent_folders_keep_the_last_ten() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    for i in 0..12 {
        let d = s.t.0.join(format!("other{i:02}"));
        fs::create_dir_all(&d).unwrap();
        app.handle(
            Input::FolderPicked {
                purpose: FolderPurpose::Project,
                path: Some(d),
            },
            Now::at(0),
        );
    }
    keys(&mut app, "<Esc><C-S-o>");
    assert_eq!(list(&app)[2], "other11", "most recent first");
    let state = fs::read_to_string(s.data().join("state.toml")).unwrap();
    assert_eq!(state.matches("other").count(), 10, "{state}");
    assert!(!state.contains("other00") && !state.contains("other01"));
}

// ----- opening and switching -----

#[test]
fn opening_a_file_saves_the_last_one_and_remembers_the_cursor() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter><Enter>"); // chapter-03
    assert_eq!(app.path(), Some(s.novel().join("chapter-03.md").as_path()));
    assert!(!screen(&app).contains("newest first"), "back to writing");
    keys(&mut app, "<C-End> More.<Left><Left>");
    keys(&mut app, "<C-o>");
    assert!(
        selected_line(&app).contains("chapter-03"),
        "the open file is selected"
    );
    keys(&mut app, "<Down><Enter>"); // chapter-02
    assert_eq!(
        fs::read_to_string(s.novel().join("chapter-03.md")).unwrap(),
        "Chapter three. More."
    );
    keys(&mut app, "<C-o><Up><Enter>");
    assert_eq!(app.editor().cursor(), "Chapter three. Mor".len());
}

#[test]
fn starting_with_no_arguments_reopens_the_last_file_at_its_cursor() {
    let s = Setup::new();
    {
        let mut app = s.app_with_library();
        keys(&mut app, "<Enter><Down><Enter><Right><Right><Right>");
        keys(&mut app, "<C-q>");
    }
    let mut app = s.app();
    app.start(None, Now::at(0));
    assert_eq!(app.path(), Some(s.novel().join("chapter-02.md").as_path()));
    assert_eq!(app.editor().cursor(), 3);
}

#[test]
fn starting_with_a_folder_lists_it_and_with_a_file_opens_it() {
    let s = Setup::new();
    let mut app = s.app();
    app.start(Some(s.novel()), Now::at(0));
    assert!(screen(&app).lines().nth(1).unwrap().contains("Novel"));
    let mut app = s.app();
    app.start(Some(s.novel().join("outline.md")), Now::at(0));
    assert_eq!(app.editor().text(), "Outline.");
}

#[test]
fn files_load_off_the_ui_thread_and_esc_cancels() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    app.set_async_loading(true);
    let effects = keys(&mut app, "<Enter><Enter>");
    let (id, path) = effects
        .iter()
        .find_map(|e| match e {
            Effect::Load { id, path } => Some((*id, path.clone())),
            _ => None,
        })
        .expect("asked the desktop to load");
    assert!(screen(&app).contains("Opening chapter-03..."));
    assert!(screen(&app).contains("Esc to cancel"));
    keys(&mut app, "<Esc>");
    // The file arrives after cancelling: ignored.
    app.handle(
        Input::Loaded {
            id,
            path: path.clone(),
            result: Ok((b"late".to_vec(), None)),
        },
        Now::at(0),
    );
    assert_ne!(app.editor().text(), "late");
    assert!(screen(&app).contains("newest first"), "still on the list");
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
            result: Ok((b"Chapter three.".to_vec(), None)),
        },
        Now::at(0),
    );
    assert_eq!(app.editor().text(), "Chapter three.");
}

// ----- new files and projects -----

#[test]
fn new_file_is_named_today_selected_so_typing_replaces_it() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter><C-n>");
    let text = screen(&app);
    assert!(text.contains("New file: 2026-12-21"), "{text}");
    keys(&mut app, "<Enter>");
    let made = s.novel().join("2026-12-21.md");
    assert_eq!(fs::read(&made).unwrap(), b"");
    assert_eq!(app.path(), Some(made.as_path()));
    keys(&mut app, "<C-n>My notes<Enter>");
    assert!(s.novel().join("My notes.md").exists());
}

#[test]
fn new_file_goes_in_the_folder_on_screen() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter><Down><Down><Right><C-n>idea<Enter>");
    assert!(s.novel().join("Research").join("idea.md").exists());
}

#[test]
fn bad_names_are_refused_with_a_reason_and_nothing_is_overwritten() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter><C-n>what?<Enter>");
    assert!(screen(&app).contains("Names cannot contain ?"));
    keys(&mut app, "<BS><BS><BS><BS><BS>CON<Enter>");
    assert!(screen(&app).contains("CON is a name Windows keeps for itself."));
    keys(&mut app, "<BS><BS><BS>outline<Enter>");
    assert!(screen(&app).contains("There is already a file called outline.md."));
    assert_eq!(
        fs::read_to_string(s.novel().join("outline.md")).unwrap(),
        "Outline."
    );
    keys(&mut app, "<Esc>");
    assert!(!screen(&app).contains("New file"));
}

#[test]
fn new_project_is_a_folder_in_the_library() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<C-t>Short stories<Enter>");
    assert!(s.lib.join("Short stories").is_dir());
    let text = screen(&app);
    assert!(text.lines().nth(1).unwrap().contains("Short stories"));
    assert!(text.contains("No files yet. Ctrl+N makes one."));
}

// ----- rename and delete -----

#[test]
fn f2_renames_and_the_open_file_follows() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter><Enter><C-End>!<C-o>");
    keys(&mut app, "<F2>");
    assert!(screen(&app).contains("Rename to: chapter-03"));
    keys(&mut app, "chapter-three<Enter>");
    let new = s.novel().join("chapter-three.md");
    assert!(new.exists() && !s.novel().join("chapter-03.md").exists());
    assert_eq!(app.path(), Some(new.as_path()));
    assert!(selected_line(&app).contains("chapter-three"));
    keys(&mut app, "<Esc><C-s>");
    assert_eq!(fs::read_to_string(&new).unwrap(), "Chapter three.!");
}

#[test]
fn renaming_keeps_other_extensions_and_allows_a_change_of_case() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter><End><F2>jottings<Enter>");
    assert!(s.novel().join("jottings.txt").exists());
    keys(&mut app, "<Home><F2>Chapter-03<Enter>");
    let names: Vec<String> = fs::read_dir(s.novel())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.contains(&"Chapter-03.md".to_string()), "{names:?}");
}

#[test]
fn rename_never_overwrites() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter><F2>outline<Enter>");
    assert!(screen(&app).contains("There is already something called outline.md."));
    assert_eq!(
        fs::read_to_string(s.novel().join("chapter-03.md")).unwrap(),
        "Chapter three."
    );
}

#[test]
fn delete_asks_first_and_uses_the_bin() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter><Delete>");
    let p = app.prompt().unwrap();
    assert!(matches!(p.kind, PromptKind::ConfirmDelete { .. }));
    assert!(p.message[0].contains("chapter-03"));
    keys(&mut app, "<Enter>");
    assert!(
        s.novel().join("chapter-03.md").exists(),
        "Cancel is the default"
    );
    keys(&mut app, "<Delete><Down><Enter>");
    assert!(!s.novel().join("chapter-03.md").exists());
    assert_eq!(s.disk.0.borrow().trashed, [s.novel().join("chapter-03.md")]);
    assert_eq!(list(&app)[0], "chapter-02");
}

#[test]
fn if_the_bin_fails_nothing_is_deleted() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    s.disk.0.borrow_mut().trash_fails = true;
    keys(&mut app, "<Enter><Delete><Down><Enter>");
    assert!(s.novel().join("chapter-03.md").exists());
    assert!(screen(&app).contains("Nothing was deleted"));
}

#[test]
fn deleting_the_open_file_closes_it() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter><Enter><C-o><Delete><Down><Enter>");
    assert_eq!(app.path(), None);
}

// ----- the menu -----

#[test]
fn esc_opens_the_menu_with_shortcuts() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter><Enter><Esc>");
    let text = screen(&app);
    assert!(text.contains("> Keep writing"), "{text}");
    assert!(text.contains("Files in this project") && text.contains("Ctrl+O"));
    assert!(text.contains("All projects") && text.contains("Ctrl+Shift+O"));
    keys(&mut app, "<Down><Enter>");
    assert!(
        screen(&app).contains("chapter-02"),
        "files list from the menu"
    );
    keys(&mut app, "<Esc>");
    assert!(
        screen(&app).contains("Keep writing"),
        "Esc goes back to the menu"
    );
    keys(&mut app, "<Home><Enter>");
    assert!(!screen(&app).contains("Keep writing"));
    assert!(matches!(app.screens(), []));
}

#[test]
fn esc_with_a_selection_clears_it_first() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter><Enter><S-Right><Esc>");
    assert_eq!(app.editor().selection(), None);
    assert!(matches!(app.screens(), []));
    keys(&mut app, "<Esc>");
    assert!(matches!(app.screens(), [Screen::Menu(_)]));
}

#[test]
fn quitting_from_a_list_still_saves() {
    let s = Setup::new();
    let mut app = s.app_with_library();
    keys(&mut app, "<Enter><Enter><C-End>?<C-o>");
    let effects = keys(&mut app, "<C-q>");
    assert!(effects.contains(&Effect::Quit));
    assert_eq!(
        fs::read_to_string(s.novel().join("chapter-03.md")).unwrap(),
        "Chapter three.?"
    );
}
