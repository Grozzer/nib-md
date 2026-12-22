# Nib

A small keyboard-only Markdown writing app in Rust. SPEC.md is the source of truth; read it before changing behaviour. If a rule in it is wrong in practice, say so and propose a change to SPEC.md rather than working around it.

## Commands

- Build: `cargo build` (release: `cargo build --release`, binary `target/release/nib[.exe]`)
- Test: `cargo test`
- Lint: `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings`
- Run: `cargo run -- path/to/file.md`; terminal version: `cargo run -p nib-term -- path/to/file.md`
- Time key presses on a big file (release build): `cargo run --release -- --measure path/to/1mb.md`. Targets are in SPEC.md section 10; results are recorded in README.md.
- Release: push a tag `vX.Y.Z`; `.github/workflows/release.yml` builds the installers and zips (scripts in `packaging/`) and publishes a GitHub Release. Do not push or tag unless asked.
- Snapshot without a window: `cargo run -- --snapshot out.png --size 800x480 --keys "Hello<Enter><C-End>" file.md`. Look at the PNG after any visual change. Key notation is documented in `crates/nib-core/src/input.rs` (`parse_keys`).

fmt, clippy and tests must all pass before a milestone is finished. Commit at each milestone; do not push unless asked.

## Crate boundary

- `crates/nib-core`: text buffer, cursor and selection, undo, wrapping, Markdown styling, folders and files, saving and recovery, menus, all app state. **No window, font, pixel, terminal or clipboard code.** It takes `Input`, returns `Effect`s, and draws to a `Grid` of character cells. The clock is passed in, never read.
- `crates/nib-host`: shared by both front ends: clock, `config.toml` reading and writing, data folder, file watcher, theme colours. **No editing or file rules.**
- `crates/nib-desktop`: window (winit), key translation (including macOS Cmd/Option mapping), font drawing, clipboard, native folder picker. **No editing or file rules.**
- `crates/nib-term`: the terminal version (crossterm): key translation (Alt stands in for keys terminals cannot send), painting the grid with escape codes, clipboard (system, OSC 52, or its own). **No editing or file rules.** `App::set_terminal` tells the core it has no picker, font or window.

Do not add a GUI framework, web view, async runtime or Markdown parser. Ask before adding any dependency not listed in SPEC.md section 2.

## Principles, in priority order

1. Never lose or silently alter the user's text.
2. The writing screen shows only text unless asked for more.
3. Every action can be reached from the keyboard, and from the menu without knowing its shortcut.
4. Files are ordinary `.md` files in ordinary folders. No database, and no app files inside the user's folders.
5. Stay small and quick (targets in SPEC.md section 10).

## Notes

- Buffer positions are char indices that always sit on grapheme boundaries (CRLF counts as one grapheme). Use the helpers in `nib-core/src/text.rs`.
- The rope holds the file's text exactly, line endings included; only a UTF-8 BOM is kept aside (`App::text` puts it back).
- The app's name lives in `nib_core::APP_NAME`.
- File access in the core goes through the `Disk` trait (`nib-core/src/disk.rs`) so tests can make writes fail or crash part-way. Saving and recovery rules (SPEC.md section 7) live in `nib-core/src/document.rs`; their tests are `nib-core/tests/saving.rs` and use real temporary folders. Write or update those tests before changing that code.
- Time comes in as `nib_core::time::Now` with every input; the core never reads the clock. The desktop crate sleeps until `App::next_deadline()` and then sends `Input::Tick`.
