#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection};
use std::net::TcpListener;

fn read(response: &str) -> Res<Reply> {
    read_bytes(response.as_bytes())
}

fn read_bytes(mut response: &[u8]) -> Res<Reply> {
    reply(&mut Source::new(&mut response))
}

fn body(response: &str) -> String {
    read(response).unwrap().body
}

#[test]
fn responses() {
    let ok = "HTTP/1.1 200 OK\r\n";
    assert_eq!(body(&format!("{ok}Content-Length: 2\r\n\r\nhiX")), "hi");
    assert_eq!(body(&format!("{ok}content-length:2 \r\n\r\nhi")), "hi");
    assert_eq!(body(&format!("{ok}\r\nuntil the end")), "until the end");
    assert_eq!(
        body(&format!(
            "{ok}Transfer-Encoding: Chunked\r\n\r\n3\r\nabc\r\nA;x=y\r\n0123456789\r\n0\r\nT: x\r\n\r\n"
        )),
        "abc0123456789"
    );
    assert_eq!(
        body(&format!("HTTP/1.1 103 Early Hints\r\nLink: x\r\n\r\n{ok}Content-Length: 1\r\n\r\na")),
        "a"
    );
    let reply =
        read("HTTP/1.0 302 Found\r\nLocation: http://evil.example/\r\nContent-Length: 0\r\n\r\n").unwrap();
    assert_eq!((reply.status, reply.received), (302, 0));
    assert_eq!(read("HTTP/1.1 204\r\nContent-Length: 5\r\n\r\n").unwrap().body, "");
    // Every way of cutting the response into pieces reads the same.
    let whole = format!("{ok}Transfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\n\u{e9}\r\n0\r\n\r\n");
    struct Drip<'a>(&'a [u8]);
    impl Read for Drip<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(&mut buf[..1])
        }
    }
    let mut drip = Drip(whole.as_bytes());
    assert_eq!(reply_of(&mut drip).unwrap().body, "abc\u{e9}");
}

fn reply_of(stream: &mut impl Read) -> Res<Reply> {
    reply(&mut Source::new(stream))
}

#[test]
fn malformed_responses() {
    let ok = "HTTP/1.1 200 OK\r\n";
    for bad in [
        "HTTP/2 200 OK\r\n\r\n".to_string(),
        "HTTP/1.1 20 OK\r\n\r\n".into(),
        "HTTP/1.1 +20 OK\r\n\r\n".into(),
        "HTTP/1.1 999 OK\r\n\r\n".into(),
        "HTTP/1.1 200 OK\n\n".into(),
        "HTTP/1.1 101 Switching\r\n\r\n".into(),
        "<html>\r\n\r\n".into(),
        format!("{ok}Content-Length: 1\r\nContent-Length: 2\r\n\r\nab"),
        format!("{ok}Content-Length: 1\r\nContent-Length: 1\r\n\r\nab"),
        format!("{ok}Content-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"),
        format!("{ok}Transfer-Encoding: gzip, chunked\r\n\r\n0\r\n\r\n"),
        format!("{ok}Transfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"),
        format!("{ok}Content-Length: -1\r\n\r\n"),
        format!("{ok}Content-Length: +1\r\n\r\na"),
        format!("{ok}Content-Length: 0x1\r\n\r\na"),
        format!("{ok}Content-Length: 99999999999999999999999\r\n\r\na"),
        format!("{ok}Content-Length: \r\n\r\n"),
        format!("{ok}Content-Length : 1\r\n\r\na"),
        format!("{ok} folded\r\n\r\n"),
        format!("{ok}no colon\r\n\r\n"),
        format!("{ok}a: b\nc: d\r\n\r\n"),
        format!("{ok}a: \0\r\n\r\n"),
        format!("{ok}Transfer-Encoding: chunked\r\n\r\n-1\r\n\r\n"),
        format!("{ok}Transfer-Encoding: chunked\r\n\r\n\r\n\r\n"),
        format!("{ok}Transfer-Encoding: chunked\r\n\r\n123456789\r\n\r\n"),
        format!("{ok}Transfer-Encoding: chunked\r\n\r\n1\r\nab\r\n0\r\n\r\n"),
        format!("{ok}{}\r\n", "a: b\r\n".repeat(LINES + 1)),
        format!("{ok}a: {}\r\n\r\n", "b".repeat(HEAD)),
        "HTTP/1.1 100 Continue\r\n\r\n".repeat(20),
    ] {
        assert_eq!(read(&bad), Err(MALFORMED), "{:?}", &bad[..bad.len().min(90)]);
    }
    for cut in [
        "".to_string(),
        "HTTP/1.1 200".into(),
        ok.into(),
        format!("{ok}Content-Length: 3\r\n\r\nab"),
        format!("{ok}Transfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n"),
        format!("{ok}Transfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\n"),
    ] {
        assert_eq!(read(&cut), Err(BROKEN), "{cut:?}");
    }
    assert_eq!(read(&format!("{ok}Content-Encoding: gzip\r\n\r\n")), Err(ENCODED));
    assert_eq!(read_bytes(b"HTTP/1.1 200 OK\r\n\r\n\xff").unwrap_err().code, "R050");
    let long = |n: usize| read(&format!("{ok}\r\n{}", "a".repeat(n))).map(|r| r.received);
    assert_eq!(long(limits::TEXT), Ok(limits::TEXT));
    assert_eq!(long(limits::TEXT + 1), Err(TEXT_LIMIT));
    assert_eq!(long(limits::TEXT * 4 + 1), Err(TEXT_LIMIT));
}

/// `http.try_get` tells a server at fault from a limit of the program by the code.
#[test]
fn a_server_at_fault_has_a_code_of_its_own() {
    for fault in [UNREACHABLE, ENCODED, UNPROVEN, SLOW, BROKEN, MALFORMED] {
        assert_eq!(fault.code, FAILED, "{}", fault.msg);
    }
    for limit in [PRIVATE, TEXT_LIMIT] {
        assert_ne!(limit.code, FAILED, "{}", limit.msg);
    }
    // No server can have this name (RFC 6761).
    assert_eq!(resolve(&Origin::parse("https://doom.invalid").unwrap()).unwrap_err().code, FAILED);
}

#[test]
fn names_that_lead_inside() {
    let at = |s: &str| SocketAddr::new(s.parse().unwrap(), 443);
    let (outside, metadata) = (at("1.1.1.1"), at("169.254.169.254"));
    assert_eq!(all_public(vec![outside]), Ok(vec![outside]));
    assert_eq!(all_public(vec![outside, metadata]), Err(PRIVATE));
    assert_eq!(all_public(vec![metadata, outside]), Err(PRIVATE));
    assert_eq!(all_public(vec![at("::ffff:10.0.0.1")]), Err(PRIVATE));
    assert_eq!(all_public(vec![]), Err(UNREACHABLE));
    // The machine's own name for itself, with nothing listening.
    assert_eq!(resolve(&Origin::parse("http://localhost:1").unwrap()), Err(PRIVATE));
    assert_eq!(
        resolve(&Origin::parse("http://127.0.0.1:1").unwrap()),
        Ok(vec!["127.0.0.1:1".parse().unwrap()])
    );
}

fn file(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/testdata/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// A TLS server with the named certificate that answers one request with `answer` and then hangs up,
/// saying goodbye only if `ends`.
fn serve(certificate: &'static str, answer: &'static str, ends: bool) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        let key = PrivateKeyDer::try_from(file("leaf.key.der")).unwrap();
        let config = ServerConfig::builder_with_provider(cryptography())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(file(certificate))], key)
            .unwrap();
        let (stream, _) = listener.accept().unwrap();
        let mut tls = StreamOwned::new(ServerConnection::new(Arc::new(config)).unwrap(), stream);
        let mut request = [0; 4096];
        // Fails when the client refuses the certificate.
        if tls.read(&mut request).is_ok() {
            let _ = tls.write_all(answer.as_bytes());
            if ends {
                tls.conn.send_close_notify();
            }
            let _ = tls.flush();
        }
    });
    address
}

fn client() -> Client {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(file("root.der"))).unwrap();
    Client::trusting(roots).unwrap()
}

fn get(client: &Client, address: SocketAddr, origin: &str, time: Duration) -> Res<Reply> {
    let origin = Origin::parse(origin).unwrap();
    let request = Request { origin: &origin, method: "GET", target: "/", headers: &[], body: None };
    client.send_to(&[address], &request, Instant::now() + time, Ends::default()).map(|(_, reply)| reply)
}

#[test]
fn a_server_must_prove_its_name() {
    const ANSWER: &str = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi";
    let try_with = |client: &Client, certificate, origin| {
        get(client, serve(certificate, ANSWER, true), origin, WHOLE).map(|r| r.body)
    };
    let ours = client();
    assert_eq!(try_with(&ours, "good.der", "https://good.example"), Ok("hi".into()));
    assert_eq!(try_with(&ours, "good.der", "https://127.0.0.1"), Ok("hi".into()));
    assert_eq!(try_with(&ours, "good.der", "https://other.example"), Err(UNPROVEN));
    assert_eq!(try_with(&ours, "good.der", "https://127.0.0.2"), Err(UNPROVEN));
    assert_eq!(try_with(&ours, "expired.der", "https://good.example"), Err(UNPROVEN));
    assert_eq!(try_with(&ours, "other.der", "https://good.example"), Err(UNPROVEN));
    assert_eq!(try_with(&ours, "selfsigned.der", "https://good.example"), Err(UNPROVEN));
    // The real client does not know the authority of these tests.
    assert_eq!(try_with(&Client::new().unwrap(), "good.der", "https://good.example"), Err(UNPROVEN));
}

/// Without the goodbye, someone on the way could have cut the response short.
#[test]
fn a_response_cannot_be_cut_short() {
    let answer = "HTTP/1.1 200 OK\r\n\r\npay 10";
    let with = |answer, ends| get(&client(), serve("good.der", answer, ends), "https://good.example", WHOLE);
    assert_eq!(with(answer, true).unwrap().body, "pay 10");
    assert_eq!(with(answer, false), Err(BROKEN));
    // A length says it all, so many servers hang up without a goodbye.
    assert_eq!(with("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi", false).unwrap().body, "hi");
}

#[test]
fn a_server_cannot_hold_the_program() {
    // Accepts and says nothing.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = silent.local_addr().unwrap();
    for origin in ["http://127.0.0.1", "https://good.example"] {
        let started = Instant::now();
        assert_eq!(get(&client(), address, origin, Duration::from_millis(300)), Err(SLOW), "{origin}");
        assert!(started.elapsed() < WHOLE);
    }
    // Sends one byte at a time, each well within any limit for a single read.
    let slow = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = slow.local_addr().unwrap();
    thread::spawn(move || {
        let (mut stream, _) = slow.accept().unwrap();
        while stream.write_all(b"x").is_ok() {
            thread::sleep(Duration::from_millis(20));
        }
    });
    let started = Instant::now();
    assert_eq!(get(&client(), address, "http://127.0.0.1", Duration::from_millis(400)), Err(SLOW));
    assert!(started.elapsed() < WHOLE);
}

/// Whoever waits for a slow server does not hold up the end of their own.
#[test]
fn a_request_ends_with_the_server_that_sent_it() {
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = silent.local_addr().unwrap();
    let origin = Origin::parse("http://127.0.0.1:1").unwrap();
    let request = Request { origin: &origin, method: "GET", target: "/", headers: &[], body: None };
    let (ends, begun) = (Ends::default(), Instant::now());
    let other = ends.clone();
    let waiting = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        other.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    assert_eq!(client().send_to(&[address], &request, Instant::now() + WHOLE, ends).unwrap_err(), BROKEN);
    assert!(begun.elapsed() < WHOLE, "{:?}", begun.elapsed());
    waiting.join().unwrap();
}

/// Each of these is read by somebody as something else.
#[test]
fn numbers_of_a_response_are_digits_only() {
    for line in
        ["HTTP/1.1 +200 OK", "HTTP/1.1 0200 OK", "HTTP/1.1 20 OK", "HTTP/1.1 600 OK", "HTTP/1.1  200 OK"]
    {
        assert_eq!(status(line), Err(MALFORMED), "{line}");
    }
    let chunked = |body: &str| read(&format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{body}"));
    assert_eq!(chunked("5\r\nhello\r\n0\r\n\r\n").unwrap().body, "hello");
    for bad in [
        "+5\r\nhello\r\n0\r\n\r\n",
        "\r\nhello",
        "5\r\nhellox\r\n0\r\n\r\n",
        "000000005\r\nhello\r\n0\r\n\r\n",
    ] {
        assert_eq!(chunked(bad), Err(MALFORMED), "{bad:?}");
    }
    assert_eq!(read("HTTP/1.1 200 OK\r\n: x\r\n\r\n"), Err(MALFORMED));
}

#[test]
fn nobody_is_asked_after_the_time_is_over() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let to = [listener.local_addr().unwrap()];
    assert!(connect(&to, Instant::now() + WHOLE).is_ok());
    assert_eq!(connect(&to, Instant::now()).map(drop), Err(SLOW));
}

/// Whoever never reads what is sent to them holds nobody up.
#[test]
fn a_client_that_reads_nothing_is_given_up() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let stream = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let _silent = listener.accept().unwrap();
    let begun = Instant::now();
    let mut stream = Timed { stream, until: begun + Duration::from_millis(300), ends: None };
    let block = vec![b'x'; 1 << 20];
    let sent = (0..10_000).take_while(|_| stream.write_all(&block).is_ok()).count();
    assert!(sent < 10_000 && begun.elapsed() < WHOLE, "{sent} in {:?}", begun.elapsed());
}
