//! Tests for checks whose absence no other test noticed when each check was taken away once (`conformance/weaken.py`).
//! They call the built-ins and the values directly, so nothing before a check can refuse first.

use super::*;
use crate::connected;
use crate::machine::{machine, Config};
use crate::tests::{nothing, Dir};
use crate::value::Heap;
use doom_code::{limits, Arith, Instr};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

/// A machine with a program that may do nothing at all.
fn with<T>(config: Config, work: impl FnOnce(&mut Machine) -> T) -> (T, String) {
    let (judged, mut out, mut log) = (nothing(), Vec::new(), Vec::new());
    let mut m = machine(&judged, config, &mut out, &mut log);
    let done = work(&mut m);
    let _ = m.report();
    drop(m);
    (done, String::from_utf8(log).unwrap())
}

fn s(h: &Heap, text: &str) -> Value {
    h.str(text.into(), Label::NONE).unwrap()
}

fn n(n: i64) -> Value {
    Value::int(n, Label::NONE)
}

/// The same text with a label.
fn about(h: &Heap, text: &str, label: Label) -> Value {
    h.str(text.into(), label).unwrap()
}

fn refused<T>(found: Res<T>) -> Option<&'static str> {
    found.err().map(|d| d.code)
}

/// Lets the program do this.
fn grant(m: &mut Machine, cap: Cap, params: &[&str]) {
    m.grants[0].insert(cap, params.iter().map(|p| p.to_string()).collect());
}

fn events(m: &Machine) -> String {
    m.recorded().concat()
}

/// Each function pays for the size of its work, and before it does it. 6,400 bytes cost 101 units, and so do 200 items.
#[test]
fn long_values_cost_more() {
    use Builtin::*;
    with(Config::default(), |m| {
        let h = m.heap.clone();
        let (long, lines) = (s(&h, &"x".repeat(6_400)), s(&h, &"xyz\n".repeat(1_600)));
        let numbers = h.list((0..200).map(n).collect(), Label::NONE).unwrap();
        let texts = h.list((0..100).map(|_| s(&h, &"y".repeat(64))).collect(), Label::NONE).unwrap();
        let shape = |root: &str| h.list(vec![s(&h, root)], Label::NONE).unwrap();
        let quoted = s(&h, &format!("\"{}\"", "x".repeat(6_400)));
        let none = s(&h, "");
        let all: Vec<(Builtin, Vec<Value>, u64)> = vec![
            (TextTrim, vec![long.clone()], 101),
            (TextLower, vec![long.clone()], 101),
            (TextContains, vec![long.clone(), s(&h, "y")], 101),
            (TextFind, vec![s(&h, "y"), long.clone()], 101),
            (TextDecimal, vec![long.clone(), n(2)], 101),
            (TextSplit, vec![long.clone(), s(&h, "y")], 202),
            (TextSplit, vec![lines.clone(), s(&h, "\n")], 802),
            (TextSplit, vec![none.clone(), long.clone()], 102),
            (TextJoin, vec![texts.clone(), none.clone()], 139),
            (TextJoin, vec![h.list(vec![none.clone(); 200], Label::NONE).unwrap(), none.clone()], 77),
            (TextReplace, vec![long.clone(), s(&h, "y"), none.clone()], 202),
            (TextReplace, vec![s(&h, &"x".repeat(100)), s(&h, "x"), s(&h, &"y".repeat(64))], 103),
            (TextSlice, vec![long.clone(), n(0), n(1)], 101),
            (ListSlice, vec![numbers.clone(), n(0), n(200)], 76),
            (ListReverse, vec![numbers.clone()], 76),
            (ListSort, vec![numbers.clone()], 601),
            (ListContains, vec![numbers.clone(), n(-1)], 76),
            (ListRange, vec![n(0), n(200)], 76),
            (TimeText, vec![n(0)], 1),
            (TimeDay, vec![n(0)], 1),
            (TimeParse, vec![long.clone()], 101),
            (TimeParts, vec![n(0)], 3),
            (TimeOf, vec![n(2026), n(1), n(1)], 1),
            (TimeAddMonths, vec![n(0), n(1)], 1),
            (TimeFormat, vec![n(0), s(&h, &"YYYY ".repeat(20))], 2),
            (TextRepeat, vec![s(&h, "x"), n(6_400)], 101),
            (TextPad, vec![none.clone(), n(6_400), s(&h, "x")], 101),
            (TextPadEnd, vec![none.clone(), n(6_400), s(&h, "\u{e9}")], 201),
            (TextCount, vec![long.clone(), s(&h, "y")], 101),
            (TextLine, vec![long.clone()], 101),
            (TextLines, vec![lines.clone()], 802),
            (TextLines, vec![long.clone()], 202),
            (ListSum, vec![numbers.clone()], 76),
            (ListMin, vec![numbers.clone()], 76),
            (ListUnique, vec![numbers.clone()], 76),
            (ListUnique, vec![texts.clone()], 138),
            (ListJoin, vec![numbers.clone(), numbers.clone()], 151),
            (ListIndex, vec![numbers.clone(), n(-1)], 76),
            (JsonBuild, vec![long.clone(), shape("Str")], 101),
            (JsonParse, vec![quoted.clone(), shape("Str")], 101),
            (JsonRead, vec![quoted.clone(), shape("Str")], 101),
        ];
        for (b, args, wanted) in all {
            m.fuel = 1_000_000;
            let done = m.builtin(b, args.clone());
            assert!(done.is_ok(), "{}: {done:?}", b.name());
            assert_eq!(1_000_000 - m.fuel, wanted, "{}", b.name());
            // One unit less is too little.
            m.fuel = wanted - 1;
            assert_eq!(refused(m.builtin(b, args)), Some("R010"), "{}", b.name());
        }
    });
}

/// What would be too long is refused before the work is paid and done, and not only by the memory that has to hold it.
#[test]
fn what_is_too_long_is_refused_first() {
    use Builtin::*;
    with(Config::default(), |m| {
        let h = m.heap.clone();
        let (half, one) = (limits::TEXT as i64 / 2, s(&h, "x"));
        let text = |chars: usize| s(&h, &"x".repeat(chars));
        let list = |items: usize| h.list(vec![n(0); items], Label::NONE).unwrap();
        let most = limits::LIST as i64;
        let all: Vec<(Builtin, Vec<Value>, bool)> = vec![
            (TextRepeat, vec![text(2), n(half)], true),
            (TextRepeat, vec![text(2), n(half + 1)], false),
            (TextPad, vec![one.clone(), n(2 * half + 1), one.clone()], false),
            (TextReplace, vec![text(1_001), one.clone(), text(1_000)], false),
            (TextJoin, vec![h.list(vec![text(1_000); 1_001], Label::NONE).unwrap(), s(&h, "")], false),
            (TextSplit, vec![text(limits::LIST), one.clone()], false),
            (TextLines, vec![s(&h, &"\n".repeat(limits::LIST + 1))], false),
            (ListJoin, vec![list(limits::LIST), list(1)], false),
            (ListRange, vec![n(0), n(most)], true),
            (ListRange, vec![n(0), n(most + 1)], false),
        ];
        for (b, args, fits) in all {
            m.fuel = limits::FUEL;
            let done = refused(m.builtin(b, args.clone()));
            let paid = limits::FUEL - m.fuel;
            assert_eq!(done, (!fits).then_some("R012"), "{} {paid}", b.name());
            // Reading the text can cost something before that. What it would become costs nothing.
            assert!(fits || paid <= 3_200, "{}: {paid}", b.name());
        }
    });
}

/// The values themselves have the same limits, whoever makes them.
#[test]
fn no_value_is_too_large() {
    let h = Heap::new();
    let too_long = "\u{e9}".repeat(limits::TEXT + 1);
    assert!(h.str(too_long[2..].into(), Label::NONE).is_ok());
    assert_eq!(refused(h.str(too_long, Label::NONE)), Some("R012"));
    let full = h.list(vec![n(0); limits::LIST], Label::NONE).unwrap();
    assert_eq!(refused(h.list(vec![n(0); limits::LIST + 1], Label::NONE)), Some("R012"));
    let Data::List(items) = full.data else { unreachable!() };
    assert_eq!(refused(h.push(items, n(0), Label::NONE)), Some("R012"));
    let entries = |count: usize| (0..count).map(|i| (i.to_string(), n(0))).collect();
    assert!(h.map_of(entries(limits::LIST), Label::NONE).is_ok());
    assert_eq!(refused(h.map_of(entries(limits::LIST + 1), Label::NONE)), Some("R012"));
}

/// Whoever forgets to ask for a permission before anything else tells more than that it is missing.
#[test]
fn nothing_happens_without_a_permission() {
    use Builtin::*;
    with(Config::default(), |m| {
        let h = m.heap.clone();
        let (secret, foreign) = (about(&h, "x", Label::S), about(&h, "x", Label::U));
        let none = h.list(Vec::new(), Label::NONE).unwrap();
        for (b, args) in [
            (Log, vec![secret.clone()]),
            (NetSend, vec![foreign.clone(), secret.clone()]),
            (Exec, vec![foreign.clone(), none.clone()]),
            (FsWrite, vec![s(&h, "data/x"), secret.clone()]),
            (FsAppend, vec![s(&h, "data/x"), secret.clone()]),
            (AccountCreate, vec![secret.clone(), secret.clone()]),
            (Secret, vec![s(&h, "K")]),
        ] {
            assert_eq!(refused(m.builtin(b, args)), Some("R020"), "{}", b.name());
        }
        assert_eq!(events(m), "");
    });
}

/// What another server or program says is untrusted, and keeps what it was asked about.
#[test]
fn answers_from_outside_keep_what_they_are_about() {
    let all = [Label::PERSONAL, Label::OWN, Label::PRIVATE, Label::WHO, Label::S, Label::UNSURE];
    for one in all {
        let kept = if one == Label::PERSONAL || one == Label::OWN { one } else { Label::NONE };
        assert_eq!(returned(one), Label::U.join(kept), "{one:?}");
    }
    let whole = Label::PERSONAL.join(Label::PRIVATE).join(Label::OWN);
    let h = Heap::new();
    let asked = [n(1), about(&h, "x", whole.join(Label::NUMBER))];
    assert_eq!(connected::about(Builtin::HttpGet, &asked), whole);
    assert_eq!(connected::about(Builtin::DbQuery, &asked), Label::PERSON);
    assert_eq!(connected::about(Builtin::TextTrim, &asked), Label::NONE);
    assert_eq!(read(Label::NONE), Label::U);
}

/// Whether a password is right says whose it is, by the password and by the hash.
#[test]
fn an_answer_is_about_both_that_were_compared() {
    with(Config::default(), |m| {
        let h = m.heap.clone();
        let hash = password::hash("another long password").unwrap();
        let stored = |l| h.list(vec![about(&h, &hash, l)], Label::NONE).unwrap();
        for (one, other) in [(Label::PERSONAL, Label::NONE), (Label::NONE, Label::OWN)] {
            let args =
                vec![about(&h, "correct horse battery", one.join(Label::S)), stored(other.join(Label::U))];
            let same = m.builtin(Builtin::PasswordVerify, args).unwrap();
            assert_eq!(same.label, one.join(other));
            let args = vec![about(&h, "a", one.join(Label::S)), about(&h, "a", other.join(Label::U))];
            let same = m.builtin(Builtin::SecretEquals, args).unwrap();
            assert_eq!((same.label, m.fuel > 0), (one.join(other), true));
        }
    });
}

/// A text about two people at once names nobody for sure, and no part of a path may be anything else than a plain name.
#[test]
fn a_path_with_a_doubtful_name_has_plain_parts() {
    with(Config::default(), |m| {
        grant(m, Cap::FsRead, &["data/"]);
        let h = m.heap.clone();
        // On a route that all who are signed in share, a doubtful name may ask.
        let shared = Label::UNSURE.join(Label::PRIVATE);
        let place = |m: &mut Machine, path: &str, l| refused(m.place(Cap::FsRead, &about(&h, path, l)));
        assert_eq!(place(m, "data/ann", shared), None);
        assert_eq!(place(m, "data/./ann", shared), Some("R037"));
        assert_eq!(place(m, "data/./ann", Label::PRIVATE), None);
        assert!(m.place(Cap::FsRead, &about(&h, "data/ann", shared)).unwrap().person);
        assert!(!m.place(Cap::FsRead, &about(&h, "data/ann", Label::PRIVATE)).unwrap().person);
    });
}

#[test]
fn text_from_outside_is_no_option_of_a_program() {
    with(Config::default(), |m| {
        grant(m, Cap::Exec, &["no-such-program"]);
        let h = m.heap.clone();
        // The list says it as well as what is in it.
        for (inner, outer) in
            [(Label::U, Label::NONE), (Label::NONE, Label::U), (Label::CHECKED, Label::NONE)]
        {
            let args = h.list(vec![about(&h, "-rf", inner)], outer).unwrap();
            assert_eq!(refused(m.builtin(Builtin::Exec, vec![s(&h, "no-such-program"), args])), Some("R033"));
        }
    });
}

#[test]
fn only_what_can_be_compared_is_looked_for() {
    use Builtin::*;
    with(Config::default(), |m| {
        let h = m.heap.clone();
        let list = |items| h.list(items, Label::NONE).unwrap();
        let (none, map) = (list(Vec::new()), h.empty_map().unwrap());
        for b in [ListIndex, ListContains] {
            // Also in an empty list, where nothing is compared.
            for wanted in [map.clone(), list(vec![n(1), n(2)])] {
                assert_eq!(refused(m.builtin(b, vec![none.clone(), wanted])), Some("R004"), "{}", b.name());
            }
        }
        for mixed in [vec![n(1), s(&h, "a")], vec![map.clone()], vec![s(&h, "a"), n(1)]] {
            assert_eq!(refused(m.builtin(ListSort, vec![list(mixed)])), Some("R004"));
        }
        for b in [PersonalShare, PersonalRefuse] {
            assert_eq!(refused(m.builtin(b, vec![n(1)])), Some("R004"), "{}", b.name());
        }
        let json = |l| Value::new(Data::Json(h.text("{}".into()).unwrap()), l);
        assert_eq!(refused(m.builtin(JsonAnswer, vec![n(201), json(Label::S)])), Some("R030"));
        assert_eq!(refused(m.builtin(JsonAnswer, vec![n(201), json(Label::U)])), None);
        let long = |chars| about(&h, &"a".repeat(chars), Label::U);
        assert_eq!(refused(m.builtin(Expect, vec![long(MAX_EXPECT), s(&h, "a+")])), None);
        assert_eq!(refused(m.builtin(Expect, vec![long(MAX_EXPECT + 1), s(&h, "a+")])), Some("R040"));
    });
}

/// Each parameter of a template is a list of its texts, with one more than there are values.
fn template_of(h: &Heap, before: &str, value: &str) -> Vec<Value> {
    let list = |items| h.list(items, Label::NONE).unwrap();
    vec![list(vec![s(h, before), s(h, "")]), list(vec![s(h, value)])]
}

#[test]
fn an_address_has_a_limit_and_a_dead_one_is_on_record() {
    with(Config { audit: true, ..Config::default() }, |m| {
        let h = m.heap.clone();
        let to = |chars: usize| template_of(&h, "/x/", &"a".repeat(chars));
        assert_eq!(refused(m.builtin(Builtin::Redirect, to(MAX_TARGET - 3))), None);
        assert_eq!(refused(m.builtin(Builtin::Redirect, to(MAX_TARGET - 2))), Some("R040"));
        assert!(m.builtin(Builtin::TextUrl, template_of(&h, "/x/", "..")).is_ok());
        assert_eq!(events(m).matches("link.replaced").count(), 1, "{}", events(m));
        assert!(m.builtin(Builtin::Respond, vec![about(&h, "<", Label::U)]).is_ok());
        assert!(events(m).contains("\"event\":\"escaped\",\"sink\":\"respond\""), "{}", events(m));
    });
}

/// A server that says `body` to each request, and its origin.
fn echo(body: &'static str, times: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().take(times) {
            let mut stream = stream.unwrap();
            let mut seen = Vec::new();
            while !seen.ends_with(b"\r\n\r\n") && stream.read(&mut [0; 1]).is_ok_and(|n| n > 0) {
                seen.push(b'?');
                if seen.len() > 40 {
                    break;
                }
            }
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
            let _ = std::io::copy(&mut stream, &mut std::io::sink());
        }
    });
    origin
}

/// What is sent and what comes back is paid by its size, and both are on record.
#[test]
fn a_request_costs_its_size() {
    const LONG: &str = "yyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyy";
    let mut paid = Vec::new();
    for (sent, back) in [(0, ""), (6_400, ""), (0, LONG)] {
        let origin = echo(back, 1);
        let (cost, _) = with(Config { audit: true, ..Config::default() }, |m| {
            grant(m, Cap::Net, &[&origin]);
            let h = m.heap.clone();
            let mut args = template_of(&h, &format!("{origin}/"), "a");
            args.push(s(&h, &"x".repeat(sent)));
            m.fuel = 1_000_000;
            let mut long = template_of(&h, &format!("{origin}/"), &"a".repeat(MAX_TARGET));
            long.push(s(&h, ""));
            assert_eq!(refused(m.builtin(Builtin::HttpPost, long)), Some("R040"));
            assert!(!events(m).contains("http.send"));
            m.fuel = 1_000_000;
            assert_eq!(refused(m.builtin(Builtin::HttpPost, args)), None);
            let seen = events(m);
            assert!(seen.contains("\"event\":\"http.reply\"") && seen.contains("\"status\":200"), "{seen}");
            1_000_000 - m.fuel
        });
        paid.push(cost);
    }
    assert_eq!((paid[1] - paid[0], paid[2] > paid[0]), (100, true), "{paid:?}");
}

/// A form is refused as soon as it is too long, and not after all of it was written.
#[test]
fn a_form_has_a_limit() {
    let h = Heap::new();
    let form = |chars: usize| {
        let field = ("a".to_string(), s(&h, &"\u{e9}".repeat(chars)));
        message(&h.map_of([field].into(), Label::NONE).unwrap())
    };
    // Each of these letters takes six characters there.
    assert!(form(600_000).is_ok());
    assert_eq!(refused(form(700_000)), Some("R012"));
}

/// A file for a visitor stays untrusted, whatever its name says, and has a limit.
#[test]
fn a_file_that_is_sent_is_untrusted() {
    let dir = Dir::new("sent-file");
    let config = Config { root: dir.0.clone(), ..Config::default() };
    let data = |name: &str| -> PathBuf { dir.0.join("data").join(name) };
    std::fs::write(data("a.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    let large = std::fs::File::create(data("b.png")).unwrap();
    large.set_len(limits::FILE as u64 + 1).unwrap();
    with(config, |m| {
        grant(m, Cap::FsRead, &["data/"]);
        let h = m.heap.clone();
        for name in ["data/a.png", "data/none.png"] {
            assert_eq!(m.file(&s(&h, name)).unwrap().label, Label::U, "{name}");
        }
        assert_eq!(refused(m.file(&s(&h, "data/b.png"))), Some("R012"));
        assert_eq!(m.shared.reading().map(drop).err(), None);
    });
    // It can grow after somebody has asked how long it is.
    let opened = std::fs::File::open(data("b.png")).unwrap();
    let opened = cap_std::fs::File::from_std(opened);
    assert_eq!(refused(Files::bytes(opened, 8)), Some("R012"));
}

/// Adding a name to a text costs its size, because the machine has to look where the name stands.
#[test]
fn joining_a_name_costs_its_size() {
    with(Config::default(), |m| {
        let h = m.heap.clone();
        let long = s(&h, &"x".repeat(6_400));
        for (label, wanted) in [(Label::NONE, 0), (Label::U, 0), (Label::WHO, 101), (Label::UNSURE, 101)] {
            let name = about(&h, "/ann", label);
            for instr in [Instr::Arith(Arith::Add), Instr::Concat(2)] {
                m.fuel = 1_000;
                m.apply(instr, vec![long.clone(), name.clone()]).unwrap();
                assert_eq!(1_000 - m.fuel, wanted, "{label:?} {instr:?}");
            }
        }
    });
}

/// A program without accounts of the runtime has none to change, also if nobody checked that before. In a test they are
/// there, and still nobody ends one that is not named for sure.
#[test]
fn accounts_are_there_or_not() {
    use Builtin::{AccountCreate, AccountInvite, AccountRemove};
    with(Config::default(), |m| {
        grant(m, Cap::Db, &[]);
        let h = m.heap.clone();
        let args = |b, l| {
            let mut args = vec![about(&h, "ann", l)];
            args.extend((b == AccountCreate).then(|| s(&h, "correct horse battery")));
            args
        };
        let every = |m: &mut Machine, reason: &str| {
            for b in [AccountCreate, AccountInvite, AccountRemove] {
                let why = m.builtin(b, args(b, Label::NONE)).unwrap_err();
                assert!(why.code == "R020" && why.msg.contains(reason), "{}: {why:?}", b.name());
            }
        };
        every(m, "no accounts");
        m.config.isolated = true;
        // A test has the permissions of its module and no others.
        let granted = m.grants.iter_mut().filter_map(|g| g.remove(&Cap::Db)).count();
        assert_eq!(granted, 1);
        every(m, "not granted");
        grant(m, Cap::Db, &[]);
        assert_eq!(refused(m.builtin(AccountCreate, args(AccountCreate, Label::NONE))), None);
        assert_eq!(refused(m.builtin(AccountInvite, args(AccountInvite, Label::NONE))), None);
        let doubtful = Label::UNSURE.join(Label::PRIVATE);
        for l in [Label::PERSONAL, doubtful, Label::WHO.join(Label::PERSONAL)] {
            assert_eq!(refused(m.builtin(AccountRemove, args(AccountRemove, l))), Some("R037"), "{l:?}");
        }
        assert_eq!(refused(m.builtin(AccountRemove, args(AccountRemove, Label::WHO))), None);
    });
}
