//! Undo and redo. Every change to the text is one [`Edit`]; edits are grouped
//! into steps. Typing is grouped by word or by a pause of more than a second,
//! a run of deletions likewise, and a paste or cut is one step on its own.

/// One change: at char `at`, `removed` was replaced by `inserted`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub at: usize,
    pub removed: String,
    pub inserted: String,
}

/// What kind of change, for grouping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    Typing,
    Deleting,
    /// Paste, cut, word deletion, list continuation: always a step of its own.
    Other,
}

/// Cursor and selection anchor.
pub type Selection = (usize, Option<usize>);

/// One undo step.
#[derive(Debug, Clone)]
pub struct Group {
    pub edits: Vec<Edit>,
    kind: EditKind,
    /// Selection before the first edit and after the last.
    pub before: Selection,
    pub after: Selection,
    last_ms: u64,
}

/// A pause longer than this starts a new undo step while typing.
pub const PAUSE_MS: u64 = 1_000;
/// Oldest steps are dropped beyond this many.
const MAX_STEPS: usize = 10_000;

#[derive(Debug, Clone, Default)]
pub struct History {
    undo: Vec<Group>,
    redo: Vec<Group>,
    /// The last step may still grow.
    open: bool,
}

impl History {
    /// Record an edit just made.
    pub fn record(
        &mut self,
        edit: Edit,
        kind: EditKind,
        before: Selection,
        after: Selection,
        now_ms: u64,
    ) {
        self.redo.clear();
        if self.open
            && kind != EditKind::Other
            && let Some(g) = self.undo.last_mut()
            && g.kind == kind
            && now_ms.saturating_sub(g.last_ms) <= PAUSE_MS
            && !starts_new_word(g, &edit, kind)
        {
            g.edits.push(edit);
            g.after = after;
            g.last_ms = now_ms;
            return;
        }
        self.undo.push(Group {
            edits: vec![edit],
            kind,
            before,
            after,
            last_ms: now_ms,
        });
        if self.undo.len() > MAX_STEPS {
            self.undo.remove(0);
        }
        self.open = kind != EditKind::Other;
    }

    /// The next edit starts a new step (after moving the cursor, undoing...).
    pub fn close(&mut self) {
        self.open = false;
    }

    /// Correct where the selection ends up after the last step (for edits
    /// that put the cursor somewhere other than after the new text).
    pub fn set_last_after(&mut self, after: Selection) {
        if let Some(g) = self.undo.last_mut() {
            g.after = after;
        }
    }

    pub fn clear(&mut self) {
        *self = History::default();
    }

    /// Take the step to undo; the caller reverts it.
    pub fn take_undo(&mut self) -> Option<Group> {
        self.open = false;
        let g = self.undo.pop()?;
        self.redo.push(g.clone());
        Some(g)
    }

    /// Take the step to redo; the caller applies it again.
    pub fn take_redo(&mut self) -> Option<Group> {
        self.open = false;
        let g = self.redo.pop()?;
        self.undo.push(g.clone());
        Some(g)
    }
}

/// Typing a letter after a space starts the next word's step.
fn starts_new_word(g: &Group, edit: &Edit, kind: EditKind) -> bool {
    if kind != EditKind::Typing {
        return false;
    }
    let prev_blank = g
        .edits
        .last()
        .and_then(|e| e.inserted.chars().last())
        .is_some_and(char::is_whitespace);
    let next_blank = edit
        .inserted
        .chars()
        .next()
        .is_some_and(char::is_whitespace);
    prev_blank && !next_blank
}
