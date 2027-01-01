//! The folder in which the tests of an agent write, inside of the one for temporary files.
//!
//! A server that is killed cannot remove its folder. So each keeps a file in it locked for as long as it runs, and
//! the next one removes the folders whose file is not locked any more.

use crate::confined::regular;
use crate::temporary;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

const NAME: &str = "doom-mcp";
const LOCK: &str = "server.lock";
/// What the file holds once it is locked. Without it, a folder may have been made just now, or by somebody else.
const OURS: &[u8] = b"doom mcp keeps this file locked while it runs\n";
/// After this time, nobody is still making a folder in which there is nothing yet.
const MAKING: Duration = Duration::from_secs(3_600);
/// How long to wait before the next try to remove what is in use.
const PAUSE: Duration = Duration::from_millis(50);

struct Folder {
    path: PathBuf,
    /// The lock ends with the process, however that ends.
    lock: File,
}

/// Made when the first test needs it.
#[derive(Default)]
pub(super) struct Scratch(Mutex<Option<Folder>>);

/// A new folder that nobody else on this computer can look into.
#[cfg(unix)]
fn private(path: &Path) -> io::Result<()> {
    std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700).create(path)
}

/// On Windows the folder for temporary files belongs to one user.
#[cfg(not(unix))]
fn private(path: &Path) -> io::Result<()> {
    fs::create_dir(path)
}

impl Folder {
    fn new(within: &Path) -> io::Result<Folder> {
        let path = within.join(temporary(NAME)?);
        private(&path)?;
        let mut lock = File::create_new(path.join(LOCK))?;
        lock.lock()?;
        lock.write_all(OURS)?;
        Ok(Folder { path, lock })
    }
}

impl Scratch {
    /// A new folder for one call.
    pub fn folder(&self) -> io::Result<PathBuf> {
        let mut own = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let own = match &*own {
            Some(folder) => folder,
            None => own.insert(Folder::new(&std::env::temp_dir())?),
        };
        let path = own.path.join(temporary("call")?);
        private(&path)?;
        Ok(path)
    }

    /// Removes everything. No call may run any more.
    pub fn end(&self) {
        if let Some(Folder { path, lock }) = self.0.lock().unwrap_or_else(PoisonError::into_inner).take() {
            // Windows does not remove a file that is open.
            drop(lock);
            remove(&path);
        }
    }
}

/// Removes a folder, and says whether nothing is left. Another server can do the same at this moment. The lock goes
/// last, and only if everything else is gone: without it, no other server would know the folder and go on.
fn remove(folder: &Path) -> bool {
    let mut all = true;
    for entry in fs::read_dir(folder).into_iter().flatten().flatten().filter(|e| e.file_name() != LOCK) {
        // Neither of them follows a link.
        let folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        let gone = if folder { fs::remove_dir_all(entry.path()) } else { fs::remove_file(entry.path()) };
        all &= gone.is_ok() || !entry.path().exists();
    }
    if all {
        // There may be none, if the server was killed before it made one.
        let _ = fs::remove_file(folder.join(LOCK));
    }
    let _ = fs::remove_dir(folder);
    !folder.exists()
}

/// Whether a folder has a name that only this module gives.
fn named(name: &str) -> bool {
    let digits = name.strip_prefix(NAME).and_then(|rest| rest.strip_prefix('-'));
    digits
        .is_some_and(|d| d.len() == 32 && d.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

/// Whether the server that made this folder has ended.
fn left_behind(folder: &Path, now: SystemTime) -> bool {
    let lock = folder.join(LOCK);
    // A server that is killed while it makes its folder leaves it empty, or with an empty lock.
    let empty = fs::read_dir(folder).is_ok_and(|mut all| all.all(|e| e.is_ok_and(|e| e.file_name() == LOCK)));
    let made = fs::metadata(folder).and_then(|m| m.modified());
    let old = made.is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age >= MAKING));
    let begun = empty && old;
    if begun && !lock.exists() {
        return true;
    }
    let opened = regular(&lock).then(|| File::open(&lock)).and_then(Result::ok);
    let Some(lock) = opened.filter(|lock| lock.try_lock().is_ok()) else { return false };
    let mut text = Vec::new();
    (&lock).take(OURS.len() as u64 + 1).read_to_end(&mut text).is_ok()
        && (text == OURS || begun && text.is_empty())
}

/// Removes the folders of servers that were killed. The calls of these end by themselves, but only soon after,
/// and what they have open cannot be removed before.
pub(super) fn clear(patience: Duration) {
    let until = Instant::now() + patience;
    while !cleared(&std::env::temp_dir(), SystemTime::now()) && Instant::now() < until {
        std::thread::sleep(PAUSE);
    }
}

/// Tries it once, and says whether none is left.
fn cleared(within: &Path, now: SystemTime) -> bool {
    let mut all = true;
    for entry in fs::read_dir(within).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_str().is_some_and(named);
        // A link is no folder here.
        if ours && entry.file_type().is_ok_and(|kind| kind.is_dir()) && left_behind(&entry.path(), now) {
            all &= remove(&entry.path());
        }
    }
    all
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A folder for one test. In the one for temporary files, other runs would find what a test makes.
    struct Own(PathBuf);

    impl Own {
        fn new() -> Own {
            let path = std::env::temp_dir().join(temporary("doom-scratch-test").unwrap());
            fs::create_dir(&path).unwrap();
            Own(path)
        }
    }

    impl Drop for Own {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn only_what_a_dead_server_left_is_removed() {
        let own = Own::new();
        let alive = Scratch(Mutex::new(Some(Folder::new(&own.0).unwrap())));
        let call = alive.folder().unwrap();
        fs::write(call.join("x"), "x").unwrap();
        let make = |lock: Option<&[u8]>| {
            let path = own.0.join(temporary(NAME).unwrap());
            fs::create_dir_all(path.join("call/deep")).unwrap();
            if let Some(text) = lock {
                fs::write(path.join(LOCK), text).unwrap();
            }
            path
        };
        let (dead, strange, begun) = (make(Some(OURS)), make(None), make(Some(b"")));
        let other = own.0.join(format!("{NAME}-notes"));
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join(LOCK), OURS).unwrap();
        assert!(cleared(&own.0, SystemTime::now()));
        assert!(!dead.exists() && call.join("x").exists());
        assert!(strange.exists() && begun.exists() && other.exists());
        let folder = call.parent().unwrap().to_path_buf();
        alive.end();
        assert!(!folder.exists());
        for made in [strange, begun, other] {
            fs::remove_dir_all(made).unwrap();
        }
    }

    /// A server can be killed at any moment, also while it makes its folder.
    #[test]
    fn a_folder_that_was_only_begun_goes_later() {
        let own = Own::new();
        let make = |lock: bool| {
            let path = own.0.join(temporary(NAME).unwrap());
            fs::create_dir(&path).unwrap();
            if lock {
                fs::write(path.join(LOCK), b"").unwrap();
            }
            path
        };
        for path in [make(false), make(true)] {
            let now = SystemTime::now();
            assert!(!left_behind(&path, now) && left_behind(&path, now + 2 * MAKING));
            assert!(remove(&path) && !path.exists());
        }
        let strange = make(true);
        fs::write(strange.join("x"), "x").unwrap();
        assert!(!left_behind(&strange, SystemTime::now() + 2 * MAKING));
        fs::remove_dir_all(strange).unwrap();
    }

    /// What is in use stays, and so does the lock, by which the next server knows the folder.
    #[cfg(windows)]
    #[test]
    fn a_folder_in_use_goes_when_it_can() {
        use std::os::windows::fs::OpenOptionsExt;
        let own = Own::new();
        let path = own.0.join(temporary(NAME).unwrap());
        fs::create_dir_all(path.join("call")).unwrap();
        fs::write(path.join(LOCK), OURS).unwrap();
        // As a program has it that lets nobody remove it.
        let open =
            File::options().write(true).create_new(true).share_mode(0).open(path.join("call/x")).unwrap();
        assert!(!remove(&path) && left_behind(&path, SystemTime::now()));
        drop(open);
        assert!(remove(&path) && !path.exists());
    }

    /// Several servers begin at once and find the same folders. None of these is left, and those of the living stay.
    #[test]
    fn servers_that_meet_leave_nothing_but_their_own() {
        let own = Own::new();
        let alive: Vec<Folder> = (0..4).map(|_| Folder::new(&own.0).unwrap()).collect();
        for _ in 0..40 {
            let dead: Vec<PathBuf> = (0..4).map(|_| Folder::new(&own.0).unwrap().path).collect();
            dead.iter().for_each(|d| fs::write(d.join("x"), "x").unwrap());
            std::thread::scope(|s| {
                for _ in 0..4 {
                    s.spawn(|| {
                        while !cleared(&own.0, SystemTime::now()) {
                            std::thread::sleep(PAUSE);
                        }
                    });
                }
            });
            assert!(dead.iter().all(|d| !d.exists()));
            assert!(alive.iter().all(|a| a.path.join(LOCK).exists()));
        }
    }
}
