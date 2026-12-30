//! Reads one request to the web server (SPEC.md section 14.3). Whatever could be understood in
//! two ways is refused, because a proxy in front of the server may have understood the other one.

use crate::doom::{Doom, TEXT_LIMIT};
use crate::login;
use crate::wire::{Source, SLOW};
use doom_code::limits;
use doom_code::route::{is_local, Login, Method, Path, Route};
use doom_code::url::percent_decoded;
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Bytes of the request line, and bytes and lines of the headers.
const LINE: usize = 8 * 1024;
const HEAD: usize = 32 * 1024;
const LINES: usize = 100;
/// Bytes after the headers.
pub(crate) const BODY: usize = limits::TEXT * 4;
/// Addresses whose requests are counted one by one. All others count as one.
const ADDRESSES: usize = 100_000;
/// Fields of a form or a query.
const FIELDS: usize = 1_000;

/// Headers that must not be repeated, because it matters which one counts.
const ONCE: [&str; 8] = [
    "authorization",
    "content-length",
    "content-type",
    "cookie",
    "host",
    "origin",
    "sec-fetch-site",
    "x-forwarded-proto",
];

pub(crate) type Fields = BTreeMap<String, String>;

/// What answers a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum To {
    /// Position of the route.
    Route(usize),
    LoginPage,
    Login,
    Logout,
}

/// A request that something answers.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Request {
    pub to: To,
    pub method: String,
    /// The path and query as they were sent.
    pub target: String,
    /// What the runtime's own cookies hold. No program sees them.
    pub session: Option<String>,
    pub known: Option<String>,
    pub path: Fields,
    pub query: Fields,
    /// The fields of a form. The body is empty then, so that a password in it has one place only.
    pub form: Fields,
    /// By name in lower case.
    pub headers: Fields,
    pub body: String,
}

/// Why a request is not answered by the program: the status, and a reason for the operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Refused(pub u16, pub &'static str);

type Res<T> = Result<T, Refused>;

const MALFORMED: Refused = Refused(400, "malformed");
const FORGED: Refused = Refused(403, "sent by another site");

fn unread(d: Doom) -> Refused {
    match d {
        SLOW => Refused(408, "too slow"),
        TEXT_LIMIT => Refused(413, "too large"),
        _ => MALFORMED,
    }
}

/// What the operator allows for every request.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// Whether a proxy has to say that the visitor used HTTPS.
    pub https: bool,
    pub body: usize,
    /// Requests in one minute for each address.
    pub rate: Option<u32>,
}

/// The usual limits.
#[cfg(test)]
pub(crate) const OPEN: Limits = Limits { https: false, body: BODY, rate: None };

/// What the server answers, and under which names.
pub(crate) struct Gate {
    entries: Vec<(Method, Path, To)>,
    /// Values of `Host`, in lower case.
    hosts: Vec<String>,
    limits: Limits,
    counts: Mutex<Counts>,
}

/// How many requests came from each address in the current minute.
#[derive(Default)]
struct Counts {
    since: Option<Instant>,
    found: HashMap<Option<IpAddr>, u32>,
}

impl Counts {
    /// Counts a request, and returns how many there were in this minute.
    fn count(&mut self, from: Option<IpAddr>, now: Instant) -> u32 {
        if self.since.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(60)) {
            self.since = Some(now);
            self.found.clear();
        }
        let from = from.filter(|_| self.found.len() < ADDRESSES || self.found.contains_key(&from));
        let n = self.found.entry(from).or_default();
        *n = n.saturating_add(1);
        *n
    }
}

/// The network of an address: whoever has one IPv6 address has the 2^64 around it as well.
fn network(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(a) => IpAddr::V6((u128::from(a) & !u128::from(u64::MAX)).into()),
        v4 => v4,
    }
}

impl Gate {
    pub fn new(routes: &[Route], login: Option<&Login>, hosts: Vec<String>, limits: Limits) -> Self {
        let routes = routes.iter().enumerate().map(|(i, r)| (r.method, r.path.clone(), To::Route(i)));
        let mut entries: Vec<_> = routes.collect();
        if let Some(l) = login {
            entries.push((Method::Get, l.path.clone(), To::LoginPage));
            entries.push((Method::Post, l.path.clone(), To::Login));
            entries.push((Method::Post, Login::logout(), To::Logout));
        }
        Gate { entries, hosts, limits, counts: Mutex::default() }
    }

    pub fn https(&self) -> bool {
        self.limits.https
    }

    /// Refuses what was read if there are too many requests from where it came.
    pub fn admit(&self, read: Res<Request>, peer: Option<IpAddr>, now: Instant) -> Res<Request> {
        let Some(rate) = self.limits.rate else { return read };
        // The last address is the one that the proxy saw. Those before it are what a visitor says.
        let seen = read
            .as_ref()
            .ok()
            .filter(|_| self.limits.https)
            .and_then(|r| r.headers.get("x-forwarded-for")?.rsplit(',').next()?.trim().parse().ok());
        let from = seen.or(peer).map(network);
        // A thread that ends while it counts leaves the counts as they are.
        let mut counts = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        if counts.count(from, now) > rate {
            return Err(Refused(429, "too many requests"));
        }
        read
    }

    /// What answers a request, and the values in its path.
    fn find<'a>(&'a self, method: Method, parts: &'a [String]) -> Res<(To, Vec<(&'a str, &'a str)>)> {
        let mut wrong = Refused(404, "no such page");
        for (m, path, to) in &self.entries {
            match path.values(parts) {
                Some(values) if *m == method => return Ok((*to, values)),
                Some(_) => wrong = Refused(405, "no such method for this page"),
                None => {}
            }
        }
        Err(wrong)
    }

    /// Whether a visitor who is sent to `target` reaches a page of the program.
    pub fn leads_to_page(&self, target: &str) -> bool {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let page = || {
            fields(query)?;
            self.find(Method::Get, &parts(path)?).map(|(to, _)| matches!(to, To::Route(_)))
        };
        is_local(target) && page() == Ok(true)
    }

    pub fn read<R: Read>(&self, stream: &mut R) -> Res<Request> {
        let mut source = Source::new(stream);
        let line = text(source.line(&mut { LINE }))?;
        let mut words = line.split(' ');
        let (Some(method), Some(target), Some("HTTP/1.1" | "HTTP/1.0"), None) =
            (words.next(), words.next(), words.next(), words.next())
        else {
            return Err(MALFORMED);
        };
        let mut headers = headers(&mut source)?;
        let (session, known) = own_cookies(&mut headers);
        let header = |name: &str| headers.get(name).map(String::as_str);
        // A page of another site could give its own name the address of this machine.
        let host = header("host").ok_or(MALFORMED)?;
        if !self.hosts.iter().any(|h| h.eq_ignore_ascii_case(host)) {
            return Err(Refused(421, "unknown host"));
        }
        if self.limits.https && header("x-forwarded-proto") != Some("https") {
            return Err(Refused(403, "not through HTTPS"));
        }
        let verb = Method::from_name(if method == "HEAD" { "GET" } else { method });
        let verb = verb.ok_or(Refused(405, "unknown method"))?;
        if !verb.only_reads() && !same_site(host, header("sec-fetch-site"), header("origin"), self.https()) {
            return Err(FORGED);
        }

        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let (parts, query) = (parts(path)?, fields(query)?);
        let (to, values) = self.find(verb, &parts)?;
        let path = values.into_iter().map(|(name, v)| (name.into(), v.into())).collect();

        // Two answers to where the body ends would let a second request hide in the first.
        if headers.contains_key("transfer-encoding") {
            return Err(MALFORMED);
        }
        let length = match header("content-length") {
            None => 0,
            Some(n) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
                n.parse().map_err(|_| Refused(413, "too large"))?
            }
            Some(_) => return Err(MALFORMED),
        };
        if length > 0 && verb.only_reads() {
            return Err(MALFORMED);
        }
        if length > self.limits.body {
            return Err(Refused(413, "too large"));
        }
        let mut body = Vec::new();
        source.take(Some(length), &mut body).map_err(unread)?;
        let mut body = String::from_utf8(body).map_err(|_| MALFORMED)?;
        let kind = header("content-type").unwrap_or_default();
        let kind = kind.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        let mut form = Fields::new();
        if kind.starts_with("multipart/") || headers.contains_key("content-encoding") {
            return Err(Refused(415, "unsupported form of body"));
        } else if kind == "application/x-www-form-urlencoded" {
            form = fields(&body)?;
            body.clear();
        } else if !printable(&body) {
            return Err(MALFORMED);
        } else if body.chars().count() > limits::TEXT {
            return Err(Refused(413, "too large"));
        }
        Ok(Request {
            to,
            method: method.into(),
            target: target.into(),
            session,
            known,
            path,
            query,
            form,
            headers,
            body,
        })
    }
}

/// Takes the cookies of the log-in out of the headers. Two with one name count as none, because it is
/// not known which one the server made.
fn own_cookies(headers: &mut Fields) -> (Option<String>, Option<String>) {
    let (mut session, mut known) = (Vec::new(), Vec::new());
    let all = headers.remove("cookie").unwrap_or_default();
    let rest: Vec<&str> = all
        .split(';')
        .map(str::trim)
        .filter(|cookie| match cookie.split_once('=') {
            Some((login::SESSION, value)) => {
                session.push(value.to_string());
                false
            }
            Some((login::KNOWN, value)) => {
                known.push(value.to_string());
                false
            }
            _ => !cookie.is_empty(),
        })
        .collect();
    if !rest.is_empty() {
        headers.insert("cookie".into(), rest.join("; "));
    }
    let only = |mut found: Vec<String>| if found.len() == 1 { found.pop() } else { None };
    (only(session), only(known))
}

/// Whether the browser says that a page of this server sent the request. Without an answer the
/// request is refused.
fn same_site(host: &str, site: Option<&str>, origin: Option<&str>, https: bool) -> bool {
    match (site, origin) {
        (Some(site), _) => matches!(site, "same-origin" | "none"),
        (None, Some(origin)) => {
            let plain = || origin.strip_prefix("http://").filter(|_| !https);
            let from = origin.strip_prefix("https://").or_else(plain);
            from.is_some_and(|from| from.eq_ignore_ascii_case(host))
        }
        (None, None) => false,
    }
}

fn text(line: Result<Vec<u8>, Doom>) -> Res<String> {
    String::from_utf8(line.map_err(unread)?).map_err(|_| MALFORMED)
}

/// Whether text has no control characters except those that lay it out.
fn printable(s: &str) -> bool {
    !s.contains(|c: char| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
}

fn headers<R: Read>(source: &mut Source<R>) -> Res<Fields> {
    let mut headers = Fields::new();
    let mut left = HEAD;
    for _ in 0..=LINES {
        let line = text(source.line(&mut left))?;
        if line.is_empty() {
            return Ok(headers);
        }
        let (name, value) = line.split_once(':').ok_or(MALFORMED)?;
        let token = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
        if name.is_empty() || !name.bytes().all(token) {
            return Err(MALFORMED);
        }
        let name = name.to_ascii_lowercase();
        let value = value.trim_matches([' ', '\t']);
        match headers.get_mut(&name) {
            None => {
                headers.insert(name, value.into());
            }
            Some(_) if ONCE.contains(&name.as_str()) => return Err(MALFORMED),
            Some(before) => {
                before.push_str(", ");
                before.push_str(value);
            }
        }
    }
    Err(MALFORMED)
}

/// The decoded parts of a path. A decoded part may hold any printable text, but a `/` or `..` in it
/// would look like more than one part to whatever reads it next.
fn parts(path: &str) -> Res<Vec<String>> {
    let rest = path.strip_prefix('/').ok_or(MALFORMED)?;
    if !path.bytes().all(|b| b.is_ascii_graphic()) || path.contains('#') {
        return Err(MALFORMED);
    }
    if rest.is_empty() {
        return Ok(Vec::new());
    }
    let part = |p: &str| {
        let part = percent_decoded(p, false)?;
        let whole = !part.contains(|c: char| c.is_control() || c == '/' || c == '\\');
        (whole && part != "." && part != "..").then_some(part)
    };
    rest.split('/').map(|p| part(p).ok_or(MALFORMED)).collect()
}

/// The fields of a form or a query. Of two fields with one name, two readers could pick different
/// ones, so they are refused.
fn fields(text: &str) -> Res<Fields> {
    let mut fields = Fields::new();
    if !text.bytes().all(|b| b.is_ascii_graphic()) || text.contains('#') {
        return Err(MALFORMED);
    }
    for field in text.split('&').filter(|f| !f.is_empty()) {
        let (name, value) = field.split_once('=').unwrap_or((field, ""));
        let decoded = |s: &str| percent_decoded(s, true).filter(|s| printable(s)).ok_or(MALFORMED);
        let (name, value) = (decoded(name)?, decoded(value)?);
        if value.chars().count() > limits::TEXT || fields.len() >= FIELDS {
            return Err(Refused(413, "too large"));
        }
        if fields.insert(name, value).is_some() {
            return Err(MALFORMED);
        }
    }
    Ok(fields)
}

#[cfg(test)]
#[path = "request_tests.rs"]
mod tests;
