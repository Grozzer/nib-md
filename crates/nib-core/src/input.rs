//! What goes into the core and what comes out.

/// Something that happened, sent to [`crate::App::handle`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// A key that is not plain typing: Enter, arrows, Ctrl shortcuts and so on.
    Key(KeyPress),
    /// Typed or composed text (including AltGr, dead keys and IME commits).
    Text(String),
    /// The window now holds this many cells.
    Resize { cols: usize, rows: usize },
    /// A deadline from [`crate::App::next_deadline`] has passed.
    Tick,
    /// The window gained (true) or lost (false) keyboard focus.
    Focus(bool),
    /// Something changed in the open file's folder.
    FileChanged,
    /// The window's close button.
    CloseRequested,
    /// Text from the clipboard, in answer to [`Effect::ReadClipboard`].
    Paste(String),
    /// The left mouse button went down, moved while down, or came up, over
    /// this cell of the grid.
    Mouse {
        kind: MouseKind,
        col: usize,
        row: usize,
        shift: bool,
    },
    /// The wheel scrolled this many rows (positive is down).
    Scroll(isize),
    /// A file asked for with [`Effect::Load`] has been read (or failed).
    Loaded {
        id: u64,
        path: std::path::PathBuf,
        result: Result<(Vec<u8>, Option<crate::disk::Stamp>), String>,
    },
    /// The folder picker closed: the new writing folder, or `None` if
    /// cancelled.
    FolderPicked(Option<std::path::PathBuf>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseKind {
    Down,
    Drag,
    Up,
}

/// A key with modifiers. On macOS the desktop crate has already turned Cmd
/// shortcuts into their Ctrl equivalents, so the core sees one key scheme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyPress {
    pub key: Key,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeyPress {
    pub fn plain(key: Key) -> Self {
        KeyPress {
            key,
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    pub fn ctrl(key: Key) -> Self {
        KeyPress {
            ctrl: true,
            ..KeyPress::plain(key)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A character key, always lower case; Shift is in [`KeyPress::shift`].
    Char(char),
    Enter,
    Tab,
    Backspace,
    Delete,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Space,
    F(u8),
}

/// Something the core asks the desktop crate to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Redraw,
    Quit,
    SetTitle(String),
    ToggleFullscreen,
    /// New text size: cell height in logical pixels.
    SetTextSize(u32),
    /// Write `config.toml` with this text. If `keep_broken_copy` is set, the
    /// file there could not be read: keep a copy of it before replacing it.
    WriteConfig {
        text: String,
        keep_broken_copy: bool,
    },
    /// Watch this file for changes made elsewhere (and stop watching any other).
    WatchFile(Option<std::path::PathBuf>),
    /// Put this text on the clipboard.
    SetClipboard(String),
    /// Use this colour theme.
    SetTheme(crate::config::ThemeChoice),
    /// Use this font.
    SetFont(crate::config::FontChoice),
    /// Show italic text this way.
    SetItalic(crate::config::ItalicStyle),
    /// Blink the cursor, or not.
    SetCursorBlink(bool),
    /// Make the whole window this opaque, in percent.
    SetOpacity(u8),
    /// Keep the window above other windows, or not.
    SetAlwaysOnTop(bool),
    /// Read the clipboard and send it back as [`Input::Paste`].
    ReadClipboard,
    /// Read this file off the UI thread and send it back as [`Input::Loaded`].
    Load {
        id: u64,
        path: std::path::PathBuf,
    },
    /// Show the system folder picker to choose the writing folder; answer
    /// with [`Input::FolderPicked`].
    PickFolder,
}

/// Parse key notation used by `--snapshot --keys` and by tests.
///
/// Plain characters are typed. `<Name>` is a key, optionally with modifiers:
/// `<C-s>`, `<S-Right>`, `<C-S-o>`, `<A-Left>`. `<lt>` types `<`. Names:
/// Enter, Tab, BS, Del, Esc, Left, Right, Up, Down, Home, End, PgUp, PgDn,
/// Space, F1 to F12, or a single character.
pub fn parse_keys(s: &str) -> Result<Vec<Input>, String> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if c != '<' {
            out.push(Input::Text(c.to_string()));
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let end = rest
            .find('>')
            .ok_or_else(|| format!("unclosed '<' in key notation: {rest}"))?;
        let token = &rest[1..end];
        rest = &rest[end + 1..];
        out.push(parse_token(token)?);
    }
    Ok(out)
}

fn parse_token(token: &str) -> Result<Input, String> {
    if token.eq_ignore_ascii_case("lt") {
        return Ok(Input::Text("<".into()));
    }
    let mut parts: Vec<&str> = token.split('-').collect();
    // `<C-->` means Ctrl and the minus key.
    if token.ends_with("--") {
        parts.truncate(parts.len() - 2);
        parts.push("-");
    }
    let name = parts
        .pop()
        .filter(|n| !n.is_empty())
        .ok_or("empty key name")?;
    let mut press = KeyPress::plain(Key::Space);
    for m in parts {
        match m {
            "C" | "c" => press.ctrl = true,
            "S" | "s" => press.shift = true,
            "A" | "a" => press.alt = true,
            _ => return Err(format!("unknown modifier '{m}' in <{token}>")),
        }
    }
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if !press.ctrl && !press.alt {
            let typed = if press.shift {
                c.to_uppercase().collect()
            } else {
                c.to_string()
            };
            return Ok(Input::Text(typed));
        }
        press.key = Key::Char(c.to_ascii_lowercase());
        return Ok(Input::Key(press));
    }
    press.key = match name.to_ascii_lowercase().as_str() {
        "enter" | "cr" | "return" => Key::Enter,
        "tab" => Key::Tab,
        "bs" | "backspace" => Key::Backspace,
        "del" | "delete" => Key::Delete,
        "esc" | "escape" => Key::Escape,
        "left" => Key::Left,
        "right" => Key::Right,
        "up" => Key::Up,
        "down" => Key::Down,
        "home" => Key::Home,
        "end" => Key::End,
        "pgup" | "pageup" => Key::PageUp,
        "pgdn" | "pagedown" => Key::PageDown,
        "space" => Key::Space,
        f if f.starts_with('f') && f.len() > 1 => {
            let n: u8 = f[1..]
                .parse()
                .map_err(|_| format!("unknown key <{token}>"))?;
            if !(1..=12).contains(&n) {
                return Err(format!("unknown key <{token}>"));
            }
            Key::F(n)
        }
        _ => return Err(format!("unknown key <{token}>")),
    };
    if press.key == Key::Space && !press.ctrl && !press.alt {
        return Ok(Input::Text(" ".into()));
    }
    Ok(Input::Key(press))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notation() {
        let keys = parse_keys("ab<Enter><C-s><S-Right><lt><C-S-o><F11><C-->").unwrap();
        assert_eq!(
            keys,
            vec![
                Input::Text("a".into()),
                Input::Text("b".into()),
                Input::Key(KeyPress::plain(Key::Enter)),
                Input::Key(KeyPress::ctrl(Key::Char('s'))),
                Input::Key(KeyPress {
                    shift: true,
                    ..KeyPress::plain(Key::Right)
                }),
                Input::Text("<".into()),
                Input::Key(KeyPress {
                    shift: true,
                    ..KeyPress::ctrl(Key::Char('o'))
                }),
                Input::Key(KeyPress::plain(Key::F(11))),
                Input::Key(KeyPress::ctrl(Key::Char('-'))),
            ]
        );
    }

    #[test]
    fn bad_notation_is_an_error() {
        assert!(parse_keys("<Nope>").is_err());
        assert!(parse_keys("<C-s").is_err());
        assert!(parse_keys("<X-a>").is_err());
    }
}
