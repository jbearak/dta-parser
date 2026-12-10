//! Writing a file on disk so that a failed write leaves whatever was
//! there before: the file is written beside its destination under a
//! name no other file has, and renamed over it only when complete.

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::{Error, ErrorKind, Result};
use crate::writer::{write_with, Dataset, WriteOptions};

/// Write `data` to the file at `path`. The file appears whole or not at
/// all: until the write succeeds, a file already at `path` is left as it
/// was. A symbolic link at `path` is followed, so the file it points to
/// is replaced and the link kept. A destination that exists but is not
/// a regular file (a directory, a device, a pipe) is an error. A file
/// replaced keeps its permissions; a new one gets those of any new file.
pub fn write_file(path: impl AsRef<Path>, data: &Dataset, options: &WriteOptions) -> Result<()> {
    let dest = follow_links(path.as_ref())?;
    let existing = match fs::metadata(&dest) {
        Ok(m) if m.is_file() => Some(m.permissions()),
        Ok(_) => {
            return Err(Error::new(format!("{} exists and is not a regular file", dest.display())).of(ErrorKind::Invalid));
        }
        Err(_) => None,
    };
    let (file, staged) = staging_file(&dest, existing.as_ref())?;
    write_with(data, file, options)?;
    if let Some(permissions) = existing {
        fs::set_permissions(&staged.0, permissions)?;
    }
    fs::rename(&staged.0, &dest)?;
    staged.keep();
    Ok(())
}

/// `path`, or the file the chain of symbolic links at `path` leads to
/// (which need not exist yet).
fn follow_links(path: &Path) -> Result<PathBuf> {
    let mut at = path.to_path_buf();
    for _ in 0..40 {
        match fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() => {
                let target = fs::read_link(&at)?;
                at = match at.parent() {
                    Some(dir) if target.is_relative() => dir.join(target),
                    _ => target,
                };
            }
            _ => return Ok(at),
        }
    }
    Err(Error::new(format!("{}: too many levels of symbolic links", path.display())).of(ErrorKind::Io))
}

/// A new file beside `dest` that no other file had the name of (so not a
/// link someone left there), and the guard that removes it unless kept.
/// On Unix it starts readable by no one else when it will replace a file
/// (the replaced file's permissions are set at the end), and with the
/// usual permissions of a new file otherwise.
fn staging_file(dest: &Path, existing: Option<&fs::Permissions>) -> Result<(File, Staged)> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = match dest.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let base = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    for _ in 0..100 {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!(".{base}.{}-{n}.tmp", std::process::id());
        let staged = dir.join(name);
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(if existing.is_some() { 0o600 } else { 0o666 });
        }
        #[cfg(not(unix))]
        let _ = existing;
        match opts.open(&staged) {
            Ok(file) => return Ok((file, Staged(staged, false))),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(Error::new(format!("could not make a new file beside {}", dest.display())).of(ErrorKind::Io))
}

/// Removes the staging file when dropped, unless kept.
struct Staged(PathBuf, bool);

impl Staged {
    fn keep(mut self) {
        self.1 = true;
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if !self.1 {
            let _ = fs::remove_file(&self.0);
        }
    }
}
