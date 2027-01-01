//! Attacks with files of visitors, written directly in bytecode.

use super::kind;
use crate::machine::{machine, Config, Machine};
use crate::request::{usual, Limits, Request, BODY};
use crate::serve::{Answer, Next};
use crate::tests::{link_dir, Dir};
use doom_code::limits;
use doom_judge::{judge, Judged, Trust};
use serde_json::{json, Value};
use std::fs;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n<script>alert(1)</script>";

/// Constants: 1 is `["", ""]`, 2 "photo", 3 0, 4 "data/", 5 ".png", 6 "SELECT 1", 7 a statement with a value, 8 "x", 9 "K",
/// 10 "data/a.png", 11 "data/a.html", 12 "data/a.jpg", 13 "a", 14 1, 15 "password".
fn server(access: &str, code: &[Value]) -> Judged {
    let mut code = code.to_vec();
    code.extend([
        json!(["CONST", 1, 0]),
        json!(["LOAD", 2, 0]),
        json!(["MKLIST", 1, 0]),
        call("html", 2),
        json!(["RET", 0, 0]),
    ]);
    let text = json!(code).to_string();
    let mut manifest = json!({ "http.serve": ["8080"] });
    for (cap, params, used) in [
        ("fs.write", json!(["data/"]), "upload.save"),
        ("db", json!([]), "db."),
        ("secrets", json!(["K"]), "\"secret\""),
    ] {
        if text.contains(used) {
            manifest[cap] = params;
        }
    }
    let mut route = json!({ "method": "POST", "path": "/", "handler": "m.add", "upload": true });
    let params = if access == "public" {
        route["public"] = json!(true);
        2
    } else {
        route["guard"] = json!("m.who");
        if access == "shared" {
            route["shared"] = json!(true);
        }
        3
    };
    let who = json!([["CONST", 8, 0], ["MKLIST", 1, 0], ["RET", 0, 0]]);
    let body = json!({
        "magic": "DOOMED", "version": doom_code::VERSION_LIBRARY_2, "module": "m", "verdict": {}, "routes": [route],
        "consts": [null, ["", ""], "photo", 0, "data/", ".png", "SELECT 1", "INSERT INTO t VALUES (?)", "x", "K",
            "data/a.png", "data/a.html", "data/a.jpg", "a", 1, "password", "CREATE TABLE IF NOT EXISTS t (a)"],
        "modules": { "m": { "manifest": manifest, "functions": {
            "main": { "params": 0, "nlocals": 0, "public": false, "code": [["CONST", 0, 0], ["RET", 0, 0]] },
            "who": { "params": 1, "nlocals": 1, "public": false, "code": who },
            "add": { "params": params, "nlocals": 4, "public": false, "code": code },
        } } }
    });
    judge(doom_code::seal_artifact(body, None).unwrap().as_bytes(), Trust::default()).unwrap()
}

fn c(i: usize) -> Value {
    json!(["CONST", i, 0])
}

fn call(name: &str, argc: usize) -> Value {
    json!(["CALLB", name, argc])
}

/// Puts the file of the field in constant `field` on the stack. Local 3 keeps it, and local 2 is "x" for the page.
fn file(files: usize, field: usize) -> Vec<Value> {
    let load = json!(["LOAD", files, 0]);
    let index = json!(["INDEX", 0, 0]);
    let store = [json!(["STORE", 3, 0]), c(8), json!(["STORE", 2, 0]), json!(["LOAD", 3, 0])];
    [&[load, c(field), index.clone(), c(3), index][..], &store].concat()
}

fn form(field: &str, bytes: &[u8]) -> Vec<u8> {
    let head =
        format!("--aB3\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"x.png\"\r\n\r\n");
    let body = [head.as_bytes(), bytes, b"\r\n--aB3--\r\n"].concat();
    let head = format!(
        "POST / HTTP/1.1\r\nHost: localhost:8080\r\nSec-Fetch-Site: same-origin\r\n\
         Content-Type: multipart/form-data; boundary=aB3\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    [head.into_bytes(), body].concat()
}

fn with<T>(judged: &Judged, dir: &Dir, work: impl FnOnce(&mut Machine) -> T) -> (T, String) {
    let config = Config {
        root: dir.0.clone(),
        audit: true,
        secrets: [("K".to_string(), "hunter2".to_string())].into(),
        ..Config::default()
    };
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let mut m = machine(judged, config, &mut out, &mut log);
    m.prepare().unwrap();
    let done = work(&mut m);
    m.report().unwrap();
    drop(m);
    (done, String::from_utf8(log).unwrap())
}

fn answer(m: &mut Machine, raw: &[u8]) -> Answer {
    let request: Request = m.gate.clone().read(&mut &raw[..]).unwrap();
    match m.answer(&request).unwrap() {
        Next::Answer(answer) => answer,
        Next::Check(_) => panic!("no password"),
    }
}

/// The code of the doom, or "ok", after one request with a picture in `field`.
fn run(access: &str, field: &str, bytes: &[u8], code: &[Value]) -> (String, String) {
    let dir = Dir::new(&format!("upload-{:?}", std::thread::current().id()));
    let (done, log) = with(&server(access, code), &dir, |m| answer(m, &form(field, bytes)));
    let code = log.split_once("DOOMED[").map_or("ok", |(_, rest)| rest.split(']').next().unwrap());
    assert_eq!(done.status, if code == "ok" { 200 } else { 500 }, "{log}");
    (code.into(), log)
}

fn pop() -> Value {
    json!(["POP", 0, 0])
}

#[test]
fn a_file_is_stored_once_and_as_it_is() {
    let dir = Dir::new("upload-save");
    let save = [file(1, 2), vec![c(10), call("upload.save", 2), json!(["STORE", 2, 0])]].concat();
    let (answers, log) = with(&server("public", &save), &dir, |m| {
        [PNG, b"\x89PNG\r\n\x1a\nother"].map(|bytes| answer(m, &form("photo", bytes)).body)
    });
    assert_eq!(answers, ["true", "false"]);
    assert_eq!(fs::read(dir.0.join("data/a.png")).unwrap(), PNG);
    assert!(log.contains("{\"event\":\"fs.write\",\"path\":\"data/a.png\"}"), "{log}");
}

/// The kind comes from the bytes, whatever a program says, and nothing that a browser runs is stored.
#[test]
fn the_name_has_to_fit_the_content() {
    let save = |at: usize| [file(1, 2), vec![c(at), call("upload.save", 2), pop()]].concat();
    for (at, bytes, code) in [
        (10, PNG, "ok"),
        (12, PNG, "R040"),
        (11, PNG, "R040"),
        (11, b"<html>", "R040"),
        (10, b"<html>", "R040"),
        (10, b"", "R040"),
        (4, PNG, "R040"),
        (13, PNG, "R021"),
    ] {
        assert_eq!(run("public", "photo", bytes, &save(at)).0, code, "{at}");
    }
}

#[test]
fn everything_of_a_file_is_untrusted() {
    for (name, item) in
        [("upload.name", false), ("upload.size", false), ("upload.kind", false), ("upload.text", true)]
    {
        let mut asked = [file(1, 2), vec![call(name, 1)]].concat();
        for as_item in [false, true] {
            if as_item && item {
                asked.extend([c(3), json!(["INDEX", 0, 0])]);
            }
            let query = [asked.clone(), vec![json!(["MKLIST", 0, 0]), call("db.query", 2), pop()]].concat();
            assert_eq!(run("public", "photo", b"text", &query).0, "R031", "{name}");
        }
        // Behind a guard it says nothing about who is asking.
        let insert = |access: &str, who: bool| {
            let made = vec![c(16), json!(["MKLIST", 0, 0]), call("db.exec", 2), pop(), c(7)];
            let asked = [file(2, 2), vec![call(name, 1), call("len", 1)]].concat();
            let asked = if item { asked } else { [file(2, 2), vec![call(name, 1)]].concat() };
            let mut code = [made, asked].concat();
            if who {
                code.extend([pop(), json!(["LOAD", 1, 0])]);
            }
            code.extend([json!(["MKLIST", 1, 0]), call("db.exec", 2), pop()]);
            run(access, "photo", b"text", &code).0
        };
        assert_eq!(
            (insert("guard", false), insert("shared", false), insert("guard", true)),
            ("R037".into(), "ok".into(), "ok".into()),
            "{name}"
        );
    }
}

/// Nothing but the functions for it takes a file, so its bytes cannot be shown or compared.
#[test]
fn a_file_is_nothing_else() {
    for b in [
        "print",
        "respond",
        "str",
        "hash",
        "len",
        "int",
        "keys",
        "input",
        "page",
        "text.trim",
        "list.sort",
        "list.unique",
        "time.text",
    ] {
        let end = if b == "page" { json!(["RET", 0, 0]) } else { pop() };
        let found = run("public", "photo", PNG, &[file(1, 2), vec![call(b, 1), end]].concat());
        assert_eq!(found.0, "R004", "{b}");
        assert!(!found.1.contains("alert"), "{b}");
    }
    let same = |more: &[Value]| run("public", "photo", PNG, &[&file(1, 2), more, &[pop()][..]].concat()).0;
    let again = json!(["LOAD", 3, 0]);
    let one = json!(["MKLIST", 1, 0]);
    assert_eq!(same(&[again.clone(), json!(["EQ", 0, 0])]), "R004");
    assert_eq!(same(&[c(8), json!(["NE", 0, 0])]), "R004");
    assert_eq!(same(&[one.clone(), again.clone(), one.clone(), json!(["EQ", 0, 0])]), "R004");
    assert_eq!(same(&[one.clone(), again.clone(), call("list.contains", 2)]), "R004");
    assert_eq!(same(&[one, c(8), call("list.index", 2)]), "R004");
    assert_eq!(same(&[json!(["CONCAT", 1, 0])]), "R004");
    assert_eq!(same(&[c(8), json!(["ADD", 0, 0])]), "R004");
    // And nothing else is a file.
    for name in ["upload.name", "upload.size", "upload.kind", "upload.text"] {
        assert_eq!(same(&[c(10), call(name, 1), pop()]), "R004", "{name}");
    }
    assert_eq!(same(&[c(10), c(10), call("upload.save", 2), pop()]), "R004");
    // Outside of a test nobody makes one up.
    assert_eq!(same(&[c(8), c(8), call("upload.sample", 2), pop()]), "R050");
}

#[test]
fn a_file_named_like_a_password_is_a_secret() {
    let asked =
        |code: &[Value]| run("public", "password", PNG, &[&file(1, 15), code, &[pop()][..]].concat()).0;
    assert_eq!(asked(&[call("upload.text", 1)]), "R038");
    assert_eq!(asked(&[c(10), call("upload.save", 2)]), "R030");
    assert_eq!(asked(&[call("upload.kind", 1), call("respond", 1)]), "R030");
    assert_eq!(asked(&[call("upload.name", 1), call("respond", 1)]), "R030");
    assert_eq!(asked(&[call("upload.size", 1), c(14), json!(["SUB", 0, 0])]), "R038");
    let hidden = [file(1, 15), vec![c(9), call("secret", 1), call("upload.save", 2), pop()]].concat();
    assert_eq!(run("public", "password", PNG, &hidden).0, "R030");
}

#[test]
fn a_name_from_the_visitor_needs_who_is_signed_in() {
    let from = [json!(["LOAD", 3, 0]), call("upload.kind", 1)];
    // `CONCAT` joins the folder, what is asked for, and the ending.
    let named = |parts: &[Value], n: usize| {
        [&file(2, 2)[..], &[c(4)], parts, &[c(5), json!(["CONCAT", n + 2, 0]), call("upload.save", 2), pop()]]
            .concat()
    };
    assert_eq!(run("guard", "photo", PNG, &named(&from, 1)).0, "R037");
    assert_eq!(run("shared", "photo", PNG, &named(&from, 1)).0, "ok");
    // With nothing between them, the kind and the name together could be the name of somebody else.
    let beside = [&from[..], &[json!(["LOAD", 1, 0])]].concat();
    assert_eq!(run("guard", "photo", PNG, &named(&beside, 2)).0, "R037");
    let both = [&from[..], &[c(5), json!(["LOAD", 1, 0])]].concat();
    assert_eq!(run("guard", "photo", PNG, &named(&both, 3)).0, "ok");
}

/// What a request stored goes with everything else that it changed.
#[test]
fn a_doomed_request_leaves_no_file() {
    let dir = Dir::new("upload-undone");
    let stop = [c(14), c(3), json!(["DIV", 0, 0]), pop()];
    let save = [&file(1, 2)[..], &[c(10), call("upload.save", 2), pop()], &stop].concat();
    let judged = server("public", &save);
    let (status, log) = with(&judged, &dir, |m| answer(m, &form("photo", PNG)).status);
    assert_eq!(status, 500);
    assert!(!dir.0.join("data/a.png").exists(), "{log}");
    assert!(log.contains("{\"event\":\"fs.undone\",\"files\":1,\"left\":0}"), "{log}");
    // What was there before stays, because this request did not store it.
    fs::write(dir.0.join("data/a.png"), "old").unwrap();
    let (_, log) = with(&judged, &dir, |m| answer(m, &form("photo", PNG)).status);
    assert_eq!(fs::read_to_string(dir.0.join("data/a.png")).unwrap(), "old");
    assert!(!log.contains("fs.undone"), "{log}");
    // A link leads to no other folder.
    let outside = dir.0.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::remove_dir_all(dir.0.join("data")).unwrap();
    link_dir(&outside, &dir.0.join("data"));
    let (status, _) = with(&judged, &dir, |m| answer(m, &form("photo", PNG)).status);
    assert_eq!((status, fs::read_dir(&outside).unwrap().count()), (500, 0));
}

/// Text that a field of a form could not hold is none.
#[test]
fn text_of_a_file() {
    let shown = |bytes: &[u8]| {
        let dir = Dir::new("upload-text");
        let code =
            [file(1, 2), vec![call("upload.text", 1), call("len", 1), json!(["STORE", 2, 0])]].concat();
        with(&server("public", &code), &dir, |m| answer(m, &form("photo", bytes)).body).0
    };
    let most = "\u{e9}".repeat(limits::TEXT);
    for (text, there) in [
        ("", "1"),
        ("a\r\n\tb", "1"),
        (&most, "1"),
        (&format!("{most}a"), "0"),
        ("a\0", "0"),
        ("\u{85}", "0"),
    ] {
        assert_eq!(shown(text.as_bytes()), there);
    }
    assert_eq!(shown(b"a\xff"), "0");
}

#[test]
fn large_files_and_smaller_limits() {
    let gate = |body: usize| {
        let judged = server("public", &[c(8), json!(["STORE", 2, 0])]);
        let limits = Limits { body, ..usual() };
        crate::request::Gate::new(&judged.program().routes, None, vec!["localhost:8080".into()], limits)
    };
    let sized = |body: usize, bytes: usize| {
        let raw = form("photo", &vec![b'-'; bytes]);
        gate(body).read(&mut raw.as_slice()).map(|r| r.files[0].1.bytes().len()).map_err(|r| r.0)
    };
    assert_eq!(sized(BODY, 16_000_000), Ok(16_000_000));
    assert_eq!(sized(BODY, 16 * 1024 * 1024), Err(413));
    // An operator who allows less gets less.
    assert_eq!((sized(65_536, 60_000), sized(65_536, 70_000)), (Ok(60_000), Err(413)));
}

#[test]
fn kinds_are_those_that_can_be_stored() {
    assert_eq!(kind(PNG), Some("png"));
    for ending in ["png", "jpg", "gif", "webp", "avif", "ico", "mp3", "mp4", "webm", "woff2", "pdf", "zip"] {
        assert_eq!(doom_code::served::keeps(&format!("a.{ending}")), Some(ending));
    }
}

/// What a request brings is from a visitor, also where nothing else says so, and a file that a test makes up is like
/// one from outside.
#[test]
fn a_file_has_the_labels_of_a_visitor() {
    use crate::value::{Label, Value as Held};
    use doom_code::Builtin;
    let dir = Dir::new("upload-labels");
    let judged = server("public", &[c(8), json!(["STORE", 2, 0])]);
    with(&judged, &dir, |m| {
        let request: Request = m.gate.clone().read(&mut form("password", PNG).as_slice()).unwrap();
        let all = m.uploads(&request, Label::NONE).unwrap();
        assert_eq!((all.label, all.deep()), (Label::VISITOR, Label::VISITOR.join(Label::S)));
        let h = m.heap.clone();
        let text = |t: &str, l| h.str(t.into(), l).unwrap();
        let mut sample = |name: Held, hex: Held| m.builtin(Builtin::UploadSample, vec![name, hex]);
        assert_eq!(sample(text("a", Label::NONE), text("", Label::NONE)).unwrap_err().code, "R050");
        m.config.isolated = true;
        let mut sample = |name: Held, hex: Held| m.builtin(Builtin::UploadSample, vec![name, hex]);
        let from_outside = Label::U.join(Label::VISITOR);
        for (name, hex) in
            [(Label::NONE, Label::NONE), (Label::PERSONAL, Label::NONE), (Label::NONE, Label::PERSONAL)]
        {
            let made = sample(text("a", name), text("00", hex)).unwrap();
            assert_eq!(made.label, from_outside.join(name).join(hex));
        }
        assert_eq!(sample(text("a", Label::S), text("00", Label::NONE)).unwrap_err().code, "R038");
        assert_eq!(sample(text("a", Label::NONE), text("00", Label::S)).unwrap_err().code, "R038");
    });
}

/// Its size is paid whatever is done with it.
#[test]
fn a_large_file_costs_more() {
    use crate::value::Label;
    use doom_code::Builtin;
    let dir = Dir::new("upload-costs");
    let save = [file(1, 2), vec![c(10), call("upload.save", 2), json!(["STORE", 2, 0])]].concat();
    with(&server("public", &save), &dir, |m| {
        let png = [PNG, &[b'x'; 6_400]].concat();
        let request: Request = m.gate.clone().read(&mut form("photo", &png).as_slice()).unwrap();
        let all = m.uploads(&request, Label::NONE).unwrap();
        let h = m.heap.clone();
        let text = |t: &str| h.str(t.into(), Label::NONE).unwrap();
        let mut cost = |b: Builtin, args| {
            m.fuel = 1_000_000;
            m.builtin(b, args).unwrap();
            1_000_000 - m.fuel
        };
        let crate::value::Data::Map(files) = &all.data else { unreachable!() };
        let photo = files.iter().next().unwrap().1.clone();
        assert_eq!(cost(Builtin::UploadText, vec![photo.clone()]), 101);
        assert_eq!(cost(Builtin::UploadSave, vec![photo, text("data/a.png")]), 101);
        m.config.isolated = true;
        m.fuel = 1_000;
        m.builtin(Builtin::UploadSample, vec![text("a"), text(&"00".repeat(3_200))]).unwrap();
        assert_eq!(1_000 - m.fuel, 101);
    });
}
