//! Log-in (SPEC.md section 14.3). The program says where the password hash of a person is stored and
//! how the page looks. It never sees a password, a session or a cookie, so it cannot get them wrong.

use crate::account_pages::field;
use crate::accounts::Proof;
use crate::doom::{doom, Res, FAULT};
use crate::guess::{Guess, Purpose};
use crate::live::{Asked, Who};
use crate::machine::{Machine, May};
use crate::password::{random, MAX_PASSWORD};
use crate::request::{Refused, Request};
use crate::serve::{Answer, Next};
use crate::shared::held;
use crate::value::{Data, Label, TextBuf, Value};
use doom_code::accounts::{Keeper, Page};
use doom_code::route::{Access, Login, Method};
use doom_code::{hex, sha256_hex};
use serde_json::json;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[path = "login_saved.rs"]
mod saved;
use saved::{who, Changed};

/// Browsers accept a cookie with this prefix only over HTTPS, for this host and all of its paths, so
/// that a neighbouring site cannot set it.
pub(crate) const SESSION: &str = "__Host-doom";
/// Says that this browser signed in before.
pub(crate) const KNOWN: &str = "__Host-doom-known";
/// Holds what a link by e-mail brought, until a password was chosen with it.
pub(crate) const LINK: &str = "__Host-doom-link";
pub(crate) const COOKIE: &str = "; Path=/; Secure; HttpOnly; SameSite=Lax";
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
pub(crate) type Digest = String;

fn digest(kind: &str, text: &str) -> Digest {
    sha256_hex(format!("{kind}:{text}").as_bytes())
}

/// A time in this process or before it. An `Instant` alone cannot be earlier than the start of the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Time {
    at: Instant,
    earlier: Duration,
}

impl From<Instant> for Time {
    fn from(at: Instant) -> Time {
        Time { at, earlier: Duration::ZERO }
    }
}

impl Ord for Time {
    /// Right for times of this process, and for those before it that were all read at the same instant.
    fn cmp(&self, other: &Self) -> Ordering {
        self.at.cmp(&other.at).then(other.earlier.cmp(&self.earlier))
    }
}

impl PartialOrd for Time {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone)]
struct Session {
    name: String,
    /// The stored password hash at log-in. A new password ends the session.
    account: Digest,
    begun: Time,
    used: Time,
}

/// Wrong passwords. One that is being checked counts as wrong until it proves right, or else many
/// at once would all be free.
#[derive(Clone)]
struct Count {
    wrong: u32,
    last: Time,
    /// Whether there is an account that it protects.
    account: bool,
}

/// The secret of a second factor that somebody was shown and has not confirmed yet.
#[derive(Clone)]
struct Offer {
    secret: String,
    begun: Time,
    /// Codes that were tried.
    tries: u32,
}

/// How long such a secret waits.
const OFFERED: Duration = Duration::from_secs(10 * 60);

/// What a person sees of one of their sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Shown {
    pub begun: Duration,
    pub used: Duration,
    /// Whether it is the one that asks.
    pub this: bool,
}

#[derive(Clone, Default)]
pub(crate) struct Logins {
    sessions: HashMap<Digest, Session>,
    /// Browsers on which a person signed in before, with a digest of the name, and since when.
    known: HashMap<Digest, (Digest, Time)>,
    counts: HashMap<Digest, Count>,
    /// By session. They are not saved: whoever was shown one before a restart begins again.
    offers: HashMap<Digest, Offer>,
    /// The program that they belong to. Only needed for the file that they are saved in.
    pub program: String,
    /// How often something changed that a restart must not undo.
    pub changes: u64,
    changed: Changed,
    /// When the last use of a session counted as such a change.
    used: Option<Instant>,
}

fn since(then: Time, now: Instant) -> Duration {
    now.saturating_duration_since(then.at).saturating_add(then.earlier)
}

/// Makes room for one more of a person by dropping the oldest, and says which.
fn make_room<T>(all: &mut HashMap<Digest, T>, of: impl Fn(&T) -> Option<Time>) -> Vec<Digest> {
    let mut mine: Vec<(Time, Digest)> =
        all.iter().filter_map(|(key, t)| Some((of(t)?, key.clone()))).collect();
    mine.sort();
    let surplus = (mine.len() + 1).saturating_sub(EACH);
    let gone: Vec<Digest> = mine.into_iter().take(surplus).map(|(_, key)| key).collect();
    gone.iter().for_each(|key| {
        all.remove(key);
    });
    gone
}

fn token() -> Res<String> {
    let mut bytes = [0; 32];
    random(&mut bytes)?;
    Ok(hex(&bytes))
}

impl Logins {
    /// Begins a session and returns what its cookie holds.
    pub fn start(&mut self, name: &str, stored: &str, now: Instant) -> Res<String> {
        self.start_from(name, stored, now.into(), now)
    }

    /// The same for somebody who gave the password at another time.
    fn start_from(&mut self, name: &str, stored: &str, begun: Time, now: Instant) -> Res<String> {
        self.sessions.retain(|_, s| since(s.used, now) < IDLE && since(s.begun, now) < TOTAL);
        let gone = make_room(&mut self.sessions, |s| (s.name == name).then_some(s.used));
        let token = token()?;
        let session =
            Session { name: name.into(), account: digest("account", stored), begun, used: now.into() };
        let key = digest(SESSION, &token);
        gone.iter().chain([&key]).for_each(|key| self.changed.session(key));
        self.sessions.insert(key, session);
        self.firmly();
        Ok(token)
    }

    /// Remembers a browser and returns what its cookie holds.
    pub fn remember(&mut self, name: &str, now: Instant) -> Res<String> {
        // The browser has forgotten its cookie by then.
        self.known.retain(|_, (_, then)| since(*then, now) < Duration::from_secs(KNOWN_AGE.into()));
        let who = who(name);
        let gone = make_room(&mut self.known, |(of, at)| (*of == who).then_some(*at));
        let token = token()?;
        let key = digest(KNOWN, &token);
        gone.iter().chain([&key]).for_each(|key| self.changed.known(key));
        self.known.insert(key, (who, now.into()));
        self.firmly();
        Ok(token)
    }

    /// Whether this person signed in before on the browser with this cookie.
    pub fn knows(&self, browser: Option<&str>, name: &str) -> bool {
        self.known_as(browser, name).is_some()
    }

    fn known_as(&self, browser: Option<&str>, name: &str) -> Option<Digest> {
        let key = digest(KNOWN, browser?);
        self.known.get(&key).is_some_and(|(of, _)| *of == who(name)).then_some(key)
    }

    /// Notes a change that must be on the disk before anybody hears of it.
    fn firmly(&mut self) {
        self.changed.firm = true;
        self.changes += 1;
    }

    /// The counts that a try belongs to. A browser that is known for this name has one of its own, so
    /// that strangers cannot lock its owner out. Everyone else shares the count of the name and the
    /// count of the account, because a program may find one account under several spellings.
    fn counted(&self, name: &str, stored: Option<&str>, browser: Option<&str>) -> (Vec<Digest>, bool) {
        if let Some(key) = self.known_as(browser, name) {
            return (vec![key], true);
        }
        let mut keys = vec![digest("name", name.trim().to_lowercase().as_str())];
        keys.extend(stored.map(|s| digest("account", s)));
        (keys, false)
    }

    /// Counts a try, and returns the counts that it belongs to and whether the browser is known. `None` if too
    /// many tries came before. Asking and counting are one step, so that many tries at once are no more than
    /// one after the other.
    fn admit(
        &mut self,
        name: &str,
        stored: Option<&str>,
        browser: Option<&str>,
        now: Instant,
    ) -> Option<(Vec<Digest>, bool)> {
        let (keys, known) = self.counted(name, stored, browser);
        if self.slowed(&keys, now) {
            // Something is written for this one too.
            self.changes += 1;
            return None;
        }
        self.count(&keys, now);
        for key in keys.iter().filter(|_| stored.is_some()) {
            self.counts.get_mut(key).into_iter().for_each(|c| c.account = true);
            self.changed.count(key, true);
        }
        Some((keys, known))
    }

    /// The person and the account of a session, or why it is over. `None` if there is no such session.
    fn open(
        &self,
        key: &Digest,
        now: Instant,
        idle: Duration,
        total: Duration,
    ) -> Option<Result<(String, Digest), &'static str>> {
        let s = self.sessions.get(key)?;
        Some(if since(s.used, now) >= idle {
            Err("no request for too long")
        } else if since(s.begun, now) >= total {
            Err("open for too long")
        } else {
            Ok((s.name.clone(), s.account.clone()))
        })
    }

    /// Notes that a session is in use. Returns whether it still is there, and whether it is time to save that,
    /// which is only `often`: a request that changes nothing else must not wait for the disk.
    pub fn touch(&mut self, key: &str, now: Instant, often: Duration) -> (bool, bool) {
        let Some(s) = self.sessions.get_mut(key) else { return (false, false) };
        s.used = s.used.max(now.into());
        let save = self.used.is_none_or(|then| now.saturating_duration_since(then) >= often);
        if save {
            self.used = Some(now);
            self.changed.session(&key.to_string());
            self.changes += 1;
        }
        (true, save)
    }

    /// How many sessions are not over.
    pub fn open_sessions(&self, now: Instant) -> usize {
        self.sessions.values().filter(|s| since(s.used, now) < IDLE && since(s.begun, now) < TOTAL).count()
    }

    fn close(&mut self, key: &Digest) -> Option<Session> {
        let ended = self.sessions.remove(key)?;
        self.changed.session(key);
        self.firmly();
        Some(ended)
    }

    /// How long ago the password was given for this session. Every log-in begins a new one, also when a page
    /// asks for the password again.
    pub fn since_password(&self, session: &str, now: Instant) -> Option<Duration> {
        self.sessions.get(&digest(SESSION, session)).map(|s| since(s.begun, now))
    }

    /// The sessions of a person that are not over, the last one first.
    pub fn of(
        &self,
        name: &str,
        session: Option<&str>,
        now: Instant,
        (idle, total): (Duration, Duration),
    ) -> Vec<Shown> {
        let this = session.map(|s| digest(SESSION, s));
        let mine = self.sessions.iter().filter(|(_, s)| s.name == name);
        let mut shown: Vec<Shown> = mine
            .map(|(key, s)| Shown {
                begun: since(s.begun, now),
                used: since(s.used, now),
                this: Some(key) == this.as_ref(),
            })
            .collect();
        shown.retain(|s| s.used < idle && s.begun < total);
        shown.sort_by_key(|s| s.used);
        shown
    }

    /// Ends every session of a person after a change of the account, and gives this one a new token. It does not
    /// become younger by that.
    pub fn renew(&mut self, name: &str, stored: &str, session: &str, now: Instant) -> Res<String> {
        let begun = self.sessions.get(&digest(SESSION, session)).map(|s| s.begun).ok_or(FAULT)?;
        self.close_all(name);
        self.start_from(name, stored, begun, now)
    }

    /// Ends every session of a person, and says how many there were.
    pub fn close_all(&mut self, name: &str) -> usize {
        let before = self.sessions.len();
        let changed = &mut self.changed;
        self.sessions.retain(|key, s| {
            let stays = s.name != name;
            if !stays {
                changed.session(key);
            }
            stays
        });
        self.firmly();
        before - self.sessions.len()
    }

    /// Forgets on which browsers a person signed in before.
    pub fn forget_browsers(&mut self, name: &str) {
        let (who, changed) = (who(name), &mut self.changed);
        self.known.retain(|key, (of, _)| {
            let stays = *of != who;
            if !stays {
                changed.known(key);
            }
            stays
        });
        self.firmly();
    }

    /// Keeps a secret that this session is shown now, in the place of one before.
    pub fn offer(&mut self, session: &str, secret: &str, now: Instant) {
        self.offers.retain(|_, o| since(o.begun, now) < OFFERED);
        let offer = Offer { secret: secret.into(), begun: now.into(), tries: 0 };
        self.offers.insert(digest(SESSION, session), offer);
    }

    /// The secret that this session was shown, for one more try to confirm it.
    pub fn offered(&mut self, session: &str, now: Instant) -> Option<String> {
        let offer = self.offers.get_mut(&digest(SESSION, session))?;
        offer.tries += 1;
        let good = offer.tries <= TRIES && since(offer.begun, now) < OFFERED;
        good.then(|| offer.secret.clone())
    }

    pub fn taken(&mut self, session: &str) {
        self.offers.remove(&digest(SESSION, session));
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
                    self.uncounted(&key);
                }
            }
            let new = Count { wrong: 0, last: now.into(), account: false };
            let c = self.counts.entry(key.clone()).or_insert(new);
            if since(c.last, now) >= FORGET {
                c.wrong = 0;
            }
            (c.wrong, c.last) = (c.wrong.saturating_add(1), now.into());
            self.changed.count(key, c.account);
        }
        self.changes += 1;
    }

    /// Takes back the count of a try that was right, or that was never checked. The tries of others
    /// still count.
    fn uncount(&mut self, keys: &[Digest]) {
        for key in keys {
            if let Some(c) = self.counts.get_mut(key) {
                c.wrong = c.wrong.saturating_sub(1);
                self.changed.count(key, c.account);
                if c.wrong == 0 {
                    self.counts.remove(key);
                }
            }
        }
        self.changes += 1;
    }

    fn uncounted(&mut self, key: &Digest) {
        if let Some(c) = self.counts.remove(key) {
            self.changed.count(key, c.account);
        }
    }
}

/// The cookie by which a browser is known again.
pub(crate) fn known_cookie(known: &str) -> String {
    format!("{KNOWN}={known}{COOKIE}; Max-Age={KNOWN_AGE}")
}

impl Machine<'_> {
    pub(crate) fn login(&self) -> Res<&Login> {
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

    /// What is stored for a person: the password hash, and what sessions hold on to.
    fn stored(&mut self, name: &str) -> Res<Option<(String, String)>> {
        let Keeper::Program(account) = self.login()?.keeper else {
            let Some(name) = self.account_name(name) else { return Ok(None) };
            return Ok(self.kept(&name)?.map(|k| (k.hash.clone(), k.mark())));
        };
        Ok(self.asked_for(account, name)?.map(|hash| (hash.clone(), hash)))
    }

    fn account(&mut self, name: &str) -> Res<Option<String>> {
        Ok(self.stored(name)?.map(|(_, mark)| mark))
    }

    /// Asks the program for the stored password hash of a person. It may only look.
    fn asked_for(&mut self, account: usize, name: &str) -> Res<Option<String>> {
        let name = self.heap.str(name.into(), Label::BEFORE)?;
        let may = std::mem::replace(&mut self.may, May::Look);
        let answer = self.call(account, vec![name]);
        self.may = may;
        self.maybe(&answer?)
    }

    /// Tells the script of a live page whether another person is signed in than before, or nobody.
    pub fn visitor(&self, request: &Request, now: Instant) -> Res<Option<Who>> {
        let Some(token) = request.session.as_deref() else { return Ok(None) };
        let (idle, total) = (self.config.site.idle, self.config.site.total);
        let logins = held(&self.shared.logins)?;
        let open = matches!(logins.open(&digest(SESSION, token), now, idle, total), Some(Ok(_)));
        let mark = digest("live", token);
        Ok(mark.get(..8).filter(|_| open).and_then(|m| u32::from_str_radix(m, 16).ok()).and_then(Who::new))
    }

    /// Who is signed in, if the session of this request is not over.
    pub fn person(&mut self, request: &Request, now: Instant) -> Res<Option<String>> {
        let Some(key) = request.session.as_deref().map(|s| digest(SESSION, s)) else { return Ok(None) };
        let (idle, total) = (self.config.site.idle, self.config.site.total);
        let found = held(&self.shared.logins)?.open(&key, now, idle, total);
        let (name, account) = match found {
            None => return Ok(None),
            Some(Err(why)) => return self.end(&key, why).map(|()| None),
            Some(Ok(found)) => found,
        };
        // Other requests go on meanwhile.
        if self.account(&name)?.is_none_or(|stored| digest("account", &stored) != account) {
            return self.end(&key, "the account changed").map(|()| None);
        }
        // Its owner may have signed out in the meantime. A page that asks for itself is no sign that somebody is there.
        let open = match request.live {
            Some(Asked::Refresh) => held(&self.shared.logins)?.sessions.contains_key(&key),
            _ => self.use_session(&key, now)?,
        };
        Ok(open.then_some(name))
    }

    fn end(&mut self, key: &Digest, why: &str) -> Res<()> {
        let ended = held(&self.shared.logins)?.close(key);
        if let Some(s) = ended {
            // Otherwise a restart would open it again.
            self.shared.save_logins()?;
            self.note(json!({ "event": "login.ended", "name": s.name, "reason": why }))?;
        }
        Ok(())
    }

    /// Sends a visitor to the log-in page, and back to where they wanted to go afterwards.
    pub fn to_login(&self, request: &Request) -> Res<Answer> {
        let mut to = self.login()?.path.to_string();
        if self.may == May::Look && self.gate.leads_to_page(&request.target) {
            to.push_str(&format!("?next={}", doom_code::url::percent_encoded(&request.target)));
        }
        Answer::redirect(to)
    }

    /// Where a visitor goes after the log-in: to `wanted` if that is a page of this program, or else
    /// to its first page.
    pub(crate) fn next(&self, wanted: Option<&String>) -> Res<String> {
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
        if !self.keeps_accounts() {
            return self.sign_in_page(&next, failed);
        }
        let path = self.login()?.path.to_string();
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
        self.frame(None, "Sign in", form.finish(), Label::NONE, if failed { 403 } else { 200 })
    }

    /// Looks up the account and asks for the check of the password, unless there were too many tries.
    pub fn try_login(&mut self, request: &Request, now: Instant) -> Res<Next> {
        let Some(name) = request.form.get("name") else {
            self.refused(Refused(400, "malformed"))?;
            return Ok(Next::Answer(Answer::plain(400)));
        };
        self.guess(request, name, Purpose::SignIn, now)
    }

    /// Asks for the check of a password that somebody gives for this name.
    pub(crate) fn guess(
        &mut self,
        request: &Request,
        name: &str,
        purpose: Purpose,
        now: Instant,
    ) -> Res<Next> {
        let form = &request.form;
        let Some(password) = form.get(field::PASSWORD) else {
            self.refused(Refused(400, "malformed"))?;
            return Ok(Next::Answer(Answer::plain(400)));
        };
        let fits = !name.is_empty() && name.chars().count() <= MAX_NAME;
        let fits = fits && password.chars().count() <= MAX_PASSWORD;
        // Sessions, counts and rights belong to the one form of a name.
        let name = self.account_name(name).filter(|_| !self.keeps_accounts()).unwrap_or_else(|| name.into());
        let (stored, mark) = if fits { self.stored(&name)?.unzip() } else { (None, None) };
        let known = request.known.as_deref();
        let admitted = held(&self.shared.logins)?.admit(&name, mark.as_deref(), known, now);
        let next = self.next(form.get("next"))?;
        // One that came too soon costs the same time as any other, or else that would tell who has an account.
        let slowed = admitted.is_none();
        let (keys, known) = admitted.unwrap_or_default();
        // Before the password is checked, or else a restart in between would give this try back.
        self.shared.save_logins()?;
        Ok(Next::Check(Guess {
            purpose,
            name,
            password: if fits { password.clone() } else { String::new() },
            code: form.get(field::CODE).cloned().unwrap_or_default(),
            slowed,
            stored,
            mark,
            keys,
            known,
            session: request.session.as_deref().map(|s| digest(SESSION, s)),
            next,
        }))
    }

    /// The same page once more. It does not say what was wrong: the name, the password, the code, or the number
    /// of tries.
    fn denied(&mut self, purpose: &Purpose, name: &str, next: &str) -> Res<Answer> {
        match purpose {
            Purpose::SignIn => self.login_page(Some(&next.to_string()), true),
            Purpose::Again => self.again_page(name, next, true),
            Purpose::Change(_) | Purpose::Link(..) => self.wrong_password(),
        }
    }

    /// Records a try. A name without an account may be a password in the wrong field.
    fn tried(&mut self, event: &str, name: &str, exists: bool) -> Res<()> {
        self.note(if exists { json!({ "event": event, "name": name }) } else { json!({ "event": event }) })
    }

    /// Too many passwords wait for their check already. The file still has this try until something else is
    /// saved, which errs on the safe side.
    pub fn too_busy(&mut self, guess: &Guess) -> Res<Answer> {
        held(&self.shared.logins)?.uncount(&guess.keys);
        self.refused(Refused(503, "too many log-ins at once"))?;
        Ok(Answer::plain(503))
    }

    /// Goes on once the password was checked.
    pub fn checked(&mut self, guess: &Guess, right: Res<bool>, now: Instant) -> Res<Answer> {
        let right = match right {
            Ok(right) => right,
            // There was nothing to be right or wrong about.
            Err(d) if matches!(guess.purpose, Purpose::Link(..)) => return Err(d),
            Err(d) => {
                self.doomed(d)?;
                false
            }
        };
        if let Purpose::Link(new, token) = &guess.purpose {
            return self.linked(token, new.hash()?, now);
        }
        // Whether the code was right is found out in any case.
        let proof = self.proof_of(guess)?;
        let good = right && !guess.slowed && !matches!(proof, Proof::Wrong);
        let Some(mark) = guess.mark.as_deref().filter(|_| good) else {
            let event = if guess.slowed { "login.slowed" } else { "login.failed" };
            self.tried(event, &guess.name, guess.stored.is_some())?;
            return self.denied(&guess.purpose, &guess.name, &guess.next);
        };
        self.use_proof(&guess.name, &proof)?;
        if let Purpose::Change(new) = &guess.purpose {
            return self.changed(guess, new.hash()?, now);
        }
        if let Some(old) = &guess.session {
            self.end(old, "a new log-in")?;
        }
        let mut answer = Answer::redirect(guess.next.clone())?;
        let mut logins = held(&self.shared.logins)?;
        logins.uncount(&guess.keys);
        let session = logins.start(&guess.name, mark, now)?;
        answer.cookies.push(format!("{SESSION}={session}{COOKIE}"));
        if guess.known {
            // Its owner is there, so earlier mistakes on it do not matter.
            guess.keys.iter().for_each(|key| logins.uncounted(key));
        } else {
            let known = logins.remember(&guess.name, now)?;
            answer.cookies.push(known_cookie(&known));
        }
        drop(logins);
        self.shared.save_logins()?;
        self.tried("login.ok", &guess.name, true)?;
        Ok(answer)
    }

    /// What the code is worth that came with a password. It is wrong if anything about the account changed since
    /// the password was read, such as by another log-in with the same code.
    fn proof_of(&mut self, guess: &Guess) -> Res<Proof> {
        if self.keeps_accounts() {
            return Ok(Proof::Unneeded);
        }
        let kept = self.kept(&guess.name)?;
        let proof = self.proof(&guess.name, kept.as_ref(), &guess.code)?;
        let same = kept.map(|k| k.mark()) == guess.mark;
        Ok(if same { proof } else { Proof::Wrong })
    }

    /// Stores the new password of somebody who knew the old one.
    fn changed(&mut self, guess: &Guess, hash: &str, now: Instant) -> Res<Answer> {
        held(&self.shared.logins)?.uncount(&guess.keys);
        self.new_password(&guess.name, hash)?;
        let mark = self.account(&guess.name)?.ok_or(FAULT)?;
        let mut answer = Answer::redirect(self.own_path(Page::Account)?)?;
        let mut logins = held(&self.shared.logins)?;
        logins.close_all(&guess.name);
        let session = logins.start(&guess.name, &mark, now)?;
        drop(logins);
        answer.cookies.push(format!("{SESSION}={session}{COOKIE}"));
        self.shared.save_logins()?;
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
