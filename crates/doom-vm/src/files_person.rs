//! Names of files that are about a person (SPEC.md section 6.5). None may lead to the files of somebody else.

use super::{Dir, Failed, Files, Place};
use crate::doom::{doom, Doom, Res, FUEL};
use doom_code::served;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::ops::Deref;
use std::path::Path;

/// A name that leads from the files of one person to those of another.
pub(crate) const ELSEWHERE: Doom = doom("R037", "a file name for a signed-in person could mean another file");

/// Most names of one folder that are kept for the rest of a request.
const KEPT: usize = 200_000;

/// A place that a program asked for. Only `Machine::place` makes one, so nobody forgets to say whether it is about
/// a person.
#[derive(Debug, Clone)]
pub(crate) struct Spot {
    pub place: Place,
    pub person: bool,
}

impl Deref for Spot {
    type Target = Place;
    fn deref(&self) -> &Place {
        &self.place
    }
}

/// What the functions on files take.
pub(crate) trait Asked {
    fn place(&self) -> &Place;
    fn person(&self) -> bool;
    fn path(&self) -> String {
        self.place().path()
    }
}

impl Asked for Spot {
    fn place(&self) -> &Place {
        &self.place
    }
    fn person(&self) -> bool {
        self.person
    }
}

/// Tests may name a file themselves.
#[cfg(test)]
impl Asked for Place {
    fn place(&self) -> &Place {
        self
    }
    fn person(&self) -> bool {
        false
    }
}

/// Whether this part of a path can lead somewhere else than to the file or folder of exactly this name.
pub(crate) fn astray(part: &str) -> bool {
    matches!(part, "" | "." | "..")
        || served::shortened(part)
        // Windows leaves these out.
        || (cfg!(windows) && part.ends_with(['.', ' ']))
}

/// The folder above, and the last part.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// The name with large and small letters the other way round. If it has no such letters, another case of all of it.
fn turned(name: &str) -> String {
    let turn = |c: char| if c.is_ascii_lowercase() { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() };
    if name.bytes().any(|b| b.is_ascii_alphabetic()) {
        return name.chars().map(turn).collect();
    }
    let large = name.to_uppercase();
    if large == name {
        name.to_lowercase()
    } else {
        large
    }
}

/// Whether the folder tells large letters from small ones. Then a name that leads to something is spelled right. A folder
/// can do that and still take a letter with a mark for the same letter and the mark by itself, so this holds only for ASCII.
fn tells_apart(dir: &Dir, name: &str) -> bool {
    if cfg!(any(windows, target_vendor = "apple")) || !name.is_ascii() {
        return false;
    }
    let other = turned(name);
    other != name && dir.symlink_metadata(other).is_err()
}

/// Whether the system itself says that `name` in the folder at `above` is spelled like this, which costs the same in
/// a folder of any size. It is asked for another spelling: one that only repeats the question never gives this one, and
/// then, as for a link, nothing is known.
fn is_spelled(above: &Path, name: &str) -> bool {
    let other = turned(name);
    let Ok(above) = std::fs::canonicalize(above) else { return false };
    let real = above.join(name);
    let gives = |asked: &str| {
        std::fs::canonicalize(above.join(asked)).is_ok_and(|found| found.as_os_str() == real.as_os_str())
    };
    // Windows is known to look the name up, so there it can be asked for as it is. Many scripts have no other spelling.
    (other != name && gives(&other)) || (cfg!(windows) && gives(name))
}

/// A granted folder: the open one, where it is on the disk, and as it stands in the source.
#[derive(Clone, Copy)]
pub(super) struct Granted<'g> {
    pub dir: &'g Dir,
    pub at: &'g Path,
    pub name: &'g str,
}

/// What is in the folders that a request came through, as it is spelled there. Many systems find `ann` for `ANN` too,
/// and those may be two people.
#[derive(Default)]
pub(super) struct Folders {
    /// By the granted folder and the way from there.
    names: HashMap<(String, String), HashSet<OsString>>,
    /// How many names may be looked at, and how many were. Each costs one unit of fuel.
    pub allowed: u64,
    pub seen: u64,
}

impl Folders {
    /// Whether the last part of `path`, which begins at `dir`, is spelled as on the disk. For a file this is asked
    /// after the opening, so whoever makes one in between changes nothing.
    pub fn last_is_exact(&mut self, of: Granted, path: &str) -> Res<bool> {
        let (above, name) = split(path);
        // Nothing in it that could be written in another way.
        if name.bytes().all(|b| b.is_ascii() && !b.is_ascii_alphabetic()) {
            return Ok(true);
        }
        let Ok(folder) = of.dir.open_dir(if above.is_empty() { "." } else { above }) else {
            return Ok(false);
        };
        if tells_apart(&folder, name) || is_spelled(&of.at.join(above), name) {
            return Ok(true);
        }
        let key = (of.name.to_string(), above.to_string());
        // A name that is not there may be that of a file that was made since.
        if self.names.get(&key).is_some_and(|names| names.contains(OsStr::new(name))) {
            return Ok(true);
        }
        let Ok(entries) = folder.entries() else { return Ok(false) };
        let mut names = HashSet::new();
        for entry in entries {
            if self.seen >= self.allowed {
                return Err(FUEL);
            }
            self.seen += 1;
            let Ok(entry) = entry else { return Ok(false) };
            names.insert(entry.file_name());
        }
        let found = names.contains(OsStr::new(name));
        if names.len() <= KEPT {
            self.names.insert(key, names);
        }
        Ok(found)
    }

    /// Whether each folder on the way to `path` is spelled as on the disk, or not there. This is asked before the
    /// opening, because that can make a file, and no program makes a folder in between.
    pub fn way_is_exact(&mut self, of: Granted, path: &str) -> Res<bool> {
        let (above, _) = split(path);
        if above.is_empty() {
            return Ok(true);
        }
        Ok(self.way_is_exact(of, above)?
            && (of.dir.symlink_metadata(above).is_err() || self.last_is_exact(of, above)?))
    }
}

impl Files {
    /// Whether a folder, with all that lead to it, is spelled as on the disk, or not there. It counts only for one that
    /// is about a person.
    pub(super) fn folder_is_exact(&mut self, root: &Path, at: &impl Asked) -> Result<bool, Failed> {
        if !at.person() || at.place().rest.is_empty() {
            return Ok(true);
        }
        let mut folders = std::mem::take(&mut self.folders);
        let grant = &at.place().grant;
        let on_disk = root.join(grant);
        // The folder is on the way to what is in it.
        let exact = self.start(root, at.place()).and_then(|(dir, name)| {
            let of = Granted { dir, at: &on_disk, name: grant };
            Ok(folders.way_is_exact(of, &format!("{name}/"))?)
        });
        self.folders = folders;
        exact
    }

    /// Forgets what the last request saw in folders.
    pub fn forget(&mut self) {
        self.folders = Folders::default();
    }

    /// Lets the next function look at so many names, and says how many the one before did.
    pub fn allow(&mut self, names: u64) -> u64 {
        self.folders.allowed = names;
        std::mem::take(&mut self.folders.seen)
    }
}
