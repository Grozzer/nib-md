# Nib

A small, keyboard-only writing app for Markdown files. It runs on Windows, Linux (including 64-bit Raspberry Pi OS) and macOS.

**Status: milestones 1 to 8.** Choose a writing folder, browse and manage its folders and files, and write Markdown with styling, list help, selection, copy and paste, undo, find and the mouse, in six colour themes and two fonts, with several files open in tabs. Your work is saved safely (see below). There is also a terminal version, `nib-term`, for a Raspberry Pi with no desktop or for writing over SSH (see "In a terminal").

## Install

Download from the [Releases page](https://github.com/Grozzer/nib-md/releases):

| System | Download | Notes |
|---|---|---|
| Windows | `nib-VERSION-windows-x64-setup.exe` | Installs for you only, no administrator rights needed. Adds Start menu shortcuts and, if you leave it ticked, puts `nib` and `nib-term` on your PATH. |
| Windows (managed PCs) | `nib-VERSION-windows-x64.msi` | Installs for everyone into Program Files (needs administrator rights) and adds Nib to the system PATH. |
| Windows, no install | `nib-VERSION-windows-x64.zip` | `nib.exe` and `nib-term.exe`: run them from anywhere. |
| macOS | `nib-VERSION-macos.dmg` | Drag Nib to Applications. Nib is not signed by Apple, so the first time, open it, then allow it in System Settings, Privacy & Security ("Open Anyway"). The terminal version is inside the app: `/Applications/Nib.app/Contents/MacOS/nib-term`. |
| macOS, no install | `nib-VERSION-macos-universal.zip` | `nib` and `nib-term` for Apple Silicon and Intel Macs. |
| Debian, Ubuntu, Raspberry Pi OS | `nib_VERSION_amd64.deb` (PC) or `_arm64.deb` (Pi, 64-bit) | `sudo apt install ./nib_VERSION_arm64.deb`. Needs Debian 12, Ubuntu 22.04 or later. |
| Pi with no desktop | `nib-term_VERSION_arm64.deb` | The terminal version only; needs no desktop libraries. |
| Linux, no install | `nib-VERSION-linux-x86_64.tar.gz` or `-arm64.tar.gz` | `nib` and `nib-term`. The window version needs GTK 3. |

`SHA256SUMS.txt` lists each file's checksum.

### Making a release

Push a version tag; GitHub Actions (`.github/workflows/release.yml`) tests on Windows, macOS and Linux (PC and ARM), builds everything above and publishes the release:

```
git tag v0.1.0
git push origin v0.1.0
```

A tag with a hyphen (`v0.2.0-rc.1`) makes a pre-release. "Run workflow" on the Actions page builds everything without releasing. Update `version` in the crates' `Cargo.toml` files to match. The icon is drawn by `cargo run -p nib-desktop --example make_icons`; the installers' scripts are in `packaging/`.

## Build and run

Install Rust (1.92 or later) from <https://rustup.rs>, then:

```
cargo run --release -- path/to/file.md
```

The program is `target/release/nib` (`nib.exe` on Windows): one file with the fonts built in, which you can copy anywhere. On Windows it opens no console window and needs no extra runtime.

`nib` with no arguments reopens the last file where you left off (or, the first time, asks for your writing folder). `nib <folder>` browses a folder and `nib <file>` opens a file; your writing folder is remembered and Ctrl+O always browses it; a folder outside it given on the command line is browsed for that run only, and a file that does not exist yet is created when you first save.

**Linux and Raspberry Pi OS (64-bit):** install the build packages first, then build as above on the Pi itself:

```
sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev libgtk-3-dev
```

**macOS:** build as above (Xcode's command line tools are needed: `xcode-select --install`).

Nib has been built and run on Windows 11. Its code compiles for 64-bit ARM Linux (the Raspberry Pi) and Apple Silicon macOS, but it has not yet been built and run on either: please report anything that goes wrong.

## Keys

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
| Ctrl+Shift+S | Save as a new file in the same folder, then carry on writing in it (the old file keeps what it last saved) |
| Ctrl+Shift+Space or Ctrl+Shift+/ | Status bar, then tabs, then file path (click it to copy), then nothing |
| Ctrl+= / Ctrl+- | Larger / smaller text |
| Ctrl+L | Next colour theme (Sand, Paper, Moss, Night, Phosphor, CRT) |
| F11 | Full screen |
| F1 | Keyboard shortcuts (also in the menu) |
| Ctrl+Q | Save and quit |

The mouse places the cursor (Shift+click or drag to select) and the wheel scrolls.

On macOS use Cmd instead of Ctrl, Option+Left/Right to move by word (Option+Backspace / Delete for whole words), Cmd+Left/Right for the start and end of a line, Cmd+Shift+Space for the status bar, and Cmd+Ctrl+F for full screen.

## Markdown

The text on screen is exactly the text in the file: markers such as `#`, `**` and `-` stay visible, just dimmed. Headings are bold, `**bold**` is bold, `*italic*` is underlined (or slanted, with the "Italic shown as" setting), `~~struck~~` is struck through, code has a shaded background, quotes are dim, links are underlined with the address dimmed, and ticked tasks are dimmed. Wrapped list items line up with their text.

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
| Ctrl+N | New file, named with today's date (type to replace it). While writing it opens in a new tab, unless Settings says "New file opens in: this tab" |
| Ctrl+Shift+N | New folder |

In any list: Up, Down, Home, End, Page Up and Page Down move; Enter opens; typing filters; Backspace edits the filter; Esc clears the filter, then goes back; Left and Right go up and into folders (never above the writing folder); Tab sorts by newest or by name; F2 renames; Delete moves to the Recycle Bin (Trash on macOS and Linux) after asking. Names Windows does not allow are refused on every system, and nothing is ever overwritten.

## Tabs

Several files can be open at once, one per tab, each with its own cursor, undo history and recovery copy. Tabs stay out of sight unless you ask: switching shows the tab's number and name on the bottom line for a moment (`2/3  chapter-02`, unless the tabs line is showing), the status bar starts with the tab number, and Ctrl+Shift+Space can show a line listing them, the current one highlighted: `| 1 | 2 - chapter-02 | 3 - notes | 4 | 5 |`. Names that do not fit become numbers.

| Key | Action |
|---|---|
| Ctrl+T | Open tabs: the list of tabs (Ctrl+T again goes back) |
| Ctrl+N | New file in a new tab |
| Ctrl+Enter in Files | Open the file in a new tab (Enter opens it in this tab) |
| Ctrl+1 to Ctrl+8 | Go to tab 1 to 8 |
| Ctrl+9 | Go to the last tab |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab |
| Ctrl+Page Down / Ctrl+Page Up | Next / previous tab too (Windows Terminal keeps Ctrl+Tab) |
| Ctrl+Shift+> / Ctrl+Shift+< | Next / previous tab too |
| Ctrl+W | Close the tab, saving first (asks if it cannot be saved) |

Opening a file that is already open goes to its tab. "Open tabs" in the menu (Ctrl+T) lists them. Leaving a tab saves it; a tab in the background still retries a save that failed, and when you come back to it Nib checks whether the file changed elsewhere, as it does for the open file. Closing the last tab opens Files. The same tabs reopen next time, and each is read only when you first go to it, so starting does not download every file from OneDrive.

On macOS: Cmd+1 to Cmd+9, Cmd+W, and Control+Tab or Cmd+Shift+] and Cmd+Shift+[ (Cmd+Tab switches apps).

## How your work is kept safe

- **Recovery copies.** One second after you stop typing (and at least every five seconds while you type), Nib writes your unsaved text to its own folder: `%LOCALAPPDATA%\Nib\data\recovery` on Windows, `~/Library/Application Support/Nib/recovery` on macOS, `~/.local/share/nib/recovery` on Linux. Nothing is ever written into your writing folders except your own files.
- **Saving.** Nib saves to the real file after 30 seconds of unsaved changes, when you press Ctrl+S, when you switch to another window, and when you quit. It writes the file in place (no temporary files that upset OneDrive) and only after the recovery copy is complete, so a crash part-way through loses nothing. If nothing changed, nothing is written.
- **If a save fails** (file locked, offline, disk full), your text stays open, the recovery copy is kept, `Not saved` shows at the bottom even with the status bar hidden, and Nib keeps retrying. Quitting asks first.
- **If the file changes outside Nib** (OneDrive, Obsidian, another computer): with no unsaved changes here it reloads and tells you. With unsaved changes, autosave pauses and Nib asks whether to save yours as a new copy (`name (conflict 2026-12-21 1744).md`, the default) and load the latest, load the latest, or save over it with yours. If the file is deleted, Nib keeps the text and asks whether to save it again.
- **After a crash,** opening the file offers to restore the recovery copy, showing when it was written.
- Line endings, a byte order mark and a missing final newline are all kept as they were. Files that are not UTF-8 open read-only and are never written.

## Settings

Open **Settings** from the menu (Esc). Up and Down choose a setting, Left and Right change it, and every change applies and is saved straight away:

| Setting | Choices | Default |
|---|---|---|
| Font | Departure Mono (pixel font) or JetBrains Mono (smooth) | Departure Mono |
| Text size | 1x, 1.5x, 2x, 2.5x, 3x, 4x (also Ctrl+= and Ctrl+-) | 1.5x |
| Theme | Sand, Paper, Moss, Night, Phosphor (green on black, like an old CRT terminal), CRT (Phosphor with still scanlines and a soft glow); also Ctrl+L | Sand |
| Window opacity | 100% down to 70%: lets what is behind the window show through, text included. Works on Windows, macOS and Linux under X11 with a compositor; not on Wayland (recent Raspberry Pi OS) | 100% |
| Always on top | Keeps the window above other windows. Not in the terminal version, whose window belongs to the terminal. |
| Italic shown as | Underlined, or Slanted (JetBrains Mono's real italic; Departure Mono's pixels lean) | Underlined |
| Column width | Full width, or 50, 60, 64, 72, 80 or 100 characters | Full width |
| Cursor blink | On or off | Off |
| Status bar on start | On or off | Off |
| Typewriter scrolling | On keeps the line you are writing in the middle of the window | Off |
| Save to the file after | 10 seconds, 30 seconds, 1, 2 or 5 minutes | 30 seconds |
| Writing folder | Opens the folder picker | |

Departure Mono is pixel-perfect when the size is a whole multiple of its grid on screen (1x, 2x, 3x and 4x at 100% display scaling) and drawn smoothly at the sizes in between.

Settings are kept in `config.toml`, which you can also edit by hand:

- Windows: `%APPDATA%\Nib\config\config.toml`
- macOS: `~/Library/Application Support/Nib/config.toml`
- Linux and Raspberry Pi: `~/.config/nib/config.toml`

```toml
text_size = 1.5              # 1, 1.5, 2, 2.5, 3 or 4
column_width = "full"        # or a number of characters from 20 up
font = "Departure Mono"      # or "JetBrains Mono"
autosave_seconds = 30        # 5 to 3600
status_bar = false
theme = "Sand"               # "Paper", "Moss", "Night", "Phosphor" or "CRT"
opacity = 100                # window opacity in percent, 50 to 100
always_on_top = false        # keep the window above other windows
italic = "underline"         # or "slant"
cursor_blink = false
typewriter = false
```

If the file cannot be read, Nib uses defaults and says so; it keeps a copy (`config.broken.toml`) before replacing it. Unknown keys are kept.

Nib also remembers, in `state.toml` next to the recovery copies, your writing folder, the last file, where the cursor was in each file, and the window's size and place (it reopens on a screen that is still connected).

## In a terminal

`nib-term` is the same editor in a terminal: the Raspberry Pi's console with no desktop, any terminal window, or over SSH. Build it with:

```
cargo build --release -p nib-term
```

and run `target/release/nib-term [file or folder]` (about 1.5 MB). It needs none of the Linux desktop packages above, only `build-essential`. It shares your settings, writing folder, open tabs and recovery copies with the window version, so run one or the other, not both.

- Themes show in their own colours where the terminal can (most can); the Linux console uses its own colours. The terminal decides the font, text size and window, so Settings leaves those out.
- Most terminals cannot send Ctrl+Shift+letter, Ctrl+Enter, Ctrl+Tab or Ctrl+1 to 9, so Alt stands in:

| Key | Does |
|---|---|
| Alt+letter | Ctrl+Shift+letter: Alt+S save as, Alt+N new folder, Alt+G previous match |
| Alt+I | Italic (in a terminal Ctrl+I is Tab) |
| Alt+Space | Ctrl+Shift+Space: status bar, tabs, path. Windows consoles keep Alt+Space (and Windows Terminal keeps Ctrl+Shift+Space) for themselves; use Ctrl+Shift+/ there |
| Alt+Enter | Ctrl+Enter: new tab from Files, tick a task |
| Alt+1 to Alt+9 | Go to a tab |
| Alt+. / Alt+, (or Ctrl+Page Down / Up) | Next / previous tab |

  Terminals with the kitty keyboard protocol (kitty, WezTerm, foot, Ghostty), and Windows, send the Ctrl keys as normal. F1 lists all of this.
- Choosing the writing folder asks you to type its path (`~` is your home folder).
- Copying uses the system clipboard if there is one, and also tells the terminal (OSC 52), so over SSH it reaches your own computer's clipboard in most terminals. The terminal's own paste (often Ctrl+Shift+V) always works.
- Hold Shift to select with the terminal's own mouse instead of Nib's.

## Speed and size

Measured on Windows 11 with the release build (`cargo build --release`):

| Measure | Target | Result |
|---|---|---|
| Program size, fonts included | under 10 MB | 2.8 MB, one file |
| Start to usable window | under 300 ms | 150 to 210 ms (about 470 ms the first time after building, while Windows scans the new file) |
| Memory with a 100 KB file open | under 60 MB | 23 MB |
| Key press to drawn frame, 1 MB file | under 16 ms | typing 0.4 ms on average; the slowest step, jumping to the end of the file for the first time, 12.7 ms |
| CPU while idle | 0% | 0 ms of CPU in 10 seconds (Nib draws only when something changes; a blinking cursor wakes it twice a second) |

`nib --measure FILE` repeats the key press timings on any file without opening a window.

## Snapshots

`nib --snapshot out.png --size 800x480 --keys "Hello<Enter>" file.md` draws the screen to a PNG without opening a window. Snapshots never write any file except the PNG.

## Accessibility

The window is drawn by the app itself, so screen readers cannot read its text.

## Fonts

Departure Mono by Helena Zhang, and JetBrains Mono by The JetBrains Mono Project Authors, both under the SIL Open Font License 1.1 (see `OFL.txt` in each folder under `crates/nib-desktop/fonts/`).
