//! What only the whole server shows, for checks whose absence no other test noticed (`conformance/weaken.py`).

mod common;

use common::server::{free_port, Server};
use common::{until, Bench};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// Ends with the test, however that ends.
struct Started(Child);

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The operator can read what `main` did as soon as the server is there, and not only after the first visitor.
#[test]
fn what_main_did_is_on_record_at_once() {
    let bench = Bench::new("record-at-once");
    let source = "module t\nneeds db, http.serve(\"$PORT\")\nroute GET \"/\" public => home\n\
                  fn main() { db.exec(\"CREATE TABLE t (a TEXT)\") }\nfn home(req: Request) -> Html { return html(\"a\") }\n";
    let server = Server::start(&bench, source, &["--audit"]);
    until("the record of main", || server.log().contains("CREATE TABLE t"));
}

/// A server that is stopped at a moment that the test chooses: something of the program goes on until `data/go` is there.
struct Stopped<'b> {
    bench: &'b Bench,
    private: String,
    server: Started,
}

const BUSY: &str = "while !fs.exists(\"data/go\") { let i = 0 while i < 10000 { i = i + 1 } }";

impl<'b> Stopped<'b> {
    fn start(bench: &'b Bench, more: &[&str]) -> Self {
        std::fs::create_dir_all(bench.dir.join("data")).unwrap();
        let private = free_port().to_string();
        let args = ["run", "t.doomed", "--root", ".", "--fuel", "100000000000", "--control", "control"];
        let args = [&args[..], &["--private", &private, "--stop-within", "300"], more].concat();
        let server = run(bench, &args, "log");
        // Somebody else can still be writing it.
        let whole = |text: String| text.trim().split(' ').count() == 3;
        until("the file to stop it", || std::fs::read_to_string(bench.dir.join("control")).is_ok_and(whole));
        Stopped { bench, private, server }
    }

    fn log(&self) -> String {
        self.bench.read("log")
    }

    fn ready(&self) -> String {
        let mut stream = TcpStream::connect(format!("127.0.0.1:{}", self.private)).unwrap();
        let ask = format!("GET /ready HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", self.private);
        stream.write_all(ask.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    /// Asks the server to stop, and lets the program go on once it does. Nothing may be cut off.
    fn stop(&mut self) {
        let mut stop = run(self.bench, &["stop", "control"], "stop");
        until("the server to stop", || self.ready().contains("not ready: stopping"));
        self.bench.write("data/go", "");
        let mut said = String::new();
        stop.0.stdout.take().unwrap().read_to_string(&mut said).unwrap();
        let ended = stop.0.wait().unwrap().code();
        assert_eq!((said.trim_end(), ended), ("stopped, 0 cut off", Some(0)), "{}", self.log());
        assert_eq!(self.server.0.wait().unwrap().code(), Some(0), "{}", self.log());
        assert!(self.log().contains("nothing was cut off"), "{}", self.log());
    }
}

fn run(bench: &Bench, args: &[&str], log: &str) -> Started {
    let file = std::fs::File::create(bench.dir.join(log)).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_doom"));
    command.args(args).current_dir(&bench.dir).stderr(file).stdout(Stdio::piped());
    Started(command.spawn().unwrap())
}

/// Somebody can stop a server that has not begun to serve. It says so, it never serves, and the mail of `main` leaves.
#[test]
fn a_server_is_stopped_while_main_runs() {
    let bench = Bench::new("stop-early");
    let port = free_port();
    bench.build(&format!(
        "module t\nneeds http.serve(\"{port}\"), fs.read(\"data/\"), mail(\"smtp.example.com\")\n\
         route GET \"/\" public => home\nfn main() {{\n\
         let sent = mail.send(\"office@example.com\", \"a\", \"b\")\n{BUSY} }}\n\
         fn home(req: Request) -> Html {{ return html(\"a\") }}\n"
    ));
    let mut server = Stopped::start(&bench, &["--mail-folder", "mails"]);
    server.stop();
    assert!(!server.log().contains("serving http") && bench.exists("mails/1.eml"), "{}", server.log());
}

/// The job that runs may end. Another one whose time has come does not begin any more.
#[test]
fn no_job_begins_while_the_server_stops() {
    let bench = Bench::new("stop-jobs");
    let port = free_port();
    bench.build(&format!(
        "module t\nneeds http.serve(\"{port}\"), fs.read(\"data/\"), fs.write(\"data/\")\n\
         route GET \"/\" public => home\nevery \"10s\" => long\nevery \"11s\" => next\nfn main() {{ }}\n\
         fn home(req: Request) -> Html {{ return html(\"a\") }}\n\
         fn long() {{ fs.write(\"data/began\", \"\")\n{BUSY}\nfs.write(\"data/ended\", \"\") }}\n\
         fn next() {{ fs.write(\"data/next\", \"\") }}\n"
    ));
    let mut server = Stopped::start(&bench, &[]);
    until("the first job", || bench.exists("data/began"));
    // The time of the second one comes while the first one runs.
    std::thread::sleep(Duration::from_millis(2_500));
    server.stop();
    assert!(bench.exists("data/ended") && !bench.exists("data/next"), "{}", server.log());
}

/// What the compiler made of a part of a function is no call that a trace shows.
#[test]
fn a_trace_counts_the_calls_of_the_author() {
    let bench = Bench::new("trace-depth");
    bench.build(
        "module t\nfn f(x: Int) -> Int { return x + 1 }\nfn main() {\n\
         print(str(all x in [1]: f(x) > 1))\nfor y in [f(x) for x in [1]] { print(str(y)) }\n}\n",
    );
    let ran = bench.doom(&["run", "t.doomed", "--trace-json"]);
    let calls: Vec<&str> = ran.stderr.lines().filter(|l| l.contains("\"function\":\"f\"")).collect();
    assert!(calls.len() == 4 && calls.iter().all(|l| l.contains("\"depth\":1")), "{}", ran.stderr);
}
