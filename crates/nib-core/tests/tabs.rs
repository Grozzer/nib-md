//! Milestone 7: tabs (SPEC.md section 12), on real temporary folders.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use nib_core::app::{Choice, PromptKind, Screen};
use nib_core::disk::RealDisk;
use nib_core::time::Now;
use nib_core::{App, Input, parse_keys};

const COLS: usize = 60;
const ROWS: usize = 16;

struct TempDir(PathBuf);

impl TempDir {
    /// A writing folder holding `a.md`, `b.md` and `c.md`.
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "nib-tabs-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(p.join("Writing")).unwrap();
        for (name, text) in [("a", "alpha"), ("b", "bravo"), ("c", "charlie")] {
            fs::write(p.join("Writing").join(format!("{name}.md")), text).unwrap();
        }
        TempDir(p)
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join("Writing").join(format!("{name}.md"))
    }
    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.file(name)).unwrap()
    }
    fn data(&self) -> PathBuf {
        self.0.join("appdata")
    }
    /// A fresh app, as after a restart.
    fn app(&self) -> App {
        let mut app = App::new(Box::new(RealDisk), Some(self.data()));
        app.handle(
            Input::Resize {
                cols: COLS,
                rows: ROWS,
            },
            Now::at(0),
        );
        app
    }
    /// An app with `a` open, then `others` each opened in a new tab.
    fn with_tabs(&self, others: &[&str]) -> App {
        let mut app = self.app();
        app.open(Some(self.file("a")), Now::at(0));
        for name in others {
            keys(&mut app, &format!("<C-o>{name}<C-Enter>"));
        }
        app
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn keys(app: &mut App, k: &str) {
    for i in parse_keys(k).unwrap() {
        app.handle(i, Now::at(0));
    }
}

fn screen(app: &App) -> String {
    app.view(COLS, ROWS).to_text()
}

fn name(app: &App) -> String {
    app.path()
        .and_then(Path::file_stem)
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Change a file as another program would, making sure its time differs.
fn edit_elsewhere(path: &Path, text: &str) {
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(path, text).unwrap();
}

#[test]
fn ctrl_enter_opens_a_new_tab_and_each_keeps_its_own_cursor_and_undo() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&[]);
    keys(&mut app, "<C-End> one");
    keys(&mut app, "<C-o>b<C-Enter>");
    assert_eq!((app.tab_count(), app.current_tab()), (2, 1));
    assert_eq!(name(&app), "b");
    assert!(screen(&app).contains("2/2  b"), "{}", screen(&app));
    assert_eq!(t.read("a"), "alpha one", "leaving a tab saves it");
    keys(&mut app, "<C-End> two");
    keys(&mut app, "<C-1>");
    assert_eq!(name(&app), "a");
    assert!(screen(&app).contains("1/2  a"));
    // The cursor is where it was, and undo is this tab's own.
    keys(&mut app, "!");
    assert_eq!(app.text(), "alpha one!");
    keys(&mut app, "<C-z>");
    assert_eq!(app.text(), "alpha one");
    keys(&mut app, "<C-2>");
    assert_eq!(app.text(), "bravo two", "b's text is untouched");
    keys(&mut app, "<C-z>");
    assert_eq!(app.text(), "bravo ", "b's own undo");
    keys(&mut app, "<C-1>");
    assert_eq!(app.text(), "alpha one");
}

#[test]
fn ctrl_tab_goes_round_and_ctrl_9_is_the_last_tab() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b", "c"]);
    assert_eq!(app.current_tab(), 2);
    keys(&mut app, "<C-Tab>");
    assert_eq!(name(&app), "a", "round the end");
    keys(&mut app, "<C-S-Tab>");
    assert_eq!(name(&app), "c");
    keys(&mut app, "<C-S-Tab>");
    assert_eq!(name(&app), "b");
    keys(&mut app, "<C-9>");
    assert_eq!(name(&app), "c");
    keys(&mut app, "<C-5>");
    assert_eq!(name(&app), "c");
    assert!(screen(&app).contains("only 3 tabs"));
}

#[test]
fn one_tab_says_how_to_open_another() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&[]);
    keys(&mut app, "<C-Tab>");
    assert!(screen(&app).contains("Only one tab is open"));
}

#[test]
fn enter_opens_in_the_current_tab_or_goes_to_its_tab() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b"]);
    keys(&mut app, "<C-1><C-o>b<Enter>");
    assert_eq!(
        (app.tab_count(), app.current_tab()),
        (2, 1),
        "went to b's tab"
    );
    keys(&mut app, "<C-o>c<Enter>");
    assert_eq!(app.tab_count(), 2);
    let names: Vec<String> = app
        .tab_paths()
        .iter()
        .map(|p| {
            p.as_ref()
                .unwrap()
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .into()
        })
        .collect();
    assert_eq!(names, ["a", "c"], "c replaced b in this tab");
    // Ctrl+Enter on a file already open goes to its tab too.
    keys(&mut app, "<C-o>a<C-Enter>");
    assert_eq!((app.tab_count(), app.current_tab()), (2, 0));
}

#[test]
fn ctrl_w_saves_and_closes_showing_the_next_tab() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b", "c"]);
    keys(&mut app, "<C-2><C-End>!<C-w>");
    assert_eq!(t.read("b"), "bravo!");
    assert_eq!(app.tab_count(), 2);
    assert_eq!(name(&app), "c", "the next tab");
    keys(&mut app, "<C-w>");
    assert_eq!(name(&app), "a", "the one before, at the end");
    keys(&mut app, "<C-w>");
    assert_eq!(app.tab_count(), 1);
    assert_eq!(app.path(), None);
    assert!(
        matches!(app.screens().last(), Some(Screen::Files(_))),
        "closing the last tab opens Files"
    );
}

#[test]
fn closing_a_tab_that_cannot_be_saved_asks_first() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b"]);
    keys(&mut app, "<C-End>!");
    edit_elsewhere(&t.file("b"), "theirs");
    keys(&mut app, "<C-w>");
    assert_eq!(app.prompt().unwrap().kind, PromptKind::CloseUnsaved);
    keys(&mut app, "<Enter>");
    assert_eq!(app.tab_count(), 2, "Keep writing");
    keys(&mut app, "<C-w>");
    app.choose(Choice::CloseAnyway);
    assert_eq!(app.tab_count(), 1);
    assert_eq!(t.read("b"), "theirs", "never saved over");
    let recovery = fs::read_dir(t.data().join("recovery")).unwrap().count();
    assert!(recovery > 0, "a recovery copy is kept");
}

#[test]
fn a_tab_reloads_changes_made_elsewhere_while_it_was_in_the_background() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b"]);
    keys(&mut app, "<C-1>");
    edit_elsewhere(&t.file("b"), "bravo, changed");
    keys(&mut app, "<C-2>");
    assert_eq!(app.text(), "bravo, changed");
}

#[test]
fn a_conflict_in_a_background_tab_is_asked_about_when_shown() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b"]);
    keys(&mut app, "<C-End>!");
    edit_elsewhere(&t.file("b"), "theirs");
    keys(&mut app, "<C-1>");
    assert_eq!(t.read("b"), "theirs", "leaving it did not save over");
    // Quitting now names it.
    keys(&mut app, "<C-q>");
    let p = app.prompt().unwrap();
    assert_eq!(p.kind, PromptKind::QuitUnsaved);
    assert!(p.message[0].contains("b.md"), "{:?}", p.message);
    keys(&mut app, "<Esc><C-2>");
    assert!(matches!(
        app.prompt().unwrap().kind,
        PromptKind::Conflict { .. }
    ));
    assert_eq!(app.text(), "bravo!");
}

#[test]
fn the_same_tabs_reopen_next_time_read_only_when_shown() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b", "c"]);
    keys(&mut app, "<C-2><C-End>?<C-3><C-1><C-q>");
    assert_eq!(t.read("b"), "bravo?");
    let mut app = t.app();
    app.start(None, Now::at(0));
    assert_eq!((app.tab_count(), app.current_tab()), (3, 0));
    assert_eq!(name(&app), "a");
    keys(&mut app, "<C-3>");
    assert_eq!(app.text(), "charlie");
    // The cursor was remembered for a tab that was in the background.
    keys(&mut app, "<C-2>!");
    assert_eq!(app.text(), "bravo?!");
}

#[test]
fn a_file_gone_since_last_time_is_left_out() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b", "c"]);
    keys(&mut app, "<C-q>");
    fs::remove_file(t.file("b")).unwrap();
    let mut app = t.app();
    app.start(None, Now::at(0));
    assert_eq!(app.tab_count(), 2);
    assert_eq!(name(&app), "c", "the last current tab");
}

#[test]
fn a_file_on_the_command_line_opens_in_a_new_tab() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b"]);
    keys(&mut app, "<C-q>");
    let mut app = t.app();
    app.start(Some(t.file("c")), Now::at(0));
    assert_eq!((app.tab_count(), app.current_tab()), (3, 2));
    assert_eq!(name(&app), "c");
    let mut app = t.app();
    app.start(Some(t.file("a")), Now::at(0));
    assert_eq!(app.tab_count(), 3, "already open: its tab");
    assert_eq!(name(&app), "a");
}

#[test]
fn status_bar_shows_the_tab_number() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b", "c"]);
    keys(&mut app, "<C-2><C-S-Space>x<BS>");
    assert!(
        screen(&app).contains("2/3  Writing / b"),
        "{}",
        screen(&app)
    );
    // With one tab, no number.
    let mut app = t.with_tabs(&[]);
    keys(&mut app, "<C-S-Space>");
    assert!(!screen(&app).contains("1/1"));
}

#[test]
fn open_tabs_in_the_menu_lists_them_and_enter_goes_there() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b", "c"]);
    keys(&mut app, "<Esc>open tabs<Enter>");
    assert!(matches!(app.screens().last(), Some(Screen::Tabs(_))));
    let s = screen(&app);
    assert!(s.contains("1  a") && s.contains("3  c  (current)"), "{s}");
    assert!(s.contains("Ctrl+2") && s.contains("Ctrl+3"), "{s}");
    keys(&mut app, "<Up><Enter>");
    assert_eq!(name(&app), "b");
    assert!(app.screens().is_empty());
}

#[test]
fn renaming_or_deleting_a_file_open_in_another_tab_follows_it() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b", "c"]);
    keys(&mut app, "<C-1><C-o>b<F2>bee<Enter><Esc>");
    assert!(t.file("bee").exists());
    keys(&mut app, "<C-2>");
    assert_eq!(name(&app), "bee");
    keys(&mut app, "<C-1><C-o>c<Del>");
    app.choose(Choice::Delete);
    assert_eq!(app.tab_count(), 2, "c's tab closed");
    assert_eq!(name(&app), "a");
}

#[test]
fn deleting_the_open_file_closes_its_tab_when_others_are_open() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b"]);
    keys(&mut app, "<C-o>b<Del>");
    app.choose(Choice::Delete);
    assert_eq!(app.tab_count(), 1);
    assert_eq!(name(&app), "a");
}

#[test]
fn tabs_load_off_the_ui_thread_and_esc_cancels_without_changing_tabs() {
    use nib_core::Effect;
    let t = TempDir::new();
    let mut app = t.with_tabs(&[]);
    app.set_async_loading(true);
    let mut effects = Vec::new();
    for i in parse_keys("<C-o>b<C-Enter>").unwrap() {
        effects.extend(app.handle(i, Now::at(0)));
    }
    let (id, path) = effects
        .iter()
        .find_map(|e| match e {
            Effect::Load { id, path } => Some((*id, path.clone())),
            _ => None,
        })
        .expect("a load");
    assert_eq!(app.tab_count(), 1, "nothing changes until it arrives");
    let result = nib_core::app::load_file(&path);
    app.handle(Input::Loaded { id, path, result }, Now::at(0));
    assert_eq!((app.tab_count(), name(&app)), (2, "b".into()));
    // Esc while opening leaves the tabs as they were.
    keys(&mut app, "<C-o>c<C-Enter><Esc>");
    assert_eq!((app.tab_count(), name(&app)), (2, "b".into()));
    // A tab reopened from last time loads the same way.
    keys(&mut app, "<C-q>");
    let mut app = t.app();
    app.set_async_loading(true);
    app.start(None, Now::at(0));
    keys(&mut app, "<C-1>");
    assert!(matches!(app.screens().last(), Some(Screen::Opening { .. })));
}

#[test]
fn ctrl_t_shows_the_open_tabs_and_again_goes_back() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b", "c"]);
    keys(&mut app, "<C-t>");
    assert!(matches!(app.screens().last(), Some(Screen::Tabs(_))));
    assert!(screen(&app).contains("Open tabs"));
    keys(&mut app, "<C-t>");
    assert!(app.screens().is_empty());
    keys(&mut app, "<C-t><Up><Enter>");
    assert_eq!(name(&app), "b");
}

#[test]
fn the_tab_bar_names_the_current_and_next_tabs() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b", "c"]);
    keys(&mut app, "<C-2><C-S-Space><C-S-Space>x<BS>");
    let bottom = screen(&app).lines().last().unwrap().trim().to_string();
    assert_eq!(bottom, "| 1 - a | 2 - b | 3 - c |");
    // The current tab stands out.
    let grid = app.view(COLS, ROWS);
    let row = ROWS - 1;
    let x = (0..COLS)
        .find(|&x| grid.cell(x, row).text == "2" && grid.cell(x + 2, row).text == "-")
        .unwrap();
    assert!(grid.cell(x, row).style.code && grid.cell(x, row).style.bold);
    assert!(grid.cell(x - 4, row).style.dim, "other tabs are dim");
    // Too narrow for every name: only the current and next are named.
    let narrow = app.view(24, ROWS).to_text();
    let bottom = narrow.lines().last().unwrap().trim().to_string();
    assert_eq!(bottom, "| 1 | 2 - b | 3 - c |");
}

#[test]
fn ctrl_n_while_writing_names_a_new_file_in_a_new_tab() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&[]);
    keys(&mut app, "<C-End> more<C-n>");
    let s = screen(&app);
    assert!(s.contains("New file:"), "{s}");
    assert!(!s.contains("alpha"), "a blank page for the new tab: {s}");
    // Esc goes back to the text.
    keys(&mut app, "<Esc>");
    assert!(screen(&app).contains("alpha more"));
    assert_eq!(app.tab_count(), 1);
    keys(&mut app, "<C-n>chapter<Enter>");
    assert_eq!((app.tab_count(), app.current_tab()), (2, 1));
    assert_eq!(name(&app), "chapter");
    assert_eq!(fs::read_to_string(t.file("chapter")).unwrap(), "");
    assert_eq!(t.read("a"), "alpha more", "the old tab was saved");
    keys(&mut app, "<C-1>");
    assert_eq!(app.text(), "alpha more");
}

#[test]
fn the_setting_can_keep_new_files_in_this_tab() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&[]);
    app.load_config(Some("new_file_in_new_tab = false"));
    keys(&mut app, "<C-n>");
    assert!(
        screen(&app).contains("alpha"),
        "the text stays behind the prompt"
    );
    keys(&mut app, "chapter<Enter>");
    assert_eq!(app.tab_count(), 1);
    assert_eq!(name(&app), "chapter");
}

#[test]
fn ctrl_shift_angle_brackets_also_switch_tabs() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b", "c"]);
    let press = |app: &mut App, c: char| {
        app.handle(
            Input::Key(nib_core::KeyPress {
                key: nib_core::Key::Char(c),
                ctrl: true,
                shift: true,
                alt: false,
            }),
            Now::at(0),
        );
    };
    // As most layouts send them, and as ',' and '.' with Shift.
    press(&mut app, '<');
    assert_eq!(name(&app), "b");
    keys(&mut app, "<C-S-,>");
    assert_eq!(name(&app), "a");
    keys(&mut app, "<C-S-.>");
    assert_eq!(name(&app), "b");
    press(&mut app, '>');
    press(&mut app, '>');
    assert_eq!(name(&app), "a", "round the end");
}

#[test]
fn ctrl_page_up_and_down_switch_tabs() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b", "c"]);
    keys(&mut app, "<C-PgUp>");
    assert_eq!(name(&app), "b");
    keys(&mut app, "<C-PgDn><C-PgDn>");
    assert_eq!(name(&app), "a", "round the end");
}

#[test]
fn the_tab_bar_stays_when_switching() {
    let t = TempDir::new();
    let mut app = t.with_tabs(&["b"]);
    keys(&mut app, "<C-S-Space><C-S-Space><C-1>");
    let bottom = screen(&app).lines().last().unwrap().trim().to_string();
    assert_eq!(bottom, "| 1 - a | 2 - b |", "not 1/2  a");
}
