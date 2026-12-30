//! The web server (SPEC.md section 14.3). Threads read requests and write answers; the program
//! handles one request at a time, on the thread that ran `main`.

use crate::builtins::NUMBERED;
use crate::db::Db;
use crate::doom::{doom, Doom, Res, FAULT};
use crate::login::{Guess, IDLE, TOTAL};
use crate::machine::Machine;
use crate::request::{Fields, Gate, Limits, Refused, Request, To, BODY};
use crate::value::{Data, Heap, Label, Value};
use crate::wire::Timed;
use doom_code::flaws::names_credential;
use doom_code::route::{is_local, port, Access, Login, Route};
use doom_code::{limits, Cap, Program};
use serde_json::json;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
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
/// Bytes of files that are on their way to visitors at the same time. Slow visitors could otherwise fill
/// the memory with them.
const SENDING: usize = limits::FILE * 16;

/// The headers of every answer. Programs cannot add to them, so text from a visitor cannot either.
const HEADERS: &str =
    "Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; \
    form-action 'self'; base-uri 'none'; frame-ancestors 'none'\r\n\
    X-Content-Type-Options: nosniff\r\n\
    Referrer-Policy: same-origin\r\n\
    Cross-Origin-Opener-Policy: same-origin\r\n\
    Cross-Origin-Resource-Policy: same-origin\r\n\
    Cache-Control: no-store\r\n\
    Connection: close\r\n";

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
        }
    }
}

impl Site {
    pub(crate) fn shorten(&mut self) {
        (self.idle, self.total) = (self.idle.min(IDLE), self.total.min(TOTAL));
        self.body = self.body.min(BODY);
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Answer {
    pub status: u16,
    pub kind: &'static str,
    pub body: String,
    /// The path on this server to which the visitor is sent.
    pub location: Option<String>,
    /// Made by the runtime and not from anything that a visitor or a program says.
    pub cookies: Vec<String>,
    /// Sent instead of the body.
    pub file: Option<Arc<Vec<u8>>>,
    /// Whether a browser stores it instead of opening it.
    pub attachment: bool,
}

impl Answer {
    /// An answer that says no more than its status.
    pub fn plain(status: u16) -> Self {
        let body = format!("{status} {}\n", meaning(status));
        Answer { status, kind: "text/plain; charset=utf-8", body, ..Answer::default() }
    }

    /// Whoever compiled the program, its visitors stay on this server.
    pub fn redirect(to: String) -> Res<Self> {
        if !is_local(&to) {
            return Err(doom("R020", "a redirect leads to a path of this server"));
        }
        Ok(Answer { location: Some(to), ..Answer::plain(303) })
    }

    /// All of it but the bytes of a file, which are sent from where they are.
    pub fn bytes(&self, only_head: bool, https: bool) -> Vec<u8> {
        let mut out = format!("HTTP/1.1 {} {}\r\n{HEADERS}", self.status, meaning(self.status));
        if https {
            out.push_str("Strict-Transport-Security: max-age=31536000\r\n");
        }
        if let Some(to) = &self.location {
            out.push_str(&format!("Location: {to}\r\n"));
        }
        for cookie in &self.cookies {
            out.push_str(&format!("Set-Cookie: {cookie}\r\n"));
        }
        if self.attachment {
            out.push_str("Content-Disposition: attachment\r\n");
        }
        let length = self.file.as_ref().map_or(self.body.len(), |file| file.len());
        out.push_str(&format!("Content-Type: {}\r\nContent-Length: {length}\r\n\r\n", self.kind));
        if !only_head {
            out.push_str(&self.body);
        }
        out.into_bytes()
    }
}

fn meaning(status: u16) -> &'static str {
    match status {
        200 => "OK",
        303 => "See Other",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        421 => "Misdirected Request",
        429 => "Too Many Requests",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    }
}

/// What the thread that runs the program has to do next, and where another thread waits for the
/// answer.
pub(crate) enum Job {
    /// What a connection has read. Refusals take the same way, so that each is on record before the
    /// visitor hears of it.
    Read(Result<Request, Refused>, Sender<Answer>),
    /// A password was checked.
    Checked(Guess, Res<bool>, Sender<Answer>),
}

/// How a request goes on.
pub(crate) enum Next {
    Answer(Answer),
    Check(Guess),
}

/// What the server answers, from what the program and the operator say.
pub(crate) fn gate(program: &Program, site: &Site) -> Gate {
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
    let limits = Limits { https: site.https, body: site.body, rate: site.rate };
    Gate::new(&program.routes, program.login.as_ref(), hosts, limits)
}

fn granted_port(program: &Program) -> Option<u16> {
    let entry = program.modules.get(program.entry)?;
    port(entry.manifest.get(&Cap::HttpServe)?.first()?)
}

/// Starts to accept requests, which are sent to `jobs`.
fn open(m: &Machine, jobs: SyncSender<Job>) -> Res<SocketAddr> {
    let granted = m.grants.get(m.program.entry).is_some_and(|g| g.contains_key(&Cap::HttpServe));
    let port = granted_port(m.program).filter(|_| granted);
    let port = port.ok_or(doom("R020", "capability was not granted"))?;
    m.outside()?;
    let listener = TcpListener::bind((m.config.site.listen, port))
        .map_err(|_| doom("R050", "the server could not listen on this address and port"))?;
    let address = listener.local_addr().map_err(|_| FAULT)?;
    let gate = m.gate.clone();
    start(move || accept(&listener, &gate, &jobs))?;
    Ok(address)
}

fn start(work: impl FnOnce() + Send + 'static) -> Res<()> {
    let started = thread::Builder::new().spawn(work);
    started.map(drop).map_err(|_| doom("R050", "the server could not start"))
}

type Checks = Receiver<(Guess, Sender<Answer>)>;

/// Checks passwords, one after the other.
fn check(waiting: &Mutex<Checks>, jobs: &SyncSender<Job>) {
    loop {
        let next = waiting.lock().ok().and_then(|w| w.recv().ok());
        let Some((guess, answer)) = next else { return };
        let right = guess.check();
        if jobs.send(Job::Checked(guess, right, answer)).is_err() {
            return;
        }
    }
}

fn accept(listener: &TcpListener, gate: &Arc<Gate>, jobs: &SyncSender<Job>) {
    let places = Arc::new(());
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            // Such as too many open files, which can only get better with time.
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        if Arc::strong_count(&places) > CONNECTIONS {
            continue;
        }
        let (gate, jobs, place) = (gate.clone(), jobs.clone(), places.clone());
        // Without a thread, the connection is closed.
        let _ = thread::Builder::new().spawn(move || {
            connection(stream, &gate, &jobs);
            drop(place);
        });
    }
}

fn connection(stream: TcpStream, gate: &Gate, jobs: &SyncSender<Job>) {
    let peer = stream.peer_addr().map(|a| a.ip()).ok();
    let mut stream = Timed { stream, until: Instant::now() + READ };
    let read = gate.admit(gate.read(&mut stream), peer, Instant::now());
    let only_head = read.as_ref().is_ok_and(|r| r.method == "HEAD");
    let (send, receive) = mpsc::channel();
    // Both fail only if the program has ended.
    let Some(answer) = jobs.send(Job::Read(read, send)).ok().and_then(|()| receive.recv().ok()) else {
        return;
    };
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

impl Machine<'_> {
    /// Serves until the process ends.
    pub fn serve(&mut self) -> Res<()> {
        let (send, jobs) = sync_channel(CONNECTIONS);
        let (checks, waiting) = sync_channel(WAITING);
        let waiting = Arc::new(Mutex::new(waiting));
        for _ in 0..if self.program.login.is_some() { CHECKERS } else { 0 } {
            let (waiting, send) = (waiting.clone(), send.clone());
            start(move || check(&waiting, &send))?;
        }
        let address = open(self, send)?;
        self.tell(&format!("serving http://{address}"))?;
        self.report()?;
        for job in jobs {
            let (done, answer) = match job {
                Job::Read(Ok(request), answer) => match self.answer(&request)? {
                    Next::Answer(done) => (done, answer),
                    Next::Check(guess) => match checks.try_send((guess, answer)) {
                        Ok(()) => {
                            self.report()?;
                            continue;
                        }
                        Err(
                            TrySendError::Full((guess, answer)) | TrySendError::Disconnected((guess, answer)),
                        ) => {
                            let done = self.too_busy(&guess)?;
                            (self.logged_in(done)?, answer)
                        }
                    },
                },
                Job::Read(Err(refused), answer) => {
                    self.refused(refused)?;
                    (Answer::plain(refused.0), answer)
                }
                Job::Checked(guess, right, answer) => {
                    let done = self.stage(true, |m| m.checked(&guess, right, Instant::now()))?;
                    (self.logged_in(done.unwrap_or_else(|stopped| stopped))?, answer)
                }
            };
            self.report()?;
            // The visitor may be gone by now.
            let _ = answer.send(done);
        }
        Ok(())
    }

    /// Records the answer to a log-in.
    fn logged_in(&mut self, answer: Answer) -> Res<Answer> {
        let path = self.program.login.as_ref().ok_or(FAULT)?.path.to_string();
        self.answered("POST", &path, answer)
    }

    pub fn refused(&mut self, Refused(status, reason): Refused) -> Res<()> {
        self.note(json!({ "event": "http.refused", "status": status, "reason": reason }))
    }

    fn answered(&mut self, method: &str, route: &str, answer: Answer) -> Res<Answer> {
        self.module = self.program.entry;
        self.note(json!({
            "event": "http.request", "method": method, "route": route, "status": answer.status
        }))?;
        Ok(answer)
    }

    /// Answers one request, or says which password must be checked first.
    pub fn answer(&mut self, request: &Request) -> Res<Next> {
        let login = self.program.login.as_ref().map(|l| l.path.to_string()).unwrap_or_default();
        let (method, path, done) = match request.to {
            To::Route(at) => {
                let route = self.program.routes.get(at).ok_or(FAULT)?;
                let done = self.stage(route.method.only_reads(), |m| m.handle(request, route))?;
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
            To::Logout => ("POST", Login::logout().to_string(), Ok(self.logout(request)?)),
        };
        self.answered(method, &path, done.unwrap_or_else(|stopped| stopped)).map(Next::Answer)
    }

    /// Runs the program for one request, with values and a budget of its own. A doom ends this request
    /// and not the server: otherwise anyone who finds a request that dooms could switch the server
    /// off.
    pub fn stage<T>(
        &mut self,
        only_reads: bool,
        work: impl FnOnce(&mut Self) -> Res<T>,
    ) -> Res<Result<T, Answer>> {
        self.heap = Heap::new();
        self.fuel = self.config.fuel;
        self.only_reads = only_reads;
        self.one_step = true;
        self.module = self.program.entry;
        let done = work(self).and_then(|done| {
            self.db.as_ref().map_or(Ok(()), Db::commit)?;
            Ok(done)
        });
        done.map_or_else(
            |d| {
                self.doomed(d)?;
                // Half of a change, such as a payment without its order, would be worse than none.
                if self.db.as_ref().map_or(Ok(false), Db::undo)? {
                    self.note(json!({ "event": "db.undone" }))?;
                }
                Ok(Err(Answer::plain(500)))
            },
            |done| Ok(Ok(done)),
        )
    }

    /// Finds out who is signed in, if the route wants that, and runs the handler.
    fn handle(&mut self, request: &Request, route: &Route) -> Res<Answer> {
        let mut args = Vec::new();
        let mut label = Label::U;
        let person = match route.access {
            Access::Public => None,
            Access::Guard(guard) => {
                let asked = self.received(request, Label::U)?;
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
                Some((name, Label::NONE))
            }
        };
        if let Some((name, known)) = person {
            // Who is signed in is what the guard found out, not what the visitor says.
            let known = known.without(Label::VISITOR).join(Label::U);
            args.push(self.heap.str(name, known.join(Label::WHO))?);
            if route.personal() {
                label = label.join(Label::PERSONAL);
            }
        }
        args.insert(0, self.received(request, label)?);
        let answer = self.call(route.handler, args)?;
        let answer = self.reply(&answer)?;
        self.with_room(answer)
    }

    /// The answer, unless too many files are on their way already.
    pub(crate) fn with_room(&mut self, answer: Answer) -> Res<Answer> {
        let Some(file) = &answer.file else { return Ok(answer) };
        self.sending.retain(|other| other.strong_count() > 0);
        let busy: usize = self.sending.iter().filter_map(Weak::upgrade).map(|other| other.len()).sum();
        if busy.saturating_add(file.len()) > SENDING {
            self.refused(Refused(503, "too many files at once"))?;
            return Ok(Answer::plain(503));
        }
        self.sending.push(Arc::downgrade(file));
        Ok(answer)
    }

    /// What a function of the program answered: a page, JSON, or a list of a status and a page or
    /// path, which is what `redirect`, `not_found` and `page` make, or a file or nothing, from `file`.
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
                let file = Some(file.bytes.clone());
                return Ok(Answer { status: 200, kind, file, attachment, ..Answer::default() });
            }
            (404, Data::None) => return Ok(Answer::plain(404)),
            (303, Data::Str(to)) => return Answer::redirect(to.as_str().to_string()),
            (200 | 404, Data::Html(t)) => ("text/html; charset=utf-8", t),
            (200, Data::Json(_)) if answer.deep().number() => return Err(NUMBERED),
            (200, Data::Json(t)) => ("application/json", t),
            _ => return Err(WRONG),
        };
        let status = if status == 404 { 404 } else { 200 };
        Ok(Answer { status, kind, body: text.as_str().to_string(), ..Answer::default() })
    }

    /// The request as the built-in struct `Request`: a list of its fields, in order.
    fn received(&self, r: &Request, label: Label) -> Res<Value> {
        let label = label.join(Label::VISITOR);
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
            self.heap.str(r.body.clone(), label)?,
        ];
        self.heap.list(fields, label)
    }
}

#[cfg(test)]
#[path = "serve_tests.rs"]
mod tests;
