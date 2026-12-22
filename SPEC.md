# Nib: a small, keyboard-only Markdown writing app

"Nib" is a working title. Keep it in one constant so it is easy to rename.

## 1. What this is

A native desktop app for drafting text. It opens in a small window that shows only the words and a cursor. Everything else (files, folders, settings) is a full-screen list inside the same window, driven by the keyboard.

It is inspired by dedicated writing devices with small LCD screens. It is not a replica: do not draw a device body, and do not use any other product's name, logo or artwork.

**Primary platform:** Windows 11. **Also must build and run on:** Linux desktop, including 64-bit Raspberry Pi OS, and macOS (untested until someone tries it on a Mac).

### Principles, in priority order

1. Never lose or silently alter the user's text.
2. The writing screen shows only text unless asked for more.
3. Every action can be reached from the keyboard, and from the menu without knowing its shortcut.
4. Files are ordinary `.md` files in ordinary folders. No database, and no app files inside the user's folders.
5. Stay small and quick (targets in section 10).

### Not in version 1

Rendered Markdown preview, split panes, tabs (milestone 7, after version 1), plugins, built-in cloud sync, spell check, search across files, images, tables, export, mouse-driven UI beyond section 5, right-to-left or complex-script shaping, and screen reader support (the custom-drawn window will not expose its text; note this in the README).

## 2. Architecture

A Cargo workspace with four crates:

| Crate | Contains | Must not contain |
|---|---|---|
| `nib-core` | Text buffer, cursor and selection, undo, wrapping, Markdown styling, folders and files, saving and recovery, menus, all app state | Any window, font, pixel, terminal or clipboard code |
| `nib-host` | What both front ends share: reading the clock, finding and writing `config.toml`, the data folder, watching the open file, theme colours | Editing or file rules |
| `nib-desktop` | The window (`nib`): key translation, font drawing, clipboard, native folder picker | Editing or file rules |
| `nib-term` | The terminal version (`nib-term`): key translation, painting the grid with escape codes, clipboard | Editing or file rules |

**The core draws to a grid of character cells, not to pixels.** Its public shape is roughly:

```rust
app.handle(Input) -> Vec<Effect>   // keys, resize, tick, file events in; clipboard, quit, etc. out
app.view(cols, rows) -> Grid       // cells: grapheme, width, style role, selected; plus cursor position
```

The desktop and terminal crates paint that grid. This has two benefits:

- Nearly all behaviour can be tested without opening a window.
- The terminal version (section 15) shares the whole editor with the window.

Pass the clock into the core rather than reading it there, so autosave can be tested.

### Suggested crates

Latest stable releases as of 21 December 2026. These were compiled together on Linux with Rust 1.97; Windows has not been tried. A minimal window using them came to 3.2 MB in release mode.

| Purpose | Crate | Note |
|---|---|---|
| Window and input | `winit` 0.30 | 0.31 is in beta; stay on 0.30 |
| Pixels to window | `softbuffer` 0.4 | CPU drawing, no GPU needed |
| Font rasterising | `fontdue` 0.9 | Cache glyphs by font, size and character |
| Text buffer | `ropey` 1.6 | 2.0 is in beta; stay on 1.6 |
| Character boundaries, widths | `unicode-segmentation`, `unicode-width` | |
| Clipboard | `arboard` 3.7 | Turn off default features (images) |
| Folder watching | `notify` 9 | Needs Rust 1.91+ |
| Recycle Bin | `trash` 5.4 | |
| Folder picker | `rfd` 0.18 | Needs Rust 1.92+ |
| Window opacity | `objc2` 0.6 (macOS), `x11rb` 0.13 (Linux X11) | Windows calls user32 directly; both crates already come in through winit and arboard |
| Config | `serde`, `toml` 1, `directories` 6 | |
| Arguments, snapshots | `lexopt` 0.3, `png` 0.18 | |
| Terminal | `crossterm` 0.29 | Only in `nib-term` |

Do not add a GUI framework, web view, async runtime or Markdown parser. Ask before adding any other dependency.

## 3. Folders and files

- Nib works with ordinary folders and files. The **writing folder** is the folder Nib browses, for example `OneDrive\Writing`; it can hold files and folders nested as deep as you like. There are no projects or other groupings.
- First run: show a short welcome with "Choose your writing folder", using the native picker. "Change writing folder..." in the menu picks another one.
- Command line: `nib`, `nib <folder>` and `nib <file>`. With no argument, reopen the last file at its last cursor position. The writing folder is remembered between runs, and Ctrl+O always browses it, even when the open file is somewhere else. A folder given on the command line that is outside the writing folder is browsed for that run only; it does not change the writing folder. Paths from the command line are stored in full.
- Show `.md`, `.markdown` and `.txt` files, plus subfolders. Hide names starting with `.` (such as `.obsidian` and `.git`) and do not follow symlinks or junctions.
- New files are `.md`, UTF-8 without BOM, with LF line endings, made in the folder being browsed (or the open file's folder). The name prompt is prefilled with today's date (`2026-12-21`), selected so that typing replaces it. New folders are made the same way.
- Reject names Windows does not allow (reserved characters, `CON`, `NUL`, trailing dots or spaces) on every platform, with a one-line reason. Never overwrite an existing file.
- Delete asks first and uses the Recycle Bin. If that fails, report it; never fall back to permanent deletion.

**OneDrive:** listing a folder must read names and dates only, never file contents, because reading would download online-only files. Load files off the UI thread and show "Opening..." with Esc to cancel.

## 4. Screens

There is one window and one screen at a time. Screens are drawn as text in the same font as the writing.

### Write

```
 The harbour was quiet when she came down
 the steps, and the boats had already gone.

 ## Tuesday

 - bring the *blue* notebook
 - ask about the key_
```

- Text only: no title, line numbers, scrollbar or borders.
- Soft wrap at word boundaries. By default the text uses the full width of the window (less the margins). The `column_width` setting (`"full"`, or a number of characters from 20 up, such as 64) limits the text column and centres it in wider windows.
- Keep at least one line visible above and below the cursor when possible.

### Status bar (Ctrl+Shift+Space)

Ctrl+Shift+Space (or Ctrl+Shift+/, for terminals that keep Ctrl+Shift+Space for themselves) cycles the bottom line: the status bar, then the tabs, then the open file's full path (or the writing folder's, with no file open; shortened from the left to fit), then nothing. Clicking the path line copies the full path, as does "Copy file path" in the menu.

One line at the bottom: `Stories / harbour    1,204 words    Saved    17:44` (the file's folder and name).

The tabs line lists the open tabs, the current one highlighted: `| 1 - harbour | 2 - ideas | 3 - plan |`. When the names do not all fit, only the current and next tabs are named and the others show their numbers (`| 1 | 2 - harbour | 3 - ideas | 4 | 5 |`), then only the current one; with too many tabs even for numbers, those furthest from the current one become `…`.

The save state is one of `Saved`, `Unsaved`, `Saving` or `Not saved`. `Not saved` means an error, and it always appears even when the bar is hidden.

### Menu (Esc)

```
 > Keep writing
   Files                     Ctrl+O
   Open tabs                 Ctrl+T
   New file                  Ctrl+N
   New folder                Ctrl+Shift+N
   Save as new file...       Ctrl+Shift+S
   Find                      Ctrl+F
   Copy file path
   Change writing folder...
   Settings
   Keyboard shortcuts        F1
   Quit                      Ctrl+Q
```

"Keyboard shortcuts" lists every key, grouped (writing, find, Markdown, files, lists, screen) and named as the system names them (Cmd and Option on macOS). Up, Down, Page Up, Page Down, Home and End scroll it; Esc or F1 goes back.

Screens taller than the window (Settings, Keyboard shortcuts) scroll to keep the selected row in view; a very short window drops the title and the hint line first.

### Files (Ctrl+O)

Opens at the open file's folder (or the writing folder), with the folder's path from the writing folder at the top. "New file..." and "New folder..." are always the first two entries (hidden while filtering), and the selection starts on the first file or folder below them. An empty folder says "No files here yet." The bottom line lists the keys (Ctrl+N new file, Ctrl+Shift+N new folder, F2 rename, Delete to bin) as far as they fit.

```
 Writing / Stories           newest first
   New file...
   New folder...
 > harbour                          today
   Drafts /                     yesterday
   ideas                           12 Dec
```

### Settings

Font, text size, theme, window opacity, always on top (`always_on_top`, keeps the window above other windows), italic shown as (underlined or slanted), column width, cursor blink, status bar on start, typewriter scrolling, autosave interval, new file opens in (a new tab or this tab), writing folder. Left and Right change a value, and changes apply immediately.

### Rules for every list

- Up, Down, Home, End, Page Up and Page Down move. Enter opens.
- Typing filters by name (case-insensitive, matches anywhere). Backspace edits the filter.
- Esc clears the filter if there is one, otherwise goes back one level. From the top level it returns to writing.
- Left goes to the parent folder, but never above the writing folder. Right opens a folder.
- Tab switches the sort between newest first and name.
- F2 renames and Delete deletes the highlighted item.
- Empty lists say what to do, for example "No files yet. Ctrl+N makes one."

## 5. Keys

| Key | Action |
|---|---|
| Esc | Open or close the menu, or go back (with a selection, the first Esc clears it) |
| Ctrl+Shift+Space or Ctrl+Shift+/ | Status bar, then tabs, then file path, then nothing |
| Ctrl+L | Next screen theme |
| Ctrl+O | Files |
| Ctrl+N / Ctrl+Shift+N | New file / new folder. While writing, Ctrl+N shows a blank page for a new tab and asks for the name; Esc goes back. The setting "New file opens in: this tab" keeps it in the current tab. |
| Ctrl+S | Save now |
| Ctrl+Shift+S | Save as a new file: asks for a name (suggesting "name copy"), writes the text there and carries on in the new file. The old file keeps what it last saved. Never overwrites an existing file. |
| Ctrl+= / Ctrl+- | Larger / smaller text |
| F11 | Full screen |
| F1 | Keyboard shortcuts |
| Ctrl+Q | Save and quit |
| Ctrl+T | Open tabs (again to go back) |
| Ctrl+1 to Ctrl+9, Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+W | Tabs (section 12, milestone 7) |
| Arrows | Move; Up and Down follow wrapped lines and remember the column |
| Ctrl+Left / Right | Move by word |
| Home / End | Start / end of the wrapped line |
| Ctrl+Home / End | Start / end of the file |
| Page Up / Down | One screen |
| Shift + any movement | Select |
| Ctrl+A, C, X, V | Select all, copy, cut, paste |
| Ctrl+Z / Ctrl+Y or Ctrl+Shift+Z | Undo / redo |
| Ctrl+Backspace / Ctrl+Delete | Delete the previous / next word |
| Ctrl+F / Ctrl+G / Ctrl+Shift+G | Find / next / previous |
| Ctrl+B / Ctrl+I | Wrap or unwrap in `**` / `*` |
| Ctrl+Enter | Tick or untick a task line |

- Match shortcuts on the logical key, not the physical position.
- **macOS:** Cmd replaces Ctrl in every shortcut. Word movement and word deletion use Option (Option+Left/Right, Option+Backspace/Delete). Cmd+Left/Right go to the start/end of the line and Cmd+Up/Down to the start/end of the file. Full screen is Cmd+Ctrl+F instead of F11. The status bar is Cmd+Shift+Space, as on the other systems (Cmd+Space alone belongs to Spotlight). Option with a character key types a character, like AltGr, and never triggers a shortcut. Tabs: Cmd+1 to Cmd+9 and Cmd+W, but Cmd+Tab belongs to the app switcher, so the next and previous tab are Control+Tab and Control+Shift+Tab, or Cmd+Shift+] and Cmd+Shift+[ as in other Mac apps.
- **UK keyboard:** AltGr arrives as Ctrl+Alt on Windows. It must type characters (such as €) and never trigger a Ctrl shortcut.
- Support dead keys and basic IME text entry.
- A movement, deletion or selection must never split a grapheme (test with `é` as two code points and with `👩‍🚀`).
- Undo groups typing by word or by a pause of more than one second. A paste or a list continuation is one step.
- Mouse: click places the cursor, drag selects, the wheel scrolls. Hide the pointer while typing.

Find opens a one-line prompt at the bottom. It is plain text and case-insensitive, jumps as you type, and wraps around. Enter closes the prompt at the match; Esc returns to where you started.

## 6. Markdown

The text on screen is exactly the text in the file. Markers stay visible but dimmed, and nothing is hidden or reflowed.

| Element | Appearance |
|---|---|
| `#` to `######` headings | Bold, same size, dim marker |
| `**bold**`, `*italic*`, `~~strike~~` | Bold, underlined, struck through |
| `` `code` `` and fenced blocks | Dim background; no other styling inside |
| `> quote` | Dim text |
| `-`, `*`, `+`, `1.` lists | Dim marker; wrapped lines align with the text |
| `- [ ]` and `- [x]` | Dim marker; completed text dimmed |
| `[text](url)` | Text underlined, URL dim |
| `---` rules, YAML front matter at the top | Dim |

Write a small line-based styler that carries only fence and front matter state between lines. After an edit, restyle from the changed line until the state matches what was there before. It does not need full CommonMark compliance, but unfinished syntax such as a lone `**` must be treated as plain text.

Typing help:

- Enter in a list item starts the next one (numbers increase, new tasks are unticked). Enter on an empty item ends the list.
- Tab and Shift+Tab indent and outdent a list item by its marker width. Elsewhere, Tab inserts four spaces.

## 7. Saving and safety

This section matters most. Write its tests before its code.

1. **Recovery copy:** one second after typing stops, and at least every five seconds during continuous typing, write the unsaved text to the app's local data folder (not roaming, never inside the project).
2. **Save to the real file** after 30 seconds of unsaved changes (configurable), and on Ctrl+S, file switch, loss of window focus and quit. The interval avoids filling OneDrive version history.
3. **Before each save,** check whether the file changed on disk since it was loaded or last saved. If it did, go to step 6.
4. **Write in place,** then flush. Do not use temp-file-and-rename in the user's folders, because it causes sync churn. The recovery copy covers a crash part-way through, so it must be complete and flushed first. Delete it only after the save succeeds.
5. **If a save fails** (locked, offline, read-only, disk full), keep the text and the recovery copy, show `Not saved`, and retry with increasing delays. If quitting would leave text unsaved, ask first.
6. **If the file changed outside the app:**
   - No unsaved changes here: reload quietly, keep the cursor as close as possible, and show a one-line note ("Reloaded: the file was changed outside Nib.").
   - Unsaved changes here: pause autosave and ask, offering "Save mine as a new copy and load the latest" (default), "Load the latest version" or "Save over it with mine". The first saves this version as `name (conflict 2026-12-21 1744).md` next to the file (no dialog; a number is added if that name is taken) and loads the other. "Load the latest version" keeps this version aside in the recovery folder rather than discarding it. Esc leaves the question open: autosave stays paused, `Not saved` shows, and Ctrl+S asks again.
   - File deleted elsewhere: keep the text open and ask whether to save it again.
7. **On start or on opening a file,** if a recovery copy differs from the file, offer to restore it. Show when it was written.

Ignore change notifications caused by the app's own saves by comparing content, not timing.

**Preserve what was there:** keep the file's line endings, BOM and presence or absence of a final newline. Opening and saving without edits must not write at all. In files with mixed line endings, leave untouched lines alone. If a file is not valid UTF-8, open it read-only with a message. Warn above 5 MB.

## 8. Appearance

- Default window 800 x 480 logical pixels, resizable, with a normal title bar. Remember size and position, but reopen on a visible monitor if the old one has gone.
- Handle Windows display scaling and moving between monitors with different scales.
- Underscore cursor by default, not blinking.
- Text sizes are multiples of Departure Mono's design grid (7 x 14 pixels): 1x, 1.5x (default), 2x, 2.5x, 3x and 4x, giving cell heights of 14, 21, 28, 35, 42 and 56 logical pixels. The text size is a setting (`text_size` in `config.toml`, for example `text_size = 1.5`); Ctrl+= and Ctrl+- change it and remember the choice. Margins are at least one cell.

| Theme | Background | Text | Dim | Selection |
|---|---|---|---|---|
| Sand (default) | `#CDBE9E` | `#3A2E22` | `#564734` | `#A9966F` |
| Paper | `#F4F1EA` | `#22201C` | `#6A645A` | `#CFC6B4` |
| Moss | `#B9C4A0` | `#232B1C` | `#465238` | `#93A273` |
| Night | `#16181A` | `#D8D2C4` | `#8F8A7E` | `#3B4046` |
| Phosphor | `#0A0F0A` | `#33FF66` | `#1E9E46` | `#1F4A2A` |
| CRT | as Phosphor | | | |

These pairs all meet 4.5:1 contrast for text and dim text on the background, and for text on the selection. Selected text always uses the Text colour.

CRT is Phosphor drawn like an old screen: every few rows of pixels are darker (scanlines, one dot apart), and the text has a soft glow. Both are still, not animated. The glow is worked out at a quarter of the size and spread back smoothly, so it adds about 5 ms a frame at 1920 x 1080.

**Window opacity** (`opacity`, 50 to 100 percent; Settings offers 100 down to 70) fades the whole window, text included, through each system's own call: softbuffer cannot draw see-through pixels. It works on Windows, macOS and Linux under X11 with a compositor. Wayland has no standard way to do it, so there the setting does nothing.

**Fonts:** monospace only. Bundle Departure Mono (a pixel font, the default) and JetBrains Mono, chosen with the `font` setting. Get them from their official repositories, confirm the licence allows bundling and include the licence files. When the cell height in physical pixels (after display scaling) is a whole multiple of 14, draw Departure Mono's pixels as crisp blocks with no smoothing. At other sizes, draw it smoothly (anti-aliased) at the matching size: it still looks low-resolution but reads well. Drawing in-between sizes as uneven blocks was tried and looked worse. JetBrains Mono is always drawn smoothly. Where a font has no bold, draw the glyph twice, one pixel apart. Characters missing from the font show as a box but are kept intact in the file.

## 9. Config

`config.toml` in the standard per-user config folder. Every setting is optional. A broken file must not stop the app: use defaults, say so once, and leave the file alone until the user changes a setting. Keep unknown keys when writing. Store window position, the writing folder, the last file and cursor positions in a separate state file in local app data.

## 10. Targets

Measure these in release builds on the Windows PC and record them in the README:

| Measure | Target |
|---|---|
| Executable | One file, under 10 MB including fonts |
| Start to usable window | Under 300 ms |
| Memory with a 100 KB file | Under 60 MB |
| Key press to drawn frame, 1 MB file | Under 16 ms |
| Idle CPU | 0%; redraw only when something changes |

Build Windows releases with no console window and with the C runtime linked statically.

## 11. Testing

- **Core tests** send key sequences and compare the resulting text, cursor and grid. Cover wrapping, movement, undo, lists and filters.
- **Randomised test:** apply thousands of random edits, then undo them all. The text must match the original exactly.
- **File tests** use temporary folders and cover every numbered item in section 7, including a simulated crash part-way through a save. Never test on the user's real writing folder.
- **Snapshots:** `nib --snapshot out.png --size 800x480 --keys "..." <file>` renders without opening a window. Look at the PNG after any visual change.
- `cargo fmt --check`, `cargo clippy -- -D warnings` and `cargo test` must pass before a milestone is finished.

## 12. Milestones

Stop after each one, summarise what works, and wait for the user to try it.

1. **Type in a window.** Workspace, grid, font drawing, Sand theme, `--snapshot`. Open a file by path, type, move, wrap. No saving yet, and say so on screen.
2. **Trustworthy files.** All of section 7, plus Ctrl+S and the status bar.
3. **Full editing.** Selection, clipboard, undo, word actions, find, mouse, AltGr and dead keys.
4. **Folders and files.** First run, menu, the file browser, create, rename, delete.
5. **Markdown.** Styling and typing help.
6. **Finish.** Settings, themes, second font, performance measurements, Windows release build, Linux build, README.
7. **Tabs** (after version 1). Several documents open at once, one per tab, each with its own cursor, undo history, recovery copy and saving as in section 7. Opening a file from a list opens it in the current tab, or switches to its tab if it is already open; Ctrl+Enter in a file list opens it in a new tab. Ctrl+1 to Ctrl+9 go to tab 1 to 9 (Ctrl+9 is always the last tab), Ctrl+Tab and Ctrl+Shift+Tab go to the next and previous tab (as do Ctrl+Page Down / Up and Ctrl+Shift+> / <, for terminals that keep Ctrl+Tab), and Ctrl+W closes the current tab (saving first, as when quitting). To keep the writing screen text-only, tabs show only when asked for: the bottom line can list them (Ctrl+Shift+Space, section 4), switching shows the tab's number and name on the bottom line for a moment (`2/3  chapter-02`; not while the tabs line shows), the status bar includes the tab number, and the menu gains "Open tabs" (Ctrl+T) listing them. Reopen the same tabs on the next start. Background tabs keep autosaving and retrying failed saves; changes made elsewhere are checked when a tab is shown again. Tabs reopened from last time are read only when first shown, so starting does not download every file. A file given on the command line opens in a new tab (or its tab). Closing the last tab leaves an empty text and opens Files. *Done.*
8. **Terminal version** (section 15). `nib-term`, sharing the editor through `nib-core` and the clock, config and themes through `nib-host`. *Done on Windows; builds for the Pi and macOS but not yet tried there.*

**Version 1 is done when** the user can start the app, choose a folder, create a folder and a file, write with Markdown styling, switch files, and quit, all without the mouse, and the same text then opens correctly in Obsidian or Typora.

## 13. Decisions the user may want to change

Use these unless told otherwise:

- It is a graphical window first; the terminal version (section 15) is the same editor for a Pi with no desktop or for SSH.
- Ctrl+L switches colour theme rather than changing screen brightness.
- Monospace fonts only, which keeps the app simpler and makes a terminal version possible later.
- Italic is shown as underlined by default, because the pixel font has no italic. The "Italic shown as" setting (`italic = "slant"`) slants it instead: JetBrains Mono uses its real italic style, and Departure Mono leans its pixels one dot right for every four rows above the baseline.

## 14. Instructions for Claude Code

- Read this whole file first. Before milestone 1, reply with a short plan and anything here that is contradictory or unworkable.
- Create a brief `CLAUDE.md` with the build and test commands, the crate boundary rule from section 2 and the principles from section 1.
- If a rule here turns out to be wrong in practice, say so and propose a change to this file. Do not quietly work around it.
- Commit at each milestone, and do not push unless asked.

## 15. The terminal version

`nib-term [FILE or FOLDER]` runs the same editor in a terminal: the Raspberry Pi's console with no desktop, a terminal window, or over SSH. It shares `config.toml`, `state.toml`, recovery copies and open tabs with the window, so do not run both at once on the same files.

- **Colours.** With `COLORTERM=truecolor` (and on Windows) themes look as in the window. Other terminals get the nearest of their 256 colours. The Linux console, `TERM=dumb` and `NO_COLOR` use the terminal's own colours with dim, bold and reverse.
- **What the terminal decides.** Font, text size, the window, its opacity and whether it stays on top. Settings leaves those rows out, and Ctrl+= says "The terminal sets the text size." "Italic shown as: Slanted" uses the terminal's italic.
- **Keys.** Most terminals cannot send Ctrl+Shift+letter, Ctrl+Enter, Ctrl+Tab or Ctrl+1 to 9 (Ctrl+I is Tab, Ctrl+3 is Esc). Terminals with the kitty keyboard protocol, and the Windows console, can, and Nib asks for it. Elsewhere Alt stands in: Alt+letter is Ctrl+Shift+letter (Alt+I italic, Alt+S save as), Alt+Space is Ctrl+Shift+Space, Alt+Enter is Ctrl+Enter, Alt+1 to 9 are Ctrl+1 to 9, and Alt+. / Alt+, (or Ctrl+Page Down / Up) are the next and previous tab. The F1 page lists these under "In a terminal".
- **Writing folder.** There is no picker: Nib asks for the path, with `~` for the home folder, and refuses one that is not a folder.
- **Clipboard.** The system clipboard when there is one. Copies also go to the terminal with OSC 52, so over SSH they reach your own computer's clipboard (not on the Linux console, which would print it). With no system clipboard, paste gives what was last copied in Nib; the terminal's own paste (often Ctrl+Shift+V) always works.
- **Mouse.** Click, drag to select and the wheel work. Most terminals still select their own way with Shift held.
- **Idle.** One thread reads keys; the main loop sleeps until a key, a file change or the core's next deadline, and redraws only changed rows.
- **Leaving.** The terminal is put back on quit, on a crash, and if the terminal goes away (a dropped SSH connection), which saves first.