use super::*;
use crate::operations::{Operator, Private, Watched};
use std::net::TcpStream;
use std::path::PathBuf;

/// The state of a server that serves already, and the address where it can be asked.
fn started(database: Option<PathBuf>, token: Option<&str>) -> (Arc<Operations>, SocketAddr) {
    let listener = Arc::new(TcpListener::bind("127.0.0.1:0").unwrap());
    let address = listener.local_addr().unwrap();
    let private = Private { listener: listener.clone(), token: token.map(String::from), control: None };
    let operator =
        Operator { private: Some(private), stop_within: Duration::from_secs(60), ..Operator::default() };
    let program = crate::tests::nothing();
    let watched = Watched { database, ..Watched::default() };
    let operations = Arc::new(Operations::new(program.program(), operator.into(), watched));
    begin(&operations, &listener).unwrap();
    (operations, address)
}

fn ask(address: SocketAddr, request: &str) -> String {
    let mut stream = TcpStream::connect(address).unwrap();
    stream.write_all(format!("{request} HTTP/1.1\r\nHost: {address}\r\n\r\n").as_bytes()).unwrap();
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer
}

fn state(address: SocketAddr) -> String {
    ask(address, "GET /ready").rsplit("\r\n\r\n").next().unwrap().trim_end().to_string()
}

#[test]
fn ready_names_the_part_that_is_not() {
    let dir = crate::tests::Dir::new("ready");
    let path = dir.0.join("app.db");
    drop(crate::db::Db::open(Some(&path)).unwrap());
    let (operations, address) = started(Some(path.clone()), None);
    assert_eq!(state(address), "not ready: starting");
    assert!(ask(address, "GET /alive").starts_with("HTTP/1.1 200"));

    let queue = Arc::new(crate::queue::Queue::default());
    assert!(operations.serve(&queue, None, 0));
    assert_eq!(state(address), "ok");
    // A second question at once does not open the database again. On a busy computer it can come too late for that.
    let asked = Instant::now();
    assert_eq!(state(address), "ok");
    std::fs::remove_file(&path).unwrap();
    let again = state(address);
    assert!(again == "ok" || asked.elapsed() > Duration::from_millis(900), "{again}");
    thread::sleep(Duration::from_millis(1_100));
    assert_eq!(state(address), "not ready: database");
}

#[test]
fn a_machine_that_is_stuck_is_not_ready_and_a_long_row_is() {
    let (operations, address) = started(None, None);
    let (changes, reads) =
        (Arc::new(crate::queue::Queue::default()), Arc::new(crate::queue::Lanes::new(2, 16)));
    assert!(operations.serve(&changes, Some(&reads), 2));
    // Visitors can make a row long. They must not get the server restarted with that.
    for _ in 0..1_000 {
        changes.push(Task::StopRefused);
    }
    assert_eq!(state(address), "ok");
    assert!(ask(address, "GET /metrics").contains("\ndoom_waiting{for=\"changes\"} 1000\n"));
    let long = crate::operations::STUCK + Duration::from_millis(100);

    let one = operations.work(1, false);
    thread::sleep(long);
    // Another machine still answers the pages.
    assert_eq!(state(address), "ok");
    let two = operations.work(2, false);
    thread::sleep(long);
    assert_eq!(state(address), "not ready: pages");
    drop((one, two));
    let work = operations.work(0, false);
    thread::sleep(long);
    assert_eq!(state(address), "not ready: changes");
    drop(work);
    assert_eq!(state(address), "ok");
}

/// A model that takes minutes says nothing about this server. What is stuck beside it does.
#[test]
fn whoever_asks_a_slow_server_is_not_stuck() {
    let (operations, address) = started(None, None);
    let reads = Arc::new(crate::queue::Lanes::new(2, 16));
    assert!(operations.serve(&Arc::new(crate::queue::Queue::default()), Some(&reads), 2));
    let long = crate::operations::STUCK + Duration::from_millis(100);
    // With one machine, that is the one for the changes.
    let asking = (operations.work(0, true), operations.work(1, true));
    thread::sleep(long);
    assert_eq!(state(address), "ok");
    let numbers = ask(address, "GET /metrics");
    for line in ["doom_asking 2", "doom_workers_busy 1", "doom_waiting{for=\"aside\"} 0"] {
        assert!(numbers.contains(&format!("\n{line}\n")), "{line}\n{numbers}");
    }
    let page = operations.work(2, false);
    thread::sleep(long);
    assert_eq!(state(address), "not ready: pages");
    drop((asking, page));
    assert_eq!(state(address), "ok");
    assert!(ask(address, "GET /metrics").contains("\ndoom_asking 0\n"));
}

#[test]
fn a_stop_while_the_program_starts() {
    let (operations, address) = started(None, Some("key"));
    let work = operations.work(0, false);
    let request = "POST /stop HTTP/1.1\r\nAuthorization: Bearer key";
    // What it says after the first line belongs to the headers.
    let asked = thread::spawn(move || {
        let mut stream = TcpStream::connect(address).unwrap();
        stream.write_all(format!("{request}\r\nHost: {address}\r\n\r\n").as_bytes()).unwrap();
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        answer
    });
    while !operations.stopping() {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(operations.enter().is_none());
    drop(work);
    assert!(asked.join().unwrap().ends_with("stopped, 0 cut off\n"));
    // Whoever was about to serve learns of it.
    assert!(!operations.serve(&Arc::new(crate::queue::Queue::default()), None, 0));
}

#[test]
fn what_begins_after_the_last_look_is_not_cut_off() {
    let looks = |found: &[usize], time: Duration| {
        let mut found = found.iter();
        let look = || Cut { requests: *found.next().unwrap(), mails: 0 };
        crate::operations::finished(Instant::now() + time, look).requests
    };
    let long = Duration::from_secs(60);
    // The machine is at work again right after nothing was left, and nobody looks any more.
    assert_eq!(looks(&[1, 1, 0, 1], long), 0);
    assert_eq!(looks(&[0, 1], long), 0);
    assert_eq!(looks(&[2, 0], Duration::ZERO), 2);
}

/// Slow or silent clients cannot keep the operator away for longer than one of them may take.
#[test]
fn whoever_says_nothing_is_cut_off() {
    let (operations, address) = started(None, None);
    assert!(operations.serve(&Arc::new(crate::queue::Queue::default()), None, 0));
    let silent: Vec<_> = (0..CONNECTIONS).map(|_| TcpStream::connect(address).unwrap()).collect();
    let begun = Instant::now();
    while ask(address, "GET /alive").is_empty() {
        assert!(begun.elapsed() < TIME * 100);
        thread::sleep(Duration::from_millis(50));
    }
    drop(silent);
}

#[test]
fn the_address_under_other_names() {
    let own = |s: &str| s.parse::<SocketAddr>().unwrap();
    let ip = |s: &str| s.parse::<IpAddr>().unwrap();
    for (at, to, port, reaches) in [
        ("127.0.0.1:9", "127.0.0.1", 9, true),
        ("127.0.0.1:9", "127.0.0.9", 9, true),
        ("127.0.0.1:9", "::1", 9, true),
        ("127.0.0.1:9", "::ffff:127.0.0.1", 9, true),
        ("127.0.0.1:9", "0.0.0.0", 9, true),
        ("0.0.0.0:9", "10.0.0.7", 9, true),
        ("10.0.0.7:9", "10.0.0.7", 9, true),
        ("10.0.0.7:9", "10.0.0.8", 9, false),
        ("127.0.0.1:9", "127.0.0.1", 10, false),
        ("127.0.0.1:9", "10.0.0.7", 9, false),
    ] {
        assert_eq!(reached(own(at), ip(to), port), reaches, "{at} {to}:{port}");
    }
}

/// A control file without a token stops nobody's server.
#[test]
fn an_empty_token_is_none() {
    let (operations, address) = started(None, Some(""));
    assert!(operations.serve(&Arc::new(crate::queue::Queue::default()), None, 0));
    for header in ["Authorization: Bearer ", "Authorization: Bearer", "X: y"] {
        let answer = ask(address, &format!("POST /stop HTTP/1.1\r\n{header}\r\nX-A: b"))
            .lines()
            .next()
            .unwrap()
            .to_string();
        assert!(answer.contains("403"), "{header}: {answer}");
    }
    assert!(!operations.stopping());
}
