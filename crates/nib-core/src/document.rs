//! An open document: the editor plus everything about its file. Saving,
//! recovery copies and noticing changes made elsewhere live here (SPEC.md
//! section 7).

use std::io;
use std::path::{Path, PathBuf};

use crate::disk::{Disk, Stamp};
use crate::editor::Editor;
use crate::recovery::RecoveryDir;
use crate::time::Now;

/// Write a recovery copy this long after typing stops...
pub const RECOVERY_IDLE_MS: u64 = 1_000;
/// ...and at least this often while typing continues.
pub const RECOVERY_MAX_MS: u64 = 5_000;
/// First retry after a failed save; it doubles up to [`RETRY_MAX_MS`].
pub const RETRY_FIRST_MS: u64 = 2_000;
pub const RETRY_MAX_MS: u64 = 60_000;

const BOM: &[u8] = b"\xEF\xBB\xBF";

/// File bytes turned into editable text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub text: String,
    pub bom: bool,
    /// False if the bytes were not valid UTF-8 (the text is then a lossy copy
    /// and must never be written back).
    pub utf8: bool,
}

pub fn decode(bytes: &[u8]) -> Decoded {
    let (bom, body) = match bytes.strip_prefix(BOM) {
        Some(rest) => (true, rest),
        None => (false, bytes),
    };
    match std::str::from_utf8(body) {
        Ok(t) => Decoded {
            text: t.to_string(),
            bom,
            utf8: true,
        },
        Err(_) => Decoded {
            text: String::from_utf8_lossy(body).into_owned(),
            bom,
            utf8: false,
        },
    }
}

/// What the file held when last loaded or saved.
#[derive(Debug, Clone)]
struct OnDisk {
    bytes: Vec<u8>,
    stamp: Option<Stamp>,
}

/// The result of looking at the file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiskChange {
    /// As we left it (or touched without changing its contents).
    Same,
    /// Someone else changed it; these are the new contents.
    Changed(Vec<u8>),
    /// It is gone.
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveResult {
    /// Nothing needed writing.
    Clean,
    Saved,
    /// Not written: the file changed elsewhere.
    Changed(Vec<u8>),
    /// Not written: the file was deleted elsewhere.
    Deleted,
    /// The write failed; the text and recovery copy are kept and it will retry.
    Failed(String),
    /// The text has no file yet.
    NoFile,
    ReadOnly,
}

/// What the status bar says about saving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveState {
    Saved,
    Unsaved,
    /// An error or an unresolved conflict: shown even when the bar is hidden.
    NotSaved,
    ReadOnly,
}

impl SaveState {
    pub fn label(self) -> &'static str {
        match self {
            SaveState::Saved => "Saved",
            SaveState::Unsaved => "Unsaved",
            SaveState::NotSaved => "Not saved",
            SaveState::ReadOnly => "Read-only",
        }
    }
}

/// The things a document needs from the app to read and write.
pub struct Io<'a> {
    pub disk: &'a mut dyn Disk,
    pub recovery: Option<&'a RecoveryDir>,
    pub now: Now,
}

pub struct Document {
    pub editor: Editor,
    path: Option<PathBuf>,
    bom: bool,
    read_only: bool,
    /// `None` when the file does not exist yet.
    on_disk: Option<OnDisk>,
    saved_version: u64,
    recovered_version: u64,
    /// Editor version last seen by [`Document::note_edits`].
    seen_version: u64,
    last_edit_ms: u64,
    /// When the oldest unsaved change was made.
    unsaved_since: Option<u64>,
    /// When the oldest change not yet in a recovery copy was made.
    unrecovered_since: Option<u64>,
    /// Why the last save failed, while it is failing.
    pub error: Option<String>,
    retry_at: Option<u64>,
    backoff_ms: u64,
    /// Autosave is paused while a conflict or deletion is unresolved.
    pub paused: bool,
    /// The last recovery copy could not be written.
    pub recovery_error: Option<String>,
}

impl Document {
    /// An empty document with no file.
    pub fn untitled() -> Self {
        Self::from_parts(
            None,
            Decoded {
                text: String::new(),
                bom: false,
                utf8: true,
            },
            None,
        )
    }

    fn from_parts(path: Option<PathBuf>, d: Decoded, on_disk: Option<OnDisk>) -> Self {
        Document {
            editor: Editor::new(&d.text),
            path,
            bom: d.bom,
            read_only: !d.utf8,
            on_disk,
            saved_version: 0,
            recovered_version: 0,
            seen_version: 0,
            last_edit_ms: 0,
            unsaved_since: None,
            unrecovered_since: None,
            error: None,
            retry_at: None,
            backoff_ms: RETRY_FIRST_MS,
            paused: false,
            recovery_error: None,
        }
    }

    /// A document from bytes already read (tests, and loading off the UI thread).
    pub fn from_bytes(path: Option<PathBuf>, bytes: Vec<u8>, stamp: Option<Stamp>) -> Self {
        let d = decode(&bytes);
        Self::from_parts(path, d, Some(OnDisk { bytes, stamp }))
    }

    /// Open a file. One that does not exist yet opens empty and is created on
    /// the first save.
    pub fn open(disk: &mut dyn Disk, path: PathBuf) -> Result<Self, String> {
        match disk.read(&path) {
            Ok(bytes) => {
                let stamp = disk.stamp(&path).ok().flatten();
                let d = decode(&bytes);
                Ok(Self::from_parts(
                    Some(path),
                    d,
                    Some(OnDisk { bytes, stamp }),
                ))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                Ok(Self::from_parts(Some(path), decode(b""), None))
            }
            Err(e) => Err(format!("Could not open {}: {e}", path.display())),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The file was renamed or moved (by Nib): use its new path.
    pub fn set_path(&mut self, path: PathBuf) {
        self.path = Some(path);
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// The file's size when opened or last saved (0 for a new file).
    pub fn disk_len(&self) -> usize {
        self.on_disk.as_ref().map_or(0, |d| d.bytes.len())
    }

    /// The bytes on disk when last loaded or saved (empty for a new file).
    pub fn disk_bytes(&self) -> &[u8] {
        self.on_disk.as_ref().map_or(&[], |d| &d.bytes)
    }

    /// The text has changes that are not in the file.
    pub fn is_dirty(&self) -> bool {
        self.editor.version() != self.saved_version
    }

    /// The document as it would be written: BOM (if it had one) and text.
    pub fn bytes(&self) -> Vec<u8> {
        let text = self.editor.text();
        let mut out = Vec::with_capacity(text.len() + 3);
        if self.bom {
            out.extend_from_slice(BOM);
        }
        out.extend_from_slice(text.as_bytes());
        out
    }

    pub fn save_state(&self) -> SaveState {
        if self.read_only {
            SaveState::ReadOnly
        } else if self.error.is_some() || self.paused {
            SaveState::NotSaved
        } else if self.is_dirty() {
            SaveState::Unsaved
        } else {
            SaveState::Saved
        }
    }

    /// Record the time of any edits made since the last call.
    pub fn note_edits(&mut self, now: Now) {
        let v = self.editor.version();
        if v == self.seen_version {
            return;
        }
        self.seen_version = v;
        self.last_edit_ms = now.ms;
        if self.is_dirty() {
            self.unsaved_since.get_or_insert(now.ms);
            self.unrecovered_since.get_or_insert(now.ms);
        } else {
            self.unsaved_since = None;
        }
    }

    fn recovery_due(&self) -> Option<u64> {
        let since = self.unrecovered_since?;
        if !self.is_dirty() || self.editor.version() == self.recovered_version {
            return None;
        }
        Some((self.last_edit_ms + RECOVERY_IDLE_MS).min(since + RECOVERY_MAX_MS))
    }

    fn autosave_due(&self, autosave_ms: u64) -> Option<u64> {
        if !self.is_dirty() || self.paused || self.read_only || self.path.is_none() {
            return None;
        }
        let due = self.unsaved_since? + autosave_ms;
        Some(self.retry_at.map_or(due, |r| r.max(due)))
    }

    /// The next time [`Document::tick`] has work to do.
    pub fn next_deadline(&self, autosave_ms: u64) -> Option<u64> {
        match (self.recovery_due(), self.autosave_due(autosave_ms)) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Run timers: write the recovery copy and autosave when they are due.
    /// Returns the result of an autosave if one ran.
    pub fn tick(&mut self, io: &mut Io, autosave_ms: u64) -> Option<SaveResult> {
        self.note_edits(io.now);
        if self.recovery_due().is_some_and(|t| io.now.ms >= t) {
            self.write_recovery(io);
        }
        if self
            .autosave_due(autosave_ms)
            .is_some_and(|t| io.now.ms >= t)
        {
            return Some(self.save(io));
        }
        None
    }

    /// Write the recovery copy now if it is out of date.
    pub fn write_recovery(&mut self, io: &mut Io) {
        let Some(rec) = io.recovery else { return };
        if !self.is_dirty() || self.editor.version() == self.recovered_version {
            return;
        }
        match rec.write(io.disk, self.path.as_deref(), &self.bytes(), io.now.local) {
            Ok(()) => {
                self.recovered_version = self.editor.version();
                self.unrecovered_since = None;
                self.recovery_error = None;
            }
            Err(e) => self.recovery_error = Some(e.to_string()),
        }
    }

    /// Look at the file on disk for changes made elsewhere. Changes to the
    /// stamp alone (a sync tool touching it, or our own save) are absorbed by
    /// comparing contents.
    pub fn check_disk(&mut self, disk: &mut dyn Disk) -> DiskChange {
        let Some(path) = self.path.clone() else {
            return DiskChange::Same;
        };
        let stamp = match disk.stamp(&path) {
            Ok(Some(s)) => s,
            Ok(None) if self.on_disk.is_some() => return DiskChange::Deleted,
            // Missing and never written, or unreadable (offline): nothing to do.
            Ok(None) | Err(_) => return DiskChange::Same,
        };
        if let Some(od) = &self.on_disk
            && od.stamp == Some(stamp)
        {
            return DiskChange::Same;
        }
        let Ok(bytes) = disk.read(&path) else {
            return DiskChange::Same;
        };
        match &mut self.on_disk {
            Some(od) if od.bytes == bytes => {
                od.stamp = Some(stamp);
                DiskChange::Same
            }
            _ => DiskChange::Changed(bytes),
        }
    }

    /// Save to the file if there is anything to save (Ctrl+S, autosave,
    /// focus loss, quit). Never writes over changes made elsewhere.
    pub fn save(&mut self, io: &mut Io) -> SaveResult {
        if self.read_only {
            return SaveResult::ReadOnly;
        }
        if self.path.is_none() {
            return SaveResult::NoFile;
        }
        if !self.is_dirty() {
            return SaveResult::Clean;
        }
        let bytes = self.bytes();
        if self.on_disk.as_ref().is_some_and(|od| od.bytes == bytes) {
            // Edited back to what the file already holds: nothing to write.
            self.mark_saved(io);
            return SaveResult::Clean;
        }
        match self.check_disk(io.disk) {
            DiskChange::Same => {}
            DiskChange::Changed(b) => return SaveResult::Changed(b),
            DiskChange::Deleted => return SaveResult::Deleted,
        }
        self.write(io)
    }

    /// Write the text to the file without checking for changes elsewhere
    /// ("Save over it with mine", "Save it again").
    pub fn write(&mut self, io: &mut Io) -> SaveResult {
        let Some(path) = self.path.clone() else {
            return SaveResult::NoFile;
        };
        // The recovery copy covers a crash part-way through the write, so it
        // must be complete first.
        self.write_recovery(io);
        let bytes = self.bytes();
        match io.disk.write_in_place(&path, &bytes) {
            Ok(()) => {
                let stamp = io.disk.stamp(&path).ok().flatten();
                self.on_disk = Some(OnDisk { bytes, stamp });
                self.mark_saved(io);
                SaveResult::Saved
            }
            Err(e) => {
                let msg = e.to_string();
                self.error = Some(msg.clone());
                self.retry_at = Some(io.now.ms + self.backoff_ms);
                self.backoff_ms = (self.backoff_ms * 2).min(RETRY_MAX_MS);
                SaveResult::Failed(msg)
            }
        }
    }

    fn mark_saved(&mut self, io: &mut Io) {
        self.saved_version = self.editor.version();
        self.recovered_version = self.saved_version;
        self.seen_version = self.saved_version;
        self.unsaved_since = None;
        self.unrecovered_since = None;
        self.error = None;
        self.retry_at = None;
        self.backoff_ms = RETRY_FIRST_MS;
        self.paused = false;
        if let Some(rec) = io.recovery {
            // The file now holds everything; the copy is no longer needed.
            let _ = rec.remove(io.disk, self.path.as_deref());
        }
    }

    /// Replace the text with what the file now holds, keeping the cursor close.
    pub fn reload(&mut self, io: &mut Io, bytes: Vec<u8>) {
        let d = decode(&bytes);
        self.editor.replace_text(&d.text);
        self.bom = d.bom;
        self.read_only = !d.utf8;
        let stamp = self
            .path
            .as_deref()
            .and_then(|p| io.disk.stamp(p).ok().flatten());
        self.on_disk = Some(OnDisk { bytes, stamp });
        self.mark_saved(io);
    }

    /// Put a recovery copy's text in the editor, as unsaved changes.
    pub fn restore(&mut self, bytes: &[u8]) {
        let d = decode(bytes);
        self.editor.replace_text(&d.text);
        self.bom = d.bom;
    }

    /// "Save mine as a new copy": write this text to
    /// `name (conflict 2026-12-21 1744).md` beside the file, then load the
    /// version on disk. Returns the copy's path.
    pub fn keep_both(&mut self, io: &mut Io, other: Vec<u8>) -> Result<PathBuf, String> {
        let path = self.path.clone().ok_or("This text has no file yet.")?;
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let ext = path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        let stamp = io.now.local.file_stamp();
        let bytes = self.bytes();
        for n in 1..100 {
            let suffix = if n == 1 {
                String::new()
            } else {
                format!(" {n}")
            };
            let copy = path.with_file_name(format!("{stem} (conflict {stamp}{suffix}){ext}"));
            match io.disk.write_new(&copy, &bytes) {
                Ok(()) => {
                    self.reload(io, other);
                    return Ok(copy);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("Could not save a copy: {e}")),
            }
        }
        Err("Could not find a free name for the copy.".into())
    }

    /// "Save as new file": write this text to `path`, which must not exist
    /// yet, and carry on in it, keeping the cursor and undo history. The old
    /// file keeps what it last saved. Its recovery copy is no longer needed:
    /// the text is safe in the new file.
    pub fn save_as(&mut self, io: &mut Io, path: PathBuf) -> Result<(), String> {
        if self.read_only {
            return Err(
                "This file is not UTF-8 text, so Nib cannot save a copy without changing it."
                    .into(),
            );
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let bytes = self.bytes();
        match io.disk.write_new(&path, &bytes) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                return Err(format!("There is already a file called {name}."));
            }
            Err(e) => return Err(format!("Could not save {name}: {e}")),
        }
        let old = self.path.replace(path.clone());
        if let Some(rec) = io.recovery {
            let _ = rec.remove(io.disk, old.as_deref());
        }
        let stamp = io.disk.stamp(&path).ok().flatten();
        self.on_disk = Some(OnDisk { bytes, stamp });
        self.mark_saved(io);
        Ok(())
    }

    /// "Load the latest version": take the file's contents. This text is kept
    /// aside in the recovery folder rather than thrown away.
    pub fn use_other(&mut self, io: &mut Io, other: Vec<u8>) {
        self.write_recovery(io);
        if let Some(rec) = io.recovery {
            let _ = rec.set_aside(io.disk, self.path.as_deref(), io.now.local);
        }
        self.reload(io, other);
    }
}
