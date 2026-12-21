//! Recovery copies: unsaved text written to the app's local data folder (never
//! the user's folders) so a crash or failed save loses nothing.
//!
//! Each document has one copy, named by a hash of its path. The file holds a
//! short header (format, original path, when it was written) and then the
//! document's bytes exactly as they would be saved.

use std::io;
use std::path::{Path, PathBuf};

use crate::disk::Disk;
use crate::time::LocalTime;

const MAGIC: &str = "nib recovery 1";

/// A recovery copy read back from disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryCopy {
    /// When it was written, as `2026-12-21 17:44`.
    pub written: String,
    pub bytes: Vec<u8>,
}

/// The folder recovery copies live in.
#[derive(Debug, Clone)]
pub struct RecoveryDir {
    dir: PathBuf,
}

impl RecoveryDir {
    pub fn new(dir: PathBuf) -> Self {
        RecoveryDir { dir }
    }

    pub fn path(&self) -> &Path {
        &self.dir
    }

    /// The copy for a document (`None` for one with no file yet).
    pub fn file_for(&self, doc: Option<&Path>) -> PathBuf {
        let key = match doc {
            Some(p) => format!("{:016x}", fnv1a(p.to_string_lossy().as_bytes())),
            None => "untitled".to_string(),
        };
        self.dir.join(format!("{key}.recovery"))
    }

    /// Write the copy completely and flush it, replacing any older one.
    pub fn write(
        &self,
        disk: &mut dyn Disk,
        doc: Option<&Path>,
        bytes: &[u8],
        when: LocalTime,
    ) -> io::Result<()> {
        let origin = doc
            .map(|p| p.to_string_lossy().replace(['\n', '\r'], " "))
            .unwrap_or_default();
        let mut out = format!("{MAGIC}\n{origin}\n{}\n", when.display()).into_bytes();
        out.extend_from_slice(bytes);
        disk.write_private(&self.file_for(doc), &out)
    }

    /// The copy for a document, if there is a readable one.
    pub fn read(&self, disk: &mut dyn Disk, doc: Option<&Path>) -> Option<RecoveryCopy> {
        let raw = disk.read(&self.file_for(doc)).ok()?;
        parse(&raw)
    }

    pub fn remove(&self, disk: &mut dyn Disk, doc: Option<&Path>) -> io::Result<()> {
        disk.remove(&self.file_for(doc))
    }

    /// Move the copy into `discarded/` instead of deleting it, for when the
    /// user chooses another version: nothing is ever thrown away silently.
    pub fn set_aside(
        &self,
        disk: &mut dyn Disk,
        doc: Option<&Path>,
        when: LocalTime,
    ) -> io::Result<()> {
        let from = self.file_for(doc);
        if disk.stamp(&from)?.is_none() {
            return Ok(());
        }
        let name = from.file_stem().unwrap_or_default().to_string_lossy();
        let to = self
            .dir
            .join("discarded")
            .join(format!("{name} {}.recovery", when.file_stamp()));
        disk.rename(&from, &to)
    }
}

fn parse(raw: &[u8]) -> Option<RecoveryCopy> {
    let mut parts = raw.splitn(4, |&b| b == b'\n');
    if parts.next()? != MAGIC.as_bytes() {
        return None;
    }
    let _origin = parts.next()?;
    let written = String::from_utf8_lossy(parts.next()?).into_owned();
    let bytes = parts.next().unwrap_or_default().to_vec();
    Some(RecoveryCopy { written, bytes })
}

/// FNV-1a: a small, stable hash for naming copies.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_round_trip_keeps_bytes_exactly() {
        let body = b"line one\r\nline two\n\nno final newline";
        let mut raw = format!("{MAGIC}\nC:\\x\\a.md\n2026-12-21 17:44\n").into_bytes();
        raw.extend_from_slice(body);
        let copy = parse(&raw).unwrap();
        assert_eq!(copy.written, "2026-12-21 17:44");
        assert_eq!(copy.bytes, body);
        assert!(parse(b"something else\n").is_none());
    }

    #[test]
    fn names_are_stable_and_distinct() {
        let dir = RecoveryDir::new(PathBuf::from("r"));
        let a = dir.file_for(Some(Path::new("a.md")));
        assert_eq!(a, dir.file_for(Some(Path::new("a.md"))));
        assert_ne!(a, dir.file_for(Some(Path::new("b.md"))));
        assert_eq!(
            dir.file_for(None),
            PathBuf::from("r").join("untitled.recovery")
        );
    }
}
