//! SPEC.md section 7, "Saving and safety", tested on real temporary folders.
//! Every numbered item has tests here, including a crash part-way through a
//! save. Never pointed at a real writing folder.

use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use nib_core::app::{Choice, PromptKind};
use nib_core::disk::{Disk, RealDisk, Stamp};
use nib_core::document::SaveState;
use nib_core::time::Now;
use nib_core::{App, Effect, Input, parse_keys};

// ----- a temporary folder that cleans up after itself -----

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "nib-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(p.join("Writing")).unwrap();
        TempDir(p)
    }
    fn folder(&self) -> PathBuf {
        self.0.join("Writing")
    }
    fn data(&self) -> PathBuf {
        self.0.join("appdata")
    }
    fn recovery(&self) -> PathBuf {
        self.0.join("appdata").join("recovery")
    }
    fn recovery_files(&self) -> Vec<PathBuf> {
        files_in(&self.recovery())
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_file())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

// ----- a disk that can fail, crash, and report what it did -----

#[derive(Default)]
struct Log {
    /// Make in-place writes fail.
    fail: bool,
    /// Make the next in-place write stop half-way, like a crash.
    crash: bool,
    /// Every in-place write: the file, and whether a complete recovery copy of
    /// the same bytes existed at that moment.
    in_place: Vec<(PathBuf, bool)>,
    recovery_dir: PathBuf,
}

#[derive(Clone)]
struct TestDisk(Rc<RefCell<Log>>);

impl TestDisk {
    fn new(t: &TempDir) -> Self {
        TestDisk(Rc::new(RefCell::new(Log {
            recovery_dir: t.recovery(),
            ..Log::default()
        })))
    }
    fn writes(&self) -> usize {
        self.0.borrow().in_place.len()
    }
}

impl Disk for TestDisk {
    fn read(&mut self, path: &Path) -> io::Result<Vec<u8>> {
        RealDisk.read(path)
    }
    fn stamp(&mut self, path: &Path) -> io::Result<Option<Stamp>> {
        RealDisk.stamp(path)
    }
    fn write_in_place(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut log = self.0.borrow_mut();
        let covered = files_in(&log.recovery_dir)
            .iter()
            .any(|f| fs::read(f).is_ok_and(|b| b.ends_with(bytes)));
        log.in_place.push((path.to_path_buf(), covered));
        if log.fail {
            return Err(io::Error::other("the disk is full"));
        }
        if log.crash {
            log.crash = false;
            fs::write(path, &bytes[..bytes.len() / 2])?;
            return Err(io::Error::other("simulated crash"));
        }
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
    fn list_dir(&mut self, dir: &Path) -> io::Result<Vec<nib_core::disk::DirEntry>> {
        RealDisk.list_dir(dir)
    }
    fn create_dir(&mut self, path: &Path) -> io::Result<()> {
        RealDisk.create_dir(path)
    }
    fn trash(&mut self, path: &Path) -> io::Result<()> {
        RealDisk.remove(path)
    }
}

// ----- helpers -----

struct Setup {
    t: TempDir,
    disk: TestDisk,
    file: PathBuf,
}

impl Setup {
    /// A writing folder with `a.md` holding `contents`.
    fn new(contents: &[u8]) -> Self {
        let t = TempDir::new();
        let file = t.folder().join("a.md");
        fs::write(&file, contents).unwrap();
        let disk = TestDisk::new(&t);
        Setup { t, disk, file }
    }

    /// Start the app (again) and open `a.md` at time `ms`.
    fn app(&self, ms: u64) -> App {
        let mut app = App::new(Box::new(self.disk.clone()), Some(self.t.data()));
        app.handle(Input::Resize { cols: 60, rows: 20 }, Now::at(ms));
        app.open(Some(self.file.clone()), Now::at(ms));
        app
    }

    fn on_disk(&self) -> String {
        String::from_utf8(fs::read(&self.file).unwrap()).unwrap()
    }

    /// Change the file as another program would. Makes sure its time differs.
    fn edit_elsewhere(&self, contents: &str) {
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&self.file, contents).unwrap();
    }
}

fn keys(app: &mut App, ms: u64, k: &str) -> Vec<Effect> {
    let mut out = Vec::new();
    for i in parse_keys(k).unwrap() {
        out.extend(app.handle(i, Now::at(ms)));
    }
    out
}

fn tick(app: &mut App, ms: u64) -> Vec<Effect> {
    app.handle(Input::Tick, Now::at(ms))
}

fn screen(app: &App) -> String {
    app.view(60, 20).to_text()
}

// ----- 1. recovery copy -----

#[test]
fn recovery_copy_one_second_after_typing_stops_and_never_in_the_writing_folder() {
    let s = Setup::new(b"hello");
    let mut app = s.app(0);
    keys(&mut app, 100, "<C-End>!");
    tick(&mut app, 1_099);
    assert!(s.t.recovery_files().is_empty(), "too early");
    assert_eq!(app.next_deadline(), Some(1_100));
    tick(&mut app, 1_100);
    let copies = s.t.recovery_files();
    assert_eq!(copies.len(), 1);
    assert!(fs::read(&copies[0]).unwrap().ends_with(b"hello!"));
    assert_eq!(files_in(&s.t.folder()), vec![s.file.clone()]);
    assert_eq!(s.on_disk(), "hello", "a recovery copy is not a save");
}

#[test]
fn recovery_copy_at_least_every_five_seconds_while_typing() {
    let s = Setup::new(b"");
    let mut app = s.app(0);
    let mut written_at = None;
    for i in 0..14 {
        let ms = i * 500;
        keys(&mut app, ms, "x");
        if written_at.is_none() && !s.t.recovery_files().is_empty() {
            written_at = Some(ms);
        }
    }
    let at = written_at.expect("a copy was written during continuous typing");
    assert!(at <= 5_000, "first copy at {at} ms");
}

// ----- 2. saving to the real file -----

#[test]
fn autosave_after_thirty_seconds_of_unsaved_changes() {
    let s = Setup::new(b"one");
    let mut app = s.app(0);
    keys(&mut app, 1_000, "<C-End> two");
    tick(&mut app, 30_999);
    assert_eq!(s.on_disk(), "one");
    assert_eq!(app.save_state(), SaveState::Unsaved);
    tick(&mut app, 31_000);
    assert_eq!(s.on_disk(), "one two");
    assert_eq!(app.save_state(), SaveState::Saved);
    assert!(
        s.t.recovery_files().is_empty(),
        "copy deleted after a good save"
    );
    assert_eq!(app.next_deadline(), None, "nothing to wake for when idle");
}

#[test]
fn autosave_interval_is_a_setting() {
    let s = Setup::new(b"");
    let mut app = s.app(0);
    app.load_config(Some("autosave_seconds = 10"));
    keys(&mut app, 0, "x");
    tick(&mut app, 10_000);
    assert_eq!(s.on_disk(), "x");
}

#[test]
fn ctrl_s_focus_loss_and_quit_all_save() {
    let s = Setup::new(b"");
    let mut app = s.app(0);
    keys(&mut app, 0, "a<C-s>");
    assert_eq!(s.on_disk(), "a");
    assert!(screen(&app).contains("Saved."));
    keys(&mut app, 100, "b");
    app.handle(Input::Focus(false), Now::at(200));
    assert_eq!(s.on_disk(), "ab");
    keys(&mut app, 300, "c");
    let effects = keys(&mut app, 400, "<C-q>");
    assert_eq!(s.on_disk(), "abc");
    assert!(effects.contains(&Effect::Quit));
}

#[test]
fn closing_the_window_saves_and_quits() {
    let s = Setup::new(b"");
    let mut app = s.app(0);
    keys(&mut app, 0, "z");
    let effects = app.handle(Input::CloseRequested, Now::at(10));
    assert!(effects.contains(&Effect::Quit));
    assert_eq!(s.on_disk(), "z");
}

// ----- 3 and 6. changes made elsewhere -----

#[test]
fn change_elsewhere_is_caught_before_saving_over_it() {
    let s = Setup::new(b"mine");
    let mut app = s.app(0);
    keys(&mut app, 0, "<C-End>!");
    s.edit_elsewhere("theirs");
    keys(&mut app, 100, "<C-s>");
    assert_eq!(s.on_disk(), "theirs", "never saved over");
    assert!(matches!(
        app.prompt().unwrap().kind,
        PromptKind::Conflict { .. }
    ));
    assert_eq!(app.save_state(), SaveState::NotSaved);
}

#[test]
fn change_elsewhere_with_no_unsaved_changes_reloads_quietly_keeping_the_cursor() {
    let s = Setup::new(b"line one\nline two\n");
    let mut app = s.app(0);
    keys(&mut app, 0, "<Down><Right><Right><Right><Right>");
    s.edit_elsewhere("line one\nline 2 changed\nline three\n");
    app.handle(Input::FileChanged, Now::at(100));
    tick(&mut app, 100 + nib_core::app::FILE_CHECK_DELAY_MS);
    assert!(app.prompt().is_none());
    assert_eq!(
        app.editor().text(),
        "line one\nline 2 changed\nline three\n"
    );
    assert_eq!(app.editor().cursor(), "line one\nline".len());
    assert!(screen(&app).contains("Reloaded"));
    assert_eq!(app.save_state(), SaveState::Saved);
}

#[test]
fn own_saves_are_not_mistaken_for_changes_elsewhere() {
    let s = Setup::new(b"");
    let mut app = s.app(0);
    keys(&mut app, 0, "text<C-s>");
    // The watcher reports our own write.
    app.handle(Input::FileChanged, Now::at(10));
    tick(&mut app, 1_000);
    app.handle(Input::Focus(true), Now::at(1_100));
    assert!(app.prompt().is_none());
    assert!(!screen(&app).contains("Reloaded"));
}

#[test]
fn a_touch_without_new_contents_is_ignored() {
    let s = Setup::new(b"same");
    let mut app = s.app(0);
    keys(&mut app, 0, "<C-End>!");
    s.edit_elsewhere("same");
    keys(&mut app, 100, "<C-s>");
    assert!(app.prompt().is_none());
    assert_eq!(s.on_disk(), "same!");
}

fn conflict_setup() -> (Setup, App) {
    let s = Setup::new(b"base");
    let mut app = s.app(0);
    keys(&mut app, 0, "<C-End> mine");
    s.edit_elsewhere("base theirs");
    app.handle(Input::FileChanged, Now::at(100));
    tick(&mut app, 500);
    let p = app.prompt().expect("asked");
    assert!(matches!(p.kind, PromptKind::Conflict { .. }));
    assert_eq!(p.options[0].0, Choice::KeepBoth, "keep both is the default");
    (s, app)
}

#[test]
fn conflict_pauses_autosave() {
    let (s, mut app) = conflict_setup();
    tick(&mut app, 120_000);
    assert_eq!(s.on_disk(), "base theirs");
    assert!(screen(&app).contains("Not saved") || app.prompt().is_some());
}

#[test]
fn conflict_keep_both_saves_mine_as_a_copy_and_loads_theirs() {
    let (s, mut app) = conflict_setup();
    keys(&mut app, 600, "<Enter>");
    let copy = s.t.folder().join("a (conflict 2026-12-21 1744).md");
    assert_eq!(fs::read_to_string(&copy).unwrap(), "base mine");
    assert_eq!(s.on_disk(), "base theirs");
    assert_eq!(app.editor().text(), "base theirs");
    assert_eq!(app.save_state(), SaveState::Saved);
    assert!(screen(&app).contains("a (conflict 2026-12-21 1744).md"));
}

#[test]
fn conflict_keep_both_never_overwrites_an_earlier_copy() {
    let (s, mut app) = conflict_setup();
    let first = s.t.folder().join("a (conflict 2026-12-21 1744).md");
    fs::write(&first, "older copy").unwrap();
    keys(&mut app, 600, "<Enter>");
    assert_eq!(fs::read_to_string(&first).unwrap(), "older copy");
    let second = s.t.folder().join("a (conflict 2026-12-21 1744 2).md");
    assert_eq!(fs::read_to_string(second).unwrap(), "base mine");
}

#[test]
fn conflict_save_over_with_mine() {
    let (s, mut app) = conflict_setup();
    keys(&mut app, 600, "<Down><Down><Enter>");
    assert_eq!(s.on_disk(), "base mine");
    assert_eq!(app.save_state(), SaveState::Saved);
}

#[test]
fn conflict_load_latest_keeps_mine_aside() {
    let (s, mut app) = conflict_setup();
    keys(&mut app, 600, "<Down><Enter>");
    assert_eq!(app.editor().text(), "base theirs");
    let aside = files_in(&s.t.recovery().join("discarded"));
    assert_eq!(aside.len(), 1);
    assert!(fs::read(&aside[0]).unwrap().ends_with(b"base mine"));
}

#[test]
fn conflict_esc_leaves_it_unsaved_and_ctrl_s_asks_again() {
    let (s, mut app) = conflict_setup();
    keys(&mut app, 600, "<Esc>");
    assert!(app.prompt().is_none());
    assert_eq!(app.save_state(), SaveState::NotSaved);
    tick(&mut app, 200_000);
    assert_eq!(s.on_disk(), "base theirs");
    keys(&mut app, 200_100, "<C-s>");
    assert!(app.prompt().is_some());
}

#[test]
fn deleted_elsewhere_keeps_the_text_and_can_save_it_again() {
    let s = Setup::new(b"keep me");
    let mut app = s.app(0);
    fs::remove_file(&s.file).unwrap();
    app.handle(Input::FileChanged, Now::at(10));
    tick(&mut app, 400);
    assert!(matches!(app.prompt().unwrap().kind, PromptKind::Deleted));
    assert_eq!(app.editor().text(), "keep me");
    keys(&mut app, 500, "<Enter>");
    assert_eq!(s.on_disk(), "keep me");
}

// ----- 4. write in place, recovery copy first -----

#[test]
fn saves_write_in_place_after_a_complete_recovery_copy() {
    let s = Setup::new(b"x");
    let mut app = s.app(0);
    keys(&mut app, 0, "<C-End>yz<C-s>");
    let log = s.disk.0.borrow();
    assert_eq!(log.in_place.len(), 1);
    assert_eq!(log.in_place[0].0, s.file);
    assert!(
        log.in_place[0].1,
        "recovery copy written and complete before the save"
    );
    drop(log);
    assert_eq!(
        files_in(&s.t.folder()),
        vec![s.file.clone()],
        "no temporary files"
    );
    assert!(
        s.t.recovery_files().is_empty(),
        "deleted after the save worked"
    );
}

#[test]
fn crash_part_way_through_a_save_loses_nothing() {
    let s = Setup::new(b"The harbour was quiet.");
    {
        let mut app = s.app(0);
        keys(&mut app, 0, "<C-End> The boats had gone.");
        s.disk.0.borrow_mut().crash = true;
        keys(&mut app, 100, "<C-s>");
        // The process dies here: no clean-up runs.
    }
    assert_ne!(s.on_disk(), "The harbour was quiet. The boats had gone.");
    let mut app = s.app(60_000);
    let p = app.prompt().expect("restore offered on the next start");
    let PromptKind::Restore { copy } = &p.kind else {
        panic!("expected a restore prompt")
    };
    assert_eq!(copy.written, "2026-12-21 17:44");
    assert!(p.message.join(" ").contains("2026-12-21 17:44"));
    keys(&mut app, 60_100, "<Enter>");
    assert_eq!(
        app.editor().text(),
        "The harbour was quiet. The boats had gone."
    );
    keys(&mut app, 60_200, "<C-s>");
    assert_eq!(s.on_disk(), "The harbour was quiet. The boats had gone.");
}

// ----- 5. failed saves -----

#[test]
fn failed_save_keeps_everything_says_not_saved_and_retries_with_growing_delays() {
    let s = Setup::new(b"");
    let mut app = s.app(0);
    s.disk.0.borrow_mut().fail = true;
    keys(&mut app, 0, "words");
    tick(&mut app, 30_000);
    assert_eq!(s.disk.writes(), 1);
    assert_eq!(app.save_state(), SaveState::NotSaved);
    assert_eq!(app.editor().text(), "words");
    assert_eq!(s.t.recovery_files().len(), 1, "recovery copy kept");
    // Shown even though the status bar is hidden.
    let bottom = screen(&app).lines().last().unwrap().to_string();
    assert!(bottom.contains("Not saved"), "{bottom}");
    // Retries after 2 s, then 4 s.
    assert_eq!(app.next_deadline(), Some(32_000));
    tick(&mut app, 32_000);
    assert_eq!(s.disk.writes(), 2);
    assert_eq!(app.next_deadline(), Some(36_000));
    s.disk.0.borrow_mut().fail = false;
    tick(&mut app, 36_000);
    assert_eq!(s.on_disk(), "words");
    assert_eq!(app.save_state(), SaveState::Saved);
    assert!(s.t.recovery_files().is_empty());
}

#[test]
fn quitting_with_unsaved_text_asks_first() {
    let s = Setup::new(b"");
    let mut app = s.app(0);
    s.disk.0.borrow_mut().fail = true;
    keys(&mut app, 0, "precious");
    let effects = keys(&mut app, 10, "<C-q>");
    assert!(!effects.contains(&Effect::Quit));
    let p = app.prompt().unwrap();
    assert!(matches!(p.kind, PromptKind::QuitUnsaved));
    assert_eq!(p.options[0].0, Choice::KeepWriting);
    assert_eq!(s.t.recovery_files().len(), 1, "copy written before asking");
    keys(&mut app, 20, "<Esc>");
    assert!(app.prompt().is_none());
    keys(&mut app, 30, "<C-q>");
    let effects = keys(&mut app, 40, "<Down><Enter>");
    assert!(effects.contains(&Effect::Quit));
    assert_eq!(s.t.recovery_files().len(), 1, "copy kept for next time");
}

// ----- 7. recovery on opening -----

#[test]
fn recovery_copy_matching_the_file_is_removed_quietly() {
    let s = Setup::new(b"abc");
    {
        let mut app = s.app(0);
        keys(&mut app, 0, "<C-End>d");
        tick(&mut app, 2_000);
    }
    // The file catches up by other means.
    fs::write(&s.file, "abcd").unwrap();
    let app = s.app(5_000);
    assert!(app.prompt().is_none());
    assert!(s.t.recovery_files().is_empty());
}

#[test]
fn declining_a_recovery_copy_keeps_it_aside_and_does_not_ask_again() {
    let s = Setup::new(b"abc");
    {
        let mut app = s.app(0);
        keys(&mut app, 0, "<C-End>d");
        tick(&mut app, 2_000);
    }
    let mut app = s.app(5_000);
    keys(&mut app, 5_000, "<Down><Enter>");
    assert_eq!(app.editor().text(), "abc");
    assert_eq!(files_in(&s.t.recovery().join("discarded")).len(), 1);
    let app = s.app(9_000);
    assert!(app.prompt().is_none());
}

// ----- preserving what was there -----

#[test]
fn opening_and_saving_without_edits_never_writes() {
    let s = Setup::new(b"untouched\r\n");
    let mut app = s.app(0);
    keys(&mut app, 0, "<C-s><Down><C-End>");
    app.handle(Input::Focus(false), Now::at(10));
    tick(&mut app, 100_000);
    keys(&mut app, 100_000, "<C-q>");
    assert_eq!(s.disk.writes(), 0);
}

#[test]
fn editing_back_to_the_saved_text_does_not_write() {
    let s = Setup::new(b"abc");
    let mut app = s.app(0);
    keys(&mut app, 0, "<C-End>x<BS><C-s>");
    assert_eq!(s.disk.writes(), 0);
    assert_eq!(app.save_state(), SaveState::Saved);
}

#[test]
fn line_endings_bom_and_missing_final_newline_are_kept() {
    let original = "\u{FEFF}first\r\nsecond\nthird\r\nlast".as_bytes();
    let s = Setup::new(original);
    let mut app = s.app(0);
    keys(&mut app, 0, "<Down><End>!<C-s>");
    assert_eq!(
        fs::read(&s.file).unwrap(),
        "\u{FEFF}first\r\nsecond!\nthird\r\nlast".as_bytes()
    );
}

#[test]
fn not_utf8_opens_read_only_and_is_never_written() {
    let s = Setup::new(b"caf\xE9");
    let mut app = s.app(0);
    keys(&mut app, 0, "typing<C-s>");
    tick(&mut app, 100_000);
    keys(&mut app, 100_000, "<C-q>");
    assert_eq!(s.disk.writes(), 0);
    assert_eq!(fs::read(&s.file).unwrap(), b"caf\xE9");
    assert_eq!(app.save_state(), SaveState::ReadOnly);
}

#[test]
fn a_new_file_is_created_on_first_save() {
    let t = TempDir::new();
    let file = t.folder().join("new.md");
    let mut app = App::new(Box::new(TestDisk::new(&t)), Some(t.data()));
    app.open(Some(file.clone()), Now::at(0));
    keys(&mut app, 0, "fresh<C-s>");
    assert_eq!(fs::read_to_string(&file).unwrap(), "fresh");
}

// ----- status bar -----

#[test]
fn status_bar_shows_place_words_state_and_time() {
    let s = Setup::new(b"one two three");
    let mut app = s.app(0);
    assert!(!screen(&app).contains("words"), "hidden by default");
    keys(&mut app, 0, "<C-S-Space>");
    let bottom = screen(&app).lines().last().unwrap().trim().to_string();
    assert_eq!(bottom, "Writing / a    3 words    Saved    17:44");
    keys(&mut app, 0, "<C-End> four");
    assert!(screen(&app).contains("4 words    Unsaved"));
    // Next: the tabs, then the file's full path, then nothing.
    keys(&mut app, 0, "<C-S-Space>");
    let bottom = screen(&app).lines().last().unwrap().trim().to_string();
    assert!(bottom.starts_with("| 1 - a |"), "{bottom}");
    keys(&mut app, 0, "<C-S-Space>");
    let bottom = screen(&app).lines().last().unwrap().trim().to_string();
    assert!(!bottom.contains("words"));
    assert!(bottom.ends_with("a.md"), "{bottom}");
    assert!(bottom.contains("Writing"));
    keys(&mut app, 0, "<C-S-Space>");
    assert!(!screen(&app).contains("a.md"));
    assert!(!screen(&app).contains("words"));
}

// ----- prompts and quitting -----

#[test]
fn switching_away_during_a_conflict_does_not_reset_the_question() {
    let (s, mut app) = conflict_setup();
    keys(&mut app, 600, "<Down>");
    app.handle(Input::Focus(false), Now::at(700));
    assert_eq!(app.prompt().unwrap().selected, 1);
    assert_eq!(s.on_disk(), "base theirs");
}

#[test]
fn closing_during_a_conflict_asks_before_quitting() {
    let (s, mut app) = conflict_setup();
    let effects = app.handle(Input::CloseRequested, Now::at(700));
    assert!(!effects.contains(&Effect::Quit));
    assert!(matches!(
        app.prompt().unwrap().kind,
        PromptKind::QuitUnsaved
    ));
    assert_eq!(s.on_disk(), "base theirs");
}

#[test]
fn closing_during_a_recovery_offer_quits_and_offers_again_next_time() {
    let s = Setup::new(b"abc");
    {
        let mut app = s.app(0);
        keys(&mut app, 0, "<C-End>d");
        tick(&mut app, 2_000);
    }
    let mut app = s.app(5_000);
    assert!(app.prompt().is_some());
    let effects = app.handle(Input::CloseRequested, Now::at(5_100));
    assert!(effects.contains(&Effect::Quit));
    let app = s.app(9_000);
    assert!(matches!(
        app.prompt().unwrap().kind,
        PromptKind::Restore { .. }
    ));
}

#[test]
fn ctrl_space_alone_does_not_toggle_the_status_bar() {
    let s = Setup::new(b"one");
    let mut app = s.app(0);
    keys(&mut app, 0, "<C-Space>");
    assert!(!screen(&app).contains("word"));
}

#[test]
fn a_long_path_is_shortened_from_the_left() {
    let s = Setup::new(b"x");
    let mut app = s.app(0);
    keys(&mut app, 0, "<C-S-Space><C-S-Space>");
    let full = s.file.to_string_lossy().into_owned();
    let line = app.path_line(12);
    assert_eq!(line.chars().count(), 12);
    assert!(
        line.starts_with('…') && full.ends_with(&line[line.char_indices().nth(1).unwrap().0..])
    );
    assert_eq!(app.path_line(1000), full);
}

// ----- save as a new file -----

#[test]
fn save_as_writes_a_new_file_and_carries_on_there() {
    let s = Setup::new(b"hello");
    let mut app = s.app(0);
    keys(&mut app, 0, "<C-End>!");
    keys(&mut app, 100, "<C-S-s>");
    assert!(screen(&app).contains("a copy"), "suggests a name");
    keys(&mut app, 100, "b<Enter>");
    let b = s.t.folder().join("b.md");
    assert_eq!(fs::read_to_string(&b).unwrap(), "hello!");
    assert_eq!(
        s.on_disk(),
        "hello",
        "the old file keeps what it last saved"
    );
    assert_eq!(app.path(), Some(b.as_path()));
    assert_eq!(app.save_state(), SaveState::Saved);
    assert!(s.t.recovery_files().is_empty(), "nothing left to recover");
    // Carry on writing: saves go to the new file only.
    keys(&mut app, 200, "?<C-s>");
    assert_eq!(fs::read_to_string(&b).unwrap(), "hello!?");
    assert_eq!(s.on_disk(), "hello");
    // The cursor and undo history come along.
    keys(&mut app, 300, "<C-z><C-z>");
    assert_eq!(app.text(), "hello");
}

#[test]
fn save_as_never_overwrites_a_file() {
    let s = Setup::new(b"hello");
    let b = s.t.folder().join("b.md");
    fs::write(&b, "other").unwrap();
    let mut app = s.app(0);
    keys(&mut app, 0, "!<C-S-s>b<Enter>");
    assert_eq!(fs::read_to_string(&b).unwrap(), "other");
    assert!(screen(&app).contains("already a file called b.md"));
    assert_eq!(app.path(), Some(s.file.as_path()));
    // Esc goes back to the text, still unsaved and still in the first file.
    keys(&mut app, 0, "<Esc>");
    assert_eq!(app.text(), "!hello");
    assert_eq!(app.save_state(), SaveState::Unsaved);
}

#[test]
fn save_as_is_refused_for_a_file_that_is_not_utf8() {
    let s = Setup::new(b"caf\xE9");
    let mut app = s.app(0);
    keys(&mut app, 0, "<C-S-s>b<Enter>");
    assert!(!s.t.folder().join("b.md").exists());
    assert_eq!(fs::read(&s.file).unwrap(), b"caf\xE9");
}

// ----- tabs -----

#[test]
fn a_background_tab_keeps_retrying_a_failed_save() {
    let s = Setup::new(b"hello");
    let b = s.t.folder().join("b.md");
    fs::write(&b, "other").unwrap();
    let mut app = s.app(0);
    s.disk.0.borrow_mut().fail = true;
    keys(&mut app, 0, "<C-End>!<C-o>b<C-Enter>");
    assert_eq!(app.tab_count(), 2);
    assert_eq!(s.on_disk(), "hello", "the save failed");
    assert!(
        !s.t.recovery_files().is_empty(),
        "a recovery copy covers it"
    );
    // The disk recovers; the background tab saves on its next retry.
    s.disk.0.borrow_mut().fail = false;
    let deadline = app.next_deadline().expect("a retry is due");
    tick(&mut app, deadline);
    assert_eq!(s.on_disk(), "hello!");
    assert!(s.t.recovery_files().is_empty());
}
