//! How the state of the log-in stands in the file of the sessions (SPEC.md section 14.3): all of it at once, and
//! then what changed, so that a wrong password costs a line and not a whole new file.

use super::{digest, since, Count, Digest, Logins, Session, Time, FORGET, KNOWN_AGE};
use crate::password::random;
use crate::sessions::as_wall;
use doom_code::hex;
use serde_json::{json, Value as Json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, Instant};

/// What changed since the state was saved the last time.
#[derive(Clone, Default)]
pub(super) struct Changed {
    sessions: BTreeSet<Digest>,
    known: BTreeSet<Digest>,
    /// Whether the count is for an account.
    counts: BTreeMap<Digest, bool>,
    /// Whether it must not be lost in any case, such as the end of a session.
    pub firm: bool,
}

impl Changed {
    pub fn session(&mut self, key: &Digest) {
        self.sessions.insert(key.clone());
    }

    pub fn known(&mut self, key: &Digest) {
        self.known.insert(key.clone());
    }

    pub fn count(&mut self, key: &Digest, account: bool) {
        *self.counts.entry(key.clone()).or_default() |= account;
    }
}

/// Bytes of an entry in the file at most, besides the name of a person.
const SESSION: usize = 200;
const KNOWN: usize = 160;
const COUNT: usize = 110;
/// The same for everything around them.
const AROUND: usize = 4096;

/// Bytes of a text in the file at most.
fn written(text: &str) -> usize {
    let one = |c: char| if c.is_ascii_alphanumeric() { 1 } else { 6 * c.len_utf16() };
    text.chars().map(one).sum::<usize>() + 3
}

/// Drops the oldest until so many bytes are free.
fn oldest<T>(all: &mut HashMap<Digest, T>, bytes: usize, of: impl Fn(&T) -> (Time, usize)) {
    let mut found: Vec<(Time, usize, Digest)> = all
        .iter()
        .map(|(key, t)| {
            let (time, size) = of(t);
            (time, size, key.clone())
        })
        .collect();
    found.sort();
    let mut free = 0;
    for (_, size, key) in found {
        if free >= bytes {
            return;
        }
        free += size;
        all.remove(&key);
    }
}

/// How times are written, and what is left of them after a restart.
#[derive(Clone, Copy)]
struct Clock {
    now: Instant,
    wall: u64,
    idle: Duration,
    total: Duration,
}

fn id(id: &Json) -> Option<Digest> {
    let id = id.as_str().filter(|id| id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()))?;
    Some(id.to_string())
}

impl Logins {
    /// Whether anything is to be saved that must not be lost.
    pub fn firm(&self) -> bool {
        self.changed.firm
    }

    /// Bytes of the whole state in the file at most.
    fn size(&self) -> usize {
        let names: BTreeSet<&str> = self.sessions.values().map(|s| s.name.as_str()).collect();
        let names: usize = names.into_iter().map(written).sum();
        AROUND + names + self.sessions.len() * SESSION + self.known.len() * KNOWN + self.counts.len() * COUNT
    }

    /// Makes the state small enough for the file. Known browsers go first, those that were seen the longest time
    /// ago before others: their owner can sign in as from a new one. Then sessions that nobody used for long. A
    /// count never goes, because that would give somebody new tries.
    pub fn fit(&mut self, most: usize) {
        if self.size() <= most {
            return;
        }
        // Somewhat smaller than it must be, so that this is rare.
        let wanted = most - most / 8;
        let much = self.size().saturating_sub(wanted);
        oldest(&mut self.known, much, |(_, then)| (*then, KNOWN));
        let much = self.size().saturating_sub(wanted);
        oldest(&mut self.sessions, much, |s| (s.used, SESSION));
    }

    /// What the file holds. All times are what the clock on the wall showed, seen from now: a clock that was set
    /// meanwhile changes nothing.
    ///
    /// Counts for names without an account are left out. They protect nothing, and such a name may be a password
    /// that somebody typed into the wrong field.
    pub fn saved(&self, now: Instant, wall: u64) -> Json {
        let at = |then: Time| as_wall(wall, since(then, now));
        // Each name once: it can be long, and somebody has several sessions.
        let names: BTreeSet<&str> = self.sessions.values().map(|s| s.name.as_str()).collect();
        let places: BTreeMap<&str, usize> = names.iter().enumerate().map(|(at, name)| (*name, at)).collect();
        let session = |(id, s): (&Digest, &Session)| {
            json!([id, places.get(s.name.as_str()), s.account, at(s.begun), at(s.used)])
        };
        let counts = self.counts.iter().filter(|(_, c)| c.account && since(c.last, now) < FORGET);
        json!({
            "program": self.program,
            "saved": wall,
            "names": names,
            "sessions": self.sessions.iter().map(session).collect::<Vec<_>>(),
            "known": self.known.iter().map(|(id, (who, then))| json!([id, who, at(*then)])).collect::<Vec<_>>(),
            "counts": counts.map(|(id, c)| json!([id, c.wrong, at(c.last)])).collect::<Vec<_>>(),
        })
    }

    /// What changed since the last time. An entry that is only an id says that it is gone. If there is nothing to
    /// say about an account, something else of this length takes its place: whether a try is written must not tell
    /// who has one.
    pub fn changes(&mut self, now: Instant, wall: u64) -> Json {
        let changed = std::mem::take(&mut self.changed);
        let at = |then: Time| as_wall(wall, since(then, now));
        let session = |id: &Digest| match self.sessions.get(id) {
            Some(s) => json!([id, s.name, s.account, at(s.begun), at(s.used)]),
            None => json!([id]),
        };
        let known = |id: &Digest| match self.known.get(id) {
            Some((who, then)) => json!([id, who, at(*then)]),
            None => json!([id]),
        };
        let count = |(id, account): (&Digest, &bool)| match self.counts.get(id) {
            _ if !account => None,
            Some(c) => Some(json!([id, c.wrong, at(c.last)])),
            None => Some(json!([id])),
        };
        let counts: Vec<Json> = changed.counts.iter().filter_map(count).collect();
        let mut nothing = [0; 64];
        // Without random bytes there are zeros, which say no more.
        let _ = random(&mut nothing);
        json!({
            "saved": wall,
            "sessions": changed.sessions.iter().map(session).collect::<Vec<_>>(),
            "known": changed.known.iter().map(known).collect::<Vec<_>>(),
            "counts": counts,
            "nothing": if counts.is_empty() { hex(&nothing) } else { String::new() },
        })
    }

    /// The state that such a file holds: one whole state, and what changed after it. `None` if it is not of this
    /// form.
    pub fn again(
        states: &[Json],
        now: Instant,
        wall: u64,
        (idle, total): (Duration, Duration),
    ) -> Option<Logins> {
        let mut logins = Logins::default();
        let (whole, _) = states.split_first()?;
        let names = whole.get("names")?.as_array()?;
        let mut certain = true;
        for state in states {
            let clock = Clock { now, wall, idle, total };
            certain &= logins.apply(state, names, clock)?;
        }
        // Nobody knows how much time passed if the clock went back. Then no session goes on.
        if !certain {
            logins.sessions.clear();
        }
        Some(logins)
    }

    /// Takes over one state, and says whether the clock went on since it was written.
    fn apply(&mut self, from: &Json, names: &[Json], clock: Clock) -> Option<bool> {
        let Clock { now, wall, idle, total } = clock;
        let saved = from.get("saved")?.as_u64()?;
        // If the clock went back, no time counts as passed, which is the longest wait for whoever guesses.
        let time = |then: &Json| {
            let then = then.as_u64().filter(|t| *t <= saved)?;
            Some(Time { at: now, earlier: Duration::from_millis(wall.max(saved) - then) })
        };
        let name = |name: &Json| {
            let name = match name.as_u64() {
                Some(at) => names.get(usize::try_from(at).ok()?)?,
                None => name,
            };
            Some(name.as_str()?.to_string())
        };
        let list = |key: &str| from.get(key)?.as_array().map(|l| l.iter().map(Json::as_array));
        for s in list("sessions")? {
            match s?.as_slice() {
                [key] => {
                    self.sessions.remove(&id(key)?);
                }
                [key, who, account, begun, used] => {
                    let (key, account) = (id(key)?, id(account)?);
                    let s = Session { name: name(who)?, account, begun: time(begun)?, used: time(used)? };
                    self.sessions.remove(&key);
                    if since(s.used, now) < idle && since(s.begun, now) < total {
                        self.sessions.insert(key, s);
                    }
                }
                _ => return None,
            }
        }
        for k in list("known")? {
            match k?.as_slice() {
                [key] => {
                    self.known.remove(&id(key)?);
                }
                [key, who, then] => {
                    let (key, who, then) = (id(key)?, id(who)?, time(then)?);
                    // The browser has forgotten its cookie by then.
                    if since(then, now) < Duration::from_secs(KNOWN_AGE.into()) {
                        self.known.insert(key, (who, then));
                    }
                }
                _ => return None,
            }
        }
        for c in list("counts")? {
            match c?.as_slice() {
                [key] => {
                    self.counts.remove(&id(key)?);
                }
                [key, wrong, last] => {
                    let wrong = u32::try_from(wrong.as_u64()?).ok()?;
                    self.counts.insert(id(key)?, Count { wrong, last: time(last)?, account: true });
                }
                _ => return None,
            }
        }
        Some(wall >= saved)
    }
}

/// Who a known browser belongs to, without the name: there are many of them, and a name can be long.
pub(super) fn who(name: &str) -> Digest {
    digest("person", name)
}
