//! `doom icons` (SPEC.md section 2.13): the file manager of this user shows the files of Doom with their icons.
//!
//! The pictures come from docs/assets/draw.py. What opens a file stays as it is.

#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(all(unix, not(target_os = "macos")))]
use linux as system;
#[cfg(windows)]
use windows as system;

use crate::{say, tell, REFUSED};

/// What was done.
#[derive(Default)]
struct Done {
    changed: bool,
    /// What the user should know, a line each.
    notes: Vec<String>,
}

/// The computers that need an application for this, or that nobody has described yet.
#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
mod system {
    pub(super) const SHOWN: &str = "";

    fn nothing() -> Result<super::Done, String> {
        let why = "Finder shows icons only for files of an application, and Doom is a command. Editors show them: doom guide editors";
        Ok(super::Done { changed: false, notes: vec![why.into()] })
    }

    pub(super) fn add() -> Result<super::Done, String> {
        nothing()
    }

    pub(super) fn remove() -> Result<super::Done, String> {
        nothing()
    }
}

pub(crate) fn run(remove: bool) -> u8 {
    match if remove { system::remove() } else { system::add() } {
        Ok(Done { changed, notes }) => {
            match (changed, remove) {
                (true, false) => tell(system::SHOWN),
                (true, true) => tell("the icons of Doom are removed"),
                (false, _) if !notes.is_empty() => {}
                (false, false) => tell("the icons of Doom are there already"),
                (false, true) => tell("there were no icons of Doom to remove"),
            }
            notes.iter().for_each(tell);
            0
        }
        Err(why) => {
            say(format_args!("error: {why}"));
            REFUSED
        }
    }
}

/// Writes a file unless it has this content already. Answers whether it wrote.
#[cfg(any(windows, all(unix, not(target_os = "macos"))))]
fn put(path: &std::path::Path, content: &[u8]) -> Result<bool, String> {
    if std::fs::read(path).is_ok_and(|there| there == content) {
        return Ok(false);
    }
    let folder = path.parent().unwrap_or(path);
    let written = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(path, content));
    written.map(|()| true).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Removes a file, and its folder and the one above if nothing else is in them. Answers whether the file was there.
#[cfg(any(windows, all(unix, not(target_os = "macos"))))]
fn take(path: &std::path::Path) -> Result<bool, String> {
    match std::fs::remove_file(path) {
        Ok(()) => {
            // A folder that is not empty stays, because the system refuses to remove it.
            let _ = path.ancestors().skip(1).take(2).try_for_each(std::fs::remove_dir);
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("cannot remove {}: {e}", path.display())),
    }
}
