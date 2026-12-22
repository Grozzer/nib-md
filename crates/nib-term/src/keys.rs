//! Turns terminal key events into core input.
//!
//! Most terminals cannot send Ctrl+Shift+letter, Ctrl+Enter, Ctrl+Tab or
//! Ctrl+digit (Ctrl+I is Tab, Ctrl+3 is Esc). Terminals that speak the
//! kitty keyboard protocol, and the Windows console, do; elsewhere Alt
//! stands in:
//!
//! - Alt+letter is Ctrl+Shift+letter (Alt+S save as, Alt+I italic).
//! - Alt+Space is Ctrl+Shift+Space, Alt+Enter is Ctrl+Enter.
//! - Alt+1 to Alt+9 are Ctrl+1 to Ctrl+9.
//! - Alt+. and Alt+, (and Ctrl+Page Down / Up) are the next and previous tab.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use nib_core::{Input, Key, KeyPress};

fn press(key: Key, ctrl: bool, shift: bool) -> Option<Input> {
    Some(Input::Key(KeyPress {
        key,
        ctrl,
        shift,
        alt: false,
    }))
}

/// Translate a key event, or `None` for keys Nib does not use.
pub fn translate(ev: &KeyEvent) -> Option<Input> {
    if ev.kind == KeyEventKind::Release {
        return None;
    }
    let m = ev.modifiers;
    let ctrl = m.contains(KeyModifiers::CONTROL);
    let alt = m.contains(KeyModifiers::ALT);
    let shift = m.contains(KeyModifiers::SHIFT);
    let key = match ev.code {
        KeyCode::Char(c) => return char_key(c, ctrl, alt, shift),
        KeyCode::Enter if alt && !ctrl => return press(Key::Enter, true, shift),
        KeyCode::PageDown if ctrl => return press(Key::Tab, true, false),
        KeyCode::PageUp if ctrl => return press(Key::Tab, true, true),
        KeyCode::BackTab => return press(Key::Tab, ctrl, true),
        KeyCode::Enter => Key::Enter,
        KeyCode::Tab => Key::Tab,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Delete => Key::Delete,
        KeyCode::Esc => Key::Escape,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::F(n) => Key::F(n),
        _ => return None,
    };
    Some(Input::Key(KeyPress {
        key,
        ctrl,
        shift,
        alt,
    }))
}

fn char_key(c: char, ctrl: bool, alt: bool, shift: bool) -> Option<Input> {
    // AltGr arrives as Ctrl+Alt: it types, and is never a shortcut.
    if ctrl && alt {
        return printable(c);
    }
    let lower = c.to_lowercase().next().unwrap_or(c);
    let shift = shift || c != lower;
    if alt {
        return match c {
            '.' | '>' => press(Key::Tab, true, false),
            ',' | '<' => press(Key::Tab, true, true),
            ' ' => press(Key::Space, true, true),
            '1'..='9' => press(Key::Char(c), true, false),
            _ if c.is_alphabetic() => press(Key::Char(lower), true, true),
            _ => None,
        };
    }
    if ctrl {
        return match c {
            ' ' => press(Key::Space, true, shift),
            _ => press(Key::Char(lower), true, shift),
        };
    }
    printable(c)
}

fn printable(c: char) -> Option<Input> {
    (!c.is_control()).then(|| Input::Text(c.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEventState;

    fn ev(code: KeyCode, m: KeyModifiers) -> Option<Input> {
        translate(&KeyEvent {
            code,
            modifiers: m,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        })
    }

    fn key(key: Key, ctrl: bool, shift: bool) -> Option<Input> {
        press(key, ctrl, shift)
    }

    const NONE: KeyModifiers = KeyModifiers::NONE;
    const CTRL: KeyModifiers = KeyModifiers::CONTROL;
    const ALT: KeyModifiers = KeyModifiers::ALT;
    const SHIFT: KeyModifiers = KeyModifiers::SHIFT;

    #[test]
    fn typing_and_shortcuts() {
        assert_eq!(ev(KeyCode::Char('a'), NONE), Some(Input::Text("a".into())));
        assert_eq!(ev(KeyCode::Char('A'), SHIFT), Some(Input::Text("A".into())));
        assert_eq!(ev(KeyCode::Char(' '), NONE), Some(Input::Text(" ".into())));
        assert_eq!(
            ev(KeyCode::Char('s'), CTRL),
            key(Key::Char('s'), true, false)
        );
        // Terminals that can tell, send Ctrl+Shift+S as Ctrl and a capital.
        assert_eq!(
            ev(KeyCode::Char('S'), CTRL | SHIFT),
            key(Key::Char('s'), true, true)
        );
        assert_eq!(
            ev(KeyCode::Char('S'), CTRL),
            key(Key::Char('s'), true, true)
        );
    }

    #[test]
    fn alt_stands_in_for_keys_terminals_cannot_send() {
        assert_eq!(ev(KeyCode::Char('s'), ALT), key(Key::Char('s'), true, true));
        assert_eq!(ev(KeyCode::Char('i'), ALT), key(Key::Char('i'), true, true));
        assert_eq!(ev(KeyCode::Char(' '), ALT), key(Key::Space, true, true));
        assert_eq!(
            ev(KeyCode::Char('3'), ALT),
            key(Key::Char('3'), true, false)
        );
        assert_eq!(ev(KeyCode::Enter, ALT), key(Key::Enter, true, false));
        assert_eq!(ev(KeyCode::Char('.'), ALT), key(Key::Tab, true, false));
        assert_eq!(ev(KeyCode::Char(','), ALT), key(Key::Tab, true, true));
        assert_eq!(ev(KeyCode::PageDown, CTRL), key(Key::Tab, true, false));
        assert_eq!(ev(KeyCode::PageUp, CTRL), key(Key::Tab, true, true));
    }

    #[test]
    fn ctrl_shift_slash_reaches_the_core() {
        assert_eq!(
            ev(KeyCode::Char('?'), CTRL | SHIFT),
            key(Key::Char('?'), true, true)
        );
    }

    #[test]
    fn altgr_types() {
        assert_eq!(
            ev(KeyCode::Char('@'), CTRL | ALT),
            Some(Input::Text("@".into()))
        );
    }

    #[test]
    fn back_tab_is_shift_tab_and_releases_are_ignored() {
        assert_eq!(ev(KeyCode::BackTab, SHIFT), key(Key::Tab, false, true));
        assert_eq!(
            ev(KeyCode::BackTab, CTRL | SHIFT),
            key(Key::Tab, true, true)
        );
        let release = KeyEvent {
            code: KeyCode::Char('a'),
            modifiers: NONE,
            kind: KeyEventKind::Release,
            state: KeyEventState::NONE,
        };
        assert_eq!(translate(&release), None);
    }
}
