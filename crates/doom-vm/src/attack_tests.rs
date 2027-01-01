//! Attacks on files and their labels that the compiler would refuse, or that need a system that fails.

use super::{c, call, forge_server, Dir};
use crate::machine::{machine, Machine};
use crate::value::{Label, Value};
use crate::Config;
use doom_code::Builtin;
use serde_json::json;
use std::fs;
use std::io;

fn with<T>(needs: serde_json::Value, root: &Dir, work: impl FnOnce(&mut Machine) -> T) -> T {
    // The judge wants every capability to be used.
    let mut code = Vec::new();
    for (cap, b) in [("fs.read", "fs.exists"), ("fs.write", "fs.append")] {
        if needs.get(cap).is_some() {
            code.extend([c(7), c(7)].into_iter().take(1 + usize::from(b == "fs.append")));
            code.extend([call(b, 1 + usize::from(b == "fs.append")), json!(["POP", 0, 0])]);
        }
    }
    code.push(c(0));
    let route = json!({ "method": "POST", "path": "/", "handler": "m.show", "public": true });
    let judged = forge_server(route, needs, json!([c(0)]), json!(code));
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let config = Config { root: root.0.clone(), audit: true, ..Config::default() };
    let mut m = machine(&judged, config, &mut out, &mut log);
    m.prepare().unwrap();
    work(&mut m)
}

fn files() -> serde_json::Value {
    json!({ "fs.read": ["data/"], "fs.write": ["data/"] })
}

fn text(m: &Machine, s: &str, label: Label) -> Value {
    m.heap.str(s.into(), label).unwrap()
}

/// The place that `fs.lines` remembers must not count if another file has taken the place of the
/// first one, also if what stands right before it is the same.
#[test]
fn a_changed_file_is_counted_again() {
    let dir = Dir::new("review-marks");
    let log = dir.0.join("data/log");
    // As many bytes, but fewer lines at the beginning.
    let same = "same line\n".repeat(30);
    let old = format!("{}{same}first after\nsecond after\n", "a\n".repeat(12_000 - 30));
    let new = format!("{}{same}first after\nsecond after\n", "a".repeat(23_939) + "\n");
    assert_eq!(old.len(), new.len());
    with(files(), &dir, |m| {
        let mut lines = |from: i64| {
            let path = text(m, "data/log", Label::NONE);
            let found = m.builtin(Builtin::FsLines, vec![path, Value::int(from, Label::NONE)]).unwrap();
            found.text_form(false).unwrap().chars().take(40).collect::<String>()
        };
        fs::write(&log, &old).unwrap();
        assert_eq!(lines(12_000), "[first after, second after]");
        // As a loop does that reads on.
        lines(2_000);
        fs::write(&log, &new).unwrap();
        assert_eq!(lines(12_000), "[]", "the new file has 33 lines");
    });
}

/// Which lines are read depends on the person, and the name of the file only on the visitor: that is a file of
/// somebody else.
#[test]
fn the_number_of_a_line_does_not_say_whose_file_it_is() {
    let dir = Dir::new("review-from");
    with(files(), &dir, |m| {
        let path = text(m, "data/notes.txt", Label::U.join(Label::PERSONAL));
        let from = Value::int(0, Label::WHO.join(Label::PERSONAL));
        let found = m.builtin(Builtin::FsLines, vec![path, from]);
        assert_eq!(found.err().map(|d| d.code), Some("R037"));
    });
}

/// A log that is full.
struct Full;

impl io::Write for Full {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::StorageFull.into())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The files of a doomed request go also if the record of the doom cannot be written, such as when the disk
/// that both are on is full.
#[test]
fn a_doomed_request_leaves_no_file_when_the_log_is_full() {
    let dir = Dir::new("review-full");
    let route = json!({ "method": "POST", "path": "/", "handler": "m.show", "public": true });
    let judged = forge_server(route, json!({}), json!([c(0)]), json!([c(0)]));
    let (mut out, mut log) = (Vec::new(), Full);
    let config = Config { root: dir.0.clone(), ..Config::default() };
    let mut m = machine(&judged, config, &mut out, &mut log);
    let at = doom_code::Place { grant: "data".into(), rest: "a.png".into() };
    let done = m.stage(false, |m| -> Result<(), crate::Doom> {
        assert!(m.files.create(&dir.0, &at, b"x")?);
        m.saved.push(at.clone());
        Err(crate::doom::FAULT)
    });
    assert!(done.is_err());
    assert!(!dir.0.join("data/a.png").exists());
}

/// The reason of a doom is on record also if its files cannot be removed.
#[test]
fn a_reason_is_kept_whatever_happens_to_the_files() {
    let dir = Dir::new("undo-fails");
    let route = json!({ "method": "POST", "path": "/", "handler": "m.show", "public": true });
    let judged = forge_server(route, json!({}), json!([c(0)]), json!([c(0)]));
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let config = Config { root: dir.0.clone(), audit: true, ..Config::default() };
    let mut m = machine(&judged, config, &mut out, &mut log);
    let shared = m.shared.clone();
    let done = m.stage(false, |m| -> Result<(), crate::Doom> {
        m.saved.push(doom_code::Place { grant: "data".into(), rest: "a.png".into() });
        // A thread that ends while it writes a file.
        std::thread::scope(|s| {
            let broken = s.spawn(|| {
                let _alone = shared.writing().unwrap();
                panic!("while a file is written");
            });
            assert!(broken.join().is_err());
        });
        Err(crate::files::ESCAPE)
    });
    assert!(done.is_err());
    drop(m);
    assert!(String::from_utf8(log).unwrap().contains("DOOMED[R021]"));
}

/// Several instructions run as one step, and stop where they would have stopped one by one.
#[test]
fn a_step_does_not_divide_by_nothing() {
    let code = |last: &[serde_json::Value]| {
        let mut code = vec![c(1), json!(["STORE", 0, 0]), json!(["LOAD", 0, 0]), c(2), json!(["MOD", 0, 0])];
        code.extend(last.iter().cloned());
        super::forge(json!([5, 0, 1]), json!(code), super::config()).0.doom.map(|d| d.code)
    };
    let one_by_one = code(&[json!(["POP", 0, 0])]);
    assert_eq!(one_by_one, Some("R003"));
    assert_eq!(code(&[c(3), json!(["EQ", 0, 0]), json!(["JMPF", 8, 0])]), one_by_one);
}

/// The compiler refuses a table that numbers its records, and so does the runtime before it serves anybody.
#[test]
fn main_makes_no_table_that_numbers_its_records() {
    let made = |sql: &str| {
        let code = json!([c(1), json!(["MKLIST", 0, 0]), call("db.exec", 2), json!(["RET", 0, 0])]);
        let config = Config { numbered: false, ..super::config() };
        super::forge(json!([sql]), code, config).0.doom.map(|d| d.code)
    };
    assert_eq!(made("CREATE TABLE t (id INTEGER PRIMARY KEY, a TEXT)"), Some("R041"));
    assert_eq!(made("CREATE TABLE t (id TEXT PRIMARY KEY, a TEXT)"), None);
}

/// The operator hears of a file that is still there or was never found.
#[test]
fn a_file_that_cannot_be_removed_is_counted() {
    let dir = Dir::new("undo-counts");
    let route = json!({ "method": "POST", "path": "/", "handler": "m.show", "public": true });
    let judged = forge_server(route, json!({}), json!([c(0)]), json!([c(0)]));
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let mut m = machine(&judged, Config { root: dir.0.clone(), ..Config::default() }, &mut out, &mut log);
    let at = |name: &str| doom_code::Place { grant: "data".into(), rest: name.into() };
    assert!(m.files.create(&dir.0, &at("a.png"), b"x").unwrap());
    m.saved.extend([at("a.png"), at("b.png")]);
    assert_eq!(m.unsave(), Ok(Some((1, 1))));
    assert_eq!(m.unsave(), Ok(None));
}

/// `needs fs.read(".")` is the whole folder of the program, which has no name of its own.
#[test]
fn a_grant_can_be_the_whole_root() {
    let dir = Dir::new("whole-root");
    fs::write(dir.0.join("a.txt"), "a").unwrap();
    let place = |path: &str| doom_code::Place::find(path, &[".".into()]);
    let read = |path: &str| crate::files::Files::default().read(&dir.0, &place(path).unwrap());
    assert_eq!(read("a.txt"), Ok("a".into()));
    assert_eq!(read("data/../a.txt"), Ok("a".into()));
    assert!(place("../a.txt").is_none() && read("b.txt").is_err());
}
