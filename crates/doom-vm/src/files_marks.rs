//! Where a line begins, for whoever reads on in a large file (SPEC.md section 14.11).
//!
//! Lines are counted once, and the place that was reached is kept. It counts later only if the file is still the
//! same up to there. Another program can change a file at any time and tells nobody, so this compares what the
//! system knows about the file, and digests of what was passed.

use super::Files;
use crate::doom::Res;
use cap_std::fs::{File, Metadata};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, LazyLock, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

/// Bytes that have one digest together.
pub(super) const CHUNK: usize = 16 * 1024;
/// Digests that are compared if the file grew. One is the first and one the last, and the others go on through
/// the file from one time to the next.
const LOOKED_AT: usize = 4;
/// Places that are remembered.
const MARKS: usize = 16;
/// Some systems count time in steps of this size, so a file could change twice in one of them.
const STEP: Duration = Duration::from_secs(2);

/// The key of the digests is another one in each process, so nobody can make two texts with the same digest.
static KEY: LazyLock<RandomState> = LazyLock::new(RandomState::new);

fn digest(bytes: &[u8]) -> u64 {
    KEY.hash_one(bytes)
}

/// What the system says about a file.
#[derive(Clone, PartialEq, Eq)]
struct Known {
    /// Which file it is, whatever its name.
    identity: (u64, u64),
    len: u64,
    changed: Option<SystemTime>,
    /// Whether the last change was long enough ago that the next one would have another time.
    settled: bool,
}

impl Known {
    fn of(found: &Metadata) -> Known {
        let changed = changed(found);
        let settled = changed.is_some_and(|t| SystemTime::now().duration_since(t).is_ok_and(|d| d > STEP));
        Known { identity: identity(found), len: found.len(), changed, settled }
    }
}

#[cfg(unix)]
fn identity(found: &Metadata) -> (u64, u64) {
    use cap_std::fs::MetadataExt;
    (found.dev(), found.ino())
}

/// The standard library does not tell the number of a file here, but when it was made.
#[cfg(not(unix))]
fn identity(found: &Metadata) -> (u64, u64) {
    let made = found.created().ok().map(cap_std::time::SystemTime::into_std);
    let since = made.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).unwrap_or_default();
    (since.as_secs(), since.subsec_nanos().into())
}

/// When a file was changed. Nobody can set this time to another one.
#[cfg(unix)]
fn changed(found: &Metadata) -> Option<SystemTime> {
    use cap_std::fs::MetadataExt;
    let nanos = u32::try_from(found.ctime_nsec()).ok()?;
    SystemTime::UNIX_EPOCH.checked_add(Duration::new(u64::try_from(found.ctime()).ok()?, nanos))
}

#[cfg(not(unix))]
fn changed(found: &Metadata) -> Option<SystemTime> {
    found.modified().ok().map(cap_std::time::SystemTime::into_std)
}

/// What was read from the beginning of a file up to a place.
#[derive(Clone, Default)]
pub(super) struct Passed {
    /// Digests of all chunks before the place.
    chunks: Arc<Vec<u64>>,
    /// What stands between the last chunk and the place.
    rest: Vec<u8>,
}

impl Passed {
    pub fn add(&mut self, mut bytes: &[u8]) {
        while self.rest.len() + bytes.len() >= CHUNK {
            let (now, later) = bytes.split_at_checked(CHUNK - self.rest.len()).unwrap_or((bytes, &[]));
            self.rest.extend_from_slice(now);
            Arc::make_mut(&mut self.chunks).push(digest(&self.rest));
            self.rest.clear();
            bytes = later;
        }
        self.rest.extend_from_slice(bytes);
    }
}

/// The place where a line begins.
#[derive(Clone)]
pub(crate) struct Mark {
    path: String,
    pub(super) line: u64,
    pub(super) offset: u64,
    known: Known,
    passed: Passed,
    /// The next digest to compare.
    next: usize,
}

/// Where to read on.
#[derive(Default)]
pub(super) struct Reached {
    pub line: u64,
    pub offset: u64,
    pub passed: Passed,
    next: usize,
}

/// Fills `into` from this place, or says that the file ends before.
fn read_at(file: &mut File, at: u64, into: &mut [u8]) -> io::Result<()> {
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(into)
}

impl Mark {
    /// Whether the file is the same up to the place. Gives the next digest to compare, and counts the bytes that
    /// it read.
    fn holds(&self, now: &Known, file: &mut File, read: &mut usize) -> Option<usize> {
        let was = &self.known;
        if now.identity != was.identity || now.len < was.len {
            return None;
        }
        let same = now.len == was.len && now.changed == was.changed;
        if now.len == was.len && !same {
            // It did not grow, so something in it changed.
            return None;
        }
        let mut buffer = vec![0; CHUNK];
        // The same lines can follow another beginning, and the end is where most changes show.
        let rest = buffer.get_mut(..self.passed.rest.len())?;
        *read += rest.len();
        read_at(file, self.offset - rest.len() as u64, rest).ok()?;
        if *rest != *self.passed.rest {
            return None;
        }
        if same && was.settled {
            return Some(self.next);
        }
        let chunks = &self.passed.chunks;
        let mut next = self.next;
        let last = chunks.len().saturating_sub(1);
        let looked_at: Vec<usize> = if chunks.len() <= LOOKED_AT {
            (0..chunks.len()).collect()
        } else {
            let between = (2..LOOKED_AT).map(|_| {
                next = next % (last - 1) + 1;
                next
            });
            between.chain([0, last]).collect()
        };
        for at in looked_at {
            *read += CHUNK;
            read_at(file, at as u64 * CHUNK as u64, &mut buffer).ok()?;
            if chunks.get(at) != Some(&digest(&buffer)) {
                return None;
            }
        }
        Some(next)
    }
}

impl Files {
    /// Before something else takes the place of a file. Another name can lead to the same one, so all places
    /// are forgotten. What is added at an end changes no place before it.
    pub(super) fn forget_marks(&self) {
        self.marks().clear();
    }

    pub(super) fn marks(&self) -> MutexGuard<'_, Vec<Mark>> {
        // Every change of the list is one step.
        self.marks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The nearest place before `line` that is remembered, if the file is still the same up to there. `paid`
    /// gets the number of bytes that were read for that.
    pub(super) fn reached(
        &self,
        path: &str,
        line: u64,
        file: &mut File,
        found: &Metadata,
        paid: impl FnOnce(usize) -> Res<()>,
    ) -> Res<Reached> {
        // Nobody waits while this looks at the file.
        let near = {
            let marks = self.marks();
            marks.iter().filter(|m| m.path == path && m.line <= line).max_by_key(|m| m.line).cloned()
        };
        let Some(mark) = near else { return Ok(Reached::default()) };
        let mut read = 0;
        let holds = mark.holds(&Known::of(found), file, &mut read);
        paid(read)?;
        if let Some(next) = holds {
            return Ok(Reached { line: mark.line, offset: mark.offset, passed: mark.passed, next });
        }
        self.marks().retain(|m| m.path != path);
        Ok(Reached::default())
    }

    /// Keeps a place in a file that was like `found` when it was opened. `began` is the line of the place from
    /// which this one was reached, and which nobody needs any more.
    pub(super) fn remember(&self, path: String, began: u64, to: Reached, found: &Metadata) {
        let mut marks = self.marks();
        marks.retain(|m| m.path != path || (m.line != began && m.line != to.line));
        if marks.len() >= MARKS {
            marks.remove(0);
        }
        let Reached { line, offset, passed, next } = to;
        marks.push(Mark { path, line, offset, known: Known::of(found), passed, next });
    }
}
