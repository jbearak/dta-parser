//! Writing a file on disk so that a failed write leaves whatever was
//! there before: the file is written beside its destination under a
//! name no other file has, and renamed over it only when complete.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::{Error, ErrorKind, Result};
use crate::writer::{write_with, Dataset, WriteOptions};

/// Write `data` to the file at `path`. The file appears whole or not at
/// all: until the write succeeds, a file already at `path` is left as it
/// was. A symbolic link at `path` is followed, so the file it points to
/// is replaced and the link kept. A file replaced keeps its permissions;
/// a new one gets those of any new file.
///
/// Two cases are written in place instead, opened only once the data has
/// passed the writer's checks (so a dataset that cannot be written leaves
/// them alone): a destination that is not a regular file, such as
/// `/dev/null` or a pipe, and a file in a directory where no other file
/// can be made. A directory is an error.
pub fn write_file(path: impl AsRef<Path>, data: &Dataset, options: &WriteOptions) -> Result<()> {
    let dest = follow_links(path.as_ref())?;
    let existing = match fs::metadata(&dest) {
        Ok(m) if m.is_dir() => {
            return Err(Error::new(format!("{} is a directory", dest.display())).of(ErrorKind::Invalid));
        }
        Ok(m) if !m.is_file() => return write_with(data, InPlace::new(&dest, false), options),
        Ok(m) => {
            // A file one may not write stays an error, as when it was
            // opened for writing, though the directory may take a new one.
            OpenOptions::new().write(true).open(&dest)?;
            Some(m.permissions())
        }
        Err(_) => None,
    };
    let (file, staged) = match staging_file(&dest, existing.as_ref()) {
        Ok(made) => made,
        Err(e) if existing.is_some() && e.kind() == io::ErrorKind::PermissionDenied => {
            return write_with(data, InPlace::new(&dest, true), options);
        }
        Err(e) => return Err(e.into()),
    };
    write_with(data, &file, options)?;
    // On the open file, not its path: another name could be put there.
    if let Some(permissions) = existing {
        file.set_permissions(permissions)?;
    }
    drop(file);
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
fn staging_file(dest: &Path, existing: Option<&fs::Permissions>) -> io::Result<(File, Staged)> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = match dest.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    for _ in 0..100 {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        // Short, so it fits wherever the destination's own name does.
        let name = format!(".dta-{}-{n}.tmp", std::process::id());
        // Never the destination's own name, in any case.
        if dest.file_name().is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case(&name)) {
            continue;
        }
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
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("could not make a new file beside {}", dest.display())))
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

/// The destination itself, opened (and with `truncate`, emptied) at the
/// first byte written: the writer checks the data before it writes any.
struct InPlace<'a> {
    path: &'a Path,
    truncate: bool,
    file: Option<File>,
}

impl<'a> InPlace<'a> {
    fn new(path: &'a Path, truncate: bool) -> Self {
        InPlace { path, truncate, file: None }
    }

    fn file(&mut self) -> io::Result<&mut File> {
        if self.file.is_none() {
            self.file = Some(OpenOptions::new().write(true).truncate(self.truncate).open(self.path)?);
        }
        Ok(self.file.as_mut().expect("opened"))
    }
}

impl Write for InPlace<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.file()?.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.file.as_mut() {
            Some(f) => f.flush(),
            None => Ok(()),
        }
    }
}
