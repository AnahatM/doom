use super::*;
use crate::tests::{link_dir, Dir};
use doom_code::Place;
use std::fmt::Write as _;
use std::fs;

fn at(rest: &str) -> Place {
    Place { grant: "data".into(), rest: rest.into() }
}

/// Fuel for a look at five chunks at most, wherever the place is.
const LOOK: u64 = 5 * 16 * 1024 / 64;

/// The lines from `from`, and the fuel that they cost.
fn read(files: &mut Files, dir: &Dir, from: u64) -> (Vec<String>, u64) {
    let mut fuel = u64::MAX;
    let lines = files.lines(&dir.0, &at("log"), from, &mut fuel).unwrap();
    (lines, u64::MAX - fuel)
}

#[test]
fn lines_are_read_on_from_where_the_program_was() {
    let dir = Dir::new("lines");
    let log = dir.0.join("data/log");
    let mut text = String::new();
    for i in 0..60_000 {
        let _ = write!(text, "line {i}{}", if i % 2 == 0 { "\n" } else { "\r\n" });
    }
    fs::write(&log, &text).unwrap();
    let mut files = Files::default();
    let (mut from, mut paid) = (0, Vec::new());
    loop {
        let (lines, fuel) = read(&mut files, &dir, from);
        if lines.is_empty() {
            break;
        }
        for (i, line) in lines.iter().enumerate() {
            assert_eq!(*line, format!("line {}", from as usize + i));
        }
        assert_eq!(lines.len(), limits::LINES);
        from += lines.len() as u64;
        paid.push(fuel);
    }
    assert_eq!(from, 60_000);
    // The last ones cost no more than the first, apart from a look at what is before them.
    assert!(paid.iter().all(|p| *p <= paid[0] + LOOK), "{paid:?}");
    // A new program has to count from the beginning.
    let (_, cold) = read(&mut Files::default(), &dir, 50_000);
    assert!(cold > paid[5] + text.len() as u64 / 100, "{cold} {paid:?}");
    // Going back, and from a line in between.
    assert_eq!(read(&mut files, &dir, 3).0[0], "line 3");
    assert_eq!(read(&mut files, &dir, 59_999).0, ["line 59999"]);
    assert_eq!(read(&mut files, &dir, 60_001).0, [""; 0]);
}

/// Looking for a line takes as long as the file is large, also if every line is empty.
#[test]
fn empty_lines_are_counted_once() {
    let dir = Dir::new("lines-empty");
    let ends = 8 * 1024 * 1024;
    fs::write(dir.0.join("data/log"), "\n".repeat(ends) + "last").unwrap();
    let began = std::time::Instant::now();
    for from in [0, 1, 65_535, 65_536, 65_537, ends as u64 - 1, ends as u64] {
        let (lines, _) = read(&mut Files::default(), &dir, from);
        assert_eq!(lines.len() as u64, (ends as u64 + 1 - from).min(limits::LINES as u64), "{from}");
    }
    assert_eq!(read(&mut Files::default(), &dir, ends as u64).0, ["last"]);
    assert!(began.elapsed().as_secs() < 120, "{:?}", began.elapsed());
}

#[test]
fn a_file_that_changes() {
    let dir = Dir::new("lines-change");
    let log = dir.0.join("data/log");
    let mut files = Files::default();
    let mut from = |line| read(&mut files, &dir, line).0;
    fs::write(&log, "one\ntwo\nthr").unwrap();
    assert_eq!(from(0), ["one", "two", "thr"]);
    assert_eq!(from(3), [""; 0]);
    // The last line was not finished, so it is still the third.
    fs::write(&log, "one\ntwo\nthree\nfour\n").unwrap();
    assert_eq!(from(3), ["four"]);
    assert_eq!(from(2), ["three", "four"]);
    assert_eq!(from(4), [""; 0]);
    fs::write(&log, "one\ntwo\nthree\nfour\nfive\n\n").unwrap();
    assert_eq!(from(4), ["five", ""]);
    // Another file took its place, longer or shorter.
    fs::write(&log, "a\nb\nc\nd\ne\nf\ng and much more than before\n").unwrap();
    assert_eq!(from(6), ["g and much more than before"]);
    fs::write(&log, "x\n").unwrap();
    assert_eq!((from(6), from(0)), (vec![], vec!["x".to_string()]));
    fs::write(&log, "").unwrap();
    assert_eq!(from(0), [""; 0]);
    fs::write(&log, b"\n\r\n\r\r\n\0\xff").unwrap();
    assert_eq!(from(0), ["", "", "\r", "\u{0}\u{fffd}"]);
}

#[test]
fn long_lines_and_large_files() {
    let dir = Dir::new("lines-long");
    let log = dir.0.join("data/log");
    let code = |files: &mut Files, from, fuel: u64| {
        files.lines(&dir.0, &at("log"), from, &mut { fuel }).err().map(|d| d.code)
    };
    // Fewer at once if they are long, and all of them in the end.
    fs::write(&log, format!("{}\n", "x".repeat(900_000)).repeat(40)).unwrap();
    let mut files = Files::default();
    let mut from = 0;
    loop {
        let n = read(&mut files, &dir, from).0.len() as u64;
        assert!(n < 20);
        from += n;
        if n == 0 {
            break;
        }
    }
    assert_eq!(from, 40);
    assert_eq!(code(&mut Files::default(), 0, 1_000), Some("R010"));
    assert_eq!(code(&mut Files::default(), 39, 1_000), Some("R010"));
    fs::write(&log, "x".repeat(limits::TEXT * 4 + 10) + "\nlast").unwrap();
    assert_eq!(code(&mut Files::default(), 0, u64::MAX), Some("R012"));
    assert_eq!(read(&mut Files::default(), &dir, 1).0, ["last"]);
    fs::File::create(&log).unwrap().set_len(limits::LOG + 1).unwrap();
    assert_eq!(code(&mut Files::default(), 0, u64::MAX), Some("R012"));
    // Nor does anyone make a file that long.
    fs::File::create(&log).unwrap().set_len(limits::LOG - 1).unwrap();
    assert!(Files::default().append(&dir.0, &at("log"), "a").is_ok());
    assert_eq!(Files::default().append(&dir.0, &at("log"), "a").err().map(|d| d.code), Some("R012"));
    assert_eq!(fs::metadata(&log).unwrap().len(), limits::LOG);
}

#[test]
fn what_a_folder_holds() {
    let dir = Dir::new("list");
    let data = dir.0.join("data");
    for name in ["b.txt", "a.txt", ".hidden", "\u{e9}.txt", "B.txt"] {
        fs::write(data.join(name.replace("B.txt", "Z.txt")), "x").unwrap();
    }
    fs::create_dir_all(data.join("folder")).unwrap();
    fs::create_dir_all(dir.0.join("outside")).unwrap();
    fs::write(dir.0.join("outside/secret.txt"), "x").unwrap();
    link_dir(&dir.0.join("outside"), &data.join("link"));
    let mut files = Files::default();
    let mut list = |rest: &str, fuel: u64| files.list(&dir.0, &at(rest), &mut { fuel }).map_err(|d| d.code);
    let names = ["Z.txt", "a.txt", "b.txt", "notes.txt", "\u{e9}.txt"].map(String::from).to_vec();
    assert_eq!(list("", 1_000), Ok(names));
    assert_eq!(list("folder", 1_000), Ok(vec![]));
    // A link leads out, and is not followed.
    assert_eq!(list("link", 1_000), Err("R021"));
    assert_eq!((list("none", 1_000), list("a.txt", 1_000)), (Err("R050"), Err("R050")));
    // Also what is left out has to be looked at.
    assert_eq!(list("", 7), Err("R010"));
    let mut exists = |rest: &str| files.exists(&dir.0, &at(rest)).map_err(|d| d.code);
    assert_eq!((exists("a.txt"), exists("none"), exists("folder")), (Ok(true), Ok(false), Ok(false)));
    assert_eq!((exists("a.txt/b"), exists("none/b")), (Ok(false), Ok(false)));
    assert_eq!(exists("link/secret.txt"), Err("R021"));
}

#[test]
fn a_new_file_replaces_nothing() {
    let dir = Dir::new("create");
    fs::create_dir_all(dir.0.join("data/folder")).unwrap();
    fs::create_dir_all(dir.0.join("outside")).unwrap();
    link_dir(&dir.0.join("outside"), &dir.0.join("data/link"));
    let mut files = Files::default();
    let mut create = |rest: &str| files.create(&dir.0, &at(rest), b"new").map_err(|d| d.code);
    assert_eq!((create("a.png"), create("a.png")), (Ok(true), Ok(false)));
    assert_eq!((create("notes.txt"), create("folder")), (Ok(false), Ok(false)));
    // Some systems say that the link is there, and others that it cannot be opened.
    assert_ne!(create("link"), Ok(true));
    assert_eq!((create("none/a.png"), create("link/a.png")), (Err("R050"), Err("R021")));
    assert_eq!(fs::read_to_string(dir.0.join("data/notes.txt")).unwrap(), "notes");
    assert_eq!(fs::read_dir(dir.0.join("outside")).unwrap().count(), 0);
    assert!(files.remove(&dir.0, &at("a.png")) && !files.remove(&dir.0, &at("a.png")));
}

/// A visitor who reads on may come to another machine, and that must neither cost more nor give other lines.
#[test]
fn several_machines_read_on_in_one_file() {
    let dir = Dir::new("lines-shared");
    let text: String = (0..40_000).map(|i| format!("line {i}\n")).collect();
    fs::write(dir.0.join("data/log"), &text).unwrap();
    let mut one = Files::default();
    let mut two = Files::with(one.marks.clone());
    let (_, first) = read(&mut one, &dir, 0);
    let (lines, on) = read(&mut two, &dir, 10_000);
    assert_eq!(lines[0], "line 10000");
    assert!(on <= first + LOOK, "{on} {first}");
    // What is added at the end moves no line before it.
    one.append(&dir.0, &at("log"), "more\n").unwrap();
    assert_eq!(read(&mut two, &dir, 40_000).0, ["more"]);
    // The program writes another text with fewer lines and the same end. What stands before a place is then the
    // same as it was, and still it is another line.
    assert_eq!(read(&mut two, &dir, 10_000).0.len(), 10_000);
    assert!(one.marks().iter().any(|m| m.line == 20_000));
    let shorter = text.replacen("line 1\nline 2\n", "line 1 line 2\n", 1);
    assert_eq!(shorter.len(), text.len());
    one.write(&dir.0, &at("log"), &shorter).unwrap();
    assert_eq!(read(&mut two, &dir, 20_000).0[0], "line 20001");
}

/// A file as long as the old one, with fewer lines at the beginning and the same end. Reads it at line `from`
/// after the program was there, and says how many lines are left then.
fn replaced(name: &str, change: impl Fn(&std::path::Path, &str)) -> usize {
    let dir = Dir::new(name);
    let log = dir.0.join("data/log");
    let same = "same line\n".repeat(3_000);
    let old = format!("{}{same}", "a\n".repeat(12_000));
    let new = format!("{}\n{same}", "a".repeat(23_999));
    assert_eq!(old.len(), new.len());
    fs::write(&log, &old).unwrap();
    let mut files = Files::default();
    assert_eq!(read(&mut files, &dir, 14_000).0.len(), 1_000);
    assert_eq!(read(&mut files, &dir, 2_000).0.len(), 10_000);
    change(&log, &new);
    read(&mut files, &dir, 12_000).0.len()
}

#[test]
fn another_file_is_counted_again() {
    // Written in place, put in its place, and with the time of the old one.
    assert_eq!(replaced("marks-write", |log, new| fs::write(log, new).unwrap()), 0);
    let put = |log: &std::path::Path, new: &str| {
        fs::write(log.with_extension("new"), new).unwrap();
        fs::rename(log.with_extension("new"), log).unwrap();
    };
    assert_eq!(replaced("marks-rename", put), 0);
    let hidden = |log: &std::path::Path, new: &str| {
        let time = fs::metadata(log).unwrap().modified().unwrap();
        put(log, new);
        fs::File::options().write(true).open(log).unwrap().set_modified(time).unwrap();
    };
    assert_eq!(replaced("marks-time", hidden), 0);
    // And if it also grew at once.
    let grew = |log: &std::path::Path, new: &str| fs::write(log, format!("{new}more\n")).unwrap();
    assert_eq!(replaced("marks-grew", grew), 0);
}

/// What another program does in the middle of a large file while the file grows is found in one of the next calls.
#[test]
fn a_change_in_the_middle_of_a_file_that_grows_is_found_in_the_end() {
    let dir = Dir::new("marks-middle");
    let log = dir.0.join("data/log");
    let mut text = "0123456\n".repeat(200_000);
    fs::write(&log, &text).unwrap();
    let mut files = Files::default();
    assert_eq!(read(&mut files, &dir, 199_990).0.len(), 10);
    // Three lines become one, 800 KB from the beginning.
    text.replace_range(800_000..800_016, "01234567 1234567".replace(' ', "x").as_str());
    let mut calls = 0;
    loop {
        text += &"0123456\n".repeat(10);
        fs::write(&log, &text).unwrap();
        calls += 1;
        let lines = text.lines().count() as u64;
        // By the old count this would be the third line from the end.
        if read(&mut files, &dir, lines - 1).0.len() == 1 {
            break;
        }
        assert!(calls < 60, "never found");
    }
    assert!(calls > 1, "the test does not test it");
}

/// A file about a person that is asked for by name says whose it is, and so does the place in it.
#[test]
fn where_to_read_is_a_part_of_the_question() {
    use crate::machine::{machine, Config};
    use crate::value::{Label, Value};
    use doom_code::{Builtin, Cap};
    let dir = Dir::new("lines-labels");
    fs::write(dir.0.join("data/log"), "a\nb\n").unwrap();
    let judged = crate::tests::nothing();
    let config = Config { root: dir.0.clone(), ..Config::default() };
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let mut m = machine(&judged, config, &mut out, &mut log);
    m.grants[0].insert(Cap::FsRead, vec!["data/".into()]);
    let h = m.heap.clone();
    let mut lines = |path: Label, from: Label| {
        m.builtin(Builtin::FsLines, vec![h.str("data/log".into(), path).unwrap(), Value::int(1, from)])
    };
    let none = Label::NONE;
    assert!(lines(none, none).is_ok() && lines(none, Label::U).is_ok());
    // Text of a request that does not say who is signed in, in the path or as the place, with one of them named or not.
    assert_eq!(lines(Label::PERSONAL, none).unwrap_err().code, "R037");
    assert_eq!(lines(none, Label::PERSONAL).unwrap_err().code, "R037");
    assert_eq!(lines(Label::PERSONAL, Label::WHO).unwrap_err().code, "R037");
    assert!(lines(Label::WHO, Label::PERSONAL).is_ok());
    // Whether there is such a line would show a secret.
    assert_eq!(lines(none, Label::S).unwrap_err().code, "R038");
}

/// Lines that are only passed cost as much as those that are read, a block at a time and at the end.
#[test]
fn passed_lines_are_paid() {
    let dir = Dir::new("lines-paid");
    fs::write(dir.0.join("data/log"), "0123456\n".repeat(100_000)).unwrap();
    let paid = |from| read(&mut Files::default(), &dir, from).1;
    // 800,000 bytes are 12,500 units, and those that are looked at again some more.
    assert!((12_500..14_500).contains(&paid(100_000)), "{}", paid(100_000));
    let (few, more) = (paid(1), paid(4_001));
    // 32,000 bytes that do not fill a block.
    assert!((500..700).contains(&(more - few)), "{few} {more}");
}

/// Windows needs most of a minute to make so many files.
#[cfg(unix)]
#[test]
fn a_folder_with_too_many_files_is_refused() {
    let dir = Dir::new("list-many");
    let many = dir.0.join("data/many");
    fs::create_dir_all(&many).unwrap();
    for i in 0..=limits::LIST {
        fs::File::create(many.join(i.to_string())).unwrap();
    }
    let list = |fuel: u64| {
        Files::default().list(&dir.0, &at("many"), &mut { fuel }).map(|l| l.len()).map_err(|d| d.code)
    };
    assert_eq!(list(u64::MAX), Err("R012"));
    fs::remove_file(many.join("0")).unwrap();
    assert_eq!(list(u64::MAX), Ok(limits::LIST));
}

/// Looking for the spelling of a name in a folder costs as much as there is in it.
#[cfg(unix)]
#[test]
fn a_long_folder_is_not_searched_for_nothing() {
    use super::super::person::{Folders, Granted};
    let dir = Dir::new("spelled");
    let data = dir.0.join("data");
    for n in 0..5 {
        fs::write(data.join(format!("\u{e9}{n}")), "x").unwrap();
    }
    let open = cap_std::fs::Dir::open_ambient_dir(&data, cap_std::ambient_authority()).unwrap();
    let of = Granted { dir: &open, at: &data, name: "data" };
    let exact = |allowed: u64, name: &str| {
        let mut folders = Folders::default();
        folders.allowed = allowed;
        folders.last_is_exact(of, name).map_err(|d| d.code)
    };
    assert_eq!((exact(100, "\u{e9}0"), exact(100, "\u{e9}9")), (Ok(true), Ok(false)));
    assert_eq!(exact(2, "\u{e9}0"), Err("R010"));
}

#[test]
fn a_long_log_is_not_read_and_what_is_passed_over_costs() {
    let dir = Dir::new("long-log");
    fs::create_dir_all(dir.0.join("data")).unwrap();
    let log = dir.0.join("data/log");
    let code = |from: u64, fuel: u64| {
        let at = at("log");
        Files::default().lines(&dir.0, &at, from, &mut { fuel }).err().map(|d| d.code)
    };
    let all = limits::LINES as u64 * 20;
    fs::write(&log, "a\n".repeat(all as usize)).unwrap();
    let cost = all * 2 / 64;
    assert_eq!((code(all - 1, cost * 2), code(all - 1, cost / 2)), (None, Some("R010")));
    // Also if the first lines would be there.
    assert_eq!(code(0, u64::MAX), None);
    fs::OpenOptions::new().write(true).open(&log).unwrap().set_len(limits::LOG + 1).unwrap();
    assert_eq!(code(0, u64::MAX), Some("R012"));
}
