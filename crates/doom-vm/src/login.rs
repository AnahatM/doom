//! Log-in (SPEC.md section 14.3). The program says where the password hash of a person is stored and
//! how the page looks. It never sees a password, a session or a cookie, so it cannot get them wrong.

use crate::doom::{doom, Res, FAULT};
use crate::machine::Machine;
use crate::password::{random, verify, MAX_PASSWORD};
use crate::request::{Refused, Request};
use crate::serve::{Answer, Next};
use crate::value::{Data, Label, TextBuf, Value};
use doom_code::route::{Access, Login, Method};
use doom_code::{hex, sha256_hex};
use serde_json::json;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Browsers accept a cookie with this prefix only over HTTPS, for this host and all of its paths, so
/// that a neighbouring site cannot set it.
pub(crate) const SESSION: &str = "__Host-doom";
/// Says that this browser signed in before.
pub(crate) const KNOWN: &str = "__Host-doom-known";
const COOKIE: &str = "; Path=/; Secure; HttpOnly; SameSite=Lax";
/// How long a browser stays known, in seconds: 90 days.
const KNOWN_AGE: u32 = 90 * 24 * 3600;

/// The longest a session lasts without a request, and in any case. An operator can only shorten it.
pub(crate) const IDLE: Duration = Duration::from_secs(30 * 60);
pub(crate) const TOTAL: Duration = Duration::from_secs(8 * 3600);

/// Wrong passwords before the first wait, which doubles with each further one.
const TRIES: u32 = 5;
const FIRST_WAIT: Duration = Duration::from_secs(60);
const LONGEST_WAIT: Duration = Duration::from_secs(3600);
/// A count that nobody added to for so long begins again.
const FORGET: Duration = Duration::from_secs(24 * 3600);
/// Counts that are kept at the same time.
const COUNTS: usize = 100_000;
/// Sessions, and known browsers, that one person has at the same time.
const EACH: usize = 10;
/// Longest name, in scalar values.
const MAX_NAME: usize = 256;

/// The server keeps SHA-256 of what a cookie holds, so that nobody can use what they read in its memory.
type Digest = String;

fn digest(kind: &str, text: &str) -> Digest {
    sha256_hex(format!("{kind}:{text}").as_bytes())
}

struct Session {
    name: String,
    /// The stored password hash at log-in. A new password ends the session.
    account: Digest,
    begun: Instant,
    used: Instant,
}

/// Wrong passwords. One that is being checked counts as wrong until it proves right, or else many
/// at once would all be free.
struct Count {
    wrong: u32,
    last: Instant,
}

#[derive(Default)]
pub(crate) struct Logins {
    sessions: HashMap<Digest, Session>,
    /// Browsers on which a person signed in before, and since when.
    known: HashMap<Digest, (String, Instant)>,
    counts: HashMap<Digest, Count>,
}

fn since(then: Instant, now: Instant) -> Duration {
    now.saturating_duration_since(then)
}

/// Makes room for one more of `name` by dropping the oldest.
fn make_room<T>(all: &mut HashMap<Digest, T>, of: impl Fn(&T) -> Option<Instant>) {
    let mut mine: Vec<(Instant, Digest)> =
        all.iter().filter_map(|(key, t)| Some((of(t)?, key.clone()))).collect();
    mine.sort();
    let surplus = (mine.len() + 1).saturating_sub(EACH);
    for (_, key) in mine.into_iter().take(surplus) {
        all.remove(&key);
    }
}

fn token() -> Res<String> {
    let mut bytes = [0; 32];
    random(&mut bytes)?;
    Ok(hex(&bytes))
}

impl Logins {
    /// Begins a session and returns what its cookie holds.
    fn start(&mut self, name: &str, stored: &str, now: Instant) -> Res<String> {
        self.sessions.retain(|_, s| since(s.used, now) < IDLE && since(s.begun, now) < TOTAL);
        make_room(&mut self.sessions, |s| (s.name == name).then_some(s.used));
        let token = token()?;
        let session =
            Session { name: name.into(), account: digest("account", stored), begun: now, used: now };
        self.sessions.insert(digest(SESSION, &token), session);
        Ok(token)
    }

    /// Remembers a browser and returns what its cookie holds.
    fn remember(&mut self, name: &str, now: Instant) -> Res<String> {
        make_room(&mut self.known, |(n, at)| (n == name).then_some(*at));
        let token = token()?;
        self.known.insert(digest(KNOWN, &token), (name.into(), now));
        Ok(token)
    }

    /// The counts that a try belongs to. A browser that is known for this name has one of its own, so
    /// that strangers cannot lock its owner out. Everyone else shares the count of the name and the
    /// count of the account, because a program may find one account under several spellings.
    fn counted(&self, name: &str, stored: Option<&str>, browser: Option<&str>) -> (Vec<Digest>, bool) {
        let known = browser.map(|b| digest(KNOWN, b));
        if let Some(key) = known.filter(|k| self.known.get(k).is_some_and(|(n, _)| n == name)) {
            return (vec![key], true);
        }
        let mut keys = vec![digest("name", name.trim().to_lowercase().as_str())];
        keys.extend(stored.map(|s| digest("account", s)));
        (keys, false)
    }

    /// Whether too many tries came before this one.
    fn slowed(&self, keys: &[Digest], now: Instant) -> bool {
        keys.iter().filter_map(|k| self.counts.get(k)).any(|c| {
            let doublings = c.wrong.saturating_sub(TRIES).min(16);
            let wait = FIRST_WAIT.saturating_mul(1 << doublings).min(LONGEST_WAIT);
            c.wrong >= TRIES && since(c.last, now) < wait
        })
    }

    fn count(&mut self, keys: &[Digest], now: Instant) {
        for key in keys {
            if self.counts.len() >= COUNTS && !self.counts.contains_key(key) {
                self.counts.retain(|_, c| since(c.last, now) < FORGET);
                // Those that hold nobody back go first, or anyone could wash a count out of here.
                let least = self.counts.iter().min_by_key(|(_, c)| (c.wrong.min(TRIES), c.last));
                if let Some(key) = least.filter(|_| self.counts.len() >= COUNTS).map(|(k, _)| k.clone()) {
                    self.counts.remove(&key);
                }
            }
            let c = self.counts.entry(key.clone()).or_insert(Count { wrong: 0, last: now });
            if since(c.last, now) >= FORGET {
                c.wrong = 0;
            }
            (c.wrong, c.last) = (c.wrong.saturating_add(1), now);
        }
    }

    /// Takes back the count of a try that was right, or that was never checked. The tries of others
    /// still count.
    fn uncount(&mut self, keys: &[Digest]) {
        for key in keys {
            if let Some(c) = self.counts.get_mut(key) {
                c.wrong = c.wrong.saturating_sub(1);
                if c.wrong == 0 {
                    self.counts.remove(key);
                }
            }
        }
    }
}

/// A password that has to be checked. That takes long enough to be done beside the program.
pub(crate) struct Guess {
    name: String,
    password: String,
    pub stored: Option<String>,
    keys: Vec<Digest>,
    /// Whether the browser is known.
    known: bool,
    /// The session that the browser has now.
    session: Option<Digest>,
    next: String,
}

impl Guess {
    /// Does the same work whether or not there is such an account.
    pub fn check(&self) -> Res<bool> {
        let right = verify(&self.password, self.stored.as_deref());
        if right.is_err() {
            verify(&self.password, None)?;
        }
        right
    }
}

impl Machine<'_> {
    fn login(&self) -> Res<&Login> {
        self.program.login.as_ref().ok_or(FAULT)
    }

    /// Text or nothing, as a function of the program answered it.
    pub fn maybe(&self, answer: &Value) -> Res<Option<String>> {
        if answer.deep().secret() {
            return Err(doom("R030", "secret value reached a sink"));
        }
        match answer.as_list().map(|l| l.items()) {
            Some([]) => Ok(None),
            Some([Value { data: Data::Str(text), .. }]) => Ok(Some(text.as_str().to_string())),
            _ => Err(doom("R004", "a guard or a log-in must be answered with text or none")),
        }
    }

    /// Asks the program for the stored password hash of a person. It may only look.
    fn account(&mut self, name: &str) -> Res<Option<String>> {
        let account = self.login()?.account;
        let name = self.heap.str(name.into(), Label::U)?;
        let changes = std::mem::replace(&mut self.only_reads, true);
        let answer = self.call(account, vec![name]);
        self.only_reads = changes;
        self.maybe(&answer?)
    }

    /// Who is signed in, if the session of this request is not over.
    pub fn person(&mut self, request: &Request, now: Instant) -> Res<Option<String>> {
        let Some(key) = request.session.as_deref().map(|s| digest(SESSION, s)) else { return Ok(None) };
        let Some(s) = self.logins.sessions.get(&key) else { return Ok(None) };
        let (name, account) = (s.name.clone(), s.account.clone());
        let over = if since(s.used, now) >= self.config.site.idle {
            Some("no request for too long")
        } else if since(s.begun, now) >= self.config.site.total {
            Some("open for too long")
        } else {
            let stored = self.account(&name)?;
            let same = stored.is_some_and(|s| digest("account", &s) == account);
            (!same).then_some("the account changed")
        };
        if let Some(why) = over {
            self.end(&key, why)?;
            return Ok(None);
        }
        if let Some(s) = self.logins.sessions.get_mut(&key) {
            s.used = now;
        }
        Ok(Some(name))
    }

    fn end(&mut self, key: &Digest, why: &str) -> Res<()> {
        if let Some(s) = self.logins.sessions.remove(key) {
            self.note(json!({ "event": "login.ended", "name": s.name, "reason": why }))?;
        }
        Ok(())
    }

    /// Sends a visitor to the log-in page, and back to where they wanted to go afterwards.
    pub fn to_login(&self, request: &Request) -> Res<Answer> {
        let mut to = self.login()?.path.to_string();
        if self.only_reads && self.gate.leads_to_page(&request.target) {
            to.push_str(&format!("?next={}", doom_code::url::percent_encoded(&request.target)));
        }
        Answer::redirect(to)
    }

    /// Where a visitor goes after the log-in: to `wanted` if that is a page of this program, or else
    /// to its first page.
    fn next(&self, wanted: Option<&String>) -> Res<String> {
        if let Some(wanted) = wanted.filter(|w| self.gate.leads_to_page(w)) {
            return Ok(wanted.clone());
        }
        let pages = self.program.routes.iter().filter(|r| r.method == Method::Get);
        let pages = pages.filter_map(|r| Some((r.path.plain()?, r.access != Access::Login)));
        match pages.min_by_key(|(path, open)| (path != "/", *open)) {
            Some((path, _)) => Ok(path),
            None => Ok(self.login()?.path.to_string()),
        }
    }

    /// The page of the program around the form. Nothing that a visitor typed comes back, because some
    /// type their password into the wrong field.
    pub fn login_page(&mut self, wanted: Option<&String>, failed: bool) -> Res<Answer> {
        let next = self.next(wanted)?;
        let login = self.login()?;
        let (page, path) = (login.page, login.path.to_string());
        let mut form = TextBuf::default();
        form.push("<form method=\"post\" action=\"")?;
        form.escaped(&path)?;
        form.push("\">\n")?;
        if failed {
            form.push(
                "<p role=\"alert\">The name or the password is wrong, or there were too many tries.</p>\n",
            )?;
        }
        form.push("<input type=\"hidden\" name=\"next\" value=\"")?;
        form.escaped(&next)?;
        form.push(
            "\">\n<p><label>Name <input name=\"name\" autocomplete=\"username\" autocapitalize=\"none\" \
             spellcheck=\"false\" required autofocus></label></p>\n\
             <p><label>Password <input name=\"password\" type=\"password\" \
             autocomplete=\"current-password\" required></label></p>\n\
             <p><button>Sign in</button></p>\n</form>",
        )?;
        let form = Value::new(Data::Html(self.heap.text(form.finish())?), Label::U);
        let answer = self.call(page, vec![form])?;
        let is_page = matches!(answer.data, Data::Html(_));
        let mut answer = self.reply(&answer)?;
        if !is_page {
            return Err(doom("R004", "the page around the form must be Html"));
        }
        if failed {
            answer.status = 403;
        }
        Ok(answer)
    }

    /// Looks up the account and asks for the check of the password, unless there were too many tries.
    pub fn try_login(&mut self, request: &Request, now: Instant) -> Res<Next> {
        let form = &request.form;
        let (Some(name), Some(password)) = (form.get("name"), form.get("password")) else {
            self.refused(Refused(400, "malformed"))?;
            return Ok(Next::Answer(Answer::plain(400)));
        };
        let fits = !name.is_empty() && name.chars().count() <= MAX_NAME;
        let fits = fits && password.chars().count() <= MAX_PASSWORD;
        let stored = if fits { self.account(name)? } else { None };
        let (keys, known) = self.logins.counted(name, stored.as_deref(), request.known.as_deref());
        if self.logins.slowed(&keys, now) {
            self.tried("login.slowed", name, stored.is_some())?;
            return self.login_page(form.get("next"), true).map(Next::Answer);
        }
        self.logins.count(&keys, now);
        Ok(Next::Check(Guess {
            name: name.clone(),
            password: if fits { password.clone() } else { String::new() },
            stored,
            keys,
            known,
            session: request.session.as_deref().map(|s| digest(SESSION, s)),
            next: self.next(form.get("next"))?,
        }))
    }

    /// Records a try. A name without an account may be a password in the wrong field.
    fn tried(&mut self, event: &str, name: &str, exists: bool) -> Res<()> {
        self.note(if exists { json!({ "event": event, "name": name }) } else { json!({ "event": event }) })
    }

    /// Too many passwords wait for their check already.
    pub fn too_busy(&mut self, guess: &Guess) -> Res<Answer> {
        self.logins.uncount(&guess.keys);
        self.refused(Refused(503, "too many log-ins at once"))?;
        Ok(Answer::plain(503))
    }

    /// Goes on once the password was checked.
    pub fn checked(&mut self, guess: &Guess, right: Res<bool>, now: Instant) -> Res<Answer> {
        let right = match right {
            Ok(right) => right,
            Err(d) => {
                self.doomed(d)?;
                false
            }
        };
        let Some(stored) = guess.stored.as_deref().filter(|_| right) else {
            self.tried("login.failed", &guess.name, guess.stored.is_some())?;
            return self.login_page(Some(&guess.next), true);
        };
        if let Some(old) = &guess.session {
            self.end(old, "a new log-in")?;
        }
        self.logins.uncount(&guess.keys);
        let mut answer = Answer::redirect(guess.next.clone())?;
        let session = self.logins.start(&guess.name, stored, now)?;
        answer.cookies.push(format!("{SESSION}={session}{COOKIE}"));
        if guess.known {
            // Its owner is there, so earlier mistakes on it do not matter.
            self.logins.counts.retain(|key, _| !guess.keys.contains(key));
        } else {
            let known = self.logins.remember(&guess.name, now)?;
            answer.cookies.push(format!("{KNOWN}={known}{COOKIE}; Max-Age={KNOWN_AGE}"));
        }
        self.tried("login.ok", &guess.name, true)?;
        Ok(answer)
    }

    pub fn logout(&mut self, request: &Request) -> Res<Answer> {
        if let Some(session) = &request.session {
            self.end(&digest(SESSION, session), "signed out")?;
        }
        let mut answer = Answer::redirect(self.login()?.path.to_string())?;
        answer.cookies.push(format!("{SESSION}={COOKIE}; Max-Age=0"));
        Ok(answer)
    }
}

#[cfg(test)]
#[path = "login_tests.rs"]
mod tests;
