//! Requests side by side (SPEC.md section 14.3), against the real server. Each test does many of them,
//! because a race shows itself only now and then.

mod common;

use common::server::Server;
use common::{until, Bench};
use serde_json::Value;
use std::io::Write;
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// How long a test goes on.
const LONG: Duration = Duration::from_millis(1500);

/// How long it goes on at most, if it did not see enough yet.
const LONGEST: Duration = Duration::from_secs(60);

/// Runs `work` on so many threads until the time is over, and returns how often it ran.
fn all_the_time(threads: usize, work: impl Fn() + Sync) -> u64 {
    until_enough(threads, || true, work)
}

/// The same, and longer while `enough` says no, because a busy computer needs its time.
fn until_enough(threads: usize, enough: impl Fn() -> bool + Sync, work: impl Fn() + Sync) -> u64 {
    let (began, count) = (Instant::now(), AtomicU64::new(0));
    let goes_on = || began.elapsed() < LONG || (!enough() && began.elapsed() < LONGEST);
    thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while goes_on() {
                    work();
                    count.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    count.into_inner()
}

const BANK: &str = r#"module bank
needs db, http.serve("$PORT")
struct Row { cents: Int }
route GET "/sum" public => sum
route GET "/count" public => count
route POST "/move" public => transfer
route POST "/add" public => add
fn main() {
    db.exec("CREATE TABLE IF NOT EXISTS accounts (name TEXT PRIMARY KEY, cents INTEGER)")
    db.exec("INSERT OR IGNORE INTO accounts VALUES ('a', 500), ('b', 500), ('n', 0)")
}
fn cents(name: Str) -> Int {
    let found = 0
    for row in db.query[Row]("SELECT cents FROM accounts WHERE name = {name}") { found = row.cents }
    return found
}
fn sum(req: Request) -> Html {
    let a = cents("a")
    let i = 0
    while i < 2000 { i = i + 1 }
    let both = a + cents("b")
    return html("{both}")
}
fn count(req: Request) -> Html {
    let n = cents("n")
    return html("{n}")
}
fn transfer(req: Request) -> Answer {
    db.exec("UPDATE accounts SET cents = cents - 7 WHERE name = 'a'")
    let i = 0
    while i < 2000 { i = i + 1 }
    db.exec("UPDATE accounts SET cents = cents + 7 WHERE name = 'b'")
    return redirect("/sum")
}
fn add(req: Request) -> Html {
    let n = cents("n") + 1
    db.exec("UPDATE accounts SET cents = {n} WHERE name = 'n'")
    return html("{n}")
}
"#;

/// Two rows that always have the same sum. Whoever sees another sum has seen half of a change, or two states.
#[test]
fn a_request_sees_one_state_of_the_database() {
    let bench = Bench::new("one-state");
    let server = Server::start(&bench, BANK, &["--db", "app.db"]);
    let (seen, changed) = (&AtomicU64::new(0), &AtomicU64::new(0));
    let server = &server;
    let (reads, writes) = thread::scope(|s| {
        // Each change waits for the disk, which other programs can keep busy.
        let enough = || seen.load(Ordering::Relaxed) > 50 && changed.load(Ordering::Relaxed) > 20;
        let writes = s.spawn(move || {
            until_enough(3, enough, || {
                assert_eq!(server.post("/move", "").0, 303);
                changed.fetch_add(1, Ordering::Relaxed);
            })
        });
        let reads = until_enough(8, enough, || {
            assert_eq!(server.get("/sum").body(), "1000");
            seen.fetch_add(1, Ordering::Relaxed);
        });
        (reads, writes.join().unwrap())
    });
    assert!(reads > 50 && writes > 20, "{reads} reads and {writes} changes are too few to find anything");
}

/// Reading a number and writing the next one is two steps, and no other change comes between them. Whoever gets
/// the answer to a change sees it in the next request.
#[test]
fn no_change_is_lost_and_each_is_seen_at_once() {
    let bench = Bench::new("no-lost-change");
    let server = Server::start(&bench, BANK, &["--db", "app.db"]);
    let number = |text: &str| text.parse::<u64>().unwrap();
    let changes = all_the_time(8, || {
        let mine = number(server.post("/add", "").body());
        let seen = number(server.get("/count").body());
        assert!(seen >= mine, "{mine} was answered, and {seen} was seen after it");
    });
    assert_eq!(number(server.get("/count").body()), changes);
}

/// Without a file there is one database in memory, and all requests share it.
#[test]
fn a_private_database_is_the_same_for_all() {
    let bench = Bench::new("private");
    let server = Server::start(&bench, BANK, &[]);
    let changes = all_the_time(4, || {
        assert_eq!(server.post("/move", "").0, 303);
        assert_eq!(server.get("/sum").body(), "1000");
        server.post("/add", "");
    });
    assert_eq!(server.get("/count").body(), changes.to_string());
}

const TABLES: &str = r#"module tables
needs db, http.serve("$PORT")
struct Row { a: Str, b: Str }
route GET "/typed" public => typed
route GET "/all" public => every
route POST "/turn" public => turn
fn main() {
    db.exec("CREATE TABLE t (a TEXT, b TEXT)")
    db.exec("INSERT INTO t VALUES ('a', 'b')")
}
fn typed(req: Request) -> Html {
    let shown = ""
    for row in db.query[Row]("SELECT a, b FROM t") {
        let a = row.a
        let b = row.b
        shown = "{shown}{a}{b}"
    }
    return html("{shown}")
}
fn every(req: Request) -> Html {
    let rows = str(db.query("SELECT * FROM t"))
    return html("{rows}")
}
fn turn(req: Request) -> Answer {
    db.exec("DROP TABLE t")
    if len(req.query) == 0 {
        db.exec("CREATE TABLE t (b TEXT, more TEXT, a TEXT)")
        db.exec("INSERT INTO t VALUES ('b', 'm', 'a')")
    } else {
        db.exec("CREATE TABLE t (a TEXT, b TEXT)")
        db.exec("INSERT INTO t VALUES ('a', 'b')")
    }
    return redirect("/typed")
}
"#;

/// The columns change their places while others read. A statement that was ready for the old table must not
/// read the new one with it.
#[test]
fn a_table_that_changes_is_read_right() {
    let bench = Bench::new("tables");
    let server = Server::start(&bench, TABLES, &["--db", "app.db"]);
    let turned = AtomicU64::new(0);
    let enough = || turned.load(Ordering::Relaxed) > 10;
    thread::scope(|s| {
        s.spawn(|| {
            until_enough(1, enough, || {
                let n = turned.fetch_add(1, Ordering::Relaxed);
                assert_eq!(
                    server.post(if n.is_multiple_of(2) { "/turn" } else { "/turn?back=1" }, "").0,
                    303
                );
            })
        });
        until_enough(8, enough, || {
            assert_eq!(server.get("/typed").body(), "ab");
            let all = server.get("/all");
            assert!(["[[a, b]]", "[[b, m, a]]"].contains(&all.body()), "{}", all.1);
        });
    });
    assert!(turned.into_inner() > 10);
}

const DOOR: &str = r#"module door
needs db, http.serve("$PORT")
struct Person { hash: Str }
login "/login" => account, sign_in
route GET "/me" login => me
route GET "/open" public => open
fn main() {
    db.exec("CREATE TABLE IF NOT EXISTS people (name TEXT PRIMARY KEY, hash TEXT)")
    let ann = password.hash(input("password"))
    let bob = password.hash(input("password"))
    db.exec("INSERT OR IGNORE INTO people VALUES ('ann', {ann}), ('bob', {bob})")
}
fn account(name: Str) -> Option[Str] {
    for p in db.query[Person]("SELECT hash FROM people WHERE name = {name}") { return some(p.hash) }
    return none
}
fn sign_in(form: Html) -> Html { return form }
fn me(req: Request, user: Str) -> Html { return html("{user}") }
fn open(req: Request) -> Html { return html("open") }
"#;

const PASSWORD: &str = "password=correct horse battery";

/// Whoever tries many passwords at the same moment gets no more tries than one who tries them in a row.
#[test]
fn guessing_at_once_gives_no_more_tries() {
    let bench = Bench::new("guess");
    for _ in 0..3 {
        let server = Server::start(&bench, DOOR, &["--db", "app.db", "--audit", "--input", PASSWORD]);
        let answers = server.at_once(50, "POST", "/login", "name=ann&password=wrong+horse+battery");
        assert!(answers.iter().all(|a| a.0 == 403), "{:?}", answers.iter().map(|a| a.0).collect::<Vec<_>>());
        let log = server.log();
        assert_eq!(log.matches("\"login.failed\"").count(), 5, "{log}");
        assert_eq!(log.matches("\"login.slowed\"").count(), 45, "{log}");
        // Not even the right one is tried now, and others are not concerned.
        assert!(server.sign_in("ann", "correct+horse+battery").is_none());
        assert!(server.sign_in("bob", "correct+horse+battery").is_some());
    }
}

/// Once somebody got the answer to a log-out, no request with this session is answered any more.
#[test]
fn a_session_that_ends_while_it_is_used() {
    let bench = Bench::new("ends");
    let server = Server::start(&bench, DOOR, &["--db", "app.db", "--input", PASSWORD]);
    for _ in 0..5 {
        let (session, _) = server.sign_in("ann", "correct+horse+battery").unwrap();
        let (over, stop) = (AtomicBool::new(false), AtomicBool::new(false));
        let (answered, refused) = (AtomicU64::new(0), AtomicU64::new(0));
        thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    while !stop.load(Ordering::SeqCst) {
                        let was_over = over.load(Ordering::SeqCst);
                        let answer = server.send("GET", "/me", &session, "");
                        assert!(answer.0 == 303 || (answer.body() == "ann" && !was_over), "{}", answer.1);
                        answered.fetch_add(u64::from(answer.0 == 200), Ordering::Relaxed);
                        refused.fetch_add(u64::from(was_over), Ordering::Relaxed);
                    }
                });
            }
            until("nobody is answered", || answered.load(Ordering::Relaxed) > 20);
            assert_eq!(server.send("POST", "/logout", &session, "").0, 303);
            over.store(true, Ordering::SeqCst);
            until("nobody asks any more", || refused.load(Ordering::Relaxed) > 20);
            stop.store(true, Ordering::SeqCst);
        });
    }
}

const MIXED: &str = r#"module mixed
needs log, http.serve("$PORT"), net("http://127.0.0.1:$OTHER")
route GET "/good" public => good
route GET "/bad" public => bad
route GET "/loop" public => forever
route GET "/wait" public => wait
fn main() {}
fn good(req: Request) -> Html {
    log("some words that belong together, and a line break\nin the middle")
    return html("good")
}
fn bad(req: Request) -> Html {
    let zero = 0
    let n = 1 / zero
    return html("{n}")
}
fn forever(req: Request) -> Html {
    while true { log("x") }
    return html("")
}
fn wait(req: Request) -> Html {
    let r = http.get("http://127.0.0.1:$OTHER/")
    let text = r.body
    return html("{text}")
}
"#;

/// One request that is stopped concerns no other, and every record is one whole line.
#[test]
fn a_doomed_request_stops_nothing_else() {
    let bench = Bench::new("doomed");
    let mut server = Server::start(&bench, &MIXED.replace("$OTHER", "9"), &["--audit", "--fuel", "2000"]);
    let turn = AtomicU64::new(0);
    all_the_time(12, || {
        let (path, status) = [("/good", 200), ("/bad", 500), ("/good", 200), ("/loop", 500)]
            [turn.fetch_add(1, Ordering::Relaxed) as usize % 4];
        assert_eq!(server.get(path).0, status, "{path}");
    });
    assert!(server.runs());
    let log = server.log();
    let (mut doomed, mut before) = (0, "");
    for line in log.lines().filter(|l| !l.starts_with("serving ")) {
        let after = std::mem::replace(&mut before, line);
        if line.starts_with("    at t.doom:") {
            // Where it was stopped. No line of another request comes between these two.
            assert!(after.starts_with("DOOMED["), "{after}\n{line}");
        } else if line.starts_with("DOOMED[") {
            assert!(line.ends_with("(this request was stopped, fail-closed)"), "{line}");
            doomed += 1;
        } else {
            let json =
                line.strip_prefix("log ").or(line.strip_prefix("audit ")).unwrap_or_else(|| panic!("{line}"));
            assert!(serde_json::from_str::<Value>(json).is_ok_and(|v| v.is_object()), "{line}");
        }
    }
    assert!(doomed > 20, "{doomed}");
}

/// A request that waits for somebody else keeps nobody waiting, unless there is only one worker.
#[test]
fn others_go_on_while_one_waits() {
    let slow = TcpListener::bind("127.0.0.1:0").unwrap();
    let other = slow.local_addr().unwrap().port().to_string();
    let bench = Bench::new("waits");
    for (workers, together) in [("8", true), ("1", false)] {
        let server = Server::start(&bench, &MIXED.replace("$OTHER", &other), &["--workers", workers]);
        thread::scope(|s| {
            let waiting = s.spawn(|| server.get("/wait"));
            // From here on that request hangs, until it gets its answer below.
            let (mut hanging, _) = slow.accept().unwrap();
            let good = s.spawn(|| server.get("/good").0);
            if together {
                assert_eq!(good.join().unwrap(), 200);
            } else {
                thread::sleep(Duration::from_millis(300));
                assert!(!good.is_finished());
            }
            assert!(!waiting.is_finished());
            hanging.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nlate").unwrap();
            drop(hanging);
            assert_eq!(waiting.join().unwrap().body(), "late");
        });
    }
}

/// Clients that send only half of a request take up places, but no worker.
#[test]
fn slow_clients_take_no_worker() {
    let bench = Bench::new("slow");
    let server = Server::start(&bench, BANK, &["--db", "app.db"]);
    let mut slow: Vec<_> = (0..56).map(|_| server.connect()).collect();
    slow.iter_mut().for_each(|s| s.write_all(b"GET /sum HTTP/1.1\r\nHost: ").unwrap());
    // The server gives them ten seconds. Whoever is answered before did not wait for one of them.
    let (begun, mut answered) = (Instant::now(), 0);
    while answered < 20 && begun.elapsed() < Duration::from_secs(6) {
        assert_eq!(server.get("/sum").body(), "1000");
        assert_eq!(server.post("/move", "").0, 303);
        answered += usize::from(begun.elapsed() < Duration::from_secs(9));
    }
    assert!(answered > 0, "{:?}", begun.elapsed());
}

const KEPT: [&str; 6] = ["--db", "app.db", "--sessions", "kept", "--input", PASSWORD];

/// The process is killed as soon as somebody has an answer, while others are being answered.
#[test]
fn what_was_answered_survives_a_crash() {
    let bench = Bench::new("crash");
    let mut server = Server::start(&bench, DOOR, &KEPT);
    let port = server.port;
    let mut open = Vec::new();
    for round in 0..6 {
        let stop = AtomicBool::new(false);
        thread::scope(|s| {
            for _ in 0..3 {
                s.spawn(|| {
                    while !stop.load(Ordering::Relaxed) {
                        // A guess for a name that does not exist, which writes the file as well.
                        server.post("/login", "name=eve&password=wrong+horse+battery");
                    }
                });
            }
            let (session, _) = server.sign_in(["ann", "bob"][round % 2], "correct+horse+battery").unwrap();
            if round % 3 == 2 {
                // One that was ended before the crash stays ended.
                assert_eq!(server.send("POST", "/logout", &session, "").0, 303);
                open.push((session, false));
            } else {
                open.push((session, true));
            }
            stop.store(true, Ordering::Relaxed);
        });
        server.kill();
        server = Server::again(&bench, port, &KEPT).unwrap_or_else(|| panic!("{}", bench.read("log")));
        for (session, is_open) in &open {
            assert_eq!(server.send("GET", "/me", session, "").0, if *is_open { 200 } else { 303 }, "{round}");
        }
    }
}

#[test]
fn a_file_of_sessions_has_one_server_and_one_program() {
    let bench = Bench::new("one-file");
    let mut server = Server::start(&bench, DOOR, &KEPT);
    let port = server.port.to_string();
    let second = bench.doom(&[&["run", "t.doomed"][..], &KEPT].concat());
    second.is(2, "another server uses this file");
    let (session, _) = server.sign_in("ann", "correct+horse+battery").unwrap();
    server.kill();
    // The same people in another program would be signed in there.
    let other = DOOR.replace("module door", "module other").replace("$PORT", &port);
    let before = std::fs::read(bench.dir.join("kept")).unwrap();
    bench.run(&other, &KEPT).is(3, "belongs to another program");
    assert_eq!(std::fs::read(bench.dir.join("kept")).unwrap(), before);
    bench.build(&DOOR.replace("$PORT", &port));
    let server = Server::again(&bench, port.parse().unwrap(), &KEPT).unwrap();
    assert_eq!(server.send("GET", "/me", &session, "").0, 200);
}

/// A job runs in the row of the changes, so it never sees half of one, and nobody sees half of it.
#[test]
fn a_job_beside_many_requests() {
    let bench = Bench::new("job");
    let src = BANK.replace("fn main() {", "every \"10s\" => work\nfn main() {")
        + "fn work() {\n    let i = 0\n    db.exec(\"UPDATE accounts SET cents = cents - 1 WHERE name = 'b'\")\n    \
           while i < 5000 { i = i + 1 }\n    let left = cents(\"a\") + cents(\"b\")\n    \
           db.exec(\"UPDATE accounts SET cents = cents + 1000 - {left} WHERE name = 'a'\")\n}\n";
    let server = Server::start(&bench, &src, &["--db", "app.db", "--audit"]);
    let over = AtomicBool::new(false);
    thread::scope(|s| {
        for n in 0..6 {
            let (server, over) = (&server, &over);
            s.spawn(move || {
                while !over.load(Ordering::Relaxed) {
                    if n < 2 {
                        assert_eq!(server.post("/move", "").0, 303);
                    }
                    assert_eq!(server.get("/sum").body(), "1000");
                }
            });
        }
        until("the job does not end", || server.log().contains("job.ended"));
        over.store(true, Ordering::Relaxed);
    });
    let log = server.log();
    assert_eq!((log.matches("job.begun").count(), log.matches("job.ended").count()), (1, 1));
}

/// The file has one name for the operator. Under another name, which somebody made in a granted folder, the
/// program cannot open it either.
#[test]
fn the_file_of_sessions_has_no_other_name() {
    let bench = Bench::new("other-name");
    std::fs::create_dir(bench.dir.join("data")).unwrap();
    let src = DOOR
        .replace("needs db,", "needs db, fs.read(\"data/\"),")
        .replace("route GET \"/open\" public => open", "route GET \"/open\" public => open\nroute GET \"/peek\" public => peek")
        + "fn peek(req: Request) -> Html {\n    let found = fs.read(\"data/other\")\n    return html(\"{found}\")\n}\n";
    let mut server = Server::start(&bench, &src, &KEPT);
    let port = server.port;
    server.kill();
    std::fs::hard_link(bench.dir.join("kept"), bench.dir.join("data/other")).unwrap();
    let mut server = Server::again(&bench, port, &KEPT).unwrap();
    let answer = server.get("/peek");
    assert_eq!(answer.0, 500, "{}", answer.1);
    let code = if cfg!(windows) { "DOOMED[R050]" } else { "DOOMED[R021]" };
    assert!(server.log().contains(code), "{}", server.log());
    // It is this file, and not something else that is wrong here.
    server.kill();
    std::fs::remove_file(bench.dir.join("data/other")).unwrap();
    std::fs::write(bench.dir.join("data/other"), "harmless").unwrap();
    let server = Server::again(&bench, port, &KEPT).unwrap();
    assert_eq!(server.get("/peek").body(), "harmless");
}

const FILES: &str = r#"module files
needs http.serve("$PORT"), fs.read("data/"), fs.write("data/")
route GET "/text" public => read
route GET "/lines" public => lines
route GET "/picture" public => picture
route GET "/quick" public => quick
route POST "/text" public => write
route POST "/line" public => add
route POST "/picture" public upload => store
route POST "/quick" public => done
fn main() {
    fs.write("data/text.txt", text.repeat("a", 200000))
    fs.append("data/log.txt", "begin of a line and its end\n")
}
fn read(req: Request) -> Html {
    let all = fs.read("data/text.txt")
    let a = text.count(all, "a")
    let b = text.count(all, "b")
    return html("{a} {b}")
}
fn lines(req: Request) -> Html {
    let found = fs.lines("data/log.txt", 0)
    let whole = len([1 for line in found if line == "begin of a line and its end"])
    let other = len(found) - whole
    return html("{other}")
}
fn picture(req: Request) -> Answer { return file("data/picture.png") }
fn quick(req: Request) -> Html { return html("quick") }
fn write(req: Request) -> Html {
    let letter = if req.query["b"] == none { "a" } else { "b" }
    fs.write("data/text.txt", text.repeat(letter, 200000))
    return html("written")
}
fn add(req: Request) -> Html {
    fs.append("data/log.txt", "begin of a line and its end\n")
    return html("added")
}
fn store(req: Request, files: Map[Upload]) -> Html {
    let photo = files["photo"] else { return html("none") }
    let stored = upload.save(photo, "data/picture.png")
    if req.query["stop"] != none {
        let zero = 0
        let n = 1 / zero
        return html("{n}")
    }
    return html("{stored}")
}
fn done(req: Request) -> Html { return html("done") }
"#;

/// Whoever reads a file while another request writes it gets all of the old one or all of the new one.
#[test]
fn a_file_is_never_seen_half_written() {
    let bench = Bench::new("files");
    std::fs::create_dir(bench.dir.join("data")).unwrap();
    let server = Server::start(&bench, FILES, &[]);
    let turn = AtomicU64::new(0);
    let often = || turn.load(Ordering::Relaxed) > 20;
    thread::scope(|s| {
        s.spawn(|| {
            until_enough(2, often, || {
                let path = if turn.fetch_add(1, Ordering::Relaxed).is_multiple_of(2) {
                    "/text?b=1"
                } else {
                    "/text"
                };
                assert_eq!(server.post(path, "").body(), "written");
                assert_eq!(server.post("/line", "").body(), "added");
            })
        });
        until_enough(8, often, || {
            let found = server.get("/text");
            assert!(["200000 0", "0 200000"].contains(&found.body()), "{:.300}", found.1);
            assert_eq!(server.get("/lines").body(), "0");
        });
    });
    assert!(often());
}

/// The body of an upload is read by the thread of its connection. However slowly it comes, nobody waits for it.
#[test]
fn a_slow_upload_holds_up_nobody() {
    let bench = Bench::new("slow-upload");
    std::fs::create_dir(bench.dir.join("data")).unwrap();
    let server = Server::start(&bench, FILES, &["--audit"]);
    let picture = [b"\x89PNG\r\n\x1a\n".as_slice(), &[7; 3_000_000]].concat();
    let upload = |path: &str| {
        let head = "--x\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"a.png\"\r\n\r\n";
        let body = [head.as_bytes(), &picture, b"\r\n--x--\r\n"].concat();
        let head = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost:{}\r\nSec-Fetch-Site: same-origin\r\n\
             Content-Type: multipart/form-data; boundary=x\r\nContent-Length: {}\r\n\r\n",
            server.port,
            body.len()
        );
        [head.as_bytes(), &body].concat()
    };
    let bytes = upload("/picture");
    let (first, last) = bytes.split_at(bytes.len() - 5);
    let mut slow: Vec<_> = (0..5).map(|_| server.connect()).collect();
    slow.iter_mut().for_each(|s| s.write_all(first).unwrap());
    // The server gives them ten seconds. Whoever is answered before did not wait for one of them.
    let (begun, mut answered) = (Instant::now(), 0);
    while answered < 20 && begun.elapsed() < Duration::from_secs(3) {
        assert_eq!((server.get("/quick").body(), server.post("/quick", "").body()), ("quick", "done"));
        // Nothing of it is there yet.
        assert_eq!(server.get("/picture").0, 404);
        answered += usize::from(begun.elapsed() < Duration::from_secs(9));
    }
    assert!(answered > 0, "{:?}", begun.elapsed());
    slow.iter_mut().for_each(|s| s.write_all(last).unwrap());
    let stored = slow.into_iter().map(|s| server.rest(s)).filter(|a| a.body() == "true").count();
    // The first one is stored, and no other one takes its place.
    assert_eq!(stored, 1);
    // Whoever asks while it is removed and stored again gets the whole picture or none.
    let file = bench.dir.join("data/picture.png");
    for _ in 0..8 {
        std::fs::remove_file(&file).unwrap();
        thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    for _ in 0..4 {
                        let found = server.fetch("/picture");
                        let (head, body) =
                            found.split_at(found.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4);
                        assert!(head.starts_with(b"HTTP/1.1 404") || body == picture, "{} bytes", body.len());
                    }
                });
            }
            // A request that is stopped takes its file with it.
            let mut stopped = server.connect();
            stopped.write_all(&upload("/picture?stop=1")).unwrap();
            assert_eq!(server.rest(stopped).0, 500);
        });
        assert!(!file.exists());
        let mut again = server.connect();
        again.write_all(&bytes).unwrap();
        assert_eq!(server.rest(again).body(), "true");
    }
}

/// Another program has the port here. Whoever hears of the missing secrets instead has never asked for it.
#[test]
fn a_server_that_is_refused_never_opens_its_port() {
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let app = r#"module t
needs db, http.serve("$PORT"), mail("smtp.example.com")
login "/login" accounts mail "https://notes.example.com" open => frame
route GET "/" login => home
fn main() { print("main ran") }
fn frame(title: Str, form: Html) -> Html { return html("<h1>{title}</h1>{form}") }
fn home(req: Request, user: Str) -> Html { return html("hello {user}") }
"#;
    let bench = Bench::new("refused-first");
    let without = bench.run(&app.replace("$PORT", &port), &[]);
    without.is(3, "R050");
    assert!(without.stderr.contains("secret"), "{}", without.stderr);
    let with = bench.doom(&["run", "t.doomed", "--mail-folder", "mails"]);
    with.is(3, "could not listen on this address and port");
    assert!(!(without.stdout + &with.stdout).contains("main ran"));
}
