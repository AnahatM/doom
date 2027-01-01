//! The web server (SPEC.md section 14.3). Threads read requests and write answers. Requests that could change
//! something are handled one after the other, on the thread that ran `main`, and those that only read by
//! several machines beside it.

use crate::builtins::NUMBERED;
use crate::db::Db;
use crate::doom::{doom, Doom, Res, FAULT};
use crate::guess::Guess;
use crate::hands::Hands;
use crate::jobs::{Clock, Plan};
use crate::live::{self, Asked, Part};
use crate::login::{IDLE, TOTAL};
use crate::machine::{Double, Machine, May, Turn};
use crate::operations::Operations;
use crate::post::{Courier, Report};
use crate::private;
use crate::proxy::Proxies;
use crate::queue::{self, Lanes, Queue};
use crate::records::Id;
use crate::request::{Fields, Gate, Limits, Refused, Request, Row, To, BODY, UNSAID};
use crate::sessions::full_path;
use crate::shared::held;
use crate::value::{Data, Heap, Label, Value};
use crate::wire::Timed;
use doom_code::flaws::names_credential;
use doom_code::origin::Origin;
use doom_code::route::{is_local, port, Access, Live, Login, Route};
use doom_code::{limits, served, status, Cap, Program};
use serde_json::{json, Value as Json};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::num::NonZero;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{mpsc, Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

/// Time to send a whole request, and time to take the answer.
const READ: Duration = Duration::from_millis(if cfg!(test) { 400 } else { 10_000 });
const WRITE: Duration = Duration::from_secs(30);
/// Connections that are open at the same time.
const CONNECTIONS: usize = 64;
/// Passwords that are checked at the same time, and that wait for it. Each check takes 19 MiB and a
/// good part of a processor, which others need too.
const CHECKERS: usize = 2;
const WAITING: usize = 16;
/// Requests that only read and are answered at the same time, at most.
pub const WORKERS: usize = 8;
/// Requests that wait for a machine to ask other servers for them. Each one also takes up a connection, and most of
/// those are for the pages.
const ASIDE: usize = 16;
const FULL: Refused = Refused(503, "too many requests aside");
/// What whoever writes a program for this server has to know.
const NAME_IT: &str =
    "A request that changes something names this server in the header Origin, as browsers do.\n";
/// As much as the thread has that runs `main`.
const STACK: usize = 64 * 1024 * 1024;
/// Bytes of files that are on their way to visitors at the same time. Slow visitors could otherwise fill
/// the memory with them.
const SENDING: usize = limits::FILE * 16;

/// The headers of every answer. Programs cannot add to them, so text from a visitor cannot either.
const HEADERS: &str = "X-Content-Type-Options: nosniff\r\n\
    Referrer-Policy: same-origin\r\n\
    Cross-Origin-Opener-Policy: same-origin\r\n\
    Cross-Origin-Resource-Policy: same-origin\r\n\
    Cache-Control: no-store\r\n\
    Connection: close\r\n";

/// The policy of every page. What a live page may do besides stands before `style-src`.
const POLICY: (&str, &str) = (
    "Content-Security-Policy: default-src 'none'; ",
    "style-src 'unsafe-inline'; img-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'\r\n",
);
/// What a page with a key leaves out of them.
const PICTURES: &str = "img-src 'self'; ";

/// Where the server can be reached, and how long people stay signed in.
#[derive(Debug, Clone)]
pub struct Site {
    pub listen: IpAddr,
    /// Further values of `Host`, with a port or without.
    pub hosts: Vec<String>,
    /// How long a session lasts without a request, and in any case. Longer times than the usual ones
    /// have no effect.
    pub idle: Duration,
    pub total: Duration,
    /// Whether visitors come only through a proxy that speaks HTTPS and says so.
    pub https: bool,
    /// Bytes that a request may carry after its headers. More than the usual number has no effect.
    pub body: usize,
    /// Requests that are answered in one minute for each address.
    pub rate: Option<u32>,
    /// Requests that only read and are answered at the same time. There are never more than the computer has
    /// processors. With 1, all requests are answered one after the other.
    pub workers: Option<usize>,
}

impl Default for Site {
    fn default() -> Self {
        Site {
            listen: Ipv4Addr::LOCALHOST.into(),
            hosts: Vec::new(),
            idle: IDLE,
            total: TOTAL,
            https: false,
            body: BODY,
            rate: None,
            workers: None,
        }
    }
}

impl Site {
    pub(crate) fn shorten(&mut self) {
        (self.idle, self.total) = (self.idle.min(IDLE), self.total.min(TOTAL));
        self.body = self.body.min(BODY);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Answer {
    pub status: u16,
    pub kind: &'static str,
    pub body: String,
    /// The path on this server to which the visitor is sent.
    pub location: Option<Box<str>>,
    /// Made by the runtime and not from anything that a visitor or a program says.
    pub cookies: Vec<String>,
    /// Sent instead of the body.
    pub file: Option<Arc<Vec<u8>>>,
    /// Whether a browser stores it instead of opening it.
    pub attachment: bool,
    /// The name for that, if the address ends with another one. It has only letters, digits, `-`, `_` and `.`.
    pub named: Option<Box<str>>,
    pub live: Part,
    /// Whether the page may load nothing at all, not even a picture of this server.
    pub sealed: bool,
}

impl Answer {
    /// An answer that says no more than its status.
    pub fn plain(status: u16) -> Self {
        let body = format!("{status} {}\n", meaning(status));
        Answer { status, kind: "text/plain; charset=utf-8", body, ..Answer::default() }
    }

    /// The answer to a request that no code of the program sees.
    fn refused(refused: Refused) -> Self {
        let mut answer = Answer::plain(refused.0);
        if refused == UNSAID {
            answer.body.push_str(NAME_IT);
        }
        answer
    }

    /// Whether this is what the runtime says when something is wrong, and no page of the program.
    fn error(&self) -> bool {
        let own = |answer: Answer| *self == answer;
        self.status >= 400
            && self.file.is_none()
            && (own(Answer::plain(self.status)) || own(Answer::refused(UNSAID)))
    }

    /// Whoever compiled the program, its visitors stay on this server.
    pub fn redirect(to: String) -> Res<Self> {
        if !is_local(&to) {
            return Err(doom("R020", "a redirect leads to a path of this server"));
        }
        Ok(Answer { location: Some(to.into()), ..Answer::plain(303) })
    }

    /// All of it but the bytes of a file, which are sent from where they are.
    pub fn bytes(&self, only_head: bool, https: bool) -> Vec<u8> {
        let own = if self.live == Part::Has { live::policy() } else { String::new() };
        let rest = if self.sealed { POLICY.1.replace(PICTURES, "") } else { POLICY.1.into() };
        let policy = format!("{}{own}{rest}", POLICY.0);
        let mut out = format!("HTTP/1.1 {} {}\r\n{policy}{HEADERS}", self.status, meaning(self.status));
        out.extend(self.live.header());
        if https {
            out.push_str("Strict-Transport-Security: max-age=31536000\r\n");
        }
        if let Some(to) = &self.location {
            out.push_str(&format!("Location: {to}\r\n"));
        }
        if self.status == 401 {
            out.push_str("WWW-Authenticate: Bearer\r\n");
        }
        for cookie in &self.cookies {
            out.push_str(&format!("Set-Cookie: {cookie}\r\n"));
        }
        if self.attachment {
            let name = self.named.as_ref().map(|n| format!("; filename=\"{n}\"")).unwrap_or_default();
            out.push_str(&format!("Content-Disposition: attachment{name}\r\n"));
        }
        let length = self.file.as_ref().map_or(self.body.len(), |file| file.len());
        out.push_str(&format!("Content-Type: {}\r\nContent-Length: {length}\r\n\r\n", self.kind));
        if !only_head {
            out.push_str(&self.body);
        }
        out.into_bytes()
    }
}

pub(crate) fn meaning(status: u16) -> &'static str {
    if let Some(meaning) = status::meaning(status) {
        return meaning;
    }
    match status {
        303 => "See Other",
        401 => "Unauthorized",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        408 => "Request Timeout",
        412 => "Precondition Failed",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        421 => "Misdirected Request",
        429 => "Too Many Requests",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    }
}

/// What a machine has to do next, and where another thread waits for the answer.
pub(crate) enum Task {
    /// What a connection has read. Refusals take the same way, so that each is on record before the
    /// visitor hears of it.
    Read(Result<Request, Refused>, Visitor),
    /// A password was checked.
    Checked(Guess, Res<bool>, Visitor),
    /// What became of a mail.
    Mailed(Report),
    /// Another thread cannot go on, so the server ends.
    Stop(Doom),
    /// Somebody who may do that stops the server, or tried without the right to.
    Stopping,
    StopRefused,
    /// Nothing runs any more.
    Stopped,
}

/// Where an answer goes, and what is known about the request apart from what it says.
pub(crate) struct Visitor {
    to: Option<Sender<Answer>>,
    /// When all of the request was there.
    came: Instant,
    pub id: Option<Id>,
}

impl Visitor {
    pub fn new(to: Sender<Answer>, id: Option<Id>) -> Visitor {
        Visitor { to: Some(to), came: Instant::now(), id }
    }

    /// Sends the answer. One that the runtime made for a mistake names the request, so that a visitor can tell
    /// whoever has the log which one it was.
    fn send(mut self, mut answer: Answer) {
        if let Some(id) = self.id.filter(|_| answer.error()) {
            answer.body.push_str(&format!("Request {id}\n"));
        }
        // The visitor may be gone by now.
        self.to.take().map(|to| to.send(answer));
    }
}

impl Task {
    fn id(&self) -> Option<Id> {
        match self {
            Task::Read(_, visitor) | Task::Checked(.., visitor) => visitor.id,
            _ => None,
        }
    }

    /// Whether it may wait for another server for a long time. With one machine, that is the one for the changes.
    fn aside(&self, gate: &Gate) -> bool {
        matches!(self, Task::Read(Ok(request), _) if gate.row(request) == Row::Aside)
    }
}

impl Drop for Visitor {
    /// Whoever waits for a machine that broke down gets an answer all the same.
    fn drop(&mut self) {
        if self.to.is_some() && thread::panicking() {
            let (to, came, id) = (self.to.take(), self.came, self.id);
            Visitor { to, came, id }.send(Answer::plain(500));
        }
    }
}

/// Where requests wait for a machine.
#[derive(Clone)]
struct Desk {
    operations: Arc<Operations>,
    /// Handled one after the other.
    changes: Arc<Queue<Task>>,
    /// Handled side by side. Without rows of their own, they wait with the others.
    reads: Option<Arc<Lanes<Task>>>,
}

impl Desk {
    /// Puts what a connection has read where it belongs. A refusal changes nothing.
    fn hand_in(&self, read: Result<Request, Refused>, gate: &Gate, visitor: Visitor) -> bool {
        let row = read.as_ref().map_or(Row::Reads, |r| gate.row(r));
        let task = Task::Read(read, visitor);
        match (&self.reads, row) {
            (Some(reads), Row::Reads) => reads.push(task),
            (Some(reads), Row::Aside) => reads.push_aside(task).unwrap_or_else(|task| {
                let Task::Read(_, visitor) = task else { return false };
                reads.push(Task::Read(Err(FULL), visitor))
            }),
            _ => self.changes.push(task),
        }
    }

    fn close(&self) {
        self.changes.close();
        self.reads.iter().for_each(|q| q.close());
    }
}

/// How a request goes on.
pub(crate) enum Next {
    Answer(Answer),
    Check(Guess),
}

/// What the server answers, from what the program and the operator say.
pub(crate) fn gate(program: &Program, site: &Site, proxies: &Proxies) -> Gate {
    let mut hosts = Vec::new();
    if let Some(port) = granted_port(program) {
        // Behind a proxy, the names of this machine would be a way around it.
        let own: &[&str] = if site.https { &[] } else { &["localhost", "127.0.0.1"] };
        for host in own.iter().copied().chain(site.hosts.iter().map(String::as_str)) {
            hosts.push(format!("{host}:{port}"));
            // Browsers leave out port 80, and an operator says how a proxy passes the name.
            if port == 80 || site.hosts.iter().any(|h| h == host) {
                hosts.push(host.into());
            }
        }
    }
    let limits = Limits { https: site.https, body: site.body, rate: site.rate, proxies: proxies.clone() };
    Gate::new(&program.routes, program.login.as_ref(), hosts, limits).with_tools(program.toolbox.as_ref())
}

pub(crate) fn granted_port(program: &Program) -> Option<u16> {
    let entry = program.modules.get(program.entry)?;
    port(entry.manifest.get(&Cap::HttpServe)?.first()?)
}

/// Starts to accept requests, which are handed in at `desk`.
fn open(m: &Machine, listener: TcpListener, desk: Desk) -> Res<SocketAddr> {
    let address = listener.local_addr().map_err(|_| FAULT)?;
    let gate = m.gate.clone();
    start(move || {
        let _ = catch_unwind(AssertUnwindSafe(|| accept(&listener, &gate, &desk)));
        // A server that hears nobody must not look as if it were running.
        desk.changes.push(Task::Stop(FAULT));
    })?;
    Ok(address)
}

/// Takes a database for the only server that uses it. The lock is on a file beside it, because the engine has
/// locks of its own on the database, and closing that file here would open them.
fn alone(database: &Path) -> Res<File> {
    // One database can have several names.
    let mut name = full_path(database).into_os_string();
    name.push("-server");
    let file = OpenOptions::new().write(true).create(true).truncate(false).open(name);
    let file = file.map_err(|_| doom("R050", "no file can be written beside the database"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => {
            Err(doom("R050", "another server uses this database, and there can be only one"))
        }
        // Some network drives have no locks. There the engine has none either.
        Err(TryLockError::Error(_)) => Ok(file),
    }
}

fn start(work: impl FnOnce() + Send + 'static) -> Res<()> {
    let started = thread::Builder::new().spawn(work);
    started.map(drop).map_err(|_| doom("R050", "the server could not start"))
}

/// The server is being stopped and begins nothing new.
pub(crate) const ENDING: Refused = Refused(503, "the server is being stopped");

/// The request that brought a password.
fn asked(guess: &Guess) -> To {
    guess.page().map_or(To::Login, To::Own)
}

type Waiting = Mutex<Receiver<(Guess, Visitor)>>;

/// The way to the threads that check passwords.
struct Checks {
    to: SyncSender<(Guess, Visitor)>,
    /// Tries that wait and did not come too soon. The others are checked too, so that the time says nothing, and
    /// no number of them may keep out whoever knows the password. Both hear that there are too many at the same
    /// moment, because that would tell them apart.
    waiting: Arc<AtomicUsize>,
}

impl Checks {
    /// Gives back what does not fit.
    fn hand_in(&self, guess: Guess, visitor: Visitor) -> Result<(), Box<(Guess, Visitor)>> {
        // Only the machine that makes the changes adds to this.
        if self.waiting.load(Ordering::SeqCst) >= WAITING {
            return Err(Box::new((guess, visitor)));
        }
        let counts = usize::from(!guess.slowed);
        self.waiting.fetch_add(counts, Ordering::SeqCst);
        self.to.try_send((guess, visitor)).map_err(|e| {
            self.waiting.fetch_sub(counts, Ordering::SeqCst);
            let (TrySendError::Full(back) | TrySendError::Disconnected(back)) = e;
            Box::new(back)
        })
    }
}

/// Checks passwords, one after the other.
fn check(waiting: &Waiting, count: &AtomicUsize, changes: &Queue<Task>) {
    loop {
        let next = waiting.lock().ok().and_then(|w| w.recv().ok());
        let Some((guess, visitor)) = next else { return };
        count.fetch_sub(usize::from(!guess.slowed), Ordering::SeqCst);
        let right = catch_unwind(|| guess.check()).unwrap_or(Err(FAULT));
        if !changes.push(Task::Checked(guess, right, visitor)) {
            return;
        }
    }
}

/// Answers requests that only read, until the queue is closed. A machine that breaks down is replaced by a
/// new one, and one that cannot go on ends the server.
pub(crate) fn read(double: &Double, number: usize, reads: &Lanes<Task>, changes: &Queue<Task>) {
    loop {
        let (mut ready, mut id) = (false, None);
        let work = || -> Res<()> {
            let mut m = double.machine()?;
            ready = true;
            while let Some((task, place)) = reads.pop() {
                let _work = double.shared.operations.work(number, place.is_some());
                id = task.id();
                m.take(task, None)?;
            }
            Ok(())
        };
        let end = match catch_unwind(AssertUnwindSafe(work)) {
            Ok(end) => end,
            Err(_) if ready => double.broke_down(id),
            Err(_) => Err(FAULT),
        };
        match end {
            Ok(()) if reads.closed() => return,
            Ok(()) => {}
            Err(d) => {
                changes.push(Task::Stop(d));
                return;
            }
        }
    }
}

fn accept(listener: &TcpListener, gate: &Arc<Gate>, desk: &Desk) {
    let places = &desk.operations.places;
    let (its_gate, its_desk) = (gate.clone(), desk.clone());
    let hands =
        Hands::new(move |(stream, _place): (TcpStream, Arc<()>)| connection(stream, &its_gate, &its_desk));
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            // Such as too many open files, which can only get better with time.
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        if Arc::strong_count(places) > CONNECTIONS {
            continue;
        }
        hands.give((stream, places.clone()));
    }
}

fn connection(stream: TcpStream, gate: &Gate, desk: &Desk) {
    let peer = stream.peer_addr().map(|a| a.ip()).ok();
    let mut stream = Timed { stream, until: Instant::now() + READ, ends: None };
    let read = gate.admit(gate.read(&mut stream), peer, Instant::now()).map(|r| gate.understood(r));
    let only_head = read.as_ref().is_ok_and(|r| r.method == "HEAD");
    let answer = match desk.operations.enter() {
        Some(open) => {
            let (send, receive) = mpsc::channel();
            // There is no answer only if the program has ended.
            let handed_in = desk.hand_in(read, gate, Visitor::new(send, desk.operations.id()));
            receive.recv().ok().filter(|_| handed_in).map(|answer| (answer, Some(open)))
        }
        None => {
            desk.operations.numbers.refused(ENDING);
            Some((Answer::plain(ENDING.0), None))
        }
    };
    // Until the visitor has it, a stop waits for this answer.
    let Some((answer, _open)) = answer else { return };
    stream.until = Instant::now() + WRITE;
    let file = answer.file.as_ref().filter(|_| !only_head);
    let sent = stream
        .write_all(&answer.bytes(only_head, gate.https()))
        .and_then(|()| file.map_or(Ok(()), |file| stream.write_all(file)));
    drop(answer);
    if sent.is_err() {
        return;
    }
    // Closing with unread bytes would make some systems throw the answer away.
    let _ = stream.stream.shutdown(Shutdown::Write);
    stream.until = Instant::now() + Duration::from_secs(1);
    let mut rest = [0; 4096];
    for _ in 0..256 {
        if !matches!(stream.read(&mut rest), Ok(1..)) {
            return;
        }
    }
}

/// Ends the work of all threads when the server ends, however that happens.
struct Closing<'s, 'a>(&'s Double<'a>, Desk);

impl Drop for Closing<'_, '_> {
    fn drop(&mut self) {
        self.0.shared.stop();
        self.0.shared.post.close();
        self.1.close();
    }
}

impl Machine<'_> {
    /// Serves until the process is stopped, or until something happens after which the server cannot go on.
    pub fn serve(&mut self, listener: TcpListener, courier: Option<Courier>) -> Res<()> {
        let readers = self.readers()?;
        let changes = Arc::new(Queue::default());
        let reads = (readers > 1).then(|| Arc::new(Lanes::new(readers, ASIDE)));
        let shared = self.shared.clone();
        let operations = &shared.operations;
        let desk = Desk { operations: operations.clone(), changes: changes.clone(), reads: reads.clone() };
        // Each of them has a connection that waits for the answer, so there are never more.
        let (to, waiting) = sync_channel(CONNECTIONS + 1);
        let checks = Checks { to, waiting: Arc::default() };
        let waiting = Arc::new(Mutex::new(waiting));
        for _ in 0..if self.program.login.is_some() { CHECKERS } else { 0 } {
            let (waiting, count, changes) = (waiting.clone(), checks.waiting.clone(), changes.clone());
            start(move || check(&waiting, &count, &changes))?;
        }
        let double = self.double();
        thread::scope(|s| {
            let _closing = Closing(&double, desk.clone());
            for (reads, number) in reads.iter().flat_map(|q| (1..=readers).map(move |n| (q, n))) {
                let (double, changes) = (&double, &changes);
                let work = move || read(double, number, reads, changes);
                let started = thread::Builder::new().stack_size(STACK).spawn_scoped(s, work);
                started.map_err(|_| doom("R050", "the server could not start"))?;
            }
            let beside = if reads.is_some() { readers } else { 0 };
            if !operations.serve(&changes, reads.as_ref(), beside) {
                // Somebody stopped the server while `main` was running, which may have written mail.
                let sent = courier.as_ref().map_or(Ok(()), |courier| {
                    let _work = operations.work(0, false);
                    self.finish_mail(courier)
                });
                operations.last_word();
                sent?;
                self.ends()?;
                return self.report();
            }
            if let Some(courier) = courier {
                let (shared, changes) = (self.shared.clone(), changes.clone());
                let tell = move |report| {
                    changes.push(Task::Mailed(report));
                };
                let started =
                    thread::Builder::new().spawn_scoped(s, move || shared.post.carry(&courier, tell));
                started.map_err(|_| doom("R050", "the server could not start"))?;
            }
            let address = open(self, listener, desk)?;
            self.tell(&format!("serving http://{address}"))?;
            self.report()?;
            let mut plan = Plan::new(&self.program.jobs, Clock::now());
            loop {
                // A request that waits comes between two jobs, and a job between two requests.
                let due = plan.due(Clock::now()).filter(|_| !operations.stopping());
                if let Some(at) = due {
                    let _work = operations.work(0, false);
                    self.job(at)?;
                    plan.done(at, Clock::now());
                }
                let wait = if due.is_some() { Some(Instant::now()) } else { plan.wake(Clock::now()) };
                match changes.pop(wait) {
                    queue::Next::One(Task::Stopped) => {
                        self.ends()?;
                        return self.report();
                    }
                    queue::Next::One(task) => {
                        let _work = operations.work(0, task.aside(&self.gate));
                        self.take(task, Some(&checks))?;
                    }
                    queue::Next::Late => {}
                    queue::Next::Closed => return Ok(()),
                }
            }
        })
    }

    /// Takes the database for this server, and begins to answer the operator. No port is open to others yet.
    pub fn take_database(&mut self) -> Res<Option<File>> {
        self.outside()?;
        self.begin_private(self.port()?)?;
        self.config.db.as_deref().filter(|_| self.may_use_db()).map(alone).transpose()
    }

    /// Takes the port. This is the last thing before the program changes anything, so that a server that is refused never
    /// opens it.
    pub fn listen(&self) -> Res<TcpListener> {
        TcpListener::bind((self.config.site.listen, self.port()?)).map_err(|e| match e.kind() {
            ErrorKind::AddrInUse => doom(
                "R050",
                "the server could not listen on this address and port, because another program does",
            ),
            _ => doom("R050", "the server could not listen on this address and port"),
        })
    }

    fn port(&self) -> Res<u16> {
        let granted = self.grants.get(self.program.entry).is_some_and(|g| g.contains_key(&Cap::HttpServe));
        granted_port(self.program).filter(|_| granted).ok_or(doom("R020", "capability was not granted"))
    }

    /// Answers on the address of the operator, if there is one and the program cannot reach it.
    fn begin_private(&self, port: u16) -> Res<()> {
        let Some(private) = &self.config.operator.private else { return Ok(()) };
        const REACHED: Doom = doom("R020", "the program could reach the address or the file of the operator");
        let own = private.listener.local_addr().map_err(|_| FAULT)?;
        // Some systems give one port to two servers if their addresses differ.
        if own.port() == port {
            return Err(doom("R020", "the operator needs another port than the visitors"));
        }
        // A name never leads to this computer or its network, which the client looks after.
        let granted = self.grants.iter().filter_map(|g| g.get(&Cap::Net)).flatten();
        let to_own = |o: Origin| o.address().is_some_and(|to| private::reached(own, to, o.port));
        if granted.filter_map(|p| Origin::parse(p)).any(to_own)
            || private.control.as_deref().is_some_and(|file| self.reaches(file))
        {
            return Err(REACHED);
        }
        private::begin(&self.shared.operations, &private.listener)
            .map_err(|_| doom("R050", "the server could not start"))
    }

    /// Says that a stop is done.
    fn ends(&mut self) -> Res<()> {
        self.turn.id = None;
        self.note(json!({ "event": "server.stopped" }))?;
        self.tell("stopped; nothing was cut off")
    }

    /// How many machines answer the requests that only read. With one, it is this one.
    fn readers(&mut self) -> Res<usize> {
        let processors = thread::available_parallelism().map_or(1, NonZero::get);
        // Each of them has a copy of the constants, which are all that there is after `main`.
        let room = limits::HEAP / self.heap.used().max(1);
        let wanted = self.config.site.workers.unwrap_or(WORKERS).min(WORKERS);
        let wanted = wanted.min(processors).min(room).max(1);
        // The steps of two requests between each other would help nobody.
        let wanted = if self.config.trace.is_some() { 1 } else { wanted };
        if !self.may_use_db() {
            return Ok(wanted);
        }
        // Nobody else can open a private database in memory.
        if self.config.db.is_none() {
            return Ok(1);
        }
        // Also for one machine: whoever copies the database is another one.
        if self.db()?.beside_readers()? || wanted == 1 {
            return Ok(wanted);
        }
        self.tell("this database cannot be read and changed at the same time; requests are answered one after the other")?;
        Ok(1)
    }

    /// Does what one thread asked for, and answers. Only the machine that makes the changes gets the way to the
    /// threads that check passwords.
    fn take(&mut self, task: Task, checks: Option<&Checks>) -> Res<()> {
        *self.turn = Turn { id: task.id(), used: 0 };
        let (to, done, visitor) = match task {
            Task::Stop(d) => return Err(d),
            Task::Mailed(report) => {
                self.mailed(report)?;
                return self.report();
            }
            Task::Stopped => return Ok(()),
            Task::Stopping => {
                self.note(json!({ "event": "server.stopping" }))?;
                self.tell("stopping; visitors get status 503 from now on")?;
                return self.report();
            }
            Task::StopRefused => {
                self.note(json!({ "event": "server.stop_refused" }))?;
                self.tell("somebody without the control file tried to stop this server")?;
                return self.report();
            }
            Task::Read(Ok(request), visitor) => match self.answer(&request)? {
                Next::Answer(done) => (Some(request.to), done, visitor),
                Next::Check(guess) => match checks.ok_or(FAULT)?.hand_in(guess, visitor) {
                    Ok(()) => return self.report(),
                    Err(back) => {
                        let (guess, visitor) = *back;
                        let done = self.too_busy(&guess)?;
                        (Some(asked(&guess)), self.logged_in(&guess, done)?, visitor)
                    }
                },
            },
            Task::Read(Err(refused), visitor) => {
                self.refused(refused)?;
                (None, Answer::refused(refused), visitor)
            }
            Task::Checked(guess, right, visitor) => {
                let done = self.stage(true, |m| m.checked(&guess, right, Instant::now()))?;
                let done = self.logged_in(&guess, done.unwrap_or_else(|stopped| stopped))?;
                (Some(asked(&guess)), done, visitor)
            }
        };
        if let Some(to) = to {
            self.count(to, done.status, visitor.came.elapsed())?;
        }
        self.report()?;
        visitor.send(done);
        self.after_answer()
    }

    /// Counts an answer, and puts it on record if it took longer than the operator wants.
    fn count(&self, to: To, status: u16, took: Duration) -> Res<()> {
        let operations = &self.shared.operations;
        operations.numbers.answered(to, status, took, self.turn.used);
        self.slow(took, |ms| {
            let route = operations.numbers.name(to);
            json!({ "fuel": self.turn.used, "ms": ms, "route": route, "status": status })
        })
    }

    /// Writes a line about something that took too long.
    pub fn slow(&self, took: Duration, line: impl FnOnce(u64) -> Json) -> Res<()> {
        let operator = self.shared.operations.operator();
        if operator.slow.is_none_or(|most| took < most) {
            return Ok(());
        }
        let ms = u64::try_from(took.as_millis()).unwrap_or(u64::MAX);
        self.shared.log(&operator.log.slow(line(ms), self.turn.id))
    }

    /// Records the answer to a password.
    fn logged_in(&mut self, guess: &Guess, answer: Answer) -> Res<Answer> {
        let path = match guess.page() {
            Some(page) => self.own_path(page)?,
            None => self.login()?.path.to_string(),
        };
        self.answered("POST", &path, None, answer)
    }

    pub fn refused(&mut self, refused: Refused) -> Res<()> {
        self.shared.operations.numbers.refused(refused);
        let Refused(status, reason) = refused;
        self.note(json!({ "event": "http.refused", "status": status, "reason": reason }))
    }

    pub fn answered(
        &mut self,
        method: &str,
        route: &str,
        live: Option<Asked>,
        answer: Answer,
    ) -> Res<Answer> {
        self.module = self.program.entry;
        let mut event =
            json!({ "event": "http.request", "method": method, "route": route, "status": answer.status });
        if let Some((live, event)) = live.zip(event.as_object_mut()) {
            event.insert("live".into(), json!(live.name()));
        }
        self.note(event)?;
        Ok(answer)
    }

    /// Answers one request, or says which password must be checked first.
    pub fn answer(&mut self, request: &Request) -> Res<Next> {
        // Nothing sends such a request here, and the connection to the database would refuse the change.
        if self.reader && self.gate.row(request) == Row::Changes {
            return Err(FAULT);
        }
        let login = self.program.login.as_ref().map(|l| l.path.to_string()).unwrap_or_default();
        #[cfg(test)]
        assert!(request.target != "/broken", "a test wants this machine to break down");
        let (method, path, done) = match request.to {
            To::Route(at) => {
                let route = self.program.routes.get(at).ok_or(FAULT)?;
                let may = if route.aside { May::Ask } else { route.method.only_reads().into() };
                let done = self.stage(may, |m| m.handle(request, route))?;
                (route.method.name(), route.path.to_string(), done)
            }
            To::LoginPage => {
                ("GET", login, self.stage(true, |m| m.login_page(request.query.get("next"), false))?)
            }
            To::Login => match self.stage(true, |m| m.try_login(request, Instant::now()))? {
                Ok(Next::Check(guess)) => return Ok(Next::Check(guess)),
                Ok(Next::Answer(done)) => ("POST", login, Ok(done)),
                Err(stopped) => ("POST", login, Err(stopped)),
            },
            To::Tools => return self.agent(request).map(Next::Answer),
            To::Logout => ("POST", Login::logout().to_string(), self.stage(true, |m| m.logout(request))?),
            To::Own(page) => {
                let done = self.stage(true, |m| m.own_page(page, request, Instant::now()))?;
                let done = match done {
                    Ok(Next::Check(guess)) => return Ok(Next::Check(guess)),
                    Ok(Next::Answer(done)) => Ok(done),
                    Err(stopped) => Err(stopped),
                };
                (if request.only_reads() { "GET" } else { "POST" }, self.own_path(page)?, done)
            }
        };
        self.answered(method, &path, request.live, done.unwrap_or_else(|stopped| stopped)).map(Next::Answer)
    }

    /// Runs the program for one request. A doom ends this request and not the server: otherwise anyone who
    /// finds a request that dooms could switch the server off.
    pub fn stage<T>(
        &mut self,
        may: impl Into<May>,
        work: impl FnOnce(&mut Self) -> Res<T>,
    ) -> Res<Result<T, Answer>> {
        self.step(may, work, Self::doomed).map(|done| done.ok_or_else(|| Answer::plain(500)))
    }

    /// Runs the program for one thing that it has to do, with values and a budget of its own. If it is doomed,
    /// `stopped` puts that on record, and the result is `None`.
    pub fn step<T>(
        &mut self,
        may: impl Into<May>,
        work: impl FnOnce(&mut Self) -> Res<T>,
        stopped: impl FnOnce(&mut Self, Doom) -> Res<()>,
    ) -> Res<Option<T>> {
        self.heap = Heap::of(&self.shared.memory);
        self.fuel = self.config.fuel;
        self.may = may.into();
        self.files.forget();
        self.one_step = true;
        self.saved.clear();
        self.module = self.program.entry;
        let done = work(self);
        self.turn.used += self.config.fuel - self.fuel.min(self.config.fuel);
        let done = done.and_then(|done| {
            self.db.as_ref().map_or(Ok(()), Db::commit)?;
            Ok(done)
        });
        // Mail about something that was undone would be wrong.
        if done.is_ok() {
            self.post_mail()?;
        } else {
            self.drop_mail();
        }
        done.map_or_else(
            |d| {
                // Half of a change, such as a payment without its order, would be worse than none. This comes
                // before the record, because a disk that is full takes no record. And the record comes before
                // an error of this, because it holds the reason.
                let undone = self.db.as_ref().map_or(Ok(false), Db::undo);
                let files = self.unsave();
                stopped(self, d)?;
                if undone? {
                    self.note(json!({ "event": "db.undone" }))?;
                }
                if let Some((gone, left)) = files? {
                    self.note(json!({ "event": "fs.undone", "files": gone, "left": left }))?;
                }
                Ok(None)
            },
            |done| Ok(Some(done)),
        )
    }

    /// Finds out who is signed in, if the route wants that, and runs the handler.
    pub(crate) fn handle(&mut self, request: &Request, route: &Route) -> Res<Answer> {
        let mut args = Vec::new();
        let mut label = Label::U;
        let person = match route.access {
            Access::Public => None,
            Access::Guard(guard) => {
                let asked = self.received(request, Label::ASKED)?;
                let who = self.call(guard, vec![asked])?;
                // Someone without a name is nobody.
                let Some(name) = self.maybe(&who)?.filter(|name| !name.is_empty()) else {
                    self.refused(Refused(403, "guard"))?;
                    return Ok(Answer::plain(403));
                };
                Some((name, who.deep()))
            }
            Access::Login => {
                let Some(name) = self.person(request, Instant::now())? else {
                    self.refused(Refused(303, "not signed in"))?;
                    return self.to_login(request);
                };
                if let Some(answer) = self.held_up(request, route, &name, Instant::now())? {
                    return Ok(answer);
                }
                Some((name, Label::NONE))
            }
        };
        if let Some((name, known)) = person {
            // Everybody who is signed in may see what is shared, and still nobody else.
            label = label.join(Label::PRIVATE);
            if route.personal() {
                label = label.join(Label::ALONE);
            }
            args.push(self.known(name, known, label)?);
        }
        args.insert(0, self.received(request, label)?);
        if route.upload {
            args.push(self.uploads(request, label)?);
        }
        if let Some(body) = &route.json {
            match self.body(&request.body, body, label)? {
                Ok(body) => args.push(body),
                Err(problem) => return Ok(problem),
            }
        }
        let answer = self.call(route.handler, args)?;
        let mut answer = self.reply(&answer)?;
        // A browser takes the end of the address, and nobody has to repeat it.
        let address = request.target.split(['?', '#']).next().unwrap_or_default();
        answer.named = answer.named.filter(|name| address.rsplit('/').next() != Some(&**name));
        let who = if route.live == Live::No { None } else { self.visitor(request, Instant::now())? };
        let answer = live::finish(answer, route, request.live, who)?;
        self.with_room(answer)
    }

    /// Who is signed in, as a value. It is what the guard found out, not what the visitor says. `sent` is the
    /// label of what they sent.
    pub fn known(&self, name: String, known: Label, sent: Label) -> Res<Value> {
        let mut known =
            known.without(Label::VISITOR.join(Label::PERSON)).join(Label::U).join(sent.only(Label::PERSON));
        if name.contains(['/', '\\']) {
            known = known.join(Label::PARTED);
        }
        self.heap.str(name, known.join(Label::WHO))
    }

    /// The answer, unless too many files are on their way already.
    pub(crate) fn with_room(&mut self, answer: Answer) -> Res<Answer> {
        let Some(file) = &answer.file else { return Ok(answer) };
        let mut sending = held(&self.shared.sending)?;
        sending.retain(|other| other.strong_count() > 0);
        let busy: usize = sending.iter().filter_map(Weak::upgrade).map(|other| other.len()).sum();
        if busy.saturating_add(file.len()) <= SENDING {
            sending.push(Arc::downgrade(file));
            drop(sending);
            return Ok(answer);
        }
        drop(sending);
        self.refused(Refused(503, "too many files at once"))?;
        Ok(Answer::plain(503))
    }

    /// What a function of the program answered: a page, JSON, or a list of a status and a page or
    /// path, which is what `redirect`, `not_found` and `page` make, or JSON, from `json.answer`, or a file or
    /// nothing, from `file`.
    pub fn reply(&self, answer: &Value) -> Res<Answer> {
        const WRONG: Doom = doom("R004", "a handler must return Html, Json or Answer");
        if answer.deep().secret() {
            return Err(doom("R030", "secret value reached a sink"));
        }
        let (status, what) = match answer.as_list().map(|l| l.items()) {
            Some([Value { data: Data::Int(status), .. }, what]) => (*status, what),
            Some(_) => return Err(WRONG),
            None => (200, answer),
        };
        let (kind, text) = match (status, &what.data) {
            (200, Data::File(file)) => {
                let (kind, attachment) = (file.kind.media, file.kind.attachment);
                let named = attachment.then(|| served::stored_as(&file.path).into());
                let file = Some(file.bytes.clone());
                return Ok(Answer { status: 200, kind, file, attachment, named, ..Answer::default() });
            }
            (404, Data::None) => return Ok(Answer::plain(404)),
            (303, Data::Str(to)) => return Answer::redirect(to.as_str().to_string()),
            (200 | 404, Data::Html(t)) => (live::PAGE, t),
            (_, Data::Json(_)) if answer.deep().number() => return Err(NUMBERED),
            (_, Data::Json(t)) => ("application/json", t),
            _ => return Err(WRONG),
        };
        let status = status::given(status).ok_or(WRONG)?;
        Ok(Answer { status, kind, body: text.as_str().to_string(), ..Answer::default() })
    }

    /// The request as the built-in struct `Request`: a list of its fields, in order.
    pub fn received(&self, r: &Request, label: Label) -> Res<Value> {
        let label = label.join(Label::VISITOR);
        // What came as JSON of a type is the last parameter of the handler, and has that one place only.
        let json =
            matches!(r.to, To::Route(at) if self.program.routes.get(at).is_some_and(|r| r.json.is_some()));
        let body = if json { String::new() } else { r.body.clone() };
        let map = |fields: &Fields| {
            let mut values = std::collections::BTreeMap::new();
            for (name, text) in fields {
                let secret = if names_credential(name) { Label::S } else { Label::NONE };
                values.insert(name.clone(), self.heap.str(text.clone(), label.join(secret))?);
            }
            self.heap.map_of(values, label)
        };
        let fields = vec![
            self.heap.str(r.method.clone(), label)?,
            map(&r.path)?,
            map(&r.query)?,
            map(&r.form)?,
            map(&r.headers)?,
            self.heap.str(body, label)?,
        ];
        self.heap.list(fields, label)
    }
}

#[cfg(test)]
#[path = "serve_tests.rs"]
mod tests;
