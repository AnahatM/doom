//! Reads one request to the web server (SPEC.md section 14.3). Whatever could be understood in
//! two ways is refused, because a proxy in front of the server may have understood the other one.

use crate::doom::{Doom, TEXT_LIMIT};
use crate::live;
use crate::login;
use crate::mcp::{self, Asked, What};
use crate::multipart;
pub(crate) use crate::multipart::Files;
use crate::proxy::Proxies;
use crate::room::Room;
use crate::wire::{Source, SLOW};
use doom_code::accounts::Page;
use doom_code::limits;
use doom_code::route::{is_local, Live, Login, Method, Path, Route};
use doom_code::tool::Toolbox;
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
/// Bytes of a message of an agent that is kept in the form in which it was understood.
const MESSAGE: usize = 64 * 1024;
/// Addresses whose requests are counted one by one. All others count as one.
const ADDRESSES: usize = 100_000;
/// Fields of a form or a query.
const FIELDS: usize = 1_000;

/// Headers that must not be repeated, because it matters which one counts.
const ONCE: [&str; 9] = [
    "authorization",
    "content-length",
    "content-type",
    "cookie",
    live::HEADER,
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
    /// Another page of the runtime.
    Own(Page),
    /// A message of an agent.
    Tools,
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
    pub link: Option<String>,
    /// Whether the script of a live page sent it, and why. No program sees that either.
    pub live: Option<live::Asked>,
    pub path: Fields,
    pub query: Fields,
    /// The fields of a form. The body is empty then, so that a password in it has one place only.
    pub form: Fields,
    /// What came with a form that has files.
    pub files: Files,
    /// By name in lower case.
    pub headers: Fields,
    pub body: String,
    /// What an agent asks, if that is known already.
    pub message: Option<Message>,
    /// The network of the visitor, if something says it.
    pub network: Option<IpAddr>,
}

/// A message of an agent, as the thread of its connection understood it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Message {
    /// What may happen while it is answered. This is what the program says about its tool, and never what the agent
    /// says.
    pub row: Row,
    /// `None` for a large one, which is read again when its turn has come. Many of them would fill the memory
    /// while they wait.
    pub read: Option<mcp::Read>,
}

/// Which row a request waits in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Row {
    /// It changes nothing, so others are answered beside it.
    Reads,
    /// It changes nothing here, and asks other servers, which can take long.
    Aside,
    /// One after the other.
    Changes,
}

/// Why a request is not answered by the program: the status, and a reason for the operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Refused(pub u16, pub &'static str);

impl Request {
    /// Whether the method says that nothing may change.
    pub fn only_reads(&self) -> bool {
        matches!(self.method.as_str(), "GET" | "HEAD")
    }
}

type Res<T> = Result<T, Refused>;

pub(crate) const MALFORMED: Refused = Refused(400, "malformed");
pub(crate) const TOO_LARGE: Refused = Refused(413, "too large");
pub(crate) const UNSUPPORTED: Refused = Refused(415, "unsupported form of body");
const AROUND: Refused = Refused(403, "not through the proxy");
pub(crate) const FORGED: Refused = Refused(403, "sent by another site");
/// Browsers always say one of both. This one has a token, so it is a program whose author wants to know.
pub(crate) const UNSAID: Refused = Refused(403, "a token, and neither Origin nor Sec-Fetch-Site");

pub(crate) fn unread(d: Doom) -> Refused {
    match d {
        SLOW => Refused(408, "too slow"),
        TEXT_LIMIT => Refused(413, "too large"),
        _ => MALFORMED,
    }
}

/// What the operator allows for every request.
#[derive(Debug, Clone)]
pub(crate) struct Limits {
    /// Whether a proxy has to say that the visitor used HTTPS.
    pub https: bool,
    pub body: usize,
    /// Requests in one minute for each address.
    pub rate: Option<u32>,
    /// Who may say where a visitor comes from.
    pub proxies: Proxies,
}

impl Limits {
    /// Bytes after the headers. An operator who allows less than usual allows no larger files either.
    fn bytes(&self, upload: bool) -> usize {
        if upload && self.body >= BODY {
            limits::UPLOAD
        } else {
            self.body
        }
    }
}

/// The usual limits.
#[cfg(test)]
pub(crate) fn usual() -> Limits {
    Limits { https: false, body: BODY, rate: None, proxies: Proxies::default() }
}

/// What the server answers, and under which names.
pub(crate) struct Gate {
    entries: Vec<(Method, Path, To)>,
    /// Values of `Host`, in lower case.
    hosts: Vec<String>,
    limits: Limits,
    counts: Mutex<Counts>,
    /// Which routes take files, by position.
    uploads: Vec<bool>,
    /// Which take JSON.
    json: Vec<bool>,
    /// Which run aside.
    aside: Vec<bool>,
    tools: Option<Agents>,
    /// Which routes are live, by position.
    lives: Vec<bool>,
    /// The memory of all forms with files. There is one gate for all connections.
    room: Room,
}

/// Where agents are answered.
struct Agents {
    path: Path,
    /// The tools that do not only read, and whether they run aside.
    others: Vec<(String, bool)>,
    /// Held while a large message is read.
    large: Mutex<()>,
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

/// Whether an address says which visitor it is. One of this computer or of a private network can be that of a proxy,
/// and then it is the same for all of them.
fn telling(address: IpAddr) -> bool {
    match address.to_canonical() {
        IpAddr::V4(a) => !(a.is_loopback() || a.is_private() || a.is_link_local()),
        IpAddr::V6(a) => !(a.is_loopback() || a.is_unique_local() || a.is_unicast_link_local()),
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
        let uploads = routes.iter().map(|r| r.upload).collect();
        let routes_ask = routes.iter().any(|r| r.fresh.is_some());
        let json = routes.iter().map(|r| r.json.is_some()).collect();
        let lives = routes.iter().map(|r| r.live != Live::No).collect();
        let aside = routes.iter().map(|r| r.aside).collect();
        let routes = routes.iter().enumerate().map(|(i, r)| (r.method, r.path.clone(), To::Route(i)));
        let mut entries: Vec<_> = routes.collect();
        if let Some(l) = login {
            entries.push((Method::Get, l.path.clone(), To::LoginPage));
            entries.push((Method::Post, l.path.clone(), To::Login));
            entries.push((Method::Post, Login::logout(), To::Logout));
            for (page, path) in l.pages(routes_ask) {
                entries.extend(page.methods().iter().map(|method| (*method, path.clone(), To::Own(page))));
            }
        }
        let (counts, room) = (Mutex::default(), Room::new(multipart::ALL));
        Gate { entries, hosts, limits, counts, uploads, lives, json, aside, tools: None, room }
    }

    /// The same, with a path at which agents are answered.
    pub fn with_tools(mut self, toolbox: Option<&Toolbox>) -> Self {
        self.entries.extend(toolbox.map(|b| (Method::Post, b.path.clone(), To::Tools)));
        self.tools = toolbox.map(|b| Agents {
            path: b.path.clone(),
            others: b.tools.iter().filter(|t| !t.reads).map(|t| (t.name.clone(), t.aside)).collect(),
            large: Mutex::default(),
        });
        self
    }

    /// Reads the message of an agent, which says whether it has to wait for its turn with the changes.
    pub fn understood(&self, mut request: Request) -> Request {
        let Some(agents) = self.tools.as_ref().filter(|_| request.to == To::Tools) else { return request };
        let row = |read: &mcp::Read| {
            let Ok(Some(Asked { what: What::Call { name, .. }, .. })) = read else { return Row::Reads };
            match agents.others.iter().find(|(other, _)| other == name) {
                None => Row::Reads,
                Some((_, true)) => Row::Aside,
                Some((_, false)) => Row::Changes,
            }
        };
        request.message = Some(if request.body.len() <= MESSAGE {
            let read = mcp::read(&request);
            Message { row: row(&read), read: Some(read) }
        } else {
            let _one = agents.large.lock().unwrap_or_else(PoisonError::into_inner);
            Message { row: row(&mcp::read(&request)), read: None }
        });
        request
    }

    /// Which row a request waits in. The program says that and never whoever sent it.
    pub fn row(&self, request: &Request) -> Row {
        match request.to {
            _ if request.only_reads() => Row::Reads,
            To::Route(at) if self.aside.get(at) == Some(&true) => Row::Aside,
            To::Tools => request.message.as_ref().map_or(Row::Changes, |m| m.row),
            _ => Row::Changes,
        }
    }

    /// Whether a browser says that another site sent the request, or does not say where it is from. An agent
    /// is no browser and says nothing at all, but only the path of the tools is for agents.
    fn forged(&self, host: &str, target: &str, site: Option<&str>, origin: Option<&str>) -> bool {
        let path = target.split('?').next().unwrap_or_default();
        if self.tools.as_ref().is_some_and(|tools| tools.path.plain().as_deref() == Some(path)) {
            let here = |site, origin| same_site(host, site, origin, self.https());
            return (site.is_some() && !here(site, None)) || (origin.is_some() && !here(None, origin));
        }
        !same_site(host, site, origin, self.https())
    }

    pub fn https(&self) -> bool {
        self.limits.https
    }

    /// Refuses what was read if there are too many requests from where it came.
    pub fn admit(&self, mut read: Res<Request>, peer: Option<IpAddr>, now: Instant) -> Res<Request> {
        let proxies = &self.limits.proxies;
        // Whoever comes around the proxy can write any header, also the one that says HTTPS.
        let around = self.limits.https && proxies.named() && !proxies.trusts(peer);
        let header = |name: &str| read.as_ref().ok()?.headers.get(name).map(String::as_str);
        let seen = if proxies.trusts(peer) {
            header(proxies.header()).map(|h| proxies.visitor(Some(h)))
        } else if self.limits.https && !proxies.named() {
            // The last address is the one that the proxy saw. Those before it are what a visitor says.
            header("x-forwarded-for").and_then(|h| h.rsplit(',').next()?.trim().parse().ok()).map(Some)
        } else {
            None
        };
        // Without the header it is the proxy itself that asks.
        let from = seen.unwrap_or(peer).map(network);
        if let Ok(request) = &mut read {
            // Who the visitor is says a proxy, or else an address that can be nobody else's.
            let known =
                seen.is_some() || (!proxies.trusts(peer) && (proxies.named() || peer.is_some_and(telling)));
            request.network = from.filter(|_| known);
        }
        let Some(rate) = self.limits.rate else { return if around { Err(AROUND) } else { read } };
        // A thread that ends while it counts leaves the counts as they are.
        let mut counts = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        if counts.count(from, now) > rate {
            return Err(Refused(429, "too many requests"));
        }
        if around {
            return Err(AROUND);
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
            // The pages of an account are places to come back to, and those about a link are not.
            let page = |to| match to {
                To::Route(_) => true,
                To::Own(page) => matches!(page, Page::Account | Page::Factor | Page::Password),
                To::LoginPage | To::Login | To::Logout | To::Tools => false,
            };
            self.find(Method::Get, &parts(path)?).map(|(to, _)| page(to))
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
        let mut headers = fields_of_head(&mut source)?;
        let [session, known, link] = own_cookies(&mut headers);
        let live = live::take(&mut headers);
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
        if !verb.only_reads() && self.forged(host, target, header("sec-fetch-site"), header("origin")) {
            let said = header("origin").or(header("sec-fetch-site")).is_some();
            return Err(if said || header("authorization").is_none() { FORGED } else { UNSAID });
        }

        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let (parts, query) = (parts(path)?, fields(query)?);
        let (to, values) = self.find(verb, &parts)?;
        let is_live = matches!(to, To::Route(at) if self.lives.get(at) == Some(&true));
        let live = live::asked(live.as_deref(), header("sec-fetch-site"), verb, is_live)?;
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
        let upload = matches!(to, To::Route(at) if self.uploads.get(at) == Some(&true));
        if length > self.limits.bytes(upload) {
            return Err(TOO_LARGE);
        }
        let kind = header("content-type").unwrap_or_default();
        let kind = kind.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        if !upload && (kind.starts_with("multipart/") || headers.contains_key("content-encoding")) {
            return Err(UNSUPPORTED);
        }
        let json = to == To::Tools || matches!(to, To::Route(at) if self.json.get(at) == Some(&true));
        if json && !is_json(header("content-type").unwrap_or_default()) {
            return Err(UNSUPPORTED);
        }
        let mut body = Vec::new();
        let (mut form, mut files) = (Fields::new(), Files::new());
        if upload {
            let boundary = multipart::boundary(&headers)?;
            (form, files) = multipart::read(&mut source, length, boundary, &self.room)?;
        } else {
            source.take(Some(length), &mut body).map_err(unread)?;
        }
        let mut body = String::from_utf8(body).map_err(|_| MALFORMED)?;
        if kind == "application/x-www-form-urlencoded" {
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
            link,
            live,
            path,
            query,
            form,
            files,
            headers,
            body,
            message: None,
            network: None,
        })
    }
}

/// Takes the cookies of the log-in out of the headers. Two with one name count as none, because it is
/// not known which one the server made.
fn own_cookies(headers: &mut Fields) -> [Option<String>; 3] {
    let mut own = [login::SESSION, login::KNOWN, login::LINK].map(|name| (name, Vec::new()));
    let all = headers.remove("cookie").unwrap_or_default();
    let rest: Vec<&str> = all
        .split(';')
        .map(str::trim)
        .filter(|cookie| {
            let (name, value) = cookie.split_once('=').unwrap_or_default();
            match own.iter_mut().find(|(ours, _)| *ours == name) {
                Some((_, values)) => {
                    values.push(value.to_string());
                    false
                }
                None => !cookie.is_empty(),
            }
        })
        .collect();
    if !rest.is_empty() {
        headers.insert("cookie".into(), rest.join("; "));
    }
    own.map(|(_, mut found)| if found.len() == 1 { found.pop() } else { None })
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

/// Whether a content type is that of JSON. It has no charset but UTF-8, and nothing else beside it.
fn is_json(kind: &str) -> bool {
    let (kind, more) = kind.split_once(';').map_or((kind, None), |(kind, more)| (kind, Some(more.trim())));
    kind.trim().eq_ignore_ascii_case("application/json")
        && more.is_none_or(|m| m.is_empty() || m.eq_ignore_ascii_case("charset=utf-8"))
}

fn text(line: Result<Vec<u8>, Doom>) -> Res<String> {
    String::from_utf8(line.map_err(unread)?).map_err(|_| MALFORMED)
}

/// Whether text has no control characters except those that lay it out.
pub(crate) fn printable(s: &str) -> bool {
    !s.contains(|c: char| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
}

/// The headers of a request, by their names in lower case.
pub(crate) fn fields_of_head<R: Read>(source: &mut Source<R>) -> Res<Fields> {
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
