# Nib

A small, keyboard-only writing app for Markdown files. It runs on Windows, Linux (including 64-bit Raspberry Pi OS) and macOS.

**Status: milestone 3 of 6.** You can open a file, write and edit it with selection, copy and paste, undo, find and the mouse, and your work is saved safely (see below). File lists, projects and Markdown styling come in later milestones.

## Build and run

Install Rust (1.92 or later) from <https://rustup.rs>, then:

```
cargo run --release -- path/to/file.md
```

A path that does not exist opens as an empty document.

On Linux you also need the usual windowing development packages (for example `libxkbcommon-dev`, plus `libwayland-dev` on Wayland desktops).

## Keys so far

| Key | Action |
|---|---|
| Arrows | Move; Up and Down follow wrapped lines |
| Ctrl+Left / Right | Move by word |
| Home / End | Start / end of the wrapped line |
| Ctrl+Home / End | Start / end of the file |
| Page Up / Down | One screen |
| Shift + any movement | Select (Ctrl+Shift+Left / Right selects a word at a time) |
| Ctrl+A, C, X, V | Select all, copy, cut, paste |
| Ctrl+Z / Ctrl+Y or Ctrl+Shift+Z | Undo / redo |
| Ctrl+Backspace / Ctrl+Delete | Delete the previous / next word |
| Ctrl+F | Find (Enter stays at the match, Esc goes back) |
| Ctrl+G / Ctrl+Shift+G | Next / previous match |
| Esc | Clear the selection |
| Ctrl+S | Save now |
| Ctrl+Shift+Space | Show or hide the status bar |
| Ctrl+= / Ctrl+- | Larger / smaller text |
| F11 | Full screen |
| Ctrl+Q | Save and quit |

The mouse places the cursor (Shift+click or drag to select) and the wheel scrolls.

On macOS use Cmd instead of Ctrl, Option+Left/Right to move by word (Option+Backspace / Delete for whole words), Cmd+Left/Right for the start and end of a line, Cmd+Shift+Space for the status bar, and Cmd+Ctrl+F for full screen.

## How your work is kept safe

- **Recovery copies.** One second after you stop typing (and at least every five seconds while you type), Nib writes your unsaved text to its own folder: `%LOCALAPPDATA%\Nib\data\recovery` on Windows, `~/Library/Application Support/Nib/recovery` on macOS, `~/.local/share/nib/recovery` on Linux. Nothing is ever written into your writing folders except your own files.
- **Saving.** Nib saves to the real file after 30 seconds of unsaved changes, when you press Ctrl+S, when you switch to another window, and when you quit. It writes the file in place (no temporary files that upset OneDrive) and only after the recovery copy is complete, so a crash part-way through loses nothing. If nothing changed, nothing is written.
- **If a save fails** (file locked, offline, disk full), your text stays open, the recovery copy is kept, `Not saved` shows at the bottom even with the status bar hidden, and Nib keeps retrying. Quitting asks first.
- **If the file changes outside Nib** (OneDrive, Obsidian, another computer): with no unsaved changes here it reloads and tells you. With unsaved changes, autosave pauses and Nib asks whether to save yours as a new copy (`name (conflict 2026-12-21 1744).md`, the default) and load the latest, load the latest, or save over it with yours. If the file is deleted, Nib keeps the text and asks whether to save it again.
- **After a crash,** opening the file offers to restore the recovery copy, showing when it was written.
- Line endings, a byte order mark and a missing final newline are all kept as they were. Files that are not UTF-8 open read-only and are never written.

## Settings

Settings live in `config.toml`, which is created the first time you change one:

- Windows: `%APPDATA%\Nib\config\config.toml`
- macOS: `~/Library/Application Support/Nib/config.toml`
- Linux and Raspberry Pi: `~/.config/nib/config.toml`

| Setting | Values | Default |
|---|---|---|
| `text_size` | `1`, `1.5`, `2`, `2.5`, `3` or `4`: multiples of Departure Mono's 7 x 14 pixel grid | `1.5` |
| `column_width` | `"full"`, or the widest the text column may be in characters (20 or more), such as `64` | `"full"` |
| `font` | `"Departure Mono"` (pixel font) or `"JetBrains Mono"` (smooth). Takes effect when Nib next starts. | `"Departure Mono"` |
| `autosave_seconds` | How long unsaved changes wait before being saved to the file, 5 to 3600 | `30` |
| `status_bar` | `true` to show the status bar when Nib starts | `false` |

Ctrl+= and Ctrl+- step through the text sizes and remember your choice. Departure Mono is pixel-perfect when the size is a whole multiple of its grid on screen (1x, 2x, 3x and 4x at 100% display scaling) and drawn smoothly at the sizes in between. If the file cannot be read, Nib uses defaults and says so; it keeps a copy (`config.broken.toml`) before replacing it.

## Snapshots

`nib --snapshot out.png --size 800x480 --keys "Hello<Enter>" file.md` draws the screen to a PNG without opening a window. Snapshots never write any file except the PNG.

## Accessibility

The window is drawn by the app itself, so screen readers cannot read its text.

## Fonts

Departure Mono by Helena Zhang, and JetBrains Mono by The JetBrains Mono Project Authors, both under the SIL Open Font License 1.1 (see `OFL.txt` in each folder under `crates/nib-desktop/fonts/`).
