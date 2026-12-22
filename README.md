# Nib

A small, keyboard-only writing app for Markdown files. It runs on Windows, Linux (including 64-bit Raspberry Pi OS) and macOS.

**Status: milestone 5 of 6.** Choose a writing folder, browse its folders and files, create, rename and delete them, and write Markdown with styling, list help, selection, copy and paste, undo, find and the mouse. Your work is saved safely (see below). The Settings screen and themes come next.

## Build and run

Install Rust (1.92 or later) from <https://rustup.rs>, then:

```
cargo run --release -- path/to/file.md
```

`nib` with no arguments reopens the last file where you left off (or, the first time, asks for your writing folder). `nib <folder>` browses a folder and `nib <file>` opens a file; your writing folder is remembered and Ctrl+O always browses it; a folder outside it given on the command line is browsed for that run only, and a file that does not exist yet is created when you first save.

On Linux (including Raspberry Pi OS) you also need the windowing and folder-picker development packages: `sudo apt install libxkbcommon-dev libwayland-dev libgtk-3-dev`.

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
| Ctrl+S | Save now |
| Ctrl+Shift+Space | Status bar, then file path (click it to copy), then nothing |
| Ctrl+= / Ctrl+- | Larger / smaller text |
| F11 | Full screen |
| Ctrl+Q | Save and quit |

The mouse places the cursor (Shift+click or drag to select) and the wheel scrolls.

On macOS use Cmd instead of Ctrl, Option+Left/Right to move by word (Option+Backspace / Delete for whole words), Cmd+Left/Right for the start and end of a line, Cmd+Shift+Space for the status bar, and Cmd+Ctrl+F for full screen.

## Markdown

The text on screen is exactly the text in the file: markers such as `#`, `**` and `-` stay visible, just dimmed. Headings are bold, `**bold**` is bold, `*italic*` is underlined (the pixel font has no italic), `~~struck~~` is struck through, code has a shaded background, quotes are dim, links are underlined with the address dimmed, and ticked tasks are dimmed. Wrapped list items line up with their text.

| Key | Action |
|---|---|
| Enter in a list | Start the next item (numbers count up, tasks start unticked); on an empty item, end the list |
| Tab / Shift+Tab in a list | Indent / outdent the item |
| Ctrl+B / Ctrl+I | Wrap or unwrap the selection in `**` / `*` |
| Ctrl+Enter | Tick or untick a task (a plain list item becomes a task) |

## Folders and files

Nib browses your **writing folder** (for example `OneDrive\Writing`): ordinary folders and files, nested however you like. Nib shows `.md`, `.markdown` and `.txt` files and subfolders, hides names starting with a dot, and never follows links. Listing a folder reads only names and dates, so OneDrive does not download anything until you open a file.

| Key | Action |
|---|---|
| Esc | Open the menu (with a selection, the first Esc clears it). "Change writing folder..." is in the menu. |
| Ctrl+O | Files (opens at the open file's folder; "New file..." and "New folder..." are at the top) |
| Ctrl+N | New file, named with today's date (type to replace it) |
| Ctrl+T | New folder |

In any list: Up, Down, Home, End, Page Up and Page Down move; Enter opens; typing filters; Backspace edits the filter; Esc clears the filter, then goes back; Left and Right go up and into folders (never above the writing folder); Tab sorts by newest or by name; F2 renames; Delete moves to the Recycle Bin (Trash on macOS and Linux) after asking. Names Windows does not allow are refused on every system, and nothing is ever overwritten.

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
