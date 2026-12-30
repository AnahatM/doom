//! File access confined to the granted roots (SPEC.md section 8).
//!
//! Every path is opened from a directory that is already open, by a library that refuses to leave
//! it. Nothing is checked by name first and opened later, so no other process can swap a file for a
//! link in between.

use crate::doom::{doom, Doom, Res, TEXT_LIMIT};
use cap_std::ambient_authority;
use cap_std::fs::{Dir, File, OpenOptions};
use doom_code::{limits, Place};
use std::collections::BTreeMap;
use std::io::{self, ErrorKind, Read, Write};
use std::path::Path;

pub(crate) const ESCAPE: Doom = doom("R021", "path escapes the granted roots");
const UNREADABLE: Doom = doom("R050", "file could not be read");
const UNWRITABLE: Doom = doom("R050", "file could not be written");
const FILE_LIMIT: Doom = doom("R012", "file size limit exceeded");

/// The directories in use, each opened once and kept open.
#[derive(Default)]
pub(crate) struct Files {
    root: Option<Dir>,
    grants: BTreeMap<String, Dir>,
}

/// `cap-std` reports an attempt to leave a directory as a refusal that no system call made.
fn reason(e: &io::Error, other: Doom) -> Doom {
    if e.kind() == ErrorKind::PermissionDenied && e.raw_os_error().is_none() {
        ESCAPE
    } else {
        other
    }
}

/// Why there is no file to work with.
enum Failed {
    /// The directory given by `--root` cannot be used.
    Root,
    Refused(io::Error),
    /// A folder, or something that is neither.
    NoFile,
}

impl Failed {
    fn doom(&self, other: Doom) -> Doom {
        match self {
            Failed::Root => doom("R050", "root directory is not accessible"),
            Failed::Refused(e) => reason(e, other),
            Failed::NoFile => other,
        }
    }

    /// Whether there is no file of this name, as when somebody typed a wrong address.
    fn missing(&self) -> bool {
        use ErrorKind::{InvalidFilename, IsADirectory, NotADirectory, NotFound};
        match self {
            Failed::Root => false,
            Failed::Refused(e) => {
                matches!(e.kind(), NotFound | NotADirectory | IsADirectory | InvalidFilename)
            }
            Failed::NoFile => true,
        }
    }
}

impl Files {
    fn open(&mut self, root: &Path, at: &Place, how: &mut OpenOptions) -> Result<File, Failed> {
        let root = match &mut self.root {
            Some(dir) => dir,
            empty => {
                empty.insert(Dir::open_ambient_dir(root, ambient_authority()).map_err(|_| Failed::Root)?)
            }
        };
        // Opening a pipe would otherwise wait for its other end. Files are not affected.
        how._cap_fs_ext_nonblock(true);
        let (dir, name) = if at.rest.is_empty() {
            // The grant itself: a single file.
            (&*root, &at.grant)
        } else if at.grant.is_empty() {
            (&*root, &at.rest)
        } else {
            if !self.grants.contains_key(&at.grant) {
                let dir = root.open_dir(&at.grant).map_err(Failed::Refused)?;
                self.grants.insert(at.grant.clone(), dir);
            }
            (self.grants.get(&at.grant).ok_or(Failed::NoFile)?, &at.rest)
        };
        let file = dir.open_with(name, how).map_err(|e| match dir.metadata(name) {
            // Windows says only that access to a folder is denied.
            Ok(found) if found.is_dir() => Failed::NoFile,
            _ => Failed::Refused(e),
        })?;
        // Asked of the open file, not of its name.
        if file.metadata().is_ok_and(|m| m.is_file()) {
            Ok(file)
        } else {
            Err(Failed::NoFile)
        }
    }

    /// Reads a regular file as UTF-8, replacing invalid bytes.
    pub fn read(&mut self, root: &Path, at: &Place) -> Res<String> {
        let file = self.open(root, at, OpenOptions::new().read(true)).map_err(|e| e.doom(UNREADABLE))?;
        // A scalar value takes at most four bytes, so anything longer is over the limit.
        let most = limits::TEXT * 4;
        let mut bytes = Vec::new();
        file.take(most as u64 + 1).read_to_end(&mut bytes).map_err(|_| UNREADABLE)?;
        if bytes.len() > most {
            return Err(TEXT_LIMIT);
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Opens a regular file to be sent, and says how long it is. `None` if there is none of this name.
    pub fn find(&mut self, root: &Path, at: &Place) -> Res<Option<(File, usize)>> {
        let file = match self.open(root, at, OpenOptions::new().read(true)) {
            Ok(file) => file,
            Err(e) if e.missing() => return Ok(None),
            Err(e) => return Err(e.doom(UNREADABLE)),
        };
        let size = file.metadata().map_err(|_| UNREADABLE)?.len();
        let size = usize::try_from(size).ok().filter(|n| *n <= limits::FILE).ok_or(FILE_LIMIT)?;
        Ok(Some((file, size)))
    }

    /// Reads such a file as it is. It may have grown since it was opened.
    pub fn bytes(file: File, size: usize) -> Res<Vec<u8>> {
        let mut bytes = Vec::with_capacity(size);
        file.take(limits::FILE as u64 + 1).read_to_end(&mut bytes).map_err(|_| UNREADABLE)?;
        if bytes.len() > limits::FILE {
            return Err(FILE_LIMIT);
        }
        Ok(bytes)
    }

    /// Replaces the contents of a regular file, creating it if needed.
    pub fn write(&mut self, root: &Path, at: &Place, data: &str) -> Res<()> {
        let mut file = self
            .open(root, at, OpenOptions::new().write(true).create(true))
            .map_err(|e| e.doom(UNWRITABLE))?;
        file.set_len(0).and_then(|()| file.write_all(data.as_bytes())).map_err(|_| UNWRITABLE)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::tests::{link_dir, Dir as Temp};
    use std::fs;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    /// Another process swaps a directory for a link as fast as it can while Doom uses it.
    #[test]
    fn a_link_put_in_place_during_access_is_never_followed() {
        let dir = Temp::new("race");
        let data = dir.0.join("data");
        let outside = dir.0.join("outside");
        for (at, text) in [(&outside, "private"), (&data.join("sub"), "inside")] {
            fs::create_dir_all(at).unwrap();
            fs::write(at.join("f"), text).unwrap();
        }
        link_dir(&outside, &data.join("link"));
        let at = Place { grant: "data".into(), rest: "sub/f".into() };
        let stop = AtomicBool::new(false);
        let (mut good, mut refused, mut wrong) = (0, 0, Vec::new());
        std::thread::scope(|s| {
            s.spawn(|| {
                let done = || stop.load(Ordering::Relaxed);
                let swap =
                    |a: &str, b: &str| while fs::rename(data.join(a), data.join(b)).is_err() && !done() {};
                while !done() {
                    swap("sub", "held");
                    swap("link", "sub");
                    swap("sub", "link");
                    swap("held", "sub");
                }
            });
            let mut files = Files::default();
            let started = Instant::now();
            // At least this long, and on a busy computer until both have been seen.
            while started.elapsed() < Duration::from_millis(1500)
                || ((good == 0 || refused == 0) && started.elapsed() < Duration::from_secs(20))
            {
                match files.read(&dir.0, &at) {
                    Ok(t) if t == "inside" => good += 1,
                    Ok(t) => wrong.push(t),
                    Err(d) if d.code == "R021" => refused += 1,
                    Err(_) => {}
                }
                let _ = files.write(&dir.0, &at, "inside");
            }
            stop.store(true, Ordering::Relaxed);
        });
        assert_eq!(wrong, [""; 0]);
        assert!(good > 0 && refused > 0, "the swap was never seen: {good} read, {refused} refused");
        assert_eq!(fs::read_to_string(outside.join("f")).unwrap(), "private");
    }
}
