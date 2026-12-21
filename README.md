# Nib

A small, keyboard-only writing app for Markdown files. It runs on Windows, Linux (including 64-bit Raspberry Pi OS) and macOS.

**Status: milestone 1 of 6.** You can open a file, type, move around and see wrapped text. **Saving is not built yet: nothing you type is kept.**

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
| Ctrl+= / Ctrl+- | Larger / smaller text |
| F11 | Full screen |
| Ctrl+Q | Quit |

On macOS use Cmd instead of Ctrl, Option+Left/Right to move by word, Cmd+Left/Right for the start and end of a line, and Cmd+Ctrl+F for full screen.

## Settings

Settings live in `config.toml`, which is created the first time you change one:

- Windows: `%APPDATA%\Nib\config\config.toml`
- macOS: `~/Library/Application Support/Nib/config.toml`
- Linux and Raspberry Pi: `~/.config/nib/config.toml`

| Setting | Values | Default |
|---|---|---|
| `text_size` | `1`, `2`, `3` or `4`: multiples of the font's 7 x 14 pixel grid | `2` |
| `column_width` | `"full"`, or the widest the text column may be in characters (20 or more), such as `64` | `"full"` |

Ctrl+= and Ctrl+- step through the text sizes and remember your choice. Every size is pixel-perfect, including with Windows display scaling (the size is rounded to the nearest whole multiple). If the file cannot be read, Nib uses defaults and says so; it keeps a copy (`config.broken.toml`) before replacing it.

## Snapshots

`nib --snapshot out.png --size 800x480 --keys "Hello<Enter>" file.md` draws the screen to a PNG without opening a window.

## Accessibility

The window is drawn by the app itself, so screen readers cannot read its text.

## Fonts

Departure Mono by Helena Zhang, under the SIL Open Font License 1.1 (`crates/nib-desktop/fonts/departure-mono/OFL.txt`).
