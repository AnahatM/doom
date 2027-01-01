//! A small, strict HTTPS client (SPEC.md section 14.4). One request, one connection: nothing
//! is reused, nothing is followed, and anything unusual in a response ends the request.

use crate::doom::{doom, Doom, Res, TEXT_LIMIT};
use crate::wire::{failure, Ends, Source, Timed, BROKEN, MALFORMED, SLOW, UNPROVEN};
use doom_code::limits;
use doom_code::origin::{public, Origin};
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

/// Fuel for one request, so that a loop cannot flood a server.
pub(crate) const FUEL: u64 = 10_000;
const CONNECT: Duration = Duration::from_secs(10);
const WHOLE: Duration = Duration::from_secs(30);
/// Bytes of status line and headers, and lines of headers.
const HEAD: usize = 64 * 1024;
const LINES: usize = 200;
/// Notices such as `103 Early Hints` before the response itself.
const NOTICES: usize = 8;

/// The code of every way in which a server can be at fault. A private address (R020) and an answer that is
/// too large (R012) have others, because they are limits of the program.
pub(crate) const FAILED: &str = "R050";
const PRIVATE: Doom = doom("R020", "this name leads to a private address");
pub(crate) const UNREACHABLE: Doom = doom("R050", "the server could not be reached");
const ENCODED: Doom = doom("R050", "the response is compressed, which was not asked for");

pub(crate) struct Request<'a> {
    pub origin: &'a Origin,
    pub method: &'static str,
    /// Path and query.
    pub target: &'a str,
    /// Names and values without line breaks.
    pub headers: &'a [(String, String)],
    /// Content type and text.
    pub body: Option<(&'static str, &'a str)>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Reply {
    pub status: u16,
    pub body: String,
    /// Bytes received in the body.
    pub received: usize,
}

/// `ring` is marked as deprecated because it has no key exchange that would withstand a future
/// quantum computer. It is used all the same, because the other provider needs CMake on every build machine.
#[allow(deprecated)]
fn cryptography() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Holds the settings for TLS. There is no way to loosen them.
pub(crate) struct Client(Arc<ClientConfig>);

impl Client {
    pub fn new() -> Res<Self> {
        Self::trusting(RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() })
    }

    /// One that trusts nobody but these authorities.
    pub fn trusting(roots: RootCertStore) -> Res<Self> {
        let config = ClientConfig::builder_with_provider(cryptography())
            .with_safe_default_protocol_versions()
            .map_err(|_| doom("R099", "TLS is not available"))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Client(Arc::new(config)))
    }

    /// Sends the request and returns the address that answered with its reply.
    /// It gives up soon after `ends` was set.
    pub fn send(&self, request: &Request, ends: Ends) -> Res<(IpAddr, Reply)> {
        let until = Instant::now() + WHOLE;
        let addresses = resolve(request.origin)?;
        self.send_to(&addresses, request, until, ends)
    }

    fn send_to(
        &self,
        addresses: &[SocketAddr],
        request: &Request,
        until: Instant,
        ends: Ends,
    ) -> Res<(IpAddr, Reply)> {
        let (address, mut stream) = connect(addresses, until)?;
        stream.ends = Some(ends);
        Ok((address, self.exchange(stream, request)?))
    }

    fn exchange(&self, stream: Timed, request: &Request) -> Res<Reply> {
        if !request.origin.secure {
            return talk(stream, request);
        }
        talk(self.secured(&request.origin.host, stream)?, request)
    }

    /// The same connection, encrypted, once the server has proved that it is `host`.
    pub fn secured(&self, host: &str, stream: Timed) -> Res<StreamOwned<ClientConnection, Timed>> {
        let name = ServerName::try_from(host.to_string()).map_err(|_| UNPROVEN)?;
        let connection = ClientConnection::new(self.0.clone(), name).map_err(|_| UNPROVEN)?;
        Ok(StreamOwned::new(connection, stream))
    }
}

/// Connects to the first of these addresses that answers, and says which one it was.
pub(crate) fn connect(addresses: &[SocketAddr], until: Instant) -> Res<(IpAddr, Timed)> {
    let connect = (Instant::now() + CONNECT).min(until);
    let mut failed = UNREACHABLE;
    for address in addresses {
        let left = connect.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(SLOW);
        }
        match TcpStream::connect_timeout(address, left) {
            Ok(stream) => return Ok((address.ip(), Timed { stream, until, ends: None })),
            Err(e) if e.kind() == ErrorKind::TimedOut => failed = SLOW,
            Err(_) => failed = UNREACHABLE,
        }
    }
    Err(failed)
}

/// The addresses of a server. A name must not lead to the machine itself or its private network,
/// not even with one of several addresses; an address that the grant names is taken as it is.
pub(crate) fn resolve(origin: &Origin) -> Res<Vec<SocketAddr>> {
    if let Some(address) = origin.address() {
        return Ok(vec![SocketAddr::new(address, origin.port)]);
    }
    let (send, receive) = mpsc::channel();
    let wanted = (origin.host.clone(), origin.port);
    // The system's lookup has no time limit of its own.
    thread::spawn(move || send.send(wanted.to_socket_addrs().map(Vec::from_iter)));
    let found = receive.recv_timeout(CONNECT).map_err(|_| SLOW)?.map_err(|_| UNREACHABLE)?;
    all_public(found)
}

fn all_public(found: Vec<SocketAddr>) -> Res<Vec<SocketAddr>> {
    if found.is_empty() {
        Err(UNREACHABLE)
    } else if found.iter().all(|a| public(a.ip())) {
        Ok(found)
    } else {
        Err(PRIVATE)
    }
}

pub(crate) fn talk(mut stream: impl Read + Write, request: &Request) -> Res<Reply> {
    let mut head = format!(
        "{} {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: doom\r\nAccept: */*\r\nAccept-Encoding: identity\r\nConnection: close\r\n",
        request.method,
        request.target,
        request.origin.authority()
    );
    for (name, value) in request.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    let body = request.body.map_or("", |(_, text)| text);
    if let Some((kind, _)) = request.body {
        head.push_str(&format!("Content-Type: {kind}\r\nContent-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    // A server may answer, and close, before it has read a body it does not want.
    let sent = stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body.as_bytes()))
        .and_then(|()| stream.flush());
    match reply(&mut Source::new(&mut stream)) {
        Err(BROKEN) => Err(sent.err().map_or(BROKEN, |e| failure(&e))),
        read => read,
    }
}

/// A line of the response. Other bytes than ASCII are allowed in headers, but nothing here depends
/// on them.
fn line<R: Read>(source: &mut Source<R>, left: &mut usize) -> Res<String> {
    Ok(String::from_utf8_lossy(&source.line(left)?).into_owned())
}

/// What the headers say about the body.
#[derive(Default)]
struct Framing {
    length: Option<usize>,
    chunked: bool,
}

fn reply<R: Read>(source: &mut Source<R>) -> Res<Reply> {
    let mut left = HEAD;
    for _ in 0..NOTICES {
        let status = status(&line(source, &mut left)?)?;
        let framing = headers(source, &mut left)?;
        if status == 101 {
            return Err(MALFORMED);
        }
        if status < 200 {
            continue;
        }
        let mut body = Vec::new();
        match framing {
            _ if status == 204 || status == 304 => {}
            Framing { chunked: true, .. } => chunks(source, &mut body)?,
            Framing { length, .. } => source.take(length, &mut body)?,
        }
        let received = body.len();
        let body = String::from_utf8(body).map_err(|_| doom("R050", "the response is not UTF-8 text"))?;
        if received > limits::TEXT && body.chars().count() > limits::TEXT {
            return Err(TEXT_LIMIT);
        }
        return Ok(Reply { status, body, received });
    }
    Err(MALFORMED)
}

fn status(line: &str) -> Res<u16> {
    let rest = line.strip_prefix("HTTP/1.1 ").or_else(|| line.strip_prefix("HTTP/1.0 ")).ok_or(MALFORMED)?;
    let digits = rest.split(' ').next().unwrap_or_default();
    let status =
        digits.parse().ok().filter(|_| digits.len() == 3 && digits.bytes().all(|b| b.is_ascii_digit()));
    status.filter(|s| (100..600).contains(s)).ok_or(MALFORMED)
}

/// Reads headers up to the empty line. Two answers to where the body ends are refused, because
/// whoever reads the other one would see a different response.
fn headers<R: Read>(source: &mut Source<R>, left: &mut usize) -> Res<Framing> {
    let mut framing = Framing::default();
    for _ in 0..=LINES {
        let line = line(source, left)?;
        if line.is_empty() {
            return if framing.chunked && framing.length.is_some() { Err(MALFORMED) } else { Ok(framing) };
        }
        let (name, value) = line.split_once(':').ok_or(MALFORMED)?;
        let value = value.trim_matches([' ', '\t']);
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(MALFORMED);
        }
        match name.to_ascii_lowercase().as_str() {
            "content-length" => {
                let digits = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
                let length = value.parse().ok().filter(|_| digits).ok_or(MALFORMED)?;
                if framing.length.replace(length).is_some() {
                    return Err(MALFORMED);
                }
            }
            "transfer-encoding" => {
                if framing.chunked || !value.eq_ignore_ascii_case("chunked") {
                    return Err(MALFORMED);
                }
                framing.chunked = true;
            }
            "content-encoding" if !value.eq_ignore_ascii_case("identity") => return Err(ENCODED),
            _ => {}
        }
    }
    Err(MALFORMED)
}

fn chunks<R: Read>(source: &mut Source<R>, body: &mut Vec<u8>) -> Res<()> {
    loop {
        let line = line(source, &mut 1_024)?;
        let size = line.split(';').next().unwrap_or_default().trim_end_matches([' ', '\t']);
        if size.is_empty() || size.len() > 8 || !size.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(MALFORMED);
        }
        let size = usize::from_str_radix(size, 16).map_err(|_| MALFORMED)?;
        if size == 0 {
            // Trailers mean nothing here, but the end of the response must be there.
            let mut left = HEAD;
            return headers(source, &mut left).map(|_| ());
        }
        source.take(Some(size), body)?;
        if !source.line(&mut 2)?.is_empty() {
            return Err(MALFORMED);
        }
    }
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
