//! The address for the operator (SPEC.md section 13.6). It is not one of the program: no route can take it, and
//! nothing that a visitor sent is ever said here.

use crate::doom::FAULT;
use crate::operations::{Cut, Operations};
use crate::proxy::here;
use crate::request::{fields_of_head, Fields};
use crate::serve::Task;
use crate::wire::{Source, Timed};
use std::io::{Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;

/// Connections at the same time. Visitors have others, so they cannot take these.
const CONNECTIONS: usize = 16;
/// Time to ask, and time to take the answer.
const TIME: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });
/// Bytes of a request. There is nothing long to say.
const MOST: usize = 8 * 1024;

struct Answer(u16, &'static str, String);

impl Answer {
    fn plain(status: u16, text: &str) -> Answer {
        Answer(status, "text/plain; charset=utf-8", format!("{text}\n"))
    }
}

/// Answers the operator from here on, on a thread of its own.
pub(crate) fn begin(operations: &Arc<Operations>, listener: &Arc<TcpListener>) -> std::io::Result<()> {
    let (operations, listener) = (operations.clone(), listener.clone());
    let work = move || {
        let _ = catch_unwind(AssertUnwindSafe(|| accept(&operations, &listener)));
        // Whoever watches the server would take it for dead.
        operations.tell(Task::Stop(FAULT));
    };
    thread::Builder::new().spawn(work).map(drop)
}

fn accept(operations: &Arc<Operations>, listener: &TcpListener) {
    let places = Arc::new(());
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        if Arc::strong_count(&places) > CONNECTIONS {
            continue;
        }
        let (operations, place) = (operations.clone(), places.clone());
        let own = listener.local_addr().ok();
        let _ = thread::Builder::new().spawn(move || {
            let mut stream = Timed { stream, until: Instant::now() + TIME, ends: None };
            asked(&operations, &mut stream, own);
            drop(place);
        });
    }
}

/// Method, path and headers, or the status that says why there are none.
fn read(stream: &mut Timed) -> Result<(String, String, Fields), u16> {
    let mut source = Source::new(stream);
    let line = source.line(&mut { MOST }).map_err(|_| 400u16)?;
    let line = String::from_utf8(line).map_err(|_| 400u16)?;
    let mut words = line.split(' ');
    let (Some(method), Some(path), Some("HTTP/1.1" | "HTTP/1.0"), None) =
        (words.next(), words.next(), words.next(), words.next())
    else {
        return Err(400);
    };
    let (method, path) = (method.to_string(), path.to_string());
    let headers = fields_of_head(&mut source).map_err(|_| 400u16)?;
    Ok((method, path, headers))
}

/// Whether a request was meant for this address. A page that a person at this computer opens could give its own
/// name the address of this one, so a name does not count, only an address.
fn meant(host: Option<&str>, own: Option<SocketAddr>) -> bool {
    let (Some(host), Some(own)) = (host, own) else { return false };
    let port = |text: &str| text.parse() == Ok(own.port());
    if let Ok(address) = host.parse::<SocketAddr>() {
        return address.port() == own.port();
    }
    match host.rsplit_once(':') {
        Some((name, given)) if name.eq_ignore_ascii_case("localhost") => port(given),
        _ => host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok(),
    }
}

fn asked(operations: &Operations, stream: &mut Timed, own: Option<SocketAddr>) {
    let (method, path, headers) = match read(stream) {
        Ok(read) => read,
        Err(status) => return send(stream, &Answer::plain(status, "not understood"), false),
    };
    let head = method == "HEAD";
    if !meant(headers.get("host").map(String::as_str), own) {
        return send(stream, &Answer::plain(421, "ask with the address and not with a name"), head);
    }
    let answer = match (method.as_str(), path.as_str()) {
        ("GET" | "HEAD", "/alive") => Answer::plain(200, "ok"),
        ("GET" | "HEAD", "/ready") => match operations.ready() {
            Ok(()) => Answer::plain(200, "ok"),
            Err(part) => Answer::plain(503, &format!("not ready: {part}")),
        },
        ("GET" | "HEAD", "/metrics") => {
            Answer(200, "text/plain; version=0.0.4; charset=utf-8", operations.text())
        }
        ("POST", "/stop") => return stop(operations, stream, &headers),
        (_, "/alive" | "/ready" | "/metrics" | "/stop") => Answer::plain(405, "not in this way"),
        _ => Answer::plain(404, "there is only /alive, /ready and /metrics"),
    };
    send(stream, &answer, head);
}

/// Stops the server for whoever has the token, and says how that went when it is done.
fn stop(operations: &Operations, stream: &mut Timed, headers: &Fields) {
    // The token is sent without encryption, so it must not cross a network.
    if !stream.stream.peer_addr().is_ok_and(|peer| here(peer.ip())) {
        operations.tell(Task::StopRefused);
        return send(stream, &Answer::plain(403, "only from the computer of the server"), false);
    }
    let private = operations.operator().private.as_ref();
    let token = private.and_then(|p| p.token.as_deref()).filter(|t| !t.is_empty());
    let given = headers.get("authorization").and_then(|h| h.strip_prefix("Bearer "));
    let right =
        token.zip(given).is_some_and(|(token, given)| token.as_bytes().ct_eq(given.as_bytes()).into());
    if !right {
        operations.tell(Task::StopRefused);
        return send(
            stream,
            &Answer::plain(403, "only who can read the control file may stop this server"),
            false,
        );
    }
    operations.stop(|cut| {
        let answer = match cut {
            Some(Cut { requests, mails: 0 }) => Answer::plain(200, &format!("stopped, {requests} cut off")),
            Some(Cut { requests, mails }) => {
                Answer::plain(200, &format!("stopped, {requests} cut off, mails not sent: {mails}"))
            }
            None => Answer::plain(409, "this server is stopping already"),
        };
        send(stream, &answer, false);
    });
}

fn send(stream: &mut Timed, Answer(status, kind, body): &Answer, only_head: bool) {
    stream.until = Instant::now() + TIME;
    let mut out = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        crate::serve::meaning(*status),
        body.len()
    );
    if !only_head {
        out.push_str(body);
    }
    let sent = stream.write_all(out.as_bytes()).is_ok();
    if sent && stream.stream.shutdown(Shutdown::Write).is_ok() {
        // As for visitors: some systems throw an answer away if something unread is left.
        stream.until = Instant::now() + Duration::from_millis(500);
        let _ = stream.read(&mut [0; 1024]);
    }
}

/// Whether a program that may send requests to this origin would reach the address of the operator.
pub(crate) fn reached(own: SocketAddr, to: IpAddr, port: u16) -> bool {
    port == own.port() && (to == own.ip() || own.ip().is_unspecified() || (here(to) && here(own.ip())))
}

#[cfg(test)]
#[path = "private_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests;
