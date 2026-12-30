#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use doom_code::route::{Access, Method, Path, Route};

/// A server that answers every request with its method, and records every refusal.
fn start() -> (SocketAddr, Receiver<u16>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let route = Route {
        method: Method::Get,
        path: Path::parse("/").unwrap(),
        access: Access::Public,
        shared: false,
        handler: 0,
    };
    let gate = Arc::new(Gate::new(&[route], None, vec!["h".into()], crate::request::OPEN));
    let (send, jobs) = sync_channel::<Job>(CONNECTIONS);
    let (record, refusals) = mpsc::channel();
    thread::spawn(move || accept(&listener, &gate, &send));
    thread::spawn(move || {
        for job in jobs {
            let Job::Read(read, visitor) = job else { panic!("there are no passwords to check") };
            let answer = match read {
                Ok(_) => Answer { status: 200, kind: "text/plain", body: "ok".into(), ..Answer::default() },
                Err(Refused(status, _)) => {
                    record.send(status).unwrap();
                    Answer::plain(status)
                }
            };
            visitor.send(answer).unwrap();
        }
    });
    (address, refusals)
}

fn rest(mut stream: TcpStream) -> String {
    let mut text = Vec::new();
    // Some systems report a closed connection as an error.
    let _ = stream.read_to_end(&mut text);
    String::from_utf8(text).unwrap()
}

const GET: &[u8] = b"GET / HTTP/1.1\r\nHost: h\r\n\r\n";

fn get(address: SocketAddr) -> String {
    let mut stream = TcpStream::connect(address).unwrap();
    let _ = stream.write_all(GET);
    rest(stream)
}

/// A client that sends a byte now and then would hold a connection for ever if only the silence
/// between two bytes were limited.
#[test]
fn a_slow_client_is_cut_off() {
    let (address, refusals) = start();
    let begun = Instant::now();
    let mut stream = TcpStream::connect(address).unwrap();
    let mut slow = stream.try_clone().unwrap();
    let writer = thread::spawn(move || {
        for byte in GET.iter().cycle().take(100) {
            if slow.write_all(&[*byte]).is_err() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    });
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut first = [0; 12];
    stream.read_exact(&mut first).unwrap();
    assert_eq!(&first, b"HTTP/1.1 408");
    assert!(begun.elapsed() >= READ && begun.elapsed() < READ * 10, "{:?}", begun.elapsed());
    assert_eq!(refusals.recv().unwrap(), 408);
    writer.join().unwrap();
}

/// Silent clients take up the places, and the server is there again once they are cut off.
#[test]
fn the_number_of_connections_is_limited() {
    let (address, _refusals) = start();
    let silent: Vec<_> = (0..CONNECTIONS).map(|_| TcpStream::connect(address).unwrap()).collect();
    // Give the server time to take them all, but less than the time they have.
    thread::sleep(READ / 4);
    assert_eq!(get(address), "");
    for stream in silent {
        assert!(rest(stream).starts_with("HTTP/1.1 408"));
    }
    // A place is free a moment after its client has gone.
    let free = (0..100).any(|_| {
        thread::sleep(Duration::from_millis(20));
        get(address).ends_with("\r\n\r\nok")
    });
    assert!(free);
}

#[test]
fn an_answer_has_one_length_and_one_type() {
    let answer = Answer {
        status: 200,
        kind: "text/html; charset=utf-8",
        body: "\u{e9}\r\nX: y".into(),
        ..Answer::default()
    };
    let text = String::from_utf8(answer.bytes(false, false)).unwrap();
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    assert_eq!(body, answer.body);
    assert!(head.contains("\r\nContent-Length: 8\r\n") || head.ends_with("\r\nContent-Length: 8"), "{head}");
    let names: Vec<_> = head.split("\r\n").skip(1).map(|l| l.split_once(": ").unwrap().0).collect();
    let mut once = names.clone();
    once.sort_unstable();
    once.dedup();
    assert_eq!((names.len(), once.len()), (9, 9));
    assert_eq!(answer.bytes(true, false).len(), head.len() + 4);
}
