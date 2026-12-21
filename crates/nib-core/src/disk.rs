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

    /// The names, kinds and times in a folder. Only reads the folder itself,
    /// never file contents (which would download online-only OneDrive files).
    fn list_dir(&mut self, dir: &Path) -> io::Result<Vec<DirEntry>>;

    /// Make a new folder; fails if it exists.
    fn create_dir(&mut self, path: &Path) -> io::Result<()>;

    /// Move to the Recycle Bin (or Trash). Never deletes permanently.
    fn trash(&mut self, path: &Path) -> io::Result<()>;
}

/// One entry in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    /// A symbolic link or junction (never followed).
    pub is_link: bool,
    pub modified: Option<SystemTime>,
}

fn real_list_dir(dir: &Path) -> io::Result<Vec<DirEntry>> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir)? {
        let Ok(e) = e else { continue };
        // DirEntry::file_type and ::metadata do not follow links, and on
        // Windows they come from the folder listing itself. On Windows,
        // is_symlink is also true for junctions ("name surrogate" reparse
        // points) but not for OneDrive's online-only files and folders.
        let Ok(ft) = e.file_type() else { continue };
        let modified = e.metadata().ok().and_then(|m| m.modified().ok());
        out.push(DirEntry {
            name: e.file_name().to_string_lossy().into_owned(),
            is_dir: ft.is_dir(),
            is_link: ft.is_symlink(),
            modified,
        });
    }
    Ok(out)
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

    fn list_dir(&mut self, dir: &Path) -> io::Result<Vec<DirEntry>> {
        real_list_dir(dir)
    }

    fn create_dir(&mut self, path: &Path) -> io::Result<()> {
        fs::create_dir(path)
    }

    fn trash(&mut self, path: &Path) -> io::Result<()> {
        trash::delete(path).map_err(|e| io::Error::other(e.to_string()))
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
    fn list_dir(&mut self, dir: &Path) -> io::Result<Vec<DirEntry>> {
        real_list_dir(dir)
    }
    fn create_dir(&mut self, _: &Path) -> io::Result<()> {
        Ok(())
    }
    fn trash(&mut self, _: &Path) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("nib-disk-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn listing_reports_kinds_and_times() {
        let d = temp("list");
        fs::write(d.join("a.md"), "x").unwrap();
        fs::create_dir(d.join("sub")).unwrap();
        let mut list = RealDisk.list_dir(&d).unwrap();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(list.len(), 2);
        assert!(!list[0].is_dir && list[0].modified.is_some());
        assert!(list[1].is_dir && !list[1].is_link);
        fs::remove_dir_all(&d).unwrap();
    }

    /// Junctions need no special rights to make on Windows.
    #[cfg(windows)]
    #[test]
    fn junctions_count_as_links() {
        let d = temp("junction");
        fs::create_dir(d.join("real")).unwrap();
        let ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(d.join("link"))
            .arg(d.join("real"))
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "could not make a junction");
        let list = RealDisk.list_dir(&d).unwrap();
        let link = list.iter().find(|e| e.name == "link").unwrap();
        let real = list.iter().find(|e| e.name == "real").unwrap();
        assert!(link.is_link, "{link:?}");
        assert!(!real.is_link);
        fs::remove_dir(d.join("link")).unwrap();
        fs::remove_dir_all(&d).unwrap();
    }
}
