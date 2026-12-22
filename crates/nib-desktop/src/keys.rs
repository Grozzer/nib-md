//! Turns window key events into core input.
//!
//! The core sees one key scheme (Windows and Linux style). On macOS, Cmd
//! shortcuts become Ctrl ones, Option+arrows become Ctrl+arrows, and so on.

use nib_core::{Input, Key, KeyPress};
use winit::keyboard::{Key as WKey, NamedKey};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// Cmd on macOS, the Windows key elsewhere.
    pub logo: bool,
}

/// Translate a key press. `text` is the text the key would type, if any.
pub fn translate(key: &WKey, text: Option<&str>, m: Mods, mac: bool) -> Option<Input> {
    if mac {
        translate_mac(key, text, m)
    } else {
        translate_pc(key, text, m)
    }
}

fn named(n: &NamedKey) -> Option<Key> {
    Some(match n {
        NamedKey::Enter => Key::Enter,
        NamedKey::Tab => Key::Tab,
        NamedKey::Backspace => Key::Backspace,
        NamedKey::Delete => Key::Delete,
        NamedKey::Escape => Key::Escape,
        NamedKey::ArrowLeft => Key::Left,
        NamedKey::ArrowRight => Key::Right,
        NamedKey::ArrowUp => Key::Up,
        NamedKey::ArrowDown => Key::Down,
        NamedKey::Home => Key::Home,
        NamedKey::End => Key::End,
        NamedKey::PageUp => Key::PageUp,
        NamedKey::PageDown => Key::PageDown,
        NamedKey::Space => Key::Space,
        NamedKey::F1 => Key::F(1),
        NamedKey::F2 => Key::F(2),
        NamedKey::F3 => Key::F(3),
        NamedKey::F4 => Key::F(4),
        NamedKey::F5 => Key::F(5),
        NamedKey::F6 => Key::F(6),
        NamedKey::F7 => Key::F(7),
        NamedKey::F8 => Key::F(8),
        NamedKey::F9 => Key::F(9),
        NamedKey::F10 => Key::F(10),
        NamedKey::F11 => Key::F(11),
        NamedKey::F12 => Key::F(12),
        _ => return None,
    })
}

/// Text that should be typed: non-empty and free of control characters.
fn printable(text: Option<&str>) -> Option<String> {
    text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control))
        .map(str::to_string)
}

fn shortcut_char(s: &str) -> Option<Key> {
    let c = s.chars().next()?;
    Some(Key::Char(c.to_lowercase().next().unwrap_or(c)))
}

fn translate_pc(key: &WKey, text: Option<&str>, m: Mods) -> Option<Input> {
    match key {
        WKey::Named(n) => {
            let k = named(n)?;
            if k == Key::Space && !m.ctrl {
                return Some(Input::Text(" ".into()));
            }
            Some(Input::Key(KeyPress {
                key: k,
                ctrl: m.ctrl,
                shift: m.shift,
                alt: m.alt,
            }))
        }
        WKey::Character(s) => {
            // AltGr arrives as Ctrl+Alt: it types, and is never a shortcut.
            if m.ctrl && !m.alt {
                return Some(Input::Key(KeyPress {
                    key: shortcut_char(s)?,
                    ctrl: true,
                    shift: m.shift,
                    alt: false,
                }));
            }
            printable(text).map(Input::Text)
        }
        _ => None,
    }
}

fn translate_mac(key: &WKey, text: Option<&str>, m: Mods) -> Option<Input> {
    let press = |key, ctrl, shift| {
        Some(Input::Key(KeyPress {
            key,
            ctrl,
            shift,
            alt: false,
        }))
    };
    match key {
        WKey::Named(n) => {
            let k = named(n)?;
            match k {
                Key::Space if m.logo && m.shift => press(Key::Space, true, true),
                // Cmd+Tab belongs to the system; Control+Tab switches tabs.
                Key::Tab if m.ctrl => press(Key::Tab, true, m.shift),
                Key::Space => Some(Input::Text(" ".into())),
                Key::Left if m.logo => press(Key::Home, false, m.shift),
                Key::Right if m.logo => press(Key::End, false, m.shift),
                Key::Up if m.logo => press(Key::Home, true, m.shift),
                Key::Down if m.logo => press(Key::End, true, m.shift),
                Key::Left | Key::Right | Key::Backspace | Key::Delete if m.alt => {
                    press(k, true, m.shift)
                }
                _ => press(k, m.logo, m.shift),
            }
        }
        WKey::Character(s) => {
            if m.logo && m.ctrl && s.eq_ignore_ascii_case("f") {
                return press(Key::F(11), false, false);
            }
            // Cmd+Shift+[ and ] go to the previous and next tab, as in other
            // Mac apps.
            if m.logo && m.shift {
                match s.as_str() {
                    "[" | "{" => return press(Key::Tab, true, true),
                    "]" | "}" => return press(Key::Tab, true, false),
                    _ => {}
                }
            }
            if m.logo {
                return press(shortcut_char(s)?, true, m.shift);
            }
            // Option on its own types characters, like AltGr.
            printable(text).map(Input::Text)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(s: &str) -> WKey {
        WKey::Character(s.into())
    }

    const CTRL: Mods = Mods {
        ctrl: true,
        shift: false,
        alt: false,
        logo: false,
    };
    const CTRL_ALT: Mods = Mods {
        ctrl: true,
        shift: false,
        alt: true,
        logo: false,
    };
    const CMD: Mods = Mods {
        ctrl: false,
        shift: false,
        alt: false,
        logo: true,
    };
    const OPT: Mods = Mods {
        ctrl: false,
        shift: false,
        alt: true,
        logo: false,
    };

    fn key(k: Key, ctrl: bool, shift: bool) -> Option<Input> {
        Some(Input::Key(KeyPress {
            key: k,
            ctrl,
            shift,
            alt: false,
        }))
    }

    #[test]
    fn plain_typing_is_text() {
        assert_eq!(
            translate(&ch("a"), Some("a"), Mods::default(), false),
            Some(Input::Text("a".into()))
        );
        assert_eq!(
            translate(
                &WKey::Named(NamedKey::Space),
                Some(" "),
                Mods::default(),
                false
            ),
            Some(Input::Text(" ".into()))
        );
    }

    #[test]
    fn ctrl_letters_are_shortcuts_matched_on_the_logical_key() {
        assert_eq!(
            translate(&ch("s"), Some("\u{13}"), CTRL, false),
            key(Key::Char('s'), true, false)
        );
        let ctrl_shift = Mods {
            shift: true,
            ..CTRL
        };
        assert_eq!(
            translate(&ch("O"), None, ctrl_shift, false),
            key(Key::Char('o'), true, true)
        );
    }

    #[test]
    fn altgr_types_and_never_triggers_a_shortcut() {
        assert_eq!(
            translate(&ch("€"), Some("€"), CTRL_ALT, false),
            Some(Input::Text("€".into()))
        );
        // Ctrl+Alt+S with nothing to type does nothing (it is not Ctrl+S).
        assert_eq!(translate(&ch("s"), None, CTRL_ALT, false), None);
    }

    #[test]
    fn named_keys_keep_modifiers_and_never_type_control_text() {
        assert_eq!(
            translate(
                &WKey::Named(NamedKey::Enter),
                Some("\r"),
                Mods::default(),
                false
            ),
            key(Key::Enter, false, false)
        );
        assert_eq!(
            translate(&WKey::Named(NamedKey::ArrowLeft), None, CTRL, false),
            key(Key::Left, true, false)
        );
        assert_eq!(
            translate(&WKey::Named(NamedKey::Space), Some(" "), CTRL, false),
            key(Key::Space, true, false)
        );
    }

    #[test]
    fn dead_keys_type_nothing_until_composed() {
        assert_eq!(
            translate(&WKey::Dead(Some('´')), None, Mods::default(), false),
            None
        );
        assert_eq!(
            translate(&ch("é"), Some("é"), Mods::default(), false),
            Some(Input::Text("é".into()))
        );
    }

    #[test]
    fn mac_mapping() {
        assert_eq!(
            translate(&ch("s"), Some("s"), CMD, true),
            key(Key::Char('s'), true, false)
        );
        assert_eq!(
            translate(&ch("e"), Some("´"), OPT, true),
            Some(Input::Text("´".into()))
        );
        assert_eq!(
            translate(&WKey::Named(NamedKey::ArrowLeft), None, OPT, true),
            key(Key::Left, true, false)
        );
        assert_eq!(
            translate(&WKey::Named(NamedKey::ArrowLeft), None, CMD, true),
            key(Key::Home, false, false)
        );
        assert_eq!(
            translate(&WKey::Named(NamedKey::ArrowDown), None, CMD, true),
            key(Key::End, true, false)
        );
        assert_eq!(
            translate(&WKey::Named(NamedKey::Backspace), None, OPT, true),
            key(Key::Backspace, true, false)
        );
        let cmd_ctrl = Mods { ctrl: true, ..CMD };
        assert_eq!(
            translate(&ch("f"), None, cmd_ctrl, true),
            key(Key::F(11), false, false)
        );
        let cmd_shift = Mods { shift: true, ..CMD };
        assert_eq!(
            translate(&WKey::Named(NamedKey::Space), None, cmd_shift, true),
            key(Key::Space, true, true)
        );
        // Ctrl+Space belongs to macOS; Ctrl on its own is not a shortcut key.
        assert_eq!(translate(&ch("s"), None, CTRL, true), None);
        // Tabs: Control+Tab (Cmd+Tab is the app switcher), Cmd+Shift+[ and ].
        assert_eq!(
            translate(&WKey::Named(NamedKey::Tab), None, CTRL, true),
            key(Key::Tab, true, false)
        );
        let ctrl_shift = Mods {
            shift: true,
            ..CTRL
        };
        assert_eq!(
            translate(&WKey::Named(NamedKey::Tab), None, ctrl_shift, true),
            key(Key::Tab, true, true)
        );
        assert_eq!(
            translate(&ch("}"), None, cmd_shift, true),
            key(Key::Tab, true, false)
        );
        assert_eq!(
            translate(&ch("{"), None, cmd_shift, true),
            key(Key::Tab, true, true)
        );
        assert_eq!(
            translate(&ch("1"), None, CMD, true),
            key(Key::Char('1'), true, false)
        );
    }
}
