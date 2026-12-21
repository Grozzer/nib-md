//! File access, behind a trait so tests can make writes fail or "crash"
//! part-way through.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::time::SystemTime;

/// What a file looked like on disk, to notice changes made elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub len: u64,
    pub modified: Option<SystemTime>,
}

pub trait Disk {
    fn read(&mut self, path: &Path) -> io::Result<Vec<u8>>;

    /// The file's size and time, or `None` if it does not exist.
    fn stamp(&mut self, path: &Path) -> io::Result<Option<Stamp>>;

    /// Overwrite (or create) a user's file in place and flush it to disk. No
    /// temporary file or rename, which would cause churn in synced folders.
    fn write_in_place(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()>;

    /// Create a new file and flush it; fails if the file already exists.
    fn write_new(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()>;

    /// Replace one of the app's own files (never a user's) all at once:
    /// written to a temporary file, flushed, then renamed over the old one.
    fn write_private(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()>;

    fn remove(&mut self, path: &Path) -> io::Result<()>;

    fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()>;
}

/// The real file system.
#[derive(Debug, Default, Clone, Copy)]
pub struct RealDisk;

impl Disk for RealDisk {
    fn read(&mut self, path: &Path) -> io::Result<Vec<u8>> {
        fs::read(path)
    }

    fn stamp(&mut self, path: &Path) -> io::Result<Option<Stamp>> {
        match fs::metadata(path) {
            Ok(m) => Ok(Some(Stamp {
                len: m.len(),
                modified: m.modified().ok(),
            })),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn write_in_place(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?;
        f.write_all(bytes)?;
        f.sync_all()
    }

    fn write_new(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut f = OpenOptions::new().write(true).create_new(true).open(path)?;
        f.write_all(bytes)?;
        f.sync_all()
    }

    fn write_private(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = Path::new(&tmp);
        {
            let mut f = fs::File::create(tmp)?;
            f.write_all(bytes)?;
            f.sync_all()?;
        }
        fs::rename(tmp, path)
    }

    fn remove(&mut self, path: &Path) -> io::Result<()> {
        match fs::remove_file(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::rename(from, to)
    }
}

/// Reads real files but never writes: for `--snapshot`, which must not touch
/// anything.
#[derive(Debug, Default, Clone, Copy)]
pub struct ReadOnlyDisk;

impl Disk for ReadOnlyDisk {
    fn read(&mut self, path: &Path) -> io::Result<Vec<u8>> {
        RealDisk.read(path)
    }
    fn stamp(&mut self, path: &Path) -> io::Result<Option<Stamp>> {
        RealDisk.stamp(path)
    }
    fn write_in_place(&mut self, _: &Path, _: &[u8]) -> io::Result<()> {
        Ok(())
    }
    fn write_new(&mut self, _: &Path, _: &[u8]) -> io::Result<()> {
        Ok(())
    }
    fn write_private(&mut self, _: &Path, _: &[u8]) -> io::Result<()> {
        Ok(())
    }
    fn remove(&mut self, _: &Path) -> io::Result<()> {
        Ok(())
    }
    fn rename(&mut self, _: &Path, _: &Path) -> io::Result<()> {
        Ok(())
    }
}
