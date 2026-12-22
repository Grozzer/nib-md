//! Milestone 5: Markdown styling on screen and typing help.

use nib_core::disk::ReadOnlyDisk;
use nib_core::document::Document;
use nib_core::time::Now;
use nib_core::{App, Input, parse_keys};

const COLS: usize = 40;
const ROWS: usize = 12;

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

fn keys(app: &mut App, k: &str) {
    for i in parse_keys(k).unwrap() {
        app.handle(i, Now::at(0));
    }
}

fn text(app: &App) -> String {
    app.editor().text()
}

// ----- lists -----

#[test]
fn enter_continues_a_list() {
    let mut a = app("- milk");
    keys(&mut a, "<C-End><Enter>eggs");
    assert_eq!(text(&a), "- milk\n- eggs");
}

#[test]
fn numbers_count_up_and_keep_their_style() {
    let mut a = app("9. nine");
    keys(&mut a, "<C-End><Enter>ten");
    assert_eq!(text(&a), "9. nine\n10. ten");
    let mut a = app("1) one");
    keys(&mut a, "<C-End><Enter>");
    assert_eq!(text(&a), "1) one\n2) ");
}

#[test]
fn new_tasks_start_unticked_and_keep_indentation() {
    let mut a = app("  - [x] done");
    keys(&mut a, "<C-End><Enter>next");
    assert_eq!(text(&a), "  - [x] done\n  - [ ] next");
}

#[test]
fn enter_on_an_empty_item_ends_the_list() {
    let mut a = app("- milk");
    keys(&mut a, "<C-End><Enter><Enter>after");
    assert_eq!(text(&a), "- milk\nafter");
}

#[test]
fn enter_in_the_middle_of_an_item_splits_it() {
    let mut a = app("- milk eggs");
    keys(&mut a, "<C-End><C-Left><BS><Enter>");
    assert_eq!(text(&a), "- milk\n- eggs");
}

#[test]
fn list_continuation_is_one_undo_step_and_follows_line_endings() {
    let mut a = app("- a\r\n");
    keys(&mut a, "<C-Home><End><Enter>");
    assert_eq!(text(&a), "- a\r\n- \r\n");
    keys(&mut a, "<C-z>");
    assert_eq!(text(&a), "- a\r\n");
}

#[test]
fn enter_outside_lists_and_in_code_is_plain() {
    let mut a = app("plain");
    keys(&mut a, "<End><Enter>");
    assert_eq!(text(&a), "plain\n");
    let mut a = app("```\n- not a list\n```");
    keys(&mut a, "<Down><End><Enter>");
    assert_eq!(text(&a), "```\n- not a list\n\n```");
}

#[test]
fn tab_and_shift_tab_indent_list_items_by_their_marker() {
    let mut a = app("- item\n10. ten");
    keys(&mut a, "<End><Tab>");
    assert_eq!(text(&a), "  - item\n10. ten");
    assert_eq!(
        a.editor().cursor(),
        "  - item".len(),
        "the cursor moves with the text"
    );
    keys(&mut a, "<S-Tab>");
    assert_eq!(text(&a), "- item\n10. ten");
    keys(&mut a, "<S-Tab>");
    assert_eq!(text(&a), "- item\n10. ten", "nothing to outdent");
    keys(&mut a, "<Down><Tab>");
    assert_eq!(text(&a), "- item\n    10. ten");
}

#[test]
fn tab_elsewhere_inserts_four_spaces() {
    let mut a = app("word");
    keys(&mut a, "<End><Tab>");
    assert_eq!(text(&a), "word    ");
}

// ----- bold, italic, tasks -----

#[test]
fn ctrl_b_and_ctrl_i_wrap_and_unwrap_the_selection() {
    let mut a = app("one two three");
    keys(&mut a, "<C-Right><C-S-Right><S-Left><C-b>");
    assert_eq!(text(&a), "one **two** three");
    assert_eq!(a.editor().selected_text().as_deref(), Some("two"));
    keys(&mut a, "<C-b>");
    assert_eq!(
        text(&a),
        "one two three",
        "unwraps from outside the selection"
    );
    keys(&mut a, "<C-i>");
    assert_eq!(text(&a), "one *two* three");
    keys(&mut a, "<S-Left><S-Right>"); // keep "two" selected
    keys(&mut a, "<C-z>");
    assert_eq!(text(&a), "one two three");
}

#[test]
fn ctrl_i_on_bold_text_adds_italic() {
    let mut a = app("**word**");
    keys(&mut a, "<C-a><C-i>");
    assert_eq!(text(&a), "***word***");
    keys(&mut a, "<C-i>");
    assert_eq!(text(&a), "**word**");
}

#[test]
fn ctrl_b_with_no_selection_puts_the_cursor_between_markers() {
    let mut a = app("x ");
    keys(&mut a, "<End><C-b>bold");
    assert_eq!(text(&a), "x **bold**");
}

#[test]
fn ctrl_enter_ticks_and_unticks_tasks() {
    let mut a = app("- [ ] post the letter");
    keys(&mut a, "<End><C-Enter>");
    assert_eq!(text(&a), "- [x] post the letter");
    keys(&mut a, "<C-Enter>");
    assert_eq!(text(&a), "- [ ] post the letter");
    let mut a = app("- plain item");
    keys(&mut a, "<End><C-Enter>");
    assert_eq!(text(&a), "- [ ] plain item");
    assert_eq!(a.editor().cursor(), "- [ ] plain item".len());
    let mut a = app("not a list");
    keys(&mut a, "<C-Enter>");
    assert_eq!(text(&a), "not a list");
}

// ----- styling on screen -----

#[test]
fn markers_are_dimmed_and_text_styled_on_screen() {
    let a = app("## Head\n**b** *i*");
    let g = a.view(COLS, ROWS);
    // Row 1 is the first text row, starting at column 1.
    assert!(g.cell(1, 1).style.dim && g.cell(2, 1).style.dim);
    assert!(g.cell(4, 1).style.bold);
    assert!(g.cell(1, 2).style.dim && g.cell(3, 2).style.bold);
    assert!(g.cell(8, 2).style.underline);
    assert_eq!(text(&a), "## Head\n**b** *i*", "the text is never changed");
}

#[test]
fn wrapped_list_items_line_up_with_their_text() {
    let a = app("- bring the blue notebook which is long enough to wrap");
    let screen = a.view(COLS, ROWS).to_text();
    let rows: Vec<&str> = screen.lines().collect();
    assert!(rows[1].starts_with(" - bring"));
    assert!(rows[2].starts_with("   "), "{:?}", rows[2]);
    assert!(!rows[2].starts_with("    "));
}

#[test]
fn opening_a_fence_restyles_the_lines_below() {
    let mut a = app("a\n*b*\nc");
    keys(&mut a, "```<Enter>");
    let g = a.view(COLS, ROWS);
    assert!(
        g.cell(1, 3).style.code,
        "the line after the new fence is code"
    );
    keys(&mut a, "<C-z>");
    let g = a.view(COLS, ROWS);
    assert!(!g.cell(1, 2).style.code, "undo restyles too");
    assert!(g.cell(2, 2).style.underline);
}
