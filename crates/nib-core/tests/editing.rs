//! Milestone 3: selection, clipboard, undo, word actions, find and mouse,
//! driven by key sequences like a user would type them.

use nib_core::disk::ReadOnlyDisk;
use nib_core::document::Document;
use nib_core::editor::{Editor, Motion};
use nib_core::time::Now;
use nib_core::{App, Effect, Input, MouseKind, parse_keys};

const COLS: usize = 40;
const ROWS: usize = 10;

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

/// Send keys at time `ms`; returns the effects.
fn keys(app: &mut App, ms: u64, k: &str) -> Vec<Effect> {
    let mut out = Vec::new();
    for i in parse_keys(k).unwrap() {
        out.extend(app.handle(i, Now::at(ms)));
    }
    out
}

/// Type text one character at a time, `gap` ms apart, starting at `ms`.
fn type_slowly(app: &mut App, ms: u64, gap: u64, text: &str) -> u64 {
    let mut t = ms;
    for c in text.chars() {
        app.handle(Input::Text(c.to_string()), Now::at(t));
        t += gap;
    }
    t
}

fn text(app: &App) -> String {
    app.editor().text()
}

fn selected(app: &App) -> Option<String> {
    app.editor().selected_text()
}

fn clipboard(effects: &[Effect]) -> Option<String> {
    effects.iter().find_map(|e| match e {
        Effect::SetClipboard(t) => Some(t.clone()),
        _ => None,
    })
}

// ----- selection -----

#[test]
fn shift_with_movement_selects() {
    let mut a = app("hello big world");
    keys(&mut a, 0, "<S-Right><S-Right>");
    assert_eq!(selected(&a).as_deref(), Some("he"));
    keys(&mut a, 0, "<S-End>");
    assert_eq!(selected(&a).as_deref(), Some("hello big world"));
    keys(&mut a, 0, "<S-Home>");
    assert_eq!(selected(&a), None);
}

#[test]
fn ctrl_shift_arrows_select_a_word_at_a_time() {
    let mut a = app("hello big world");
    keys(&mut a, 0, "<C-S-Right>");
    assert_eq!(selected(&a).as_deref(), Some("hello "));
    keys(&mut a, 0, "<C-S-Right>");
    assert_eq!(selected(&a).as_deref(), Some("hello big "));
    keys(&mut a, 0, "<C-S-Left>");
    assert_eq!(selected(&a).as_deref(), Some("hello "));
    keys(&mut a, 0, "<End><C-S-Left>");
    assert_eq!(selected(&a).as_deref(), Some("world"));
}

#[test]
fn left_and_right_collapse_a_selection_to_its_ends() {
    let mut a = app("abcdef");
    keys(&mut a, 0, "<Right><S-Right><S-Right><S-Right><Left>");
    assert_eq!((a.editor().cursor(), selected(&a)), (1, None));
    keys(&mut a, 0, "<S-Right><S-Right><Right>");
    assert_eq!(a.editor().cursor(), 3);
}

#[test]
fn typing_and_deleting_replace_the_selection() {
    let mut a = app("one two three");
    keys(&mut a, 0, "<C-Right><C-S-Right>2 ");
    assert_eq!(text(&a), "one 2 three");
    keys(&mut a, 0, "<C-a><BS>");
    assert_eq!(text(&a), "");
}

#[test]
fn selection_never_splits_a_grapheme() {
    let mut a = app("ae\u{301}👩\u{200d}🚀b");
    keys(&mut a, 0, "<Right><S-Right>");
    assert_eq!(selected(&a).as_deref(), Some("e\u{301}"));
    keys(&mut a, 0, "<S-Right>");
    assert_eq!(selected(&a).as_deref(), Some("e\u{301}👩\u{200d}🚀"));
}

#[test]
fn selection_is_drawn() {
    let mut a = app("abc\ndef");
    keys(&mut a, 0, "<Right><S-Down>");
    let g = a.view(COLS, ROWS);
    // Row 1 is the first text row; the text starts at column 1.
    assert!(!g.cell(1, 1).selected);
    assert!(g.cell(2, 1).selected && g.cell(3, 1).selected);
    assert!(
        g.cell(4, 1).selected,
        "the selected line break shows as a cell"
    );
    assert!(g.cell(1, 2).selected);
    assert!(!g.cell(2, 2).selected);
}

// ----- clipboard -----

#[test]
fn copy_cut_and_paste() {
    let mut a = app("alpha beta");
    let e = keys(&mut a, 0, "<C-S-Right><C-c>");
    assert_eq!(clipboard(&e).as_deref(), Some("alpha "));
    assert_eq!(text(&a), "alpha beta");
    let e = keys(&mut a, 0, "<C-x>");
    assert_eq!(clipboard(&e).as_deref(), Some("alpha "));
    assert_eq!(text(&a), "beta");
    let e = keys(&mut a, 0, "<C-End><C-v>");
    assert!(e.contains(&Effect::ReadClipboard));
    a.handle(Input::Paste(" gamma\r\ndelta".into()), Now::at(0));
    assert_eq!(
        text(&a),
        "beta gamma\ndelta",
        "pasted line breaks follow the file"
    );
}

#[test]
fn copy_with_nothing_selected_does_nothing() {
    let mut a = app("text");
    assert_eq!(clipboard(&keys(&mut a, 0, "<C-c>")), None);
}

// ----- undo -----

#[test]
fn undo_groups_typing_by_word() {
    let mut a = app("");
    type_slowly(&mut a, 0, 100, "the quiet harbour");
    keys(&mut a, 2_000, "<C-z>");
    assert_eq!(text(&a), "the quiet ");
    keys(&mut a, 2_000, "<C-z>");
    assert_eq!(text(&a), "the ");
    keys(&mut a, 2_000, "<C-z>");
    assert_eq!(text(&a), "");
    keys(&mut a, 2_000, "<C-y><C-S-z>");
    assert_eq!(text(&a), "the quiet ");
}

#[test]
fn undo_splits_typing_at_a_pause() {
    let mut a = app("");
    type_slowly(&mut a, 0, 100, "abc");
    type_slowly(&mut a, 5_000, 100, "def");
    keys(&mut a, 9_000, "<C-z>");
    assert_eq!(text(&a), "abc");
}

#[test]
fn a_paste_is_one_step() {
    let mut a = app("");
    type_slowly(&mut a, 0, 100, "x");
    a.handle(Input::Paste("pasted words here".into()), Now::at(150));
    keys(&mut a, 200, "<C-z>");
    assert_eq!(text(&a), "x");
}

#[test]
fn undo_restores_the_cursor_and_moving_starts_a_new_step() {
    let mut a = app("start end");
    type_slowly(&mut a, 0, 50, "AB");
    keys(&mut a, 100, "<End>");
    type_slowly(&mut a, 150, 50, "CD");
    keys(&mut a, 300, "<C-z>");
    assert_eq!(text(&a), "ABstart end");
    assert_eq!(a.editor().cursor(), "ABstart end".len());
    keys(&mut a, 300, "<C-z>");
    assert_eq!(text(&a), "start end");
    assert_eq!(a.editor().cursor(), 0);
}

#[test]
fn a_new_edit_clears_redo() {
    let mut a = app("");
    type_slowly(&mut a, 0, 50, "one");
    keys(&mut a, 100, "<C-z>");
    type_slowly(&mut a, 200, 50, "two");
    keys(&mut a, 300, "<C-y>");
    assert_eq!(text(&a), "two");
}

#[test]
fn backspaces_group_too() {
    let mut a = app("abcdef");
    keys(&mut a, 0, "<End><BS><BS><BS>");
    assert_eq!(text(&a), "abc");
    keys(&mut a, 100, "<C-z>");
    assert_eq!(text(&a), "abcdef");
}

/// A tiny random number generator, so the test needs no extra crate.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

#[test]
fn thousands_of_random_edits_all_undo_exactly() {
    let original =
        "The harbour was quiet\r\nwhen she came down\n\nCafé e\u{301} 👩\u{200d}🚀 界\n- [ ] list";
    let pieces = [
        "a",
        " ",
        "word",
        "\n",
        "é",
        "e\u{301}",
        "👩\u{200d}🚀",
        "界",
        "\r\n",
        "  ",
    ];
    let motions = [
        Motion::Left,
        Motion::Right,
        Motion::Up,
        Motion::Down,
        Motion::WordLeft,
        Motion::WordRight,
        Motion::RowStart,
        Motion::RowEnd,
        Motion::DocStart,
        Motion::DocEnd,
    ];
    for seed in 1..=5u64 {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ seed);
        let mut ed = Editor::new(original);
        ed.set_size(12, 6);
        let mut steps = 0;
        for i in 0..3_000u64 {
            ed.set_now(i * 400);
            let before = ed.text();
            match rng.below(14) {
                0..=2 => ed.insert(pieces[rng.below(pieces.len() as u64) as usize]),
                3 => ed.backspace(),
                4 => ed.delete(),
                5 => ed.delete_word_left(),
                6 => ed.delete_word_right(),
                7 => ed.paste("pasted\nlines"),
                8 => ed.toggle_wrap(if rng.below(2) == 0 { "*" } else { "**" }),
                9 => {
                    if !ed.enter_in_list() {
                        ed.insert_newline();
                    }
                }
                10 => {
                    ed.indent_list(rng.below(2) == 0);
                }
                11 => {
                    ed.toggle_task();
                }
                _ => ed.move_cursor(
                    motions[rng.below(motions.len() as u64) as usize],
                    rng.below(2) == 0,
                ),
            }
            if ed.text() != before {
                steps += 1;
            }
        }
        assert!(steps > 1_000, "seed {seed}: only {steps} edits");
        while ed.undo() {}
        assert_eq!(ed.text(), original, "seed {seed}");
        while ed.redo() {}
        while ed.undo() {}
        assert_eq!(ed.text(), original, "seed {seed} after redo and undo again");
    }
}

// ----- word actions -----

#[test]
fn ctrl_backspace_and_ctrl_delete_remove_words() {
    let mut a = app("one two three");
    keys(&mut a, 0, "<End><C-BS>");
    assert_eq!(text(&a), "one two ");
    keys(&mut a, 0, "<C-Home><C-Del>");
    assert_eq!(text(&a), "two ");
    keys(&mut a, 0, "<C-z><C-z>");
    assert_eq!(text(&a), "one two three");
}

// ----- find -----

#[test]
fn find_jumps_as_you_type_ignoring_case_and_wraps() {
    let mut a = app("Boat one. boat two. BOAT three.");
    keys(&mut a, 0, "<C-End><C-f>bo");
    // From the end it wraps to the first match.
    assert_eq!(a.editor().selection(), Some(0..2));
    keys(&mut a, 0, "at<Enter>");
    assert_eq!(a.editor().selection(), Some(0..4));
    keys(&mut a, 0, "<C-g>");
    assert_eq!(a.editor().selection(), Some(10..14));
    keys(&mut a, 0, "<C-g><C-g>");
    assert_eq!(a.editor().selection(), Some(0..4), "wraps around");
    keys(&mut a, 0, "<C-S-g>");
    assert_eq!(a.editor().selection(), Some(20..24), "backwards wraps too");
}

#[test]
fn find_esc_returns_to_where_you_started() {
    let mut a = app("one two three two");
    keys(&mut a, 0, "<Right><Right><C-f>two");
    assert_eq!(a.editor().selection(), Some(4..7));
    keys(&mut a, 0, "<Esc>");
    assert_eq!((a.editor().cursor(), a.editor().selection()), (2, None));
}

#[test]
fn find_shows_a_prompt_and_says_when_nothing_matches() {
    let mut a = app("some text");
    keys(&mut a, 0, "<C-f>xyz");
    let screen = a.view(COLS, ROWS).to_text();
    let bottom = screen.lines().last().unwrap();
    assert!(bottom.contains("Find: xyz"), "{bottom}");
    assert!(bottom.contains("no matches"));
    assert_eq!(
        text(&a),
        "some text",
        "typing goes to the query, not the text"
    );
    keys(&mut a, 0, "<BS><BS><BS>ext");
    assert_eq!(a.editor().selection(), Some(6..9));
}

#[test]
fn find_never_matches_part_of_a_grapheme() {
    let mut a = app("e\u{301} and e");
    keys(&mut a, 0, "<C-f>e");
    assert_eq!(a.editor().selection(), Some(7..8));
}

// ----- mouse -----

#[test]
fn click_places_the_cursor_and_drag_selects() {
    let mut a = app("first line\nsecond line");
    let at = |kind, col, row| Input::Mouse {
        kind,
        col,
        row,
        shift: false,
    };
    // Text starts at column 1, row 1.
    a.handle(at(MouseKind::Down, 4, 2), Now::at(0));
    assert_eq!(a.editor().cursor(), "first line\nsec".len());
    a.handle(at(MouseKind::Drag, 7, 2), Now::at(0));
    a.handle(at(MouseKind::Up, 7, 2), Now::at(0));
    assert_eq!(selected(&a).as_deref(), Some("ond"));
    // Clicking past the end of a line goes to its end; below the text, to the end.
    a.handle(at(MouseKind::Down, 30, 1), Now::at(0));
    assert_eq!(a.editor().cursor(), "first line".len());
    a.handle(at(MouseKind::Down, 3, 8), Now::at(0));
    assert_eq!(a.editor().cursor(), "first line\nsecond line".len());
}

#[test]
fn shift_click_extends_the_selection() {
    let mut a = app("abcdefgh");
    keys(&mut a, 0, "<Right><Right>");
    a.handle(
        Input::Mouse {
            kind: MouseKind::Down,
            col: 6,
            row: 1,
            shift: true,
        },
        Now::at(0),
    );
    assert_eq!(selected(&a).as_deref(), Some("cde"));
}

#[test]
fn the_wheel_scrolls_without_moving_the_cursor() {
    let text: String = (0..50).map(|i| format!("line {i}\n")).collect();
    let mut a = app(&text);
    a.handle(Input::Scroll(10), Now::at(0));
    assert_eq!(a.editor().cursor(), 0);
    assert_eq!(a.editor().top().line, 10);
    let screen = a.view(COLS, ROWS).to_text();
    assert!(screen.lines().nth(1).unwrap().contains("line 10"));
    // Typing brings the cursor back into view.
    keys(&mut a, 0, "x");
    assert_eq!(a.editor().top().line, 0);
}

#[test]
fn find_says_how_to_get_to_the_next_match() {
    let mut a = app("boat boat");
    keys(&mut a, 0, "<C-f>boat");
    let bottom = a
        .view(COLS + 20, ROWS)
        .to_text()
        .lines()
        .last()
        .unwrap()
        .to_string();
    assert!(
        bottom.contains("Find: boat  (Ctrl+G for the next match)"),
        "{bottom}"
    );
    a.set_mac(true);
    let bottom = a
        .view(COLS + 20, ROWS)
        .to_text()
        .lines()
        .last()
        .unwrap()
        .to_string();
    assert!(bottom.contains("(Cmd+G for the next match)"), "{bottom}");
}

#[test]
fn the_find_hint_is_left_out_rather_than_cut_off() {
    let mut a = app("boat boat");
    keys(&mut a, 0, "<C-f>boat");
    let bottom = a
        .view(COLS, ROWS)
        .to_text()
        .lines()
        .last()
        .unwrap()
        .to_string();
    assert_eq!(bottom.trim(), "Find: boat");
}
