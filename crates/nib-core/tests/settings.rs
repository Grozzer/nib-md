//! Milestone 6: the Settings screen, themes and typewriter scrolling.

use nib_core::app::Screen;
use nib_core::config::{FontChoice, ItalicStyle, ThemeChoice};
use nib_core::disk::ReadOnlyDisk;
use nib_core::document::Document;
use nib_core::time::Now;
use nib_core::{App, Effect, Input, parse_keys};

const COLS: usize = 60;
const ROWS: usize = 16;

fn app(text: &str) -> App {
    let mut app = App::new(Box::new(ReadOnlyDisk), None);
    app.set_document(Document::from_bytes(None, text.as_bytes().to_vec(), None));
    app.handle(
        Input::Resize {
            cols: COLS,
            rows: ROWS,
        },
        Now::at(0),
    );
    app
}

fn keys(app: &mut App, k: &str) -> Vec<Effect> {
    let mut out = Vec::new();
    for i in parse_keys(k).unwrap() {
        out.extend(app.handle(i, Now::at(0)));
    }
    out
}

fn screen(app: &App) -> String {
    app.view(COLS, ROWS).to_text()
}

fn config_text(effects: &[Effect]) -> Option<String> {
    effects.iter().rev().find_map(|e| match e {
        Effect::WriteConfig { text, .. } => Some(text.clone()),
        _ => None,
    })
}

fn open_settings(a: &mut App) {
    keys(a, "<Esc>settings<Enter>");
    assert!(matches!(a.screens().last(), Some(Screen::Settings { .. })));
}

#[test]
fn settings_lists_every_setting_with_its_value() {
    let mut a = app("text");
    open_settings(&mut a);
    // Tall enough for every row.
    let s = a.view(COLS, 24).to_text();
    for label in [
        "Font",
        "Text size",
        "Theme",
        "Window opacity",
        "Always on top",
        "Column width",
        "Cursor blink",
        "Status bar on start",
        "Typewriter scrolling",
        "Save to the file after",
        "Writing folder",
    ] {
        assert!(s.contains(label), "{label} missing:\n{s}");
    }
    assert!(
        s.contains("< Departure Mono >"),
        "the selected value has arrows"
    );
    assert!(s.contains("Sand") && s.contains("30 seconds") && s.contains("Full width"));
}

#[test]
fn left_and_right_change_and_save_at_once() {
    let mut a = app("text");
    open_settings(&mut a);
    let e = keys(&mut a, "<Right>");
    assert!(e.contains(&Effect::SetFont(FontChoice::JetBrainsMono)));
    assert!(
        config_text(&e)
            .unwrap()
            .contains("font = \"JetBrains Mono\"")
    );
    let e = keys(&mut a, "<Down><Right>");
    assert!(e.contains(&Effect::SetTextSize(28)));
    let e = keys(&mut a, "<Down><Left>");
    assert!(
        e.contains(&Effect::SetTheme(ThemeChoice::Crt)),
        "Left wraps round"
    );
    let e = keys(&mut a, "<Down><Right><Right>");
    assert!(e.contains(&Effect::SetOpacity(90)));
    assert!(config_text(&e).unwrap().contains("opacity = 90"));
    let e = keys(&mut a, "<Left><Left><Left>");
    assert!(e.contains(&Effect::SetOpacity(100)), "stops at 100%");
    let e = keys(&mut a, "<Down><Right>");
    assert!(e.contains(&Effect::SetAlwaysOnTop(true)));
    assert!(config_text(&e).unwrap().contains("always_on_top = true"));
    let e = keys(&mut a, "<Down><Right>");
    assert!(e.contains(&Effect::SetItalic(ItalicStyle::Slant)));
    assert!(config_text(&e).unwrap().contains("italic = \"slant\""));
    let e = keys(&mut a, "<Down><Right>");
    assert!(config_text(&e).unwrap().contains("column_width = 50"));
    let e = keys(&mut a, "<Down><Right>");
    assert!(e.contains(&Effect::SetCursorBlink(true)));
    let e = keys(&mut a, "<Down><Down><Down><Right>");
    assert!(config_text(&e).unwrap().contains("autosave_seconds = 60"));
    let e = keys(&mut a, "<Down><Right>");
    assert!(
        config_text(&e)
            .unwrap()
            .contains("new_file_in_new_tab = false")
    );
    let e = keys(&mut a, "<Down><Enter>");
    assert!(
        e.contains(&Effect::PickFolder),
        "the writing folder opens the picker"
    );
    keys(&mut a, "<Esc>");
    assert!(!matches!(a.screens().last(), Some(Screen::Settings { .. })));
}

#[test]
fn column_width_applies_immediately() {
    let mut a = app(&"word ".repeat(40));
    open_settings(&mut a);
    keys(&mut a, "<Down><Down><Down><Down><Down><Down><Right><Esc>");
    let first = screen(&a).lines().nth(1).unwrap().to_string();
    assert!(first.trim().len() <= 50, "{first}");
    assert!(first.starts_with("     "), "centred");
}

#[test]
fn ctrl_l_cycles_themes_and_remembers() {
    let mut a = app("text");
    let e = keys(&mut a, "<C-l>");
    assert!(e.contains(&Effect::SetTheme(ThemeChoice::Paper)));
    assert!(config_text(&e).unwrap().contains("theme = \"Paper\""));
    assert!(screen(&a).contains("Theme: Paper"));
    keys(&mut a, "<C-l><C-l>");
    assert_eq!(a.theme(), ThemeChoice::Night);
    keys(&mut a, "<C-l>");
    assert_eq!(a.theme(), ThemeChoice::Phosphor);
    keys(&mut a, "<C-l>");
    assert_eq!(a.theme(), ThemeChoice::Crt);
    keys(&mut a, "<C-l>");
    assert_eq!(a.theme(), ThemeChoice::Sand, "and round again");
}

#[test]
fn themes_and_other_settings_load_from_config() {
    let mut a = app("text");
    a.load_config(Some(
        "theme = \"Moss\"\ncursor_blink = true\ntypewriter = true\n",
    ));
    assert_eq!(a.theme(), ThemeChoice::Moss);
    assert!(a.cursor_blink());
}

#[test]
fn typewriter_scrolling_keeps_the_cursor_in_the_middle() {
    let text: String = (0..60).map(|i| format!("line {i}\n")).collect();
    let mut a = app(&text);
    a.load_config(Some("typewriter = true"));
    keys(&mut a, &"<Down>".repeat(30));
    let g = a.view(COLS, ROWS);
    let (_, row) = g.cursor.unwrap();
    // 14 text rows from row 1: the middle is around row 8.
    assert!((7..=9).contains(&row), "cursor on row {row}");
    keys(&mut a, "<Down><Down>");
    assert_eq!(
        a.view(COLS, ROWS).cursor.unwrap().1,
        row,
        "the text moves, not the cursor"
    );
}

#[test]
fn status_bar_on_start_shows_it_now_too() {
    let mut a = app("one two");
    open_settings(&mut a);
    keys(
        &mut a,
        "<Down><Down><Down><Down><Down><Down><Down><Down><Right><Esc>",
    );
    assert!(screen(&a).contains("2 words"));
}

fn resize(a: &mut App, cols: usize, rows: usize) {
    a.handle(Input::Resize { cols, rows }, Now::at(0));
}

#[test]
fn settings_scroll_to_keep_the_selected_row_in_view() {
    let mut a = app("text");
    resize(&mut a, COLS, 9);
    open_settings(&mut a);
    let s = a.view(COLS, 9).to_text();
    assert!(s.contains("Font") && !s.contains("Writing folder"), "{s}");
    keys(&mut a, "<End>");
    let s = a.view(COLS, 9).to_text();
    assert!(s.contains("> Writing folder"), "{s}");
    assert!(!s.contains("Font"), "scrolled past the first rows:\n{s}");
    assert!(s.contains("Esc goes back"));
    // Even in a tiny window the selected row shows.
    resize(&mut a, COLS, 3);
    keys(&mut a, "<Up><Up>");
    let s = a.view(COLS, 3).to_text();
    assert!(s.contains("> Save to the file after"), "{s}");
}

#[test]
fn f1_and_the_menu_show_the_shortcuts() {
    let mut a = app("text");
    keys(&mut a, "<F1>");
    assert!(matches!(a.screens().last(), Some(Screen::Shortcuts { .. })));
    let s = screen(&a);
    assert!(s.contains("Keyboard shortcuts"), "{s}");
    assert!(
        s.contains("Ctrl+Left / Right") && s.contains("Move by word"),
        "{s}"
    );
    assert!(!s.contains("Full screen"), "the end is further down:\n{s}");
    keys(&mut a, "<End>");
    let s = screen(&a);
    assert!(s.contains("Full screen") && s.contains("F11"), "{s}");
    keys(&mut a, "<F1>");
    assert!(a.screens().is_empty(), "F1 again goes back");
    keys(&mut a, "<Esc>keyboard<Enter>");
    assert!(matches!(a.screens().last(), Some(Screen::Shortcuts { .. })));
    keys(&mut a, "<Esc>");
    assert!(a.screens().is_empty());
    assert_eq!(a.editor().text(), "text", "nothing was typed");
}

#[test]
fn shortcuts_use_mac_names_on_a_mac() {
    let mut a = app("text");
    a.set_mac(true);
    keys(&mut a, "<F1>");
    let s = screen(&a);
    assert!(s.contains("Option+Left / Right"), "{s}");
    assert!(s.contains("Cmd+A") && !s.contains("Ctrl+A"), "{s}");
    keys(&mut a, "<End>");
    assert!(screen(&a).contains("Cmd+Ctrl+F"));
}

#[test]
fn shortcuts_fit_a_narrow_window() {
    let mut a = app("text");
    resize(&mut a, 30, 12);
    keys(&mut a, "<F1>");
    let s = a.view(30, 12).to_text();
    // Too narrow for two columns: each action goes under its keys.
    assert!(s.contains("Arrows"), "{s}");
    assert!(s.lines().all(|l| l.chars().count() <= 30));
}

// ----- in a terminal -----

fn terminal_app() -> App {
    let mut a = app("text");
    a.set_terminal(Some(std::env::temp_dir()));
    a
}

#[test]
fn a_terminal_leaves_out_what_the_terminal_decides() {
    let mut a = terminal_app();
    open_settings(&mut a);
    let s = screen(&a);
    assert!(s.contains("Theme") && s.contains("Italic shown as"), "{s}");
    assert!(!s.contains("Font") && !s.contains("Text size"), "{s}");
    assert!(!s.contains("Window opacity"), "{s}");
    assert!(!s.contains("Always on top"), "{s}");
    keys(&mut a, "<Esc><Esc>");
    let e = keys(&mut a, "<C-=>");
    assert!(config_text(&e).is_none());
    assert!(screen(&a).contains("The terminal sets the text size."));
}

#[test]
fn a_terminal_types_the_writing_folder() {
    let mut a = terminal_app();
    let e = keys(&mut a, "<Esc>change<Enter>");
    assert!(!e.contains(&Effect::PickFolder));
    assert!(screen(&a).contains("Writing folder:"), "{}", screen(&a));
    // A folder that is not there is refused, and nothing changes.
    // The suggestion is selected, so typing replaces it.
    keys(&mut a, "no-such-folder-for-nib<Enter>");
    assert!(
        screen(&a).contains("There is no folder at"),
        "{}",
        screen(&a)
    );
    // ~ is the home folder.
    for _ in 0.."no-such-folder-for-nib".len() {
        keys(&mut a, "<BS>");
    }
    keys(&mut a, "~<Enter>");
    assert!(
        matches!(a.screens().last(), Some(Screen::Files(_))),
        "{}",
        screen(&a)
    );
}

#[test]
fn a_terminal_lists_the_alt_keys() {
    let mut a = terminal_app();
    keys(&mut a, "<F1><End>");
    let s = screen(&a);
    assert!(
        s.contains("In a terminal") && s.contains("Alt+letter"),
        "{s}"
    );
    assert!(!s.contains("Larger / smaller text"));
}

#[test]
fn ctrl_shift_slash_also_cycles_the_bottom_line() {
    let mut a = app("one two");
    // Shift+/ arrives as '?' on most layouts, or as '/' with Shift.
    keys(&mut a, "<C-S-?>");
    assert!(screen(&a).contains("2 words"), "{}", screen(&a));
    keys(&mut a, "<C-S-/>");
    assert!(screen(&a).contains("| 1 - Untitled |"), "{}", screen(&a));
}
