//! Nib's editor core: text, cursor, layout and all app state. It draws to a
//! grid of character cells and never touches windows, fonts, pixels or the
//! clipboard; the desktop crate does that.

pub mod app;
pub mod config;
pub mod disk;
pub mod document;
pub mod editor;
pub mod grid;
pub mod input;
pub mod listing;
pub mod markdown;
pub mod names;
pub mod recovery;
pub mod state;
pub mod text;
pub mod time;
pub mod undo;
pub mod wrap;

pub use app::App;
pub use grid::{Cell, Grid, Style};
pub use input::{Effect, Input, Key, KeyPress, MouseKind, parse_keys};

/// The app's name, in one place so it is easy to change.
pub const APP_NAME: &str = "Nib";
