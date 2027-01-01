//! The file with the state of the log-in, so that a restart ends no session and gives nobody new tries
//! (SPEC.md section 14.3). It holds digests of what is in the cookies, and never what is in them.
//!
//! The file is never replaced by another one, so its permissions and the lock on it stay. A new state goes to
//! a place in it that the last one does not use, and gets its first line only when the rest is on the disk. If
//! the computer stops in the middle, there is no such line and the last state counts. What changes later is
//! written behind the state, one record after the other, until there is so much of it that a new state is shorter.
//!
//! The end of a session, and everything else that must not be undone, is on the disk before anybody hears of it.
//! Only the last count of wrong passwords, or the last time at which a session was used, can be lost, if the
//! computer stops while it is written.

use crate::doom::{doom, Doom, Res, FAULT};
use crate::login::Logins;
use crate::machine::Machine;
use crate::shared::{held, Shared};
use doom_code::{canonical, sha256_hex, Cap, Place};
use serde_json::{json, Value};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const BROKEN: Doom = doom("R050", "the file with the sessions is broken, or it is another kind of file");
const FOREIGN: Doom = doom("R050", "the file with the sessions belongs to another program");
const UNSAVED: Doom = doom("R050", "the sessions could not be saved");
const REACHED: Doom = doom("R020", "the program could reach the file with the sessions");

const MAGIC: &str = "DOOM SESSIONS 1";
/// Largest state, in bytes.
const MOST: usize = 16 * 1024 * 1024;
/// Each state begins at a multiple of this.
const BLOCK: usize = 4096;
/// Longer than any first line.
const MOST_LINE: usize = 256;
/// Begins the first line of a record of what changed.
const CHANGE: &str = "DOOM CHANGE 1";
/// Bytes of such records after which a whole state is written: as many as the state has, within these limits.
const LEAST_CHANGES: usize = 64 * 1024;
const MOST_CHANGES: usize = 1024 * 1024;
/// The last use of a session is saved at least so often. Until then a restart takes the one that was saved
/// before, which can only end the session earlier.
const OFTEN: Duration = Duration::from_secs(60);

/// A file that only this user can read and only this process uses, open for reading and writing. The operator
/// provides it.
#[derive(Debug, Clone)]
pub struct SessionFile {
    pub file: Arc<File>,
    pub path: PathBuf,
}

/// Where states are saved, one after the other.
pub(crate) struct Store {
    file: Arc<File>,
    /// Counts the states that were written.
    number: u64,
    /// Where the last one begins and ends, and how long it is. The changes are between that and `end`.
    begin: usize,
    length: usize,
    end: usize,
    /// How many of them there are.
    records: u64,
    /// Whether nobody knows what is on the disk after an error, so that everything has to be written again.
    unknown: bool,
    /// How many changes of the log-in the last one has.
    changes: u64,
}

/// The first line of a state: its number, how long the text after it is, and the digest of both. The line ends
/// with a digest of its own, so that one that was only half replaced counts as none.
fn head(number: u64, text: &str) -> String {
    let digest = sha256_hex(format!("{number}\n{text}").as_bytes());
    whole(format!("{MAGIC} {number:020} {:010} {digest}", text.len()))
}

/// The first line of a record: the state that it changes, its number, and whether it was on the disk before
/// anybody heard of it. Such a one got this line only after the rest.
fn record_head(state: u64, number: u64, firm: bool, text: &str) -> String {
    let (kind, length) = (if firm { "firm" } else { "last" }, text.len());
    let digest = sha256_hex(format!("{state}\n{number}\n{kind}\n{text}").as_bytes());
    whole(format!("{CHANGE} {state:020} {number:010} {kind} {length:010} {digest}"))
}

/// The first line of a record at the beginning of these bytes: the state, the number, whether it is firm, and how
/// long the line and the text are.
fn record(bytes: &[u8]) -> Option<(u64, u64, bool, usize, usize)> {
    let line = bytes.get(..bytes.iter().take(MOST_LINE).position(|b| *b == b'\n')?)?;
    let line = std::str::from_utf8(line).ok()?;
    let (plain, _) = line.rsplit_once(' ')?;
    let mut parts = plain.strip_prefix(CHANGE)?.split(' ').skip(1);
    let mut number = || parts.next()?.parse::<u64>().ok();
    let (state, number) = (number()?, number()?);
    let (firm, length) = (parts.next()? == "firm", parts.next()?.parse().ok()?);
    (whole(plain.into()) == format!("{line}\n")).then_some((state, number, firm, line.len() + 1, length))
}

/// The records behind a state, and where the last one ends.
fn records(bytes: &[u8], state: u64, mut at: usize) -> Res<(Vec<&str>, usize)> {
    let (mut found, mut torn) = (Vec::new(), None);
    let rest = |at: usize| bytes.get(at..).unwrap_or_default();
    while let Some((of, number, firm, line, length)) = record(rest(at)) {
        if (of, number) != (state, found.len() as u64) {
            break;
        }
        let begin = at + line;
        let text = begin.checked_add(length).and_then(|end| std::str::from_utf8(bytes.get(begin..end)?).ok());
        let good = |text: &&str| rest(at).starts_with(record_head(state, number, firm, text).as_bytes());
        match text.filter(good) {
            Some(text) => {
                found.push(text);
                at = begin + length;
            }
            // Nobody was told that it is there.
            None if !firm => {
                torn = Some(at);
                break;
            }
            None => return Err(BROKEN),
        }
    }
    // If there is a later one, something before it is damaged. Without it, a session that ended could go on.
    let from = torn.map_or(at, |torn| torn + CHANGE.len());
    let next = found.len() as u64;
    let mut lines = rest(from).windows(CHANGE.len()).enumerate().filter(|(_, w)| *w == CHANGE.as_bytes());
    if lines.any(|(i, _)| record(rest(from + i)).is_some_and(|(of, n, ..)| of == state && n >= next)) {
        return Err(BROKEN);
    }
    Ok((found, at))
}

fn whole(line: String) -> String {
    let check = sha256_hex(line.as_bytes());
    format!("{line} {check}\n")
}

/// What stands at the beginning of a block.
enum Found<'b> {
    /// The rest of something older, or nothing.
    Nothing,
    /// The number and text of a state.
    State(u64, &'b str),
    /// The first line of a state with this number, and another text than it had.
    Damaged(u64),
}

fn look(bytes: &[u8]) -> Found<'_> {
    let read = || {
        let line = bytes.get(..bytes.iter().take(MOST_LINE).position(|b| *b == b'\n')?)?;
        let line = std::str::from_utf8(line).ok()?;
        let (plain, _) = line.rsplit_once(' ')?;
        let mut parts = plain.strip_prefix(MAGIC)?.split(' ').skip(1);
        let (number, length) = (parts.next()?.parse().ok()?, parts.next()?.parse::<usize>().ok()?);
        // Of all the ways to write such a line, only one is ours.
        (whole(plain.into()) == format!("{line}\n")).then_some((number, line.len() + 1, length))
    };
    let Some((number, start, length)) = read() else { return Found::Nothing };
    let text = start.checked_add(length).and_then(|end| std::str::from_utf8(bytes.get(start..end)?).ok());
    match text {
        Some(text) if bytes.starts_with(head(number, text).as_bytes()) => Found::State(number, text),
        _ => Found::Damaged(number),
    }
}

fn wall() -> Res<u64> {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).ok();
    since.and_then(|d| u64::try_from(d.as_millis()).ok()).ok_or(UNSAVED)
}

/// The number of the newest state, where it begins, and its text.
fn newest(bytes: &[u8]) -> Res<(u64, usize, &str)> {
    let (mut last, mut damaged): (Option<(u64, usize, &str)>, u64) = (None, 0);
    for begin in (0..bytes.len()).step_by(BLOCK) {
        match look(bytes.get(begin..).unwrap_or_default()) {
            Found::State(number, text) if last.is_none_or(|(before, ..)| number > before) => {
                last = Some((number, begin, text));
            }
            Found::Damaged(number) => damaged = damaged.max(number),
            Found::State(..) | Found::Nothing => {}
        }
    }
    // Nothing overwrites a part of the newest state. An older one could end fewer sessions and know of fewer
    // wrong passwords, so it does not take its place.
    last.filter(|(number, ..)| damaged < *number).ok_or(BROKEN)
}

impl Store {
    /// Finds the last state, and what changed after it. A new file has none.
    fn open(file: &Arc<File>) -> Res<(Store, Vec<String>)> {
        // A state goes behind the last one only if it does not fit before it, so there is an end to this.
        let most = 3 * MOST + 2 * MOST_CHANGES + 4 * BLOCK;
        let mut bytes = Vec::new();
        let mut from = file.as_ref();
        let read =
            from.seek(SeekFrom::Start(0)).and_then(|_| from.take(most as u64 + 1).read_to_end(&mut bytes));
        read.map_err(|_| doom("R050", "the file with the sessions could not be read"))?;
        let mut store = Store {
            file: file.clone(),
            number: 0,
            begin: 0,
            length: 0,
            end: 0,
            records: 0,
            unknown: false,
            changes: 0,
        };
        if bytes.is_empty() {
            // So that the file is known as ours, even if the first real state never gets there.
            store.write("").map_err(|_| UNSAVED)?;
            return Ok((store, Vec::new()));
        }
        if bytes.len() > most {
            return Err(BROKEN);
        }
        let (number, begin, text) = newest(&bytes)?;
        let length = head(number, text).len() + text.len();
        let (records, end) = records(&bytes, number, begin + length)?;
        (store.number, store.begin, store.length, store.end) = (number, begin, length, end);
        store.records = records.len() as u64;
        if text.is_empty() {
            return Ok((store, Vec::new()));
        }
        Ok((store, [text].into_iter().chain(records).map(String::from).collect()))
    }

    fn put(&mut self, at: usize, text: &str) -> io::Result<()> {
        let mut to = self.file.as_ref();
        to.seek(SeekFrom::Start(at as u64))?;
        to.write_all(text.as_bytes())?;
        self.file.sync_data()
    }

    /// Whether so many bytes more are too much to stand behind the last state.
    fn full(&self, more: usize) -> bool {
        let most = self.length.clamp(LEAST_CHANGES, MOST_CHANGES);
        self.unknown || self.end - self.begin - self.length + more + MOST_LINE > most
    }

    /// Writes what changed behind the last state, and returns once it is on the disk.
    fn append(&mut self, text: &str, firm: bool) -> io::Result<()> {
        let head = record_head(self.number, self.records, firm, text);
        self.unknown = true;
        if firm {
            self.put(self.end + head.len(), text)?;
            self.put(self.end, &head)?;
        } else {
            self.put(self.end, &format!("{head}{text}"))?;
        }
        self.unknown = false;
        self.end += head.len() + text.len();
        self.records += 1;
        Ok(())
    }

    /// Writes a whole state, and returns once it is on the disk.
    fn write(&mut self, text: &str) -> io::Result<()> {
        if text.len() > MOST {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let number = self.number + 1;
        let head = head(number, text);
        let length = head.len() + text.len();
        let begin = if length <= self.begin { 0 } else { self.end.next_multiple_of(BLOCK) };
        self.unknown = true;
        self.put(begin + head.len(), text)?;
        self.put(begin, &head)?;
        self.unknown = false;
        (self.number, self.begin, self.length, self.end) = (number, begin, length, begin + length);
        self.records = 0;
        Ok(())
    }
}

impl Shared<'_> {
    /// Returns once the file, if there is one, has all that happened to the log-in until now.
    pub fn save_logins(&self) -> Res<()> {
        let Some(store) = self.store.get() else { return Ok(()) };
        let wanted = held(&self.logins)?.changes;
        let mut store = held(store)?;
        // While this thread waited, another one has saved this change together with its own.
        if store.changes >= wanted {
            return Ok(());
        }
        let (now, wall) = (Instant::now(), wall()?);
        let mut logins = held(&self.logins)?;
        let (changes, firm) = (logins.changes, logins.firm());
        let text = canonical(&logins.changes(now, wall)).ok_or(FAULT)?;
        let written = if store.full(text.len()) {
            logins.fit(MOST);
            // Others can go on while the state is written.
            let whole = logins.clone();
            drop(logins);
            store.write(&canonical(&whole.saved(now, wall)).ok_or(FAULT)?)
        } else {
            drop(logins);
            store.append(&text, firm)
        };
        written.map_err(|_| UNSAVED)?;
        store.changes = changes;
        Ok(())
    }
}

impl Machine<'_> {
    /// Goes on with the sessions of the last run, if the operator gave a file for them. This comes before
    /// everything else, so that a file that cannot be used stops the program before it did anything.
    pub fn open_sessions(&mut self) -> Res<()> {
        let Some(given) = self.config.sessions.clone().filter(|_| self.program.login.is_some()) else {
            return Ok(());
        };
        if self.reaches(&given.path) {
            return Err(REACHED);
        }
        self.files.keep_away_from(&given.file);
        let (mut store, texts) = Store::open(&given.file)?;
        let mut logins = Logins::default();
        let read = |text: &String| doom_judge::parse(text.as_bytes());
        let found: Vec<Value> = texts.iter().map(read).collect::<Option<_>>().ok_or(BROKEN)?;
        if let Some(whole) = found.first() {
            if whole.get("program").and_then(Value::as_str) != Some(self.name()?) {
                return Err(FOREIGN);
            }
            let site = &self.config.site;
            logins = Logins::again(&found, Instant::now(), wall()?, (site.idle, site.total)).ok_or(BROKEN)?;
        }
        logins.program = self.name()?.into();
        // Written at once: a file that cannot be written is found out now and not at the first log-in.
        logins.changes = 1;
        store.unknown = true;
        *held(&self.shared.logins)? = logins;
        self.shared.store.set(Mutex::new(store)).map_err(|_| FAULT)?;
        self.shared.save_logins()
    }

    /// Whether a granted folder holds this file, or the database is this file.
    pub(crate) fn reaches(&self, path: &Path) -> bool {
        let path = full_path(path);
        let granted = self.grants.iter().flatten().filter(|(c, _)| matches!(c, Cap::FsRead | Cap::FsWrite));
        let mut roots = granted.flat_map(|(_, roots)| roots).map(|root| {
            let place = Place::find(root, std::slice::from_ref(root)).map(|p| p.path()).unwrap_or_default();
            full_path(&self.config.root.join(place))
        });
        roots.any(|root| path.starts_with(root)) || self.config.db.as_deref().map(full_path) == Some(path)
    }

    fn name(&self) -> Res<&str> {
        self.program.modules.get(self.program.entry).map(|m| m.name.as_str()).ok_or(FAULT)
    }

    /// Notes that a session is in use, and saves that now and then. Returns whether the session is still there.
    pub fn use_session(&self, key: &str, now: Instant) -> Res<bool> {
        let often = OFTEN.min(self.config.site.idle / 4);
        let (open, save) = held(&self.shared.logins)?.touch(key, now, often);
        if save && self.shared.save_logins().is_err() {
            // The file has an earlier time, so nobody gets more than they should.
            self.tell("the last use of the sessions could not be saved; after a restart they end earlier")?;
        }
        Ok(open)
    }
}

/// A path without links or a relative part. What does not exist yet stands below something that does.
pub fn full_path(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
    let there = path.ancestors().find_map(|a| Some((a, a.canonicalize().ok()?)));
    match there {
        Some((above, found)) => path.strip_prefix(above).map_or(found.clone(), |rest| {
            if rest.as_os_str().is_empty() {
                found
            } else {
                found.join(rest)
            }
        }),
        None => path,
    }
}

/// A time as the file has it, in milliseconds.
pub(crate) fn as_wall(now: u64, age: Duration) -> Value {
    json!(now.saturating_sub(u64::try_from(age.as_millis()).unwrap_or(u64::MAX)))
}

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod tests;
