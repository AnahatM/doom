//! `doom dev` (SPEC.md section 2.12).

mod common;

use common::{server::free_port, Bench};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

struct Dev {
    child: Child,
    said: Receiver<String>,
}

impl Dev {
    fn new(b: &Bench, folder: &str, options: &[&str]) -> Dev {
        let mut child = Command::new(env!("CARGO_BIN_EXE_doom"))
            .arg("dev")
            .args(options)
            .current_dir(b.dir.join(folder))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (send, said) = channel();
        let pipes: [Box<dyn Read + Send>; 2] =
            [Box::new(child.stdout.take().unwrap()), Box::new(child.stderr.take().unwrap())];
        for pipe in pipes {
            let send = send.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                    let _ = send.send(line);
                }
            });
        }
        Dev { child, said }
    }

    /// Waits until a line has this in it.
    #[track_caller]
    fn says(&self, part: &str) {
        self.says_all(&[part]);
    }

    /// Waits until each of these was in a line of its own, in any order. `doom dev` and the program that it started
    /// write at the same time, so either can be first.
    #[track_caller]
    fn says_all(&self, parts: &[&str]) {
        let (mut wanted, mut before) = (parts.to_vec(), Vec::new());
        while !wanted.is_empty() {
            let Ok(line) = self.said.recv_timeout(Duration::from_secs(120)) else {
                panic!("nobody said {wanted:?}: {before:?}");
            };
            match wanted.iter().position(|part| line.contains(part)) {
                Some(found) => drop(wanted.remove(found)),
                None => before.push(line),
            }
        }
    }
}

impl Drop for Dev {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn page(port: u16) -> Option<String> {
    let mut to = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(30)).ok()?;
    write!(to, "GET / HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n").ok()?;
    let mut answer = String::new();
    to.read_to_string(&mut answer).ok()?;
    Some(answer)
}

/// How many artifacts of `doom dev` there are.
fn left_behind() -> usize {
    let all = std::fs::read_dir(std::env::temp_dir()).unwrap().flatten();
    all.filter(|f| f.file_name().to_string_lossy().starts_with("doom-dev-")).count()
}

#[test]
fn the_last_good_version_runs_until_there_is_a_better_one() {
    let b = Bench::new("dev");
    let port = free_port();
    let app = |word: &str| {
        format!("module app\nneeds http.serve(\"{port}\")\nroute GET \"/\" public => home\npub fn main() {{}}\npub fn word() -> Str {{ return \"{word}\" }}\nfn home(req: Request) -> Html {{\n    let word = word()\n    return html(\"<p>{{word}}</p>\")\n}}\n")
    };
    b.write("app.doom", app("one"));
    b.write(
        "app_test.doom",
        "module app_test\nimport app\nfn test_short() -> Bool { return len(app.word()) == 3 }\n",
    );
    // Another program in the folder, whose tests fail, is none of its business.
    b.write("other_test.doom", "module other_test\nfn test_no() -> Bool { return false }\n");
    let dev = Dev::new(&b, ".", &["app.doom", "--db", "app.sqlite"]);
    dev.says_all(&["ok: 1 test passed; started", "serving http://127.0.0.1"]);
    assert!(page(port).unwrap().contains("<p>one</p>"));

    let began = Instant::now();
    b.write("app.doom", app("two"));
    dev.says("changed: app.doom");
    let noticed = began.elapsed();
    dev.says_all(&["started", "serving"]);
    assert!(page(port).unwrap().contains("<p>two</p>"));
    // Usually a quarter of a second. Tests share the computer.
    assert!(noticed < Duration::from_secs(30), "{noticed:?}");

    // A failing test, and a finding.
    b.write("app.doom", app("three"));
    dev.says("FAILED  test_short");
    dev.says("1 problem; the last good version keeps running");
    b.write("app.doom", app("{nobody}"));
    dev.says("error[B002]");
    dev.says("keeps running");
    assert!(page(port).unwrap().contains("<p>two</p>"));

    // However it ends, the program ends with it.
    drop(dev);
    let began = Instant::now();
    while page(port).is_some() {
        assert!(began.elapsed() < Duration::from_secs(120), "the program was left behind");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The options go to every new version of the program, so whoever is signed in stays so while somebody writes.
#[test]
fn a_new_version_keeps_the_sessions() {
    let b = Bench::new("dev-sessions");
    let port = free_port();
    let app = |word: &str| {
        format!(
            "module app\nneeds db, http.serve(\"{port}\")\nstruct A {{ hash: Str }}\nlogin \"/login\" => account, sign_in\n\
             route GET \"/\" login => home\nfn main() {{\n    \
             db.exec(\"CREATE TABLE IF NOT EXISTS a (name TEXT PRIMARY KEY, hash TEXT)\")\n    \
             let hash = password.hash(input(\"password\"))\n    db.exec(\"INSERT OR IGNORE INTO a VALUES ('ann', {{hash}})\")\n}}\n\
             fn account(name: Str) -> Option[Str] {{\n    \
             for a in db.query[A](\"SELECT hash FROM a WHERE name = {{name}}\") {{ return some(a.hash) }}\n    return none\n}}\n\
             fn sign_in(form: Html) -> Html {{ return form }}\n\
             fn home(req: Request, user: Str) -> Html {{ return html(\"{word} {{user}}\") }}\n"
        )
    };
    b.write("app.doom", app("one"));
    let kept = [
        "--db",
        "app.db",
        "--sessions",
        "kept",
        "--workers",
        "2",
        "--input",
        "password=correct horse battery",
    ];
    let dev = Dev::new(&b, ".", &[&["app.doom"], &kept[..]].concat());
    dev.says("serving");
    let ask = |method: &str, path: &str, more: &str| {
        let mut to = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            to,
            "{method} {path} HTTP/1.1\r\nHost: localhost:{port}\r\nSec-Fetch-Site: same-origin\r\n{more}"
        )
        .unwrap();
        let mut answer = String::new();
        to.read_to_string(&mut answer).unwrap();
        answer
    };
    let form = "name=ann&password=correct+horse+battery";
    let signed = ask(
        "POST",
        "/login",
        &format!(
            "Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{form}",
            form.len()
        ),
    );
    let session = signed.split_once("__Host-doom=").unwrap().1.split(';').next().unwrap();
    let home = || ask("GET", "/", &format!("Cookie: __Host-doom={session}\r\n\r\n"));
    assert!(home().ends_with("one ann"));
    b.write("app.doom", app("two"));
    dev.says("changed: app.doom");
    dev.says("serving");
    assert!(home().ends_with("two ann"), "{}", home());
}

/// Ctrl+C goes to every program of the terminal. The one that `doom dev` started ends after it, and tidies up.
#[cfg(unix)]
#[test]
fn an_interrupt_leaves_nothing_behind() {
    use std::os::unix::process::CommandExt;
    let b = Bench::new("dev-interrupt");
    let port = free_port();
    b.write("app.doom", format!("module app\nneeds http.serve(\"{port}\")\nroute GET \"/\" public => home\nfn main() {{}}\nfn home(req: Request) -> Html {{ return html(\"\") }}\n"));
    let mut command = Command::new(env!("CARGO_BIN_EXE_doom"));
    let mut child = command.args(["dev", "app.doom"]).current_dir(&b.dir).process_group(0).spawn().unwrap();
    let began = Instant::now();
    while page(port).is_none() {
        assert!(began.elapsed() < Duration::from_secs(120));
        std::thread::sleep(Duration::from_millis(50));
    }
    // The one of the shell, because the programs with this name do not agree on how to name a group.
    let interrupt = format!("kill -INT -{}", child.id());
    assert!(Command::new("sh").args(["-c", &interrupt]).status().unwrap().success());
    child.wait().unwrap();
    let began = Instant::now();
    while page(port).is_some() {
        assert!(began.elapsed() < Duration::from_secs(120), "the program was left behind");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_package_is_watched_with_its_rules() {
    let b = Bench::new("dev-package");
    let before = left_behind();
    b.doom(&["new", "app"]).is(0, "");
    b.doom_in("app", &["keygen", "mine"]).is(0, "");
    let dev = Dev::new(&b, "app", &["--input", "name=Ann"]);
    dev.says_all(&["ok: 3 tests passed; started", "Hello, Ann!"]);
    dev.says("the program ended");
    // Nothing changed, so nothing happens.
    assert!(dev.said.recv_timeout(Duration::from_millis(700)).is_err());
    let main = b.read("app/src/main.doom");
    let main =
        main.replace("module main\n", "module main\nneeds log\n").replace("print(", "log(\"x\") print(");
    b.write("app/src/main.doom", main);
    dev.says("error[B010]");
    dev.says("nothing runs");
    let rules = b.read("app/Doomfile") + "log = true\n";
    b.write("app/Doomfile", &rules);
    dev.says("changed: Doomfile");
    dev.says("Hello, Ann!");
    // Nobody signs for a person.
    b.write("app/Doomfile", format!("{rules}[trust]\nkeys = [\"mine.doomkey.pub\"]\n"));
    dev.says("the Doomfile asks for a signature, so give --sign KEY.doomkey to run it");
    drop(dev);
    let dev = Dev::new(&b, "app", &["--sign", "mine.doomkey", "--input", "name=Bob"]);
    dev.says("Hello, Bob!");
    dev.says("the program ended");
    drop(dev);
    let began = Instant::now();
    // Another test may just be starting its program.
    while left_behind() > before {
        assert!(began.elapsed() < Duration::from_secs(120), "an artifact was left behind");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn wrong_options_are_told_at_once() {
    let b = Bench::new("dev-options");
    b.doom(&["dev", "--nothing"]).is(2, "--nothing");
    b.doom(&["dev", "a.doom", "b.doom"]).is(2, "b.doom");
    b.doom(&["dev", "--sign"]).is(2, "needs a KEY.doomkey");
}
