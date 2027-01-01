//! The mail that waits (SPEC.md section 14.13). A thread of its own hands it in, so that no visitor waits for
//! another server. It is kept in memory only: a mail can hold a link that nobody else may read.

use crate::doom::{doom, Doom, Res};
use crate::http::Client;
use crate::letter::{Kind, Letter, Sender};
use crate::machine::Config;
use crate::queue::{Next, Queue};
use crate::smtp::{self, Account, Refused};
use doom_code::mail::{mailbox, FROM, PASSWORD, USER};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::CertificateDer;
use rustls::RootCertStore;
use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

const NOT_THERE: Doom = doom("R050", "the secrets MAIL_USER and MAIL_PASSWORD are not provisioned");

/// Mails of each kind that wait at the same time, also for another try. Each kind has places of its own, so that
/// none of them keeps out the others.
const PLACES: [usize; 3] = [140, 30, 30];
/// How long a server waits before each further try. After the last one a mail is given up.
const PAUSES: [Duration; 3] = [Duration::from_secs(2), Duration::from_secs(60), Duration::from_secs(600)];
/// The same for a program that ends when its mail is on the way.
const SHORT_PAUSES: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(10)];

/// How often the thread that sends mail looks for notices whose time has come.
const LOOK: Duration = Duration::from_secs(60);
/// The same while the server ends.
const SHORT_LOOK: Duration = Duration::from_millis(50);

const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);

/// Networks and addresses that are counted at the same time, if there is no limit for all of them. Beyond that nobody
/// is counted, or else whoever has many networks could keep out everybody else. The limits for mail that is really
/// sent hold in any case.
const COUNTED: usize = 100_000;
/// Notices that an account gets at once. Further ones are joined into one that comes when the hour is over.
const NOTICES: u32 = 3;

/// How much somebody gets in a time, and how much all get together.
struct Window {
    length: Duration,
    each: u32,
    all: Option<u32>,
    since: Option<Instant>,
    found: HashMap<String, u32>,
    sum: u32,
}

impl Window {
    fn new(length: Duration, each: u32, all: Option<u32>) -> Self {
        Window { length, each, all, since: None, found: HashMap::new(), sum: 0 }
    }

    fn open(&mut self, who: &str, now: Instant) -> bool {
        if self.since.is_none_or(|t| now.saturating_duration_since(t) >= self.length) {
            self.since = Some(now);
            self.found.clear();
            self.sum = 0;
        }
        let found = self.found.get(who).copied().unwrap_or_default();
        self.all.is_none_or(|all| self.sum < all) && found < self.each
    }

    fn count(&mut self, who: &str) {
        if self.found.len() < COUNTED || self.found.contains_key(who) {
            *self.found.entry(who.into()).or_default() += 1;
        }
        self.sum += 1;
    }

    fn end(&self, now: Instant) -> Instant {
        self.since.unwrap_or(now) + self.length
    }
}

/// The same for an hour and for a day.
struct Limit([Window; 2]);

impl Limit {
    fn new(each: [u32; 2], all: Option<[u32; 2]>) -> Self {
        let [hour, day] = [(0, HOUR), (1, DAY)].map(|(i, length)| {
            Window::new(length, each.get(i).copied().unwrap_or(0), all.and_then(|all| all.get(i).copied()))
        });
        Limit([hour, day])
    }

    /// Whether one more fits. It counts only if it does, and if it is wanted.
    fn admit(&mut self, who: &str, wanted: bool, now: Instant) -> bool {
        // Each of them is asked, because that is also when an old one begins again.
        let open = self.0.iter_mut().fold(true, |open, w| w.open(who, now) && open);
        if open && wanted {
            self.0.iter_mut().for_each(|w| w.count(who));
        }
        open && wanted
    }
}

/// Who gets a link that somebody asked for. Each group has limits of its own, so that strangers use up nothing of
/// those who have an account, and nobody anything of those whose browser is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum To {
    /// Somebody without an account, who may join. The limit is for the mailbox.
    Stranger,
    /// Somebody who has an account of exactly this address.
    Account,
    /// The same, asked for by a browser on which they signed in before.
    Known,
}

/// Several notices for one account that wait to become one mail.
struct Joined {
    /// The last one of them.
    letter: Letter,
    /// What each of them says, and how often.
    what: Vec<(&'static str, u32)>,
    due: Instant,
}

impl Joined {
    fn letter(self) -> Letter {
        let Joined { mut letter, what, .. } = self;
        let rest = match letter.kind {
            Kind::Notice(last) => letter.body.strip_prefix(last).unwrap_or_default(),
            Kind::Program | Kind::Link => &letter.body,
        };
        let mut body = String::from("This happened within an hour:\n\n");
        for (what, times) in what {
            let times = if times == 1 { String::new() } else { format!(" ({times} times)") };
            body.push_str(&format!("- {what}{times}\n"));
        }
        body.push_str(rest);
        letter.body = body;
        letter
    }
}

struct Counts {
    waiting: [usize; 3],
    /// Mail that the program sends, by mailbox.
    mails: Limit,
    /// What people ask for: by network, and by network and address. It counts whether or not somebody has this
    /// address, so nobody learns that from it.
    networks: Limit,
    asked: Limit,
    /// Links that are really sent.
    strangers: Limit,
    accounts: Limit,
    known: Limit,
    /// Links to whom the program invites, by mailbox.
    invitations: Limit,
    /// By account. No other account counts here, so nobody can delay the notices of somebody else.
    notices: Window,
    joined: BTreeMap<String, Joined>,
}

pub(crate) struct Post {
    /// `None` says that the server is being stopped.
    queue: Queue<Option<Letter>>,
    counts: Mutex<Counts>,
}

impl Default for Post {
    fn default() -> Self {
        let counts = Counts {
            waiting: [0; 3],
            mails: Limit::new([5, 20], Some([1_000, 10_000])),
            networks: Limit::new([30, 100], None),
            asked: Limit::new([3, 6], None),
            strangers: Limit::new([3, 10], Some([50, 500])),
            accounts: Limit::new([3, 10], Some([100, 1_000])),
            known: Limit::new([3, 10], Some([50, 500])),
            invitations: Limit::new([3, 10], Some([200, 2_000])),
            notices: Window::new(HOUR, NOTICES, None),
            joined: BTreeMap::new(),
        };
        Post { queue: Queue::default(), counts: Mutex::new(counts) }
    }
}

impl Counts {
    /// Keeps a place for one more mail of this kind, if there is one.
    fn place(&mut self, kind: Kind) -> bool {
        let at = kind.at();
        match (self.waiting.get_mut(at), PLACES.get(at)) {
            (Some(waiting), Some(most)) if *waiting < *most => {
                *waiting += 1;
                true
            }
            _ => false,
        }
    }

    fn leave(&mut self, kind: Kind) {
        self.waiting.get_mut(kind.at()).into_iter().for_each(|n| *n = n.saturating_sub(1));
    }

    /// The notice, if it may go at once. Otherwise it waits and becomes a part of a later one.
    fn notice(&mut self, letter: Letter, what: &'static str, now: Instant) -> Option<Letter> {
        let open = self.notices.open(&letter.to, now) && !self.joined.contains_key(&letter.to);
        if open && self.place(letter.kind) {
            self.notices.count(&letter.to);
            return Some(letter);
        }
        let due = self.notices.end(now);
        let joined = self.joined.entry(letter.to.clone());
        let joined = joined.or_insert_with(|| Joined { letter: letter.clone(), what: Vec::new(), due });
        joined.letter = letter;
        match joined.what.iter_mut().find(|(same, _)| *same == what) {
            Some((_, times)) => *times = times.saturating_add(1),
            None => joined.what.push((what, 1)),
        }
        None
    }
}

/// What became of a mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Report {
    pub host: String,
    pub tries: usize,
    /// Why it was given up.
    pub failed: Option<&'static str>,
}

impl Post {
    fn counts(&self) -> MutexGuard<'_, Counts> {
        // Nothing here can stop half-way.
        self.counts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps a place for one more mail of the program to this address. `false` if there are too many already.
    pub fn place(&self, to: &str, now: Instant) -> bool {
        let mut counts = self.counts();
        if !counts.place(Kind::Program) {
            return false;
        }
        let open = counts.mails.admit(&mailbox(to), true, now);
        if !open {
            counts.leave(Kind::Program);
        }
        open
    }

    /// Counts that somebody asks for a link to this address, from this network if that is known. `false` if the
    /// network asked too often.
    pub fn ask(&self, network: Option<IpAddr>, to: &str, now: Instant) -> bool {
        let Some(network) = network.map(|n| n.to_string()) else { return true };
        let mut counts = self.counts();
        counts.networks.admit(&network, true, now)
            && counts.asked.admit(&format!("{network} {to}"), true, now)
    }

    /// Whether a link that somebody asked for may be sent. The work is the same if there is none to send, and then
    /// nothing is counted.
    pub fn link(&self, to: &str, group: To, wanted: bool, now: Instant) -> bool {
        let (mut counts, mailbox) = (self.counts(), mailbox(to));
        let (limit, who) = match group {
            To::Stranger => (&mut counts.strangers, mailbox.as_str()),
            To::Account => (&mut counts.accounts, to),
            To::Known => (&mut counts.known, to),
        };
        limit.admit(who, wanted, now)
    }

    /// Whether the program may invite somebody at this address. It counts whether or not there is an account.
    pub fn invite(&self, to: &str, now: Instant) -> bool {
        self.counts().invitations.admit(&mailbox(to), true, now)
    }

    /// Keeps a place for a link.
    pub fn link_place(&self) -> bool {
        self.counts().place(Kind::Link)
    }

    /// Gives back the place of a mail that was not sent, or has arrived.
    pub fn leave(&self, kind: Kind) {
        self.counts().leave(kind);
    }

    /// Forgets mail that is not sent after all.
    pub fn forget(&self, letters: Vec<Letter>) {
        // A notice gets its place only when it is sent.
        let placed = letters.iter().filter(|l| !matches!(l.kind, Kind::Notice(_)));
        placed.for_each(|l| self.leave(l.kind));
    }

    /// Sends mail for which there is a place. A notice needs none: without one, it is sent later.
    pub fn put(&self, letters: impl IntoIterator<Item = Letter>) {
        for letter in letters {
            let letter = match letter.kind {
                Kind::Notice(what) => self.counts().notice(letter, what, Instant::now()),
                Kind::Program | Kind::Link => Some(letter),
            };
            let Some(letter) = letter else { continue };
            let kind = letter.kind;
            if !self.queue.push(Some(letter)) {
                self.leave(kind);
            }
        }
    }

    /// How many are not on their way yet, also those that wait to become a part of another one.
    pub fn waiting(&self) -> usize {
        let counts = self.counts();
        counts.waiting.iter().sum::<usize>() + counts.joined.len()
    }

    /// Tries everything once more now and then gives it up, because the server ends.
    pub fn hurry(&self) {
        self.queue.push(None);
    }

    /// The joined notices whose time has come, or all of them.
    fn joined(&self, until: Option<Instant>) -> Vec<Letter> {
        let mut counts = self.counts();
        let due = counts.joined.iter().filter(|(_, j)| until.is_none_or(|until| j.due <= until));
        let due: Vec<String> = due.map(|(to, _)| to.clone()).collect();
        let mut letters = Vec::new();
        for to in due {
            let Some(joined) = counts.joined.remove(&to) else { continue };
            let letter = joined.letter();
            // There are never more of these than accounts, so they need no place that somebody else could hold.
            counts.waiting.get_mut(letter.kind.at()).into_iter().for_each(|n| *n += 1);
            if let Some(now) = until {
                counts.notices.open(&to, now);
                counts.notices.count(&to);
            }
            letters.push(letter);
        }
        letters
    }

    pub fn close(&self) {
        self.queue.close();
    }

    /// Hands mail in until the queue is closed, one after the other, and tells what became of each.
    pub fn carry(&self, courier: &Courier, tell: impl Fn(Report)) {
        self.carry_with(|letter| courier.hand_in(letter), tell);
    }

    fn carry_with(&self, hand_in: impl Fn(&Letter) -> Result<(), Refused>, tell: impl Fn(Report)) {
        // What failed waits here, with the time of its next try and how many there were.
        let mut later: Vec<(Instant, usize, Letter)> = Vec::new();
        // Whether the last one was a new one. Then one that waited comes first, or else new ones could keep it
        // waiting for ever.
        let mut new = false;
        let mut last = false;
        loop {
            let now = Instant::now();
            // No notice waits for its hour when the server ends.
            later.extend(self.joined(Some(now).filter(|_| !last)).into_iter().map(|letter| (now, 0, letter)));
            let next = later.iter().enumerate().min_by_key(|(_, (at, ..))| *at).map(|(i, (at, ..))| (i, *at));
            let due = next.is_some_and(|(_, at)| at <= now);
            let found = if due && new && !self.queue.closed() {
                Next::Late
            } else {
                // Nothing says that notices are joined meanwhile, so it looks now and then.
                let look = now + if last { SHORT_LOOK } else { LOOK };
                self.queue.pop(Some(next.map_or(look, |(_, at)| at.min(look))))
            };
            new = matches!(found, Next::One(_));
            let (tries, letter) = match (found, next.filter(|(_, at)| *at <= Instant::now())) {
                (Next::Closed, _) => return,
                (Next::One(Some(letter)), _) => (1, letter),
                (Next::One(None), _) => {
                    last = true;
                    let now = Instant::now();
                    later.iter_mut().for_each(|(at, ..)| *at = now);
                    continue;
                }
                (Next::Late, Some((i, _))) => {
                    let (_, tries, letter) = later.swap_remove(i);
                    (tries + 1, letter)
                }
                (Next::Late, None) => continue,
            };
            let failed = match (hand_in(&letter), PAUSES.get(tries - 1).filter(|_| !last)) {
                (Ok(()), _) => None,
                (Err(Refused::Now(_)), Some(pause)) => {
                    later.push((Instant::now() + *pause, tries, letter));
                    continue;
                }
                (Err(Refused::Now(why) | Refused::Always(why)), _) => Some(why),
            };
            // In this order: a stop that sees no mail any more must not come before the report about it.
            tell(Report { host: letter.relay.server.host, tries, failed });
            self.leave(letter.kind);
        }
    }

    /// Hands in all that waits, for a program that ends then.
    pub fn finish(&self, courier: &Courier) -> Vec<Report> {
        let mut reports = Vec::new();
        for letter in self.joined(None) {
            self.queue.push(Some(letter));
        }
        while let Next::One(letter) = self.queue.pop(Some(Instant::now())) {
            let Some(letter) = letter else { continue };
            let (mut tries, mut done) = (1, courier.hand_in(&letter));
            for pause in SHORT_PAUSES {
                if matches!(done, Err(Refused::Now(_))) {
                    thread::sleep(pause);
                    (tries, done) = (tries + 1, courier.hand_in(&letter));
                }
            }
            let failed = done.err().map(|(Refused::Now(why) | Refused::Always(why))| why);
            self.leave(letter.kind);
            reports.push(Report { host: letter.relay.server.host, tries, failed });
        }
        reports
    }
}

/// The authorities whose word counts for the mail server, instead of the usual ones.
#[derive(Debug, Clone)]
pub struct Roots(RootCertStore);

impl Roots {
    /// Reads certificates from a file, as PEM or DER.
    pub fn read(bytes: &[u8]) -> Result<Roots, String> {
        let pem: Result<Vec<_>, _> = CertificateDer::pem_slice_iter(bytes).collect();
        let mut found = pem.map_err(|_| "it holds no valid certificate")?;
        if found.is_empty() {
            found.push(CertificateDer::from(bytes.to_vec()));
        }
        let mut roots = RootCertStore::empty();
        for certificate in found {
            roots.add(certificate).map_err(|_| "it holds no valid certificate of an authority")?;
        }
        Ok(Roots(roots))
    }
}

/// Where mail goes.
enum Way {
    Server(Client, Account),
    /// For trying things out: one file for each mail.
    Folder(PathBuf),
}

pub(crate) struct Courier {
    way: Way,
    from: Sender,
}

impl Courier {
    pub fn new(config: &Config) -> Res<Courier> {
        let secret = |name: &str| config.secrets.get(name).filter(|value| !value.is_empty()).cloned();
        let from = secret(FROM).or_else(|| secret(USER));
        if let Some(folder) = &config.mail_folder {
            let from = Sender::new(&from.unwrap_or_else(|| "doom@localhost.example".into()))?;
            return Ok(Courier { way: Way::Folder(folder.clone()), from });
        }
        let (user, password) = (secret(USER).ok_or(NOT_THERE)?, secret(PASSWORD).ok_or(NOT_THERE)?);
        let from = Sender::new(&from.ok_or(NOT_THERE)?)?;
        let client = match &config.mail_roots {
            Some(Roots(roots)) => Client::trusting(roots.clone())?,
            None => Client::new()?,
        };
        Ok(Courier { way: Way::Server(client, Account { user, password }), from })
    }

    fn hand_in(&self, letter: &Letter) -> Result<(), Refused> {
        match &self.way {
            Way::Server(client, account) => smtp::send(client, account, &self.from, letter),
            Way::Folder(folder) => self.store(folder, letter),
        }
    }

    /// Writes a mail into the first file that is not there yet.
    fn store(&self, folder: &Path, letter: &Letter) -> Result<(), Refused> {
        const FAILED: Refused = Refused::Always("the mail could not be written into its folder");
        let message = letter.message(&self.from).map_err(|_| FAILED)?;
        std::fs::create_dir_all(folder).map_err(|_| FAILED)?;
        for n in 1..100_000 {
            // Whole or not there: whoever looks into the folder reads no half of a mail.
            let (part, whole) = (folder.join("part"), folder.join(format!("{n}.eml")));
            if !whole.exists() {
                return std::fs::write(&part, message)
                    .and_then(|()| std::fs::rename(part, whole))
                    .map_err(|_| FAILED);
            }
        }
        Err(FAILED)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    const ANN: &str = "ann@example.com";

    fn letter(to: &str, kind: Kind) -> Letter {
        let relay = doom_code::mail::Relay::parse("smtp.example.com").unwrap();
        let body = if let Kind::Notice(what) = kind { format!("{what}\n\nThe end.\n") } else { "x".into() };
        Letter { relay, to: to.into(), subject: "s".into(), body, html: false, kind }
    }

    /// Sends everything that waits now, at this time.
    fn sent(post: &Post, now: Instant) -> Vec<Letter> {
        let mut all = post.joined(Some(now));
        while let Next::One(letter) = post.queue.pop(Some(Instant::now())) {
            all.extend(letter);
        }
        all.iter().for_each(|letter| post.leave(letter.kind));
        all
    }

    #[test]
    fn nobody_is_flooded() {
        let (post, now) = (Post::default(), Instant::now());
        let many = |to: &str, at| (0..50).filter(|_| post.place(to, at)).count();
        assert_eq!(many(ANN, now), 5);
        // Other ways to write the same mailbox.
        for same in ["a.nn@example.com", "ann+1@example.com", "ANN+x@example.com"] {
            assert_eq!(many(same, now), 0, "{same}");
        }
        assert_eq!(many("bob@example.com", now), 5);
        let hours: usize = (1..24).map(|n| many(ANN, now + HOUR * n)).sum();
        assert_eq!(hours, 15);
        assert_eq!(many(ANN, now + DAY), 5);
        // Links and invitations have limits of their own.
        let links = |to: &str, group| (0..50).filter(|_| post.link(to, group, true, now)).count();
        assert_eq!((links(ANN, To::Account), links("bob@example.com", To::Account)), (3, 3));
        assert_eq!(
            (links("ann+1@example.com", To::Stranger), links("a.nn@example.com", To::Stranger)),
            (3, 0)
        );
        assert_eq!((0..50).filter(|_| post.invite("eve@example.com", now)).count(), 3);
    }

    #[test]
    fn nobody_uses_up_the_links_of_somebody_else() {
        let (post, now) = (Post::default(), Instant::now());
        // What is not sent does not count.
        for n in 0..10_000 {
            assert!(!post.link(&format!("x{n}@example.org"), To::Stranger, false, now));
            assert!(!post.link(ANN, To::Account, false, now));
        }
        // Everybody who may join, and everybody who has an account.
        for n in 0..1_000 {
            post.link(&format!("x{n}@example.org"), To::Stranger, true, now);
        }
        assert!(post.link("bob@example.com", To::Account, true, now));
        for n in 0..1_000 {
            post.link(&format!("x{n}@example.org"), To::Account, true, now);
        }
        assert!(!post.link(ANN, To::Account, true, now));
        assert!(post.link(ANN, To::Known, true, now) && post.invite("new@example.com", now));
    }

    #[test]
    fn a_network_asks_only_so_often() {
        let (post, now) = (Post::default(), Instant::now());
        let from = |n: u8| Some(IpAddr::from([192, 0, 2, n]));
        let asked = |n, to: &str| (0..50).filter(|_| post.ask(from(n), to, now)).count();
        assert_eq!((asked(1, ANN), asked(1, "bob@example.com"), asked(2, ANN)), (3, 0, 3));
        assert_eq!((0..50).filter(|n| post.ask(from(3), &format!("x{n}@example.com"), now)).count(), 30);
        // One network never uses up what an account gets in a day.
        let day: usize =
            (0..24).map(|h| (0..50).filter(|_| post.ask(from(4), ANN, now + HOUR * h)).count()).sum();
        assert!(day < 10, "{day}");
        // A network that nobody knows has no limit of its own.
        assert!((0..500).all(|_| post.ask(None, ANN, now)));
    }

    #[test]
    fn each_kind_has_its_places() {
        let (post, now) = (Post::default(), Instant::now());
        let placed = (0..1_000).filter(|n| post.place(&format!("a{n}@example.com"), now)).count();
        assert_eq!(placed, PLACES[0]);
        assert_eq!((0..1_000).filter(|_| post.link_place()).count(), PLACES[1]);
        post.put([letter(ANN, Kind::Notice("a"))]);
        assert_eq!(sent(&post, now).len(), 1);
        // All of them arrive, and then the limit for an hour counts.
        let mut sum = placed;
        while sum < 1_000 {
            (0..PLACES[0]).for_each(|_| post.leave(Kind::Program));
            sum += (0..PLACES[0]).filter(|n| post.place(&format!("b{sum}{n}@example.com"), now)).count();
        }
        (0..PLACES[0]).for_each(|_| post.leave(Kind::Program));
        assert!(!post.place("new@example.com", now) && post.place("new@example.com", now + HOUR));
    }

    /// There is always another new mail, and still the one that failed gets its next try.
    #[test]
    fn new_mail_does_not_keep_back_what_waits() {
        let post = Post::default();
        let (late, tries) = (letter(ANN, Kind::Link), std::cell::Cell::new(0));
        post.put([late.clone()]);
        let hand_in = |one: &Letter| {
            post.put([letter("bob@example.com", Kind::Program)]);
            if *one != late {
                thread::sleep(Duration::from_millis(1));
                return Ok(());
            }
            tries.set(tries.get() + 1);
            if tries.get() == 1 {
                Err(Refused::Now("busy"))
            } else {
                Ok(())
            }
        };
        let begun = Instant::now();
        post.carry_with(hand_in, |report| {
            if report.tries == 2 || begun.elapsed() > PAUSES[0] * 5 {
                post.close();
            }
        });
        assert_eq!(tries.get(), 2);
    }

    /// A notice that waits for its hour goes out when the server is stopped, and the stop waits for it.
    #[test]
    fn a_stop_sends_what_was_joined() {
        let post = Post::default();
        post.put((0..5).map(|_| letter(ANN, Kind::Notice("The app."))));
        assert_eq!(post.waiting(), 4);
        post.hurry();
        let sent = std::cell::RefCell::new(Vec::new());
        let hand_in = |letter: &Letter| {
            sent.borrow_mut().push(letter.body.clone());
            // One that comes while the server ends goes out as well.
            if sent.borrow().len() == 4 {
                post.put([letter.clone()]);
            }
            Ok(())
        };
        post.carry_with(hand_in, |_| {
            if sent.borrow().len() == 5 {
                post.close();
            }
        });
        assert_eq!(post.waiting(), 0);
        assert!(sent.borrow()[3].contains("- The app. (2 times)"));
    }

    #[test]
    fn no_notice_is_lost() {
        let (post, now) = (Post::default(), Instant::now());
        for _ in 0..20 {
            post.put([letter(ANN, Kind::Notice("The password."))]);
        }
        post.put([letter(ANN, Kind::Notice("The app."))]);
        post.put([letter("bob@example.com", Kind::Notice("The password."))]);
        let first = sent(&post, now);
        assert_eq!(first.iter().filter(|l| l.to == ANN).count(), 3);
        assert_eq!(first.len(), 4);
        assert!(sent(&post, now + HOUR / 2).is_empty());
        let rest = sent(&post, now + HOUR * 2);
        let [one] = rest.as_slice() else { panic!("{rest:?}") };
        let list = "- The password. (17 times)\n- The app.\n\n\nThe end.\n";
        assert_eq!(one.body, format!("This happened within an hour:\n\n{list}"));
        // Many accounts at once use up the places, and still each of them hears of it.
        let to: Vec<String> = (0..100).map(|n| format!("a{n}@example.com")).collect();
        to.iter().for_each(|to| post.put([letter(to, Kind::Notice("The app."))]));
        let mut all = sent(&post, now);
        assert_eq!(all.len(), PLACES[2]);
        all.extend(sent(&post, now + HOUR * 4));
        let mut found: Vec<String> = all.into_iter().map(|l| l.to).collect();
        found.sort();
        let mut to = to;
        to.sort();
        assert_eq!(found, to);
    }

    /// A notice that is not sent after all gives back nothing, because it had no place yet.
    #[test]
    fn what_is_forgotten_gives_back_only_its_own_place() {
        let (post, now) = (Post::default(), Instant::now());
        assert!(post.link_place());
        let notice = Kind::Notice("a");
        post.put([letter(ANN, notice)]);
        let waiting = |post: &Post, kind: Kind| post.counts().waiting[kind.at()];
        assert_eq!((waiting(&post, Kind::Link), waiting(&post, notice)), (1, 1));
        post.forget(vec![letter(ANN, notice), letter(ANN, Kind::Link)]);
        assert_eq!((waiting(&post, Kind::Link), waiting(&post, notice)), (0, 1));
        assert_eq!(sent(&post, now).len(), 1);
    }

    /// While the server ends, a mail that fails gets one more try and no time to wait for others.
    #[test]
    fn a_stop_does_not_wait_for_a_third_try() {
        let post = Post::default();
        post.put([letter(ANN, Kind::Link)]);
        post.hurry();
        let tried = Mutex::new(Vec::new());
        let begun = Instant::now();
        thread::scope(|s| {
            s.spawn(|| {
                let tell = |report: Report| {
                    tried.lock().unwrap().push(report.tries);
                    post.close();
                };
                post.carry_with(|_| Err(Refused::Now("busy")), tell);
            });
            while tried.lock().unwrap().is_empty() && begun.elapsed() < PAUSES[0] * 5 {
                thread::sleep(SHORT_LOOK);
            }
            post.close();
        });
        assert_eq!(*tried.lock().unwrap(), [2]);
    }
}
