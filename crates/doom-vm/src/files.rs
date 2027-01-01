//! File access confined to the granted roots (SPEC.md section 8).
//!
//! Every path is opened from a directory that is already open, by a library that refuses to leave
//! it. Nothing is checked by name first and opened later, so no other process can swap a file for a
//! link in between.

#[path = "files_library.rs"]
mod library;
#[path = "files_marks.rs"]
mod marks;
#[path = "files_person.rs"]
mod person;

use crate::doom::{doom, Doom, Res, TEXT_LIMIT};
use cap_std::ambient_authority;
use cap_std::fs::{Dir, File, OpenOptions};
use doom_code::{limits, Place};
use std::collections::BTreeMap;
use std::io::{self, ErrorKind, Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use person::Granted;
pub(crate) use person::{astray, Asked, Spot, ELSEWHERE};

pub(crate) const ESCAPE: Doom = doom("R021", "path escapes the granted roots");
const UNREADABLE: Doom = doom("R050", "file could not be read");
const UNWRITABLE: Doom = doom("R050", "file could not be written");
/// Nothing here makes a folder, so this is the usual reason that a new program cannot write.
const NO_FOLDER: Doom = doom("R050", "file could not be written, because its folder is not there");
const FILE_LIMIT: Doom = doom("R012", "file size limit exceeded");

/// The places in large files that are remembered, for all machines of one process.
pub(crate) type Marks = Arc<Mutex<Vec<marks::Mark>>>;

/// The directories in use, each opened once and kept open.
#[derive(Default)]
pub(crate) struct Files {
    root: Option<Dir>,
    grants: BTreeMap<String, Dir>,
    /// What the current request saw on the way to files that are about a person.
    folders: person::Folders,
    /// How far `fs.lines` came, so that it can read on from there.
    marks: Marks,
    /// The file with the sessions, which has no other name either.
    #[cfg(unix)]
    apart: Option<(u64, u64)>,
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
    /// The file has another name, or the search for its name used up the budget.
    Stopped(Doom),
}

impl From<Doom> for Failed {
    fn from(d: Doom) -> Failed {
        Failed::Stopped(d)
    }
}

/// How a file is opened.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Read,
    Write,
    Append,
    /// Made, and there must be none.
    New,
}

impl How {
    /// `make` says that a file is made if there is none.
    fn options(self, make: bool) -> OpenOptions {
        let mut how = OpenOptions::new();
        how.read(self == How::Read).write(self != How::Read).append(self == How::Append);
        how.create(make).create_new(self == How::New);
        // Opening a pipe would otherwise wait for its other end. Files are not affected.
        how._cap_fs_ext_nonblock(true);
        how
    }
}

impl Failed {
    fn doom(&self, other: Doom) -> Doom {
        match self {
            Failed::Root => doom("R050", "root directory is not accessible"),
            Failed::Refused(e) => reason(e, other),
            Failed::NoFile => other,
            Failed::Stopped(why) => *why,
        }
    }

    /// Why there is no file to write into.
    fn unwritable(&self) -> Doom {
        match self {
            Failed::Refused(e) if e.kind() == ErrorKind::NotFound => NO_FOLDER,
            _ => self.doom(UNWRITABLE),
        }
    }

    /// Whether there is no file of this name, as when somebody typed a wrong address.
    fn missing(&self) -> bool {
        use ErrorKind::{InvalidFilename, IsADirectory, NotADirectory, NotFound};
        match self {
            Failed::Root | Failed::Stopped(_) => false,
            Failed::Refused(e) => {
                matches!(e.kind(), NotFound | NotADirectory | IsADirectory | InvalidFilename)
            }
            Failed::NoFile => true,
        }
    }
}

impl Files {
    pub fn with(marks: Marks) -> Files {
        Files { marks, ..Files::default() }
    }

    /// Refuses to open this file, by whatever name or link. Windows does that itself, because the file was
    /// opened for one user only.
    pub fn keep_away_from(&mut self, file: &std::fs::File) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            self.apart = file.metadata().ok().map(|m| (m.dev(), m.ino()));
        }
        let _ = file;
    }

    /// The open directory in which a place is looked for, and the name that it has there.
    fn start<'f>(&'f mut self, root: &Path, at: &'f Place) -> Result<(&'f Dir, &'f str), Failed> {
        let root = match &mut self.root {
            Some(dir) => dir,
            empty => {
                empty.insert(Dir::open_ambient_dir(root, ambient_authority()).map_err(|_| Failed::Root)?)
            }
        };
        if at.rest.is_empty() {
            // The grant itself, such as a single file.
            return Ok((root, &at.grant));
        }
        if at.grant.is_empty() {
            return Ok((root, &at.rest));
        }
        if !self.grants.contains_key(&at.grant) {
            let dir = root.open_dir(&at.grant).map_err(Failed::Refused)?;
            self.grants.insert(at.grant.clone(), dir);
        }
        Ok((self.grants.get(&at.grant).ok_or(Failed::NoFile)?, &at.rest))
    }

    /// Opens a file. To write or append makes one if there is none.
    fn open(&mut self, root: &Path, at: &impl Asked, how: How) -> Result<File, Failed> {
        let mut folders = std::mem::take(&mut self.folders);
        let makes = matches!(how, How::Write | How::Append);
        // A file about a person is made only if there is none by any spelling of its name.
        let mut opened = self.opened(root, at, how.options(makes && !at.person()), how, &mut folders);
        if makes
            && at.person()
            && matches!(&opened, Err(Failed::Refused(e)) if e.kind() == ErrorKind::NotFound)
        {
            opened = self.opened(root, at, How::New.options(false), How::New, &mut folders);
        }
        self.folders = folders;
        opened
    }

    fn opened(
        &mut self,
        root: &Path,
        at: &impl Asked,
        options: OpenOptions,
        how: How,
        folders: &mut person::Folders,
    ) -> Result<File, Failed> {
        #[cfg(unix)]
        let apart = self.apart;
        let (dir, name) = self.start(root, at.place())?;
        // The grant itself stands in the source.
        let person = at.person() && !at.place().rest.is_empty();
        let grant = &at.place().grant;
        let on_disk = root.join(grant);
        let of = Granted { dir, at: &on_disk, name: grant };
        if person && !folders.way_is_exact(of, name)? {
            return Err(ELSEWHERE.into());
        }
        let file = dir.open_with(name, &options).map_err(|e| match dir.metadata(name) {
            // Windows says only that access to a folder is denied.
            Ok(found) if found.is_dir() => Failed::NoFile,
            _ => Failed::Refused(e),
        })?;
        // Asked of the open file, not of its name.
        let found = file.metadata().map_err(|_| Failed::NoFile)?;
        #[cfg(unix)]
        {
            use cap_std::fs::MetadataExt;
            if apart == Some((found.dev(), found.ino())) {
                return Err(Failed::Refused(ErrorKind::PermissionDenied.into()));
            }
        }
        if !found.is_file() {
            Err(Failed::NoFile)
        } else if person && how != How::New && !folders.last_is_exact(of, name)? {
            Err(ELSEWHERE.into())
        } else {
            Ok(file)
        }
    }

    /// Reads a regular file as UTF-8, replacing invalid bytes.
    pub fn read(&mut self, root: &Path, at: &impl Asked) -> Res<String> {
        let file = self.open(root, at, How::Read).map_err(|e| e.doom(UNREADABLE))?;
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
    pub fn find(&mut self, root: &Path, at: &impl Asked) -> Res<Option<(File, usize)>> {
        let file = match self.open(root, at, How::Read) {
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
    pub fn write(&mut self, root: &Path, at: &impl Asked, data: &str) -> Res<()> {
        let mut file = self.open(root, at, How::Write).map_err(|e| e.unwritable())?;
        self.forget_marks();
        file.set_len(0).and_then(|()| file.write_all(data.as_bytes())).map_err(|_| UNWRITABLE)
    }

    /// Makes a new file with these contents. Says whether it did, because what is there stays as it is.
    pub fn create(&mut self, root: &Path, at: &impl Asked, data: &[u8]) -> Res<bool> {
        self.forget_marks();
        let mut file = match self.open(root, at, How::New) {
            Ok(file) => file,
            Err(Failed::Refused(e)) if e.kind() == ErrorKind::AlreadyExists => return Ok(false),
            // A folder has this name.
            Err(Failed::NoFile) => return Ok(false),
            Err(e) => return Err(e.unwritable()),
        };
        if file.write_all(data).is_ok() {
            return Ok(true);
        }
        // Such as a full disk. Half a file is of no use.
        drop(file);
        self.remove(root, at.place());
        Err(UNWRITABLE)
    }

    /// Removes a file that this program made. Says whether it is gone.
    pub fn remove(&mut self, root: &Path, at: &Place) -> bool {
        self.forget_marks();
        self.start(root, at).is_ok_and(|(dir, name)| dir.remove_file(name).is_ok())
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

    #[test]
    fn a_link_put_in_place_during_access_is_never_followed() {
        let (good, refused) = raced("race", false);
        assert!(good > 0 && refused > 0, "the swap was never seen: {good} read, {refused} refused");
    }

    /// The same while Doom asks how the name is spelled. That holds up the swaps, so it may be too seldom to see one.
    #[test]
    fn nor_is_one_on_the_way_to_a_file_of_a_person() {
        raced("race-person", true);
    }

    /// Another process swaps a directory for a link as fast as it can while Doom uses it. Says how often the file was
    /// read, and how often that was refused.
    fn raced(name: &str, person: bool) -> (u32, u32) {
        let dir = Temp::new(name);
        let data = dir.0.join("data");
        let outside = dir.0.join("outside");
        for (at, text) in [(&outside, "private"), (&data.join("sub"), "inside")] {
            fs::create_dir_all(at).unwrap();
            fs::write(at.join("f"), text).unwrap();
        }
        link_dir(&outside, &data.join("link"));
        let at = Spot { place: Place { grant: "data".into(), rest: "sub/f".into() }, person };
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
            files.allow(u64::MAX);
            let started = Instant::now();
            // At least this long, and on a busy computer until both have been seen.
            while started.elapsed() < Duration::from_millis(1500)
                || (!person && (good == 0 || refused == 0) && started.elapsed() < Duration::from_secs(20))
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
        assert_eq!(fs::read_to_string(outside.join("f")).unwrap(), "private");
        (good, refused)
    }
}
