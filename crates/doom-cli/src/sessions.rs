//! The file in which a server keeps its sessions (SPEC.md section 14.3): who may read it, and that only one
//! server uses it. What is in it is the business of the runtime.

use crate::keys::{create_private, is_private};
use crate::shown::Shown;
use doom_vm::SessionFile;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::Arc;

/// Opens the file, or makes a new one that only this user can read.
pub(crate) fn open(path: &Path) -> Result<SessionFile, String> {
    let wrong = |why: &str| format!("cannot keep the sessions in {}: {why}", path.shown());
    let file = match create_private(path) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => existing(path),
        made => made,
    };
    let file = file.map_err(|e| wrong(&if in_use(&e) { IN_USE.into() } else { e.to_string() }))?;
    match file.try_lock() {
        Ok(()) => Ok(SessionFile { file: Arc::new(file), path: path.into() }),
        Err(TryLockError::WouldBlock) => Err(wrong(IN_USE)),
        Err(TryLockError::Error(e)) => Err(wrong(&e.to_string())),
    }
}

const IN_USE: &str = "another server uses this file";

/// Windows refuses to open a file that somebody has for themselves, with the code of a sharing violation.
fn in_use(e: &io::Error) -> bool {
    cfg!(windows) && e.raw_os_error() == Some(32)
}

fn existing(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    let file = options.open(path)?;
    if file.metadata()?.is_file() && is_private(path, &file)? {
        Ok(file)
    } else {
        // Its rights are not corrected here, because it may be the file of somebody else.
        Err(io::Error::other("others can read this file; delete it, or let only this user read it"))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_file_for_one_user_and_one_server() {
        let dir = std::env::temp_dir().join(format!("doom-sessions-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sessions");
        let first = open(&path).unwrap();
        assert!(open(&path).unwrap_err().contains("another server"));
        drop(first);
        open(&path).unwrap();
        // One that inherits the rights of its folder, or is open to a group.
        let other = dir.join("other");
        std::fs::write(&other, "x").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&other, std::os::unix::fs::PermissionsExt::from_mode(0o640)).unwrap();
        assert!(open(&other).unwrap_err().contains("others can read"));
        assert_eq!(std::fs::read(&other).unwrap(), b"x");
        assert!(open(&dir).is_err() && open(&dir.join("none/sessions")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
