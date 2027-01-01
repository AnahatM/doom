//! Attacks written directly in bytecode. Every artifact here passes the judge, so these show what
//! the runtime guarantees without any help from the compiler.

use crate::{run, Config, Outcome};
use doom_code::seal_artifact;
use doom_judge::{judge, Trust};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

#[path = "alias_tests.rs"]
mod alias;
#[path = "attack_tests.rs"]
mod attacks;
#[path = "contract_tests.rs"]
mod contracts;
#[path = "forms_tests.rs"]
mod forms;
#[path = "joints_tests.rs"]
mod joints;
#[path = "outside_tests.rs"]
mod outside;
#[path = "person_tests.rs"]
mod person;
#[path = "served_tests.rs"]
mod served;
#[path = "text_tests.rs"]
mod texts;

/// A directory of its own for one test, removed afterwards.
pub(crate) struct Dir(pub PathBuf);

impl Dir {
    pub fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("doom-vm-{}-{name}", std::process::id()));
        fs::create_dir_all(dir.join("data")).unwrap();
        fs::write(dir.join("data/notes.txt"), "notes").unwrap();
        fs::write(dir.join("private.txt"), "private").unwrap();
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn config() -> Config {
    let pair = |k: &str, v: &str| [(k.to_string(), v.to_string())].into();
    Config {
        inputs: pair("q", "x' OR '1'='1"),
        secrets: pair("K", "hunter2"),
        audit: true,
        ..Config::default()
    }
}

/// A program that does nothing.
pub(crate) fn nothing() -> doom_judge::Judged {
    let main = json!({ "params": 0, "nlocals": 0, "code": [["CONST", 0, 0], ["RET", 0, 0]] });
    let body = json!({ "magic": "DOOMED", "version": 1, "module": "m", "verdict": {}, "consts": [null],
        "manifest": {}, "functions": { "main": main } });
    judge(seal_artifact(body, None).unwrap().as_bytes(), Trust::default()).unwrap()
}

/// Runs a `main` made of `code`, which must pass the judge. Two locals are available.
fn forge(consts: Value, code: Value, config: Config) -> (Outcome, String) {
    let manifest = json!({ "db": [], "secrets": ["K"], "net": ["a.example"], "exec": ["echo"],
        "fs.read": ["data/"], "fs.write": ["data/"] });
    forge_with(manifest, consts, code, config)
}

/// The same with what `manifest` allows.
fn forge_with(manifest: Value, consts: Value, code: Value, config: Config) -> (Outcome, String) {
    let (outcome, out, _) = forge_log(manifest, consts, code, config);
    (outcome, out)
}

/// The same, and what the program logged.
fn forge_log(mut manifest: Value, consts: Value, code: Value, config: Config) -> (Outcome, String, String) {
    let mut code = code.as_array().unwrap().clone();
    code.extend([json!(["CONST", 0, 0]), json!(["RET", 0, 0])]);
    let mut all = vec![Value::Null];
    all.extend(consts.as_array().unwrap().iter().cloned());
    let since = |i: &Value| i[1].as_str().and_then(doom_code::Builtin::from_name).map(|b| b.since());
    let version = code.iter().filter_map(since).max().unwrap_or(1);
    let used = |cap: &str| {
        let caps = code.iter().filter_map(|i| i[1].as_str().and_then(doom_code::Builtin::from_name)?.cap());
        caps.into_iter().any(|c| c.name() == cap)
    };
    // The judge refuses a permission that nothing uses.
    manifest.as_object_mut().unwrap().retain(|cap, _| used(cap));
    let mut main = json!({ "params": 0, "nlocals": 2, "code": code });
    let mut body =
        json!({ "magic": "DOOMED", "version": version, "module": "forged", "verdict": {}, "consts": all });
    if version < 4 {
        body["manifest"] = manifest;
        body["functions"] = json!({ "main": main });
    } else {
        main["public"] = json!(false);
        body["modules"] = json!({ "forged": { "manifest": manifest, "functions": { "main": main } } });
    }
    let artifact = seal_artifact(body, None).unwrap();
    let judged = judge(artifact.as_bytes(), Trust::default()).expect("the judge accepts it");
    let mut out = Vec::new();
    let mut log = Vec::new();
    let outcome = run(&judged, config, &mut out, &mut log);
    (outcome, String::from_utf8(out).unwrap(), String::from_utf8(log).unwrap())
}

/// All that is on record. What nothing can undo is written before it happens, and the rest at the end.
fn recorded(outcome: &Outcome, log: &str) -> String {
    log.to_string() + &outcome.audit.concat()
}

/// A disk that takes nothing more.
pub(crate) struct Full;

impl std::io::Write for Full {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::StorageFull.into())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Runs a `main` made of `code` that cannot write its record.
fn unrecorded(manifest: Value, consts: Value, code: Value) -> (Option<&'static str>, String) {
    let mut code = code.as_array().unwrap().clone();
    code.extend([json!(["CONST", 0, 0]), json!(["RET", 0, 0])]);
    let mut all = vec![Value::Null];
    all.extend(consts.as_array().unwrap().iter().cloned());
    let main = json!({ "params": 0, "nlocals": 0, "public": false, "code": code });
    let body = json!({ "magic": "DOOMED", "version": 5, "module": "t", "verdict": {}, "consts": all,
        "modules": { "t": { "manifest": manifest, "functions": { "main": main } } } });
    let judged = judge(seal_artifact(body, None).unwrap().as_bytes(), Trust::default()).unwrap();
    let mut out = Vec::new();
    let outcome = run(&judged, config(), &mut out, &mut Full);
    (outcome.doom.map(|d| d.code), String::from_utf8(out).unwrap())
}

/// What nothing can undo does not happen if it cannot be put on record first.
#[test]
fn no_record_no_effect() {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", server.local_addr().unwrap());
    let get = seq(&[&[c(1), list(0), call("http.get", 2), pop()]]);
    let consts = json!([[format!("{origin}/")]]);
    assert_eq!(unrecorded(json!({ "net": [origin] }), consts, get).0, Some("R050"));
    assert_eq!(server.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    let exec = seq(&[&[c(1), list(0), call("exec", 2), call("print", 1), pop()]]);
    let done = unrecorded(json!({ "exec": ["hostname"] }), json!(["hostname"]), exec);
    assert_eq!(done, (Some("R050"), String::new()));
}

fn code_of(consts: Value, code: Value) -> &'static str {
    forge(consts, code, config()).0.doom.map_or("ok", |d| d.code)
}

/// Pushes `secret("K")`; constant 1 must be `"K"`.
fn secret() -> [Value; 2] {
    [json!(["CONST", 1, 0]), json!(["CALLB", "secret", 1])]
}

fn seq(parts: &[&[Value]]) -> Value {
    json!(parts.concat())
}

fn c(i: usize) -> Value {
    json!(["CONST", i, 0])
}

fn call(name: &str, argc: usize) -> Value {
    json!(["CALLB", name, argc])
}

fn pop() -> Value {
    json!(["POP", 0, 0])
}

fn list(n: usize) -> Value {
    json!(["MKLIST", n, 0])
}

#[test]
fn input_concatenated_into_sql_is_r031() {
    let consts = json!(["q", "SELECT * FROM u WHERE a = '", "'"]);
    let code = json!([
        ["CONST", 2, 0],
        ["CONST", 1, 0],
        ["CALLB", "input", 1],
        ["CONST", 3, 0],
        ["CONCAT", 3, 0],
        ["MKLIST", 0, 0],
        ["CALLB", "db.query", 2],
        ["POP", 0, 0]
    ]);
    assert_eq!(code_of(consts, code), "R031");
}

#[test]
fn escaping_does_not_launder_untrusted_text() {
    // html(["", ""], [input("q")]) is escaped, and `"" + html` is a plain string.
    let laundered = [c(2), c(1), call("input", 1), list(1), call("html", 2), c(3), json!(["ADD", 0, 0])];
    let consts = json!(["q", ["", ""], ""]);
    assert_eq!(
        code_of(consts.clone(), seq(&[&laundered, &[list(0), call("db.query", 2), json!(["POP", 0, 0])]])),
        "R031"
    );
    assert_eq!(
        code_of(consts.clone(), seq(&[&laundered, &[c(3), call("net.send", 2), json!(["POP", 0, 0])]])),
        "R032"
    );
    assert_eq!(
        code_of(consts, seq(&[&laundered, &[list(0), call("exec", 2), json!(["POP", 0, 0])]])),
        "R031"
    );
}

#[test]
fn every_sink_refuses_secrets_at_run_time() {
    let consts = json!(["K", "a.example", "data/x", ["", ""], "SELECT ?", "echo"]);
    let pop = json!(["POP", 0, 0]);
    let k = secret();
    let nested = [&k[..], &[list(1), list(1)]].concat();
    for hidden in [&k[..], &nested[..]] {
        let programs = [
            seq(&[hidden, &[call("respond", 1), pop.clone()]]),
            seq(&[&[c(4)], hidden, &[list(1), call("html", 2), pop.clone()]]),
            seq(&[&[c(2)], hidden, &[call("net.send", 2), pop.clone()]]),
            seq(&[hidden, &[c(2), call("net.send", 2), pop.clone()]]),
            seq(&[&[c(3)], hidden, &[call("fs.write", 2), pop.clone()]]),
            seq(&[hidden, &[c(2), call("fs.write", 2), pop.clone()]]),
            seq(&[hidden, &[call("fs.read", 1), pop.clone()]]),
            seq(&[&[c(5)], hidden, &[list(1), call("db.query", 2), pop.clone()]]),
            seq(&[&[c(5)], hidden, &[list(1), call("db.exec", 2), pop.clone()]]),
            seq(&[&[c(6)], hidden, &[list(1), call("exec", 2), pop.clone()]]),
        ];
        for p in programs {
            let (outcome, out) = forge(consts.clone(), p.clone(), config());
            assert_eq!(outcome.doom.unwrap().code, "R030", "{p}");
            assert!(!out.contains("hunter2") && !outcome.audit.concat().contains("hunter2"), "{p}");
        }
    }
}

#[test]
fn printing_redacts_and_audits() {
    let k = secret();
    let p = seq(&[
        &k,
        &[call("print", 1), json!(["POP", 0, 0]), c(2)],
        &k,
        &[list(2), call("print", 1), json!(["POP", 0, 0])],
    ]);
    let (outcome, out) = forge(json!(["K", 7]), p, config());
    assert_eq!(out, "[REDACTED]\n[7, [REDACTED]]\n");
    assert_eq!(outcome.audit.iter().filter(|e| e.contains("\"redacted\"")).count(), 2);
}

#[test]
fn only_granted_resources_are_reachable() {
    let pop = json!(["POP", 0, 0]);
    assert_eq!(code_of(json!(["OTHER"]), json!([c(1), call("secret", 1), pop])), "R020");
    assert_eq!(code_of(json!(["evil.example", "x"]), json!([c(1), c(2), call("net.send", 2), pop])), "R020");
    assert_eq!(code_of(json!(["rm"]), json!([c(1), list(0), call("exec", 2), pop])), "R020");
    assert_eq!(code_of(json!(["private.txt"]), json!([c(1), call("fs.read", 1), pop])), "R021");
}

#[test]
fn wrong_types_and_unset_locals_doom() {
    let pop = json!(["POP", 0, 0]);
    assert_eq!(code_of(json!([]), json!([["LOAD", 0, 0], pop])), "R005");
    let consts = json!([1, "a", ["x"], true]);
    for (args, name) in [
        (vec![1], "input"),
        (vec![1], "secret"),
        (vec![1, 2], "expect"),
        (vec![2, 1], "expect"),
        (vec![1], "len"),
        (vec![4], "int"),
        (vec![2, 1], "push"),
        (vec![1, 3], "db.query"),
        (vec![2, 1], "db.exec"),
        (vec![1], "fs.read"),
        (vec![1, 1], "fs.write"),
        (vec![1, 3], "exec"),
        (vec![1, 1], "net.send"),
        (vec![1, 3], "html"),
        (vec![3, 1], "html"),
        (vec![3, 3], "html"),
    ] {
        let mut p: Vec<Value> = args.iter().map(|i| c(*i)).collect();
        p.extend([call(name, args.len()), pop.clone()]);
        assert_eq!(code_of(consts.clone(), json!(p)), "R004", "{name} {args:?}");
    }
    // An invalid pattern can only come from forged code, and so can one that allows anything.
    for pattern in ["(a", ".*", "[^b]", "[ -~]"] {
        assert_eq!(
            code_of(json!(["a", pattern]), json!([c(1), c(2), call("expect", 2), pop])),
            "R040",
            "{pattern}"
        );
    }
}

#[test]
fn checked_text_is_no_code_whoever_compiled_it() {
    let pop = json!(["POP", 0, 0]);
    let consts = json!([
        "id",
        "[a-z0-9-]+",
        "[]",
        "echo",
        "env",
        ["x", "7", "550e8400-e29b-41d4-a716-446655440000"],
        0,
        "-"
    ]);
    let run = |text: &str, code: &[Value]| {
        let mut config = config();
        config.inputs = [("id".to_string(), text.to_string())].into();
        let start = [c(1), call("input", 1), c(2), call("expect", 2)];
        let grants = json!({ "db": [], "exec": ["echo", "env"] });
        forge_with(grants, consts.clone(), seq(&[&start, code, std::slice::from_ref(&pop)]), config)
            .0
            .doom
            .map_or("ok", |d| d.code)
    };
    // As the text of a statement, a pattern and the name of a program, also as a number or an id.
    let first = [c(7), json!(["INDEX", 0, 0])];
    for (text, change) in [
        ("x", &[][..]),
        ("7", &[call("int", 1), call("str", 1)]),
        ("550e8400-e29b-41d4-a716-446655440000", &[[call("id.parse", 1)].as_slice(), &first].concat()),
        ("x", &[json!(["CONCAT", 1, 0])]),
    ] {
        let sql = [change, &[list(1), list(0), call("db.query", 2)]].concat();
        assert_eq!(run(text, &sql), "R031", "{text} {change:?}");
        let pattern =
            [change, &[json!(["STORE", 0, 0]), c(1), json!(["LOAD", 0, 0]), call("expect", 2)]].concat();
        assert_eq!(run(text, &pattern), "R031", "{text} {change:?}");
        assert_eq!(run(text, &[change, &[list(0), call("exec", 2)]].concat()), "R031", "{text} {change:?}");
    }
    // As an argument it stays text from outside.
    let argument = |program: usize| {
        [json!(["STORE", 0, 0]), c(program), json!(["LOAD", 0, 0]), list(1), call("exec", 2)]
    };
    assert_eq!(run("a", &argument(5)), "R031");
    assert_eq!(run("-n", &argument(4)), "R033");
    assert_eq!(run("a", &argument(4)), "ok");
}

#[test]
fn file_access_stays_inside_the_grant() {
    let dir = Dir::new("confine");
    let outside = dir.0.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("s.txt"), "private").unwrap();
    link_dir(&outside, &dir.0.join("data/link"));
    link_dir(&dir.0.join("data"), &dir.0.join("data/self"));
    let missing = dir.0.join("missing");
    fs::create_dir_all(&missing).unwrap();
    link_dir(&missing, &dir.0.join("data/dangling"));
    fs::remove_dir(&missing).unwrap();

    let read = |path: &str| {
        let conf = Config { root: dir.0.clone(), ..config() };
        let (o, out) =
            forge(json!([path]), json!([c(1), call("fs.read", 1), call("print", 1), ["POP", 0, 0]]), conf);
        o.doom.map_or(out, |d| d.code.to_string())
    };
    let write = |path: &str| {
        let conf = Config { root: dir.0.clone(), ..config() };
        let (o, _) =
            forge(json!([path, "new"]), json!([c(1), c(2), call("fs.write", 2), ["POP", 0, 0]]), conf);
        o.doom.map_or("ok", |d| d.code)
    };
    for ok in [
        "data/notes.txt",
        "./data/../data/notes.txt",
        "data/nope/../notes.txt",
        // `..` is taken out before anything is opened, so the link before it plays no part.
        "data/link/../notes.txt",
    ] {
        assert_eq!(read(ok), "notes\n", "{ok}");
    }
    for bad in [
        "private.txt",
        "data/../private.txt",
        "data/../../x",
        "",
        ".",
        "..",
        "/etc/passwd",
        "database",
        "data/link/s.txt",
        "data/link/../../private.txt",
        // A link with an absolute target is refused even if it leads back inside.
        "data/self/notes.txt",
        "data/dangling/x",
        "data/\0",
    ] {
        assert_eq!(read(bad), "R021", "{bad:?}");
        assert_eq!(write(bad), "R021", "{bad:?}");
    }
    let absolute = dir.0.join("private.txt");
    assert_eq!(read(absolute.to_str().unwrap()), "R021");
    assert!(!missing.exists());
    assert_eq!(fs::read_to_string(outside.join("s.txt")).unwrap(), "private");
    if cfg!(windows) {
        for bad in ["data/notes.txt:hidden", "C:data/notes.txt", "data\\..\\private.txt", "\\\\?\\C:\\x"] {
            assert_eq!(write(bad), "R021", "{bad:?}");
        }
    }
    assert_eq!(read("data"), "R050");
    assert_eq!(write("data"), "R050");
    assert_eq!(read("data/nope.txt"), "R050");
    assert_eq!(write("data/new.txt"), "ok");
    assert_eq!(read("data/new.txt"), "new\n");
}

#[cfg(unix)]
pub(crate) fn try_link_dir(target: &std::path::Path, link: &std::path::Path) -> bool {
    std::os::unix::fs::symlink(target, link).is_ok()
}

/// Junctions redirect like symbolic links but need no special right to create.
#[cfg(windows)]
pub(crate) fn try_link_dir(target: &std::path::Path, link: &std::path::Path) -> bool {
    let own = |p: &std::path::Path| p.to_str().unwrap().replace('/', "\\");
    let made =
        std::process::Command::new("cmd").args(["/c", "mklink", "/J", &own(link), &own(target)]).output();
    made.is_ok_and(|made| made.status.success())
}

pub(crate) fn link_dir(target: &std::path::Path, link: &std::path::Path) {
    assert!(try_link_dir(target, link), "no link at {}", link.display());
}

#[test]
fn file_contents_are_bounded_and_decoded() {
    let dir = Dir::new("contents");
    let read = |bytes: &[u8]| {
        fs::write(dir.0.join("data/f"), bytes).unwrap();
        let conf = Config { root: dir.0.clone(), ..config() };
        let (o, out) = forge(
            json!(["data/f"]),
            json!([c(1), call("fs.read", 1), call("print", 1), ["POP", 0, 0]]),
            conf,
        );
        o.doom.map_or(out, |d| d.code.to_string())
    };
    assert_eq!(read(b"a\xffb\r\n"), "a\u{fffd}b\r\n\n");
    assert_eq!(read(&vec![b'x'; 1_000_000]).len(), 1_000_001);
    assert_eq!(read(&vec![b'x'; 1_000_001]), "R012");
    assert_eq!(read(&vec![b'x'; 5_000_000]), "R012");
}

/// Runs one statement given as constant text, without parameters.
fn sql(statement: &str, builtin: &str, config: Config) -> &'static str {
    let p = json!([c(1), list(0), call(builtin, 2), ["POP", 0, 0]]);
    forge(json!([statement]), p, config).0.doom.map_or("ok", |d| d.code)
}

#[test]
fn sql_cannot_leave_its_database() {
    let dir = Dir::new("sql");
    let target = dir.0.join("stolen.db").to_str().unwrap().replace('\\', "/");
    for s in [
        format!("ATTACH DATABASE '{target}' AS x"),
        format!("VACUUM INTO '{target}'"),
        "DETACH DATABASE main".into(),
        "PRAGMA writable_schema = 1".into(),
        "PRAGMA max_page_count = 1000000000".into(),
        "PRAGMA database_list".into(),
        "BEGIN".into(),
        "SAVEPOINT s".into(),
        "SELECT load_extension('x')".into(),
        "".into(),
        "-- nothing".into(),
        "SELECT 1; SELECT 2".into(),
        "SELECT 1; nonsense".into(),
        "SELECT 1\0; DROP TABLE t".into(),
        "SELECT ?".into(),
        "SELECT zeroblob(1000000000)".into(),
        "nonsense".into(),
    ] {
        assert_eq!(sql(&s, "db.exec", config()), "R050", "{s:.40}");
    }
    assert!(!dir.0.join("stolen.db").exists());
    for fine in ["SELECT 1;", "SELECT 1; -- done", " CREATE TABLE t (a) ; "] {
        assert_eq!(sql(fine, "db.exec", config()), "ok", "{fine}");
    }
    assert_eq!(sql("SELECT 1.5", "db.query", config()), "R004");
    assert_eq!(sql("SELECT x'00'", "db.query", config()), "R004");
    assert_eq!(sql("CREATE TABLE t (a)", "db.query", config()), "R050");
}

#[test]
fn an_endless_statement_uses_up_the_budget() {
    let endless = "SELECT max(x) FROM (WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT x FROM c)";
    let small = || Config { fuel: 10_000, ..config() };
    assert_eq!(sql(endless, "db.query", small()), "R010");
    assert_eq!(sql(endless, "db.exec", small()), "R010");
}

#[test]
fn writes_reach_a_database_file_and_parameters_stay_data() {
    let dir = Dir::new("file-db");
    let conf = || Config { db: Some(dir.0.join("app.db")), ..config() };
    assert_eq!(sql("CREATE TABLE t (a TEXT)", "db.exec", conf()), "ok");
    // INSERT ... VALUES (?) with input("q"), then print the count of changed rows and the rows.
    let p = json!([
        c(1),
        c(2),
        call("input", 1),
        list(1),
        call("db.exec", 2),
        call("print", 1),
        ["POP", 0, 0],
        c(3),
        list(0),
        call("db.query", 2),
        call("print", 1),
        ["POP", 0, 0],
        c(4),
        list(0),
        call("db.exec", 2),
        call("print", 1),
        ["POP", 0, 0]
    ]);
    let consts = json!(["INSERT INTO t VALUES (?)", "q", "SELECT a, 7, NULL FROM t", "CREATE TABLE u (a)"]);
    let (o, out) = forge(consts, p, conf());
    assert_eq!((o.doom, out.as_str()), (None, "1\n[[x' OR '1'='1, 7, ]]\n0\n"));
}

#[test]
fn resource_use_is_bounded() {
    let program = |consts: Value, body: &[Value]| {
        // local 0 = first constant; loop forever over `body`, which leaves the next local 0.
        let mut p = vec![c(1), json!(["STORE", 0, 0])];
        p.extend_from_slice(body);
        p.extend([json!(["STORE", 0, 0]), json!(["JMP", 2, 0])]);
        code_of(consts, json!(p))
    };
    let load = json!(["LOAD", 0, 0]);
    assert_eq!(program(json!([1]), &[load.clone(), list(1)]), "R012");
    assert_eq!(program(json!(["aaaaaaaa"]), &[load.clone(), load.clone(), json!(["ADD", 0, 0])]), "R012");
    assert_eq!(program(json!(["aaaaaaaa"]), &[load.clone(), load.clone(), json!(["CONCAT", 2, 0])]), "R012");
    // Many large strings, each within its own limit: push(l, l0 + "x") with a 900,000 character string.
    let big = "x".repeat(900_000);
    assert_eq!(
        program(json!([[], big, "y"]), &[load.clone(), c(2), c(3), json!(["ADD", 0, 0]), call("push", 2)]),
        "R012"
    );
    assert_eq!(program(json!([1]), &[load]), "R010");
}

#[test]
fn shared_lists_cannot_blow_up() {
    // 100 doublings: 2^100 elements in text form, about 100 lists in memory.
    let doubled = |local: usize| {
        let mut p = vec![c(1), json!(["STORE", local, 0])];
        for _ in 0..100 {
            p.extend([
                json!(["LOAD", local, 0]),
                json!(["LOAD", local, 0]),
                list(2),
                json!(["STORE", local, 0]),
            ]);
        }
        p
    };
    let pop = json!(["POP", 0, 0]);
    for sink in ["print", "respond", "hash", "str"] {
        let p = seq(&[&doubled(0), &[json!(["LOAD", 0, 0]), call(sink, 1), pop.clone()]]);
        assert_eq!(code_of(json!([1]), p), "R012", "{sink}");
    }
    let compare = seq(&[
        &doubled(0),
        &doubled(1),
        &[json!(["LOAD", 0, 0]), json!(["LOAD", 1, 0]), json!(["EQ", 0, 0]), pop],
    ]);
    assert_eq!(code_of(json!([1]), compare), "R012");
}

#[test]
fn programs_run_without_a_shell_and_within_five_seconds() {
    let exec = |args: Value| {
        let mut consts = vec![json!("echo")];
        consts.extend(args.as_array().unwrap().iter().cloned());
        let n = consts.len();
        let mut p: Vec<Value> = (1..=n).map(c).collect();
        p.extend([list(n - 1), call("exec", 2), json!(["POP", 0, 0])]);
        (json!(consts), json!(p))
    };
    let untrusted_option = json!([
        c(1),
        c(2),
        c(3),
        call("input", 1),
        json!(["CONCAT", 2, 0]),
        list(1),
        call("exec", 2),
        ["POP", 0, 0]
    ]);
    assert_eq!(code_of(json!(["echo", "-", "q"]), untrusted_option), "R033");
    let (consts, p) = exec(json!(["a\0b"]));
    assert_eq!(code_of(consts, p), "R050");
}

#[test]
fn a_program_that_hangs_is_stopped() {
    let args = if cfg!(windows) { ("ping", vec!["-n", "300", "127.0.0.1"]) } else { ("sleep", vec!["300"]) };
    let args = (args.0, args.1.into_iter().map(String::from).collect::<Vec<_>>());
    let start = std::time::Instant::now();
    assert_eq!(crate::process::run(args.0, &args.1).unwrap_err().code, "R050");
    // It gets five seconds. A busy computer needs some more to stop it, but not the five minutes that it takes.
    assert!(start.elapsed() < std::time::Duration::from_secs(120));
    assert_eq!(crate::process::run("no-such-program-anywhere", &[]).unwrap_err().code, "R050");
}

fn op(name: &str, a: usize) -> Value {
    json!([name, a, 0])
}

#[test]
fn maps_keep_the_labels_of_keys_and_values() {
    // Each program leaves one value on the stack that says something about the secret.
    let consts = json!(["K", "a", "b", 0, "a.example", "q", "hunter2"]);
    let k = secret();
    let put = |key: &[Value], value: &[Value]| [&[call("map", 0)], key, value, &[call("put", 3)]].concat();
    let secret_key = put(&k, &[c(2)]);
    let leaks = [
        [&put(&[c(2)], &k)[..], &[c(2), op("INDEX", 0)]].concat(),
        [&put(&[c(2)], &k)[..], &[call("map", 0), op("EQ", 0)]].concat(),
    ];
    // Which keys a map has, and which one is looked up, must not depend on a secret at all.
    let decided: [Vec<Value>; 7] = [
        [&secret_key[..], &[call("keys", 1)]].concat(),
        [&secret_key[..], &[call("keys", 1), c(4), op("INDEX", 0)]].concat(),
        [&secret_key[..], &[call("len", 1)]].concat(),
        // Whether a clean key is present depends on the secret one.
        [&secret_key[..], &[c(2), op("INDEX", 0), call("len", 1)]].concat(),
        [&secret_key[..], &[call("map", 0), op("EQ", 0)]].concat(),
        [&put(&[c(2)], &[c(3)])[..], &k, &[op("INDEX", 0), call("len", 1)]].concat(),
        // Writing the same key again does not make it public.
        [&put(&k, &[c(2)])[..], &[json!(["CONST", 7, 0]), c(2), call("put", 3), call("keys", 1)]].concat(),
    ];
    for (leak, code) in leaks.iter().map(|l| (l, "R030")).chain(decided.iter().map(|l| (l, "R038"))) {
        let p = seq(&[leak, &[call("respond", 1), op("POP", 0)]]);
        assert_eq!(code_of(consts.clone(), p.clone()), code, "{p}");
    }
    let untrusted_key = put(&[c(6), call("input", 1)], &[c(2)]);
    let host =
        [&untrusted_key[..], &[call("keys", 1), c(4), op("INDEX", 0), c(2), call("net.send", 2)]].concat();
    assert_eq!(code_of(consts.clone(), seq(&[&host, &[op("POP", 0)]])), "R032");
    let sql =
        [&untrusted_key[..], &[call("keys", 1), c(4), op("INDEX", 0), list(0), call("db.exec", 2)]].concat();
    assert_eq!(code_of(consts, seq(&[&sql, &[op("POP", 0)]])), "R031");
}

#[test]
fn maps_refuse_what_they_are_not() {
    let consts = json!(["a", 1, ["x"]]);
    let one = [call("map", 0), c(1), c(2), call("put", 3)];
    for (code, what) in [
        (seq(&[&one, &[call("print", 1)]]), "text form"),
        (seq(&[&one, &[list(1), call("str", 1)]]), "text form in a list"),
        (seq(&[&one, &[list(1), call("hash", 1)]]), "hash"),
        (seq(&[&one, &[c(2), op("INDEX", 0)]]), "integer key"),
        (seq(&[&[c(3)], &[c(1), op("INDEX", 0)]]), "string index of a list"),
        (seq(&[&[c(3), c(1), c(2), call("put", 3)]]), "put into a list"),
        (seq(&[&[call("map", 0), c(2), c(2), call("put", 3)]]), "integer key in put"),
        (seq(&[&[c(3), call("keys", 1)]]), "keys of a list"),
        (seq(&[&one, &[c(1), call("push", 2)]]), "push onto a map"),
        (seq(&[&one, &[c(1), op("ADD", 0)]]), "arithmetic"),
    ] {
        let code = seq(&[code.as_array().unwrap(), &[op("POP", 0)]]);
        assert_eq!(code_of(consts.clone(), code), "R004", "{what}");
    }
    let present = seq(&[&one, &[c(1), op("INDEX", 0), call("print", 1), op("POP", 0)]]);
    assert_eq!(forge(consts.clone(), present, config()).1, "[1]\n");
    let absent = seq(&[&[call("map", 0), c(1), op("INDEX", 0), call("print", 1), op("POP", 0)]]);
    assert_eq!(forge(consts, absent, config()).1, "[]\n");
}

#[test]
fn maps_are_bounded() {
    // x = map(); loop { x = put(map(), "a", x) }
    let nest = json!([
        call("map", 0),
        op("STORE", 0),
        call("map", 0),
        c(1),
        op("LOAD", 0),
        call("put", 3),
        op("STORE", 0),
        op("JMP", 2)
    ]);
    assert_eq!(code_of(json!(["a"]), nest), "R012");
    // Two maps that share everything below, compared: 2^60 comparisons if each were followed.
    let build = |slot: usize| {
        let mut code = vec![call("map", 0), op("STORE", slot)];
        for _ in 0..60 {
            let x = op("LOAD", slot);
            code.extend([
                call("map", 0),
                c(1),
                x.clone(),
                call("put", 3),
                c(2),
                x,
                call("put", 3),
                op("STORE", slot),
            ]);
        }
        code
    };
    let compare = [op("LOAD", 0), op("LOAD", 1), op("EQ", 0), op("POP", 0)];
    assert_eq!(code_of(json!(["a", "b"]), seq(&[&build(0), &build(1), &compare])), "R012");
    // Many copies of a growing map: s = s + "a"; m = put(m, s, m0) with every version kept in a list.
    let grow = json!([
        call("map", 0),
        op("STORE", 0),
        list(0),
        op("STORE", 1),
        op("LOAD", 0),
        op("LOAD", 1),
        call("len", 1),
        call("str", 1),
        c(1),
        call("put", 3),
        op("STORE", 0),
        op("LOAD", 1),
        op("LOAD", 0),
        call("push", 2),
        op("STORE", 1),
        op("JMP", 4)
    ]);
    assert_eq!(code_of(json!(["a"]), grow), "R012");
}

#[test]
fn typed_queries_hold_every_guarantee_of_queries() {
    let consts = json!([
        "K",
        "q",
        "SELECT 'x'",
        ["Str"],
        ["Str", "Str"],
        ["Float"],
        "SELECT ?",
        ["Int?"],
        "SELECT 7",
        "DELETE FROM t",
        ["Int"]
    ]);
    let pop = op("POP", 0);
    let typed = |sql: &[Value], params: &[Value], row: &[Value]| {
        seq(&[sql, params, row, &[call("db.query_typed", 3), pop.clone()]])
    };
    let untrusted = [c(2), call("input", 1)];
    let no = [list(0)];
    assert_eq!(code_of(consts.clone(), typed(&[c(3)], &no, &[c(4)])), "ok");
    assert_eq!(code_of(consts.clone(), typed(&untrusted, &no, &[c(4)])), "R031");
    assert_eq!(code_of(consts.clone(), typed(&[c(3)], &no, &[&untrusted[..], &[list(1)]].concat())), "R031");
    assert_eq!(
        code_of(consts.clone(), typed(&[c(7)], &[&secret()[..], &[list(1)]].concat(), &[c(4)])),
        "R030"
    );
    assert_eq!(code_of(consts.clone(), typed(&[c(3)], &no, &[c(5)])), "R004");
    assert_eq!(code_of(consts.clone(), typed(&[c(3)], &no, &[c(6)])), "R004");
    assert_eq!(code_of(consts.clone(), typed(&[c(3)], &no, &[c(3)])), "R004");
    assert_eq!(code_of(consts.clone(), typed(&[c(3)], &no, &[c(11)])), "R004");
    assert_eq!(code_of(consts.clone(), typed(&[c(10)], &no, &[c(11)])), "R050");
    // The rows are untrusted, whatever type they have.
    let host = seq(&[
        &[c(3), list(0), c(4), call("db.query_typed", 3)],
        &[
            json!(["CONST", 12, 0]),
            op("INDEX", 0),
            json!(["CONST", 12, 0]),
            op("INDEX", 0),
            c(3),
            call("net.send", 2),
            pop.clone(),
        ],
    ]);
    let mut with_zero = consts.as_array().unwrap().clone();
    with_zero.push(json!(0));
    assert_eq!(code_of(json!(with_zero), host), "R032");
    let option = seq(&[&[c(9), list(0), c(8), call("db.query_typed", 3), call("print", 1), pop.clone()]]);
    let (outcome, out) = forge(consts, option, config());
    assert_eq!((outcome.doom, out.as_str()), (None, "[[[7]]]\n"));
    assert!(outcome.audit.concat().contains("\"event\":\"db.query\""));
}

/// Runs a package of two modules. `app` may reach `a.example` and `data/`, `util` only `b.example`
/// and `other/`. `util.act` has the code `act` and takes no arguments.
fn forge_package(main: Value, act: Value) -> (Outcome, String) {
    let end = [json!(["CONST", 0, 0]), json!(["RET", 0, 0])];
    let function = |code: Value, public: bool| {
        let mut code = code.as_array().unwrap().clone();
        code.extend(end.iter().cloned());
        json!({ "params": 0, "nlocals": 0, "public": public, "code": code })
    };
    // Never called. The judge refuses a permission that nothing uses.
    let own = json!([
        c(0),
        c(0),
        call("net.send", 2),
        json!(["POP", 0, 0]),
        c(0),
        call("fs.read", 1),
        json!(["POP", 0, 0]),
        c(0),
        call("secret", 1),
        json!(["POP", 0, 0])
    ]);
    let dir = Dir::new(&format!("package-{:?}", std::thread::current().id()).replace(['(', ')'], ""));
    let body = json!({
        "magic": "DOOMED", "version": 3, "module": "app", "verdict": {},
        "consts": [null, "a.example", "b.example", "data/notes.txt", "K"],
        "modules": {
            "app": { "manifest": { "net": ["a.example"], "fs.read": ["data/"], "secrets": ["K"] },
                "functions": { "main": function(main, false), "own": function(own.clone(), false) } },
            "util": { "manifest": { "net": ["b.example"], "fs.read": ["other/"], "secrets": [] },
                "functions": { "act": function(act, true), "own": function(own, false) } },
        },
    });
    let artifact = seal_artifact(body, None).unwrap();
    let judged = judge(artifact.as_bytes(), Trust::default()).expect("the judge accepts it");
    let mut out = Vec::new();
    let outcome = run(&judged, Config { root: dir.0.clone(), ..config() }, &mut out, &mut std::io::sink());
    (outcome, String::from_utf8(out).unwrap())
}

#[test]
fn the_runtime_checks_the_manifest_of_the_module_that_acts() {
    let pop = json!(["POP", 0, 0]);
    let act = json!(["CALL", "util.act", 0]);
    let send = |host: usize| [c(host), c(0), call("net.send", 2), pop.clone()];
    let read = [c(3), call("fs.read", 1), pop.clone()];
    let secret = [c(4), call("secret", 1), pop.clone()];
    let code = |main: &[Value], util: &[Value]| {
        forge_package(json!(main), json!(util)).0.doom.map_or("ok", |d| d.code)
    };
    assert_eq!(code(&send(1), &[]), "ok");
    assert_eq!(code(&send(2), &[]), "R020");
    let calls = [act.clone(), pop.clone()];
    assert_eq!(code(&calls, &send(2)), "ok");
    assert_eq!(code(&calls, &send(1)), "R020");
    assert_eq!(code(&read, &[]), "ok");
    assert_eq!(code(&calls, &read), "R021");
    assert_eq!(code(&secret, &[]), "ok");
    assert_eq!(code(&calls, &secret), "R020");
    // After the call returns, the importer has its own capabilities again and no others.
    let then = |after: &[Value]| [&calls[..], after].concat();
    assert_eq!(code(&then(&send(1)), &send(2)), "ok");
    assert_eq!(code(&then(&send(2)), &send(2)), "R020");
}

#[test]
fn the_audit_log_names_the_module_that_acts() {
    let pop = json!(["POP", 0, 0]);
    let main = json!([c(1), c(0), call("net.send", 2), pop, ["CALL", "util.act", 0], pop]);
    let (outcome, _) = forge_package(main, json!([c(2), c(0), call("net.send", 2), pop]));
    let events: Vec<Value> = outcome.audit.iter().map(|e| serde_json::from_str(e).unwrap()).collect();
    let seen: Vec<_> = events.iter().map(|e| (e["module"].as_str(), e["host"].as_str())).collect();
    assert_eq!(seen, [(Some("app"), Some("a.example")), (Some("util"), Some("b.example"))]);
}

/// Runs `html(parts, values)`, where `values` is code that pushes `n` values.
fn html(parts: Value, values: &[Value], n: usize) -> (Outcome, String) {
    let respond = [list(n), call("html", 2), call("respond", 1), json!(["POP", 0, 0])];
    forge(json!(["q", parts, "K"]), seq(&[&[c(2)], values, &respond]), config())
}

#[test]
fn html_places_are_checked_again() {
    let input = [c(1), call("input", 1)];
    let doomed = |parts: Value, values: &[Value], n: usize| {
        let (outcome, out) = html(parts.clone(), values, n);
        assert_eq!(out, "", "{parts}");
        outcome.doom.map_or("ok", |d| d.code)
    };
    for parts in [
        json!(["<p title=", ">x</p>"]),
        json!(["<script>", "</script>"]),
        json!(["<p onclick='", "'>x</p>"]),
        json!(["<a href='https://", "/'>x</a>"]),
        json!(["<!-- ", " -->"]),
        json!(["<", ">"]),
        json!(["<b>", "</b"]),
    ] {
        assert_eq!(doomed(parts, &input, 1), "R034");
    }
    // Browsers end these comments before the value.
    for start in ["<!-->", "<!--->", "<!-- --!>"] {
        assert_eq!(doomed(json!([format!("{start}<script>-->"), "</script>"]), &input, 1), "R034", "{start}");
    }
    // Without a value a template must still end between tags.
    assert_eq!(doomed(json!(["<p title='"]), &[], 0), "R034");
    // The input is `x' OR '1'='1`.
    assert_eq!(
        html(json!(["<p title='", "'>x</p>"]), &input, 1).1,
        "<p title='x&#x27; OR &#x27;1&#x27;=&#x27;1'>x</p>\n"
    );
    assert_eq!(
        html(json!(["<a href='/", "'>x</a>"]), &input, 1).1,
        "<a href='/x%27%20OR%20%271%27%3D%271'>x</a>\n"
    );
    // Markup only fits between tags.
    let markup = [&[c(2)][..], &input, &[list(1), call("html", 2)]].concat();
    for parts in [json!(["<p title='", "'>"]), json!(["<a href='", "'>"]), json!(["<title>", "</title>"])] {
        let consts = json!(["q", ["<b>", "</b>"], parts]);
        let code = seq(&[&[c(3)], &markup, &[list(1), call("html", 2), json!(["POP", 0, 0])]]);
        assert_eq!(code_of(consts, code), "R004", "{parts}");
    }
}

#[test]
fn the_start_of_a_redirect_is_checked_again() {
    let to = |parts: Value| {
        let n = parts.as_array().unwrap().len() - 1;
        let input = [c(2), call("input", 1)];
        let values = if n == 0 { &[][..] } else { &input[..] };
        let code = seq(&[&[c(1)], values, &[list(n), call("redirect", 2), json!(["POP", 0, 0])]]);
        code_of(json!([parts, "q"]), code)
    };
    for good in [json!(["/"]), json!(["/a"]), json!(["/a/", "/b"]), json!(["/?q=", ""])] {
        assert_eq!(to(good.clone()), "ok", "{good}");
    }
    for bad in [
        json!(["https://evil.example/"]),
        json!(["//evil.example/"]),
        json!(["/\\evil.example/"]),
        json!([""]),
        json!(["a"]),
        json!(["", ""]),
        json!(["", "/a"]),
        json!(["//", "/"]),
        json!(["/a b"]),
        json!(["/a#", ""]),
    ] {
        assert_eq!(to(bad.clone()), "R020", "{bad}");
    }
}

#[test]
fn json_shapes_are_checked_again() {
    let pop = json!(["POP", 0, 0]);
    let build = |value: &[Value], shape: Value| {
        code_of(json!(["K", shape, "a", 1]), seq(&[value, &[c(2), call("json.build", 2), pop.clone()]]))
    };
    assert_eq!(build(&[c(4)], json!(["Int"])), "ok");
    assert_eq!(build(&secret(), json!(["Str"])), "R030");
    assert_eq!(build(&[&secret()[..], &[list(1), list(1)]].concat(), json!(["List[1]", "s:Str"])), "R030");
    for (value, shape) in [
        (&[c(3)][..], json!(["Int"])),
        (&[c(4)], json!(["List[Int]"])),
        (&[c(3)], json!(["Id"])),
        (&[c(4), list(1)], json!(["1", "a:Int,b:Int"])),
        (&[c(4), c(4), list(2)], json!(["Option[Int]"])),
        (&[c(0)], json!(["Int"])),
        // Not shapes at all.
        (&[c(4)], json!([])),
        (&[c(4)], json!(["1"])),
        (&[c(4)], json!("Int")),
        (&[c(4)], json!(["Html"])),
    ] {
        assert_eq!(build(value, shape.clone()), "R004", "{shape}");
    }
    let parse = |shape: &[Value]| {
        code_of(json!(["q", ["Int"], "1"]), seq(&[&[c(3)], shape, &[call("json.parse", 2), pop.clone()]]))
    };
    assert_eq!(parse(&[c(2)]), "ok");
    assert_eq!(parse(&[c(1), call("input", 1), list(1)]), "R031");
}

#[test]
fn parsed_json_is_untrusted_whatever_it_came_from() {
    let code = json!([c(3), c(2), call("json.parse", 2), c(3), call("net.send", 2), ["POP", 0, 0]]);
    assert_eq!(code_of(json!(["q", ["Str"], "\"a.example\""]), code), "R032");
    // Whether a secret is JSON is nobody's business.
    let read = [c(2), call("json.parse", 2), call("respond", 1), json!(["POP", 0, 0])];
    let secrets = [("K".to_string(), "7".to_string())].into();
    let (outcome, out) =
        forge(json!(["K", ["Int"]]), seq(&[&secret(), &read]), Config { secrets, ..config() });
    assert_eq!((outcome.doom.unwrap().code, out.as_str()), ("R038", ""));
}

#[test]
fn keys_and_passwords_are_checked_again() {
    let pop = json!(["POP", 0, 0]);
    let consts = json!(["K", "text", "q", 21, ["x", "y"], "fifteen letters"]);
    let hmac = |key: &[Value]| code_of(consts.clone(), seq(&[key, &[c(2), call("hmac", 2), pop.clone()]]));
    assert_eq!(hmac(&secret()), "ok");
    assert_eq!(hmac(&[c(2)]), "R035");
    assert_eq!(hmac(&[c(3), call("input", 1)]), "R035");
    assert_eq!(hmac(&[c(4)]), "R004");
    let verify = |stored: &[Value]| {
        code_of(consts.clone(), seq(&[&[c(2)], stored, &[call("password.verify", 2), pop.clone()]]))
    };
    assert_eq!(verify(&[list(0)]), "ok");
    assert_eq!(verify(&[c(2)]), "R004");
    assert_eq!(verify(&[c(5)]), "R004");
    assert_eq!(verify(&[c(4), list(1)]), "R004");
    let (outcome, _) = forge(consts.clone(), json!([c(6), call("password.hash", 1), pop]), config());
    assert_eq!(outcome.audit, ["{\"event\":\"password.hash\"}"]);
    let short = json!([c(2), call("password.hash", 1), pop]);
    assert_eq!(code_of(consts.clone(), short), "R040");
    assert_eq!(code_of(consts, json!([c(2), call("random.bytes", 1), pop])), "R004");
}

#[test]
fn passwords_from_outside_are_secrets_at_run_time() {
    let pop = json!(["POP", 0, 0]);
    let consts = json!(["password", "[a-z]*", "SELECT ?", "echo"]);
    let input = [c(1), call("input", 1)];
    let run = |code: &[Value]| {
        let mut config = config();
        config.inputs = [("password".to_string(), "abcdefghijklmnop".to_string())].into();
        forge(consts.clone(), seq(&[code, std::slice::from_ref(&pop)]), config)
            .0
            .doom
            .map_or("ok", |d| d.code)
    };
    let then = |code: &[Value]| run(&[&input[..], code].concat());
    assert_eq!(then(&[call("respond", 1)]), "R030");
    assert_eq!(then(&[call("hash", 1)]), "R036");
    assert_eq!(then(&[c(2), call("expect", 2)]), "R038");
    assert_eq!(then(&[c(2), call("hmac", 2)]), "R035");
    assert_eq!(then(&[call("password.hash", 1)]), "ok");
    for (first, sink) in [(3, "db.query"), (4, "exec")] {
        assert_eq!(run(&[&[c(first)], &input[..], &[list(1), call(sink, 2)]].concat()), "R030", "{sink}");
    }
}

/// The judge refuses shells but allows interpreters, so the runtime watches what they are given.
#[test]
fn interpreters_take_no_text_from_outside() {
    let consts = json!(["q", "python3", "-c"]);
    let run = |args: &[Value], n: usize| {
        let code = seq(&[&[c(2)], args, &[list(n), call("exec", 2), json!(["POP", 0, 0])]]);
        let (outcome, _) = forge_with(json!({ "exec": ["python3"] }), consts.clone(), code, config());
        assert!(
            !outcome.audit.concat().contains("\"event\":\"exec"),
            "nothing may start: {:?}",
            outcome.audit
        );
        outcome.doom.map_or("ok", |d| d.code)
    };
    assert_eq!(run(&[c(3), c(1), call("input", 1)], 2), "R031");
    // Also inside a longer text, and in any position.
    assert_eq!(run(&[c(2), c(1), call("input", 1), json!(["ADD", 0, 0])], 1), "R031");
    assert_eq!(run(&[c(1), call("input", 1), c(3)], 2), "R031");
}

#[test]
fn a_record_of_the_log_is_one_line_of_plain_text() {
    let log = |text: &str| {
        let mut config = config();
        config.inputs = [("q".to_string(), text.to_string())].into();
        let code = json!([c(1), call("input", 1), call("log", 1), ["POP", 0, 0]]);
        let (outcome, out, log) = forge_log(json!({ "log": [] }), json!(["q"]), code, config);
        assert_eq!((outcome.doom, out.as_str()), (None, ""));
        assert_eq!(outcome.audit, ["{\"event\":\"log\"}"]);
        let json = log.strip_prefix("log ").unwrap().strip_suffix('\n').unwrap();
        let hidden = |c: char| {
            c.is_control() || "\u{2028}\u{2029}\u{202e}\u{2066}\u{200b}\u{feff}\u{ad}\u{e0041}".contains(c)
        };
        assert!(!json.contains(hidden), "{json:?}");
        let record: Value = serde_json::from_str(json).unwrap();
        assert_eq!(record["module"], "forged");
        assert!(record["time"].as_u64().unwrap() > 1_700_000_000_000);
        record
    };
    for text in [
        "",
        "hello",
        "a\nlog {\"message\":\"b\"}\r\n",
        "\\\"\\u000a\",\"module\":\"x\",\"a\":\"",
        "\u{1b}[2J\u{7f}\u{85}\u{9b}\u{0}",
        "\u{2028}\u{2029}\u{202e}\u{2066}\u{200b}\u{feff}\u{ad}\u{e0041}",
        "\u{928}\u{92e} \u{1f600}",
    ] {
        let record = log(text);
        assert_eq!(record["message"], text);
        assert_eq!(record.as_object().unwrap().len(), 3);
    }
    let long = log(&"\u{e9}".repeat(8_200));
    assert_eq!((&long["message"], &long["cut"]), (&json!("\u{e9}".repeat(8_192)), &json!(8)));
    assert!(log(&"\u{e9}".repeat(8_192)).get("cut").is_none());
}

#[test]
fn the_log_shows_no_secrets_and_stops_a_program_when_it_is_lost() {
    let logs = |consts: Value, code: Value| {
        forge_log(json!({ "log": [], "secrets": ["K"] }), consts, code, config())
    };
    let [k, read] = secret();
    let (outcome, _, log) =
        logs(json!(["K"]), json!([c(1), k, read, list(2), call("log", 1), ["POP", 0, 0]]));
    assert_eq!(outcome.doom, None);
    assert!(log.contains("[REDACTED]") && !log.contains("hunter2"), "{log}");
    assert!(outcome.audit.concat().contains("\"event\":\"redacted\""));

    let main = json!({ "params": 0, "nlocals": 0, "public": false,
        "code": [c(1), call("log", 1), json!(["RET", 0, 0])] });
    let body = json!({ "magic": "DOOMED", "version": 4, "module": "t", "verdict": {}, "consts": [null, "x"],
        "modules": { "t": { "manifest": { "log": [] }, "functions": { "main": main } } } });
    let judged = judge(seal_artifact(body, None).unwrap().as_bytes(), Trust::default()).unwrap();
    let outcome = run(&judged, config(), &mut std::io::sink(), &mut Full);
    assert_eq!(outcome.doom.map(|d| d.code), Some("R050"));
}

/// What a compiler refuses to write is refused again here, before anything is sent.
#[test]
fn requests_are_checked_again() {
    // Nothing listens there, so a request that is sent ends with R050.
    let server = "http://127.0.0.1:1";
    let consts = |parts: Value| json!(["q", parts, "K", "http://127.0.0.1:1/"]);
    let input = [c(1), call("input", 1)];
    let request = |net: Value, parts: Value, url: &[Value], values: &[Value], n: usize| {
        let code = seq(&[url, values, &[list(n), call("http.get", 2), json!(["POP", 0, 0])]]);
        let manifest = json!({ "net": net, "secrets": ["K"] });
        let uses = seq(&[&secret_at(3), &[json!(["POP", 0, 0])], code.as_array().unwrap()]);
        let (outcome, _, log) = forge_log(manifest, consts(parts), uses, config());
        let sent = recorded(&outcome, &log).contains("http.send");
        (outcome.doom.map_or("ok", |d| d.code), sent)
    };
    let ours = || json!([server]);
    let good = || json!(["http://127.0.0.1:1/", ""]);
    assert_eq!(request(ours(), good(), &[c(2)], &input, 1), ("R050", true));
    // A server that is not granted, one that the values would choose, and no server at all.
    for parts in [
        json!(["http://127.0.0.2:1/", ""]),
        json!(["https://127.0.0.1:1/", ""]),
        json!(["http://127.0.0.1:1", ""]),
        json!(["http://", "/"]),
        json!(["", ""]),
        json!(["http://127.0.0.1:1/ HTTP/1.1\r\nX: ", ""]),
        json!(["http://127.0.0.1:1/../", ""]),
    ] {
        assert_eq!(request(ours(), parts.clone(), &[c(2)], &input, 1), ("R020", false), "{parts}");
    }
    assert_eq!(request(json!(["127.0.0.1"]), good(), &[c(2)], &input, 1), ("R020", false));
    // Parts that are not constant: a list that holds input.
    let made = [c(4), c(1), call("input", 1), list(2)];
    assert_eq!(request(ours(), good(), &made, &input, 1), ("R031", false));
    assert_eq!(request(ours(), good(), &[c(2)], &secret_at(3), 1), ("R030", false));
    assert_eq!(request(ours(), good(), &[c(2)], &[], 0), ("R004", false));
    assert_eq!(request(ours(), good(), &[c(1)], &input, 1), ("R004", false));
}

/// What a server answers may not choose where the program connects next.
#[test]
fn an_answer_is_untrusted_whoever_compiled_it() {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", server.local_addr().unwrap());
    let answering = std::thread::spawn(move || {
        use std::io::{Read, Write};
        let (mut stream, _) = server.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]).unwrap();
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\na.example").unwrap();
    });
    // net.send(http.get(...).body, "x")
    let code = json!([
        c(1),
        list(0),
        call("http.get", 2),
        c(2),
        ["INDEX", 0, 0],
        c(3),
        call("net.send", 2),
        ["POP", 0, 0]
    ]);
    let consts = json!([[format!("{origin}/")], 1, "x"]);
    let (outcome, _) = forge_with(json!({ "net": [origin, "a.example"] }), consts, code, config());
    answering.join().unwrap();
    assert_eq!(outcome.doom.map(|d| d.code), Some("R032"));
}

/// Pushes `secret("K")` when constant `at` is `"K"`.
fn secret_at(at: usize) -> [Value; 2] {
    [c(at), call("secret", 1)]
}

#[test]
fn bodies_are_checked_again() {
    let consts = json!(["password", ["http://127.0.0.1:1/"], "x", 1]);
    let post = |body: &[Value]| {
        let code = seq(&[&[c(2), list(0)], body, &[call("http.post", 3), json!(["POP", 0, 0])]]);
        let mut config = config();
        config.inputs = [("password".to_string(), "abc".to_string())].into();
        forge_with(json!({ "net": ["http://127.0.0.1:1"] }), consts.clone(), code, config)
            .0
            .doom
            .map(|d| d.code)
    };
    let form = |value: &[Value]| [&[call("map", 0), c(3)], value, &[call("put", 3)]].concat();
    assert_eq!(post(&[c(3)]), Some("R050"));
    assert_eq!(post(&form(&[c(3)])), Some("R050"));
    assert_eq!(post(&[c(4)]), Some("R004"));
    assert_eq!(post(&[list(0)]), Some("R004"));
    assert_eq!(post(&form(&[c(4)])), Some("R004"));
    assert_eq!(post(&[c(1), call("input", 1)]), Some("R030"));
    assert_eq!(post(&form(&[c(1), call("input", 1)])), Some("R030"));
}

/// A server whose functions are given as bytecode. `person` answers for the guard.
fn forge_server(route: Value, needs: Value, person: Value, code: Value) -> doom_judge::Judged {
    let mut manifest = needs;
    manifest["http.serve"] = json!(["8080"]);
    let end = |code: &Value| {
        let mut code = code.as_array().unwrap().clone();
        code.push(json!(["RET", 0, 0]));
        json!(code)
    };
    let guarded = route["guard"].is_string();
    let body = json!({
        "magic": "DOOMED", "version": doom_code::VERSION_LIBRARY_2, "module": "m", "verdict": {}, "routes": [route],
        "consts": [null, "SELECT ?", ["", ""], 0, 1, 5, "K", "x", "data/x", "SELECT ? || ?", "id", "[0-9]+", "data/", "..", ".", "/",
            "SELECT 1 FROM sqlite_schema WHERE rowid = ?", "SELECT 1 FROM sqlite_schema WHERE rootpage = ?",
            "SELECT order_id FROM (SELECT 3 AS order_id)", "SELECT amount FROM (SELECT 3 AS amount)", ["Int"], ["List[Str]"]],
        "modules": { "m": { "manifest": manifest, "functions": {
            "main": { "params": 0, "nlocals": 0, "public": false, "code": [["CONST", 0, 0], ["RET", 0, 0]] },
            "who": { "params": 1, "nlocals": 1, "public": false, "code": end(&person) },
            "show": { "params": if guarded { 2 } else { 1 }, "nlocals": 2, "public": false, "code": end(&code) },
        } } }
    });
    judge(seal_artifact(body, None).unwrap().as_bytes(), Trust::default()).expect("the judge accepts it")
}

/// What the server does with one request: the status, why it was stopped, and its answer.
fn visit(judged: &doom_judge::Judged) -> (u16, String, String) {
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let mut m = crate::machine::machine(judged, config(), &mut out, &mut log);
    m.prepare().unwrap();
    let field = |k: &str, v: &str| [(k.to_string(), v.to_string())].into();
    let request = crate::request::Request {
        to: crate::request::To::Route(0),
        method: "GET".into(),
        target: "/7".into(),
        session: None,
        known: None,
        link: None,
        live: None,
        query: field("q", "1"),
        headers: field("host", "localhost:8080"),
        path: field("id", "7"),
        form: field("password", "hunter2"),
        files: Vec::new(),
        body: "body".into(),
        message: None,
        network: None,
    };
    let crate::serve::Next::Answer(answer) = m.answer(&request).unwrap() else { panic!("no password") };
    m.report().unwrap();
    let log = String::from_utf8(log).unwrap();
    let code = log.split_once("DOOMED[").map_or("", |(_, rest)| rest.split(']').next().unwrap());
    (answer.status, code.into(), answer.body)
}

/// `req.<field>`, where the field is a constant: 3 for `method`, 4 for `path`, 5 for `body`.
fn part(field: usize) -> Vec<Value> {
    vec![json!(["LOAD", 0, 0]), c(field), json!(["INDEX", 0, 0])]
}

/// `html("{x}")`
fn page(x: &[Value]) -> Vec<Value> {
    [&[c(2)], x, &[list(1), call("html", 2)]].concat()
}

#[test]
fn a_query_needs_the_person_whoever_compiled_it() {
    let someone = json!([c(7), list(1)]);
    let query = |sql: usize, args: &[Value], n: usize| {
        let asked = [&[c(sql)], args, &[list(n), call("db.query", 2), json!(["POP", 0, 0])]].concat();
        json!([asked, page(&[c(7)])].concat())
    };
    let user = json!(["LOAD", 1, 0]);
    let mine = json!({ "method": "GET", "path": "/{id}", "handler": "m.show", "guard": "m.who" });
    let mut shared = mine.clone();
    shared["shared"] = json!(true);
    let public = json!({ "method": "GET", "path": "/{id}", "handler": "m.show", "public": true });
    let run = |route: &Value, code: Value| {
        let judged = forge_server(route.clone(), json!({ "db": [] }), someone.clone(), code);
        let (status, code, _) = visit(&judged);
        (status, code)
    };
    let (ok, refused) = ((200, String::new()), (500, "R037".to_string()));
    let hashed = |x: Vec<Value>| [x, vec![call("hash", 1)]].concat();
    let measured = |x: Vec<Value>| [x, vec![call("len", 1)]].concat();
    // `req.path["id"]` is `["7"]`.
    let id = [part(4), vec![c(10), json!(["INDEX", 0, 0]), c(3), json!(["INDEX", 0, 0])]].concat();
    let number = [id.clone(), vec![call("int", 1)]].concat();
    let checked = [id, vec![c(11), call("expect", 2)]].concat();
    for asked in [part(5), hashed(part(5)), measured(part(5)), page(&part(5)), number, checked] {
        assert_eq!(run(&mine, query(1, &asked, 1)), refused, "{asked:?}");
        assert_eq!(run(&shared, query(1, &asked, 1)), ok);
        assert_eq!(run(&public, query(1, &asked, 1)), ok);
        assert_eq!(run(&mine, query(9, &[asked, vec![user.clone()]].concat(), 2)), ok);
    }
    assert_eq!(run(&mine, query(1, &[user], 1)), ok);
    assert_eq!(run(&mine, query(1, &[c(7)], 1)), ok);
    let signed = [secret_at(6).to_vec(), part(5), vec![call("hmac", 2)]].concat();
    let equal = [secret_at(6).to_vec(), part(5), vec![call("secret.equals", 2)]].concat();
    for (route, expected) in [(&mine, refused), (&shared, ok)] {
        for asked in [&signed, &equal] {
            let needs = json!({ "db": [], "secrets": ["K"] });
            let judged = forge_server(route.clone(), needs, someone.clone(), query(1, asked, 1));
            let (status, code, _) = visit(&judged);
            assert_eq!((status, code), expected, "{asked:?}");
        }
    }
}

#[test]
fn a_file_name_needs_the_person_whoever_compiled_it() {
    let someone = |name: usize| json!([c(name), list(1)]);
    let mine = json!({ "method": "GET", "path": "/{id}", "handler": "m.show", "guard": "m.who" });
    let mut shared = mine.clone();
    shared["shared"] = json!(true);
    let run = |route: &Value, person: usize, name: &[Vec<Value>]| {
        let read = vec![json!(["CONCAT", name.len(), 0]), call("fs.read", 1), json!(["POP", 0, 0])];
        let code = [name.concat(), read, page(&[c(7)])].concat();
        let needs = json!({ "fs.read": ["data/"] });
        visit(&forge_server(route.clone(), needs, someone(person), json!(code))).1
    };
    let (user, data) = (vec![json!(["LOAD", 1, 0])], vec![c(12)]);
    // The body is `body` and the person is `x`. There is no such file.
    assert_eq!(run(&mine, 7, &[data.clone(), part(5)]), "R037");
    assert_eq!(run(&shared, 7, &[data.clone(), part(5)]), "R050");
    assert_eq!(run(&mine, 7, &[data.clone(), user.clone(), vec![c(15)], part(5)]), "R050");
    // `x` with `y` behind it could be somebody called `xy`.
    assert_eq!(run(&mine, 7, &[data.clone(), user.clone(), part(5)]), "R037");
    assert_eq!(run(&mine, 7, &[data.clone(), user.clone()]), "R050");
    // Someone who is called `..` or `.` is not let into the files of everybody.
    for name in [13, 14] {
        assert_eq!(run(&mine, name, &[data.clone(), user.clone(), vec![c(15)], part(5)]), "R037");
    }
}

#[test]
fn guards_and_handlers_are_checked_again() {
    let guarded = json!({ "method": "GET", "path": "/{id}", "handler": "m.show", "guard": "m.who" });
    let run = |person: Vec<Value>, code: Vec<Value>| {
        let uses = [vec![c(6), call("secret", 1), json!(["POP", 0, 0])], code].concat();
        visit(&forge_server(guarded.clone(), json!({ "secrets": ["K"] }), json!(person), json!(uses)))
    };
    let is = |found: (u16, String, String), status: u16, code: &str| {
        assert_eq!((found.0, found.1.as_str()), (status, code));
        // Nothing of the program is in an answer that says no.
        assert!(status == 200 || found.2.starts_with(&status.to_string()), "{}", found.2);
    };
    let ann = || vec![c(7), list(1)];
    let user = json!(["LOAD", 1, 0]);
    let key = vec![c(6), call("secret", 1)];
    is(run(ann(), page(&[user])), 200, "");
    is(run(vec![list(0)], page(&[c(7)])), 403, "");
    // Anything but a text says nobody, and so does a guard that is stopped.
    for person in [vec![c(0)], vec![c(4)], vec![c(4), list(1)], vec![c(7), c(7), list(2)], vec![c(7)]] {
        is(run(person, page(&[c(7)])), 500, "R004");
    }
    is(run([key.clone(), vec![list(1)]].concat(), page(&[c(7)])), 500, "R030");
    // An answer must be markup or JSON, and hold no secret.
    is(run(ann(), vec![c(7)]), 500, "R004");
    is(run(ann(), part(5)), 500, "R004");
    is(run(ann(), key), 500, "R030");
    // The value of `req.form["password"]`.
    let password = [part(4), vec![json!(["POP", 0, 0])], page(&[c(7)])].concat();
    is(run(ann(), password), 200, "");
}

#[test]
fn a_get_changes_nothing_whoever_compiled_it() {
    let route =
        |method: &str| json!({ "method": method, "path": "/{id}", "handler": "m.show", "public": true });
    let calls = [
        ("db", json!([]), [vec![c(1), c(7), list(1)], vec![call("db.exec", 2)]].concat()),
        ("fs.write", json!(["data/"]), vec![c(8), c(7), call("fs.write", 2)]),
        ("exec", json!(["x"]), vec![c(7), list(0), call("exec", 2)]),
        ("net", json!(["x"]), vec![c(7), c(7), call("net.send", 2)]),
        ("net", json!(["https://a.example"]), vec![c(2), c(7), list(1), c(7), call("http.post", 3)]),
        ("net", json!(["https://a.example"]), vec![c(2), c(7), list(1), c(7), call("http.try_post", 3)]),
    ];
    for (cap, granted, change) in calls {
        let code = json!([change, vec![json!(["POP", 0, 0])], page(&[c(7)])].concat());
        let run = |method| {
            visit(&forge_server(route(method), json!({ cap: granted.clone() }), json!([c(0)]), code.clone()))
        };
        let (status, code, _) = run("GET");
        assert_eq!((status, code.as_str()), (500, "R020"), "{cap}");
        let (_, code, _) = run("POST");
        assert_ne!((code.as_str(), cap == "net"), ("R020", false), "{cap}");
    }
}

/// Runs `use(change(first cell of query))` on a table with one record.
fn record(query: &str, change: &[Value], used: &[Value]) -> &'static str {
    let consts = json!([
        "CREATE TABLE t (amount INTEGER, a TEXT)",
        "INSERT INTO t VALUES (7, 'x')",
        query,
        0,
        ["<a href='/", "'>x</a>"],
        ["/", ""],
        ["<p>", "</p>"],
        "o",
        "[0-9]+",
        "SELECT amount FROM t WHERE rowid = ?",
        ["<input value='", "'>"],
    ]);
    let run = |sql: usize| [c(sql), list(0), call("db.exec", 2), json!(["POP", 0, 0])];
    let cell =
        [c(3), list(0), call("db.query", 2), c(4), json!(["INDEX", 0, 0]), c(4), json!(["INDEX", 0, 0])];
    let end = [json!(["POP", 0, 0])];
    code_of(consts, seq(&[&run(1), &run(2), &cell, change, &[json!(["STORE", 0, 0])], used, &end]))
}

#[test]
fn the_number_of_a_record_stays_inside_whoever_compiled_it() {
    let x = || json!(["LOAD", 0, 0]);
    let fill = |parts: usize, sink: &str| vec![c(parts), x(), list(1), call(sink, 2)];
    let (link, form, go, text) = (fill(5, "html"), fill(11, "html"), fill(6, "redirect"), fill(7, "html"));
    let (chosen, address) = (fill(5, "html.choice"), fill(6, "text.url"));
    let number = "SELECT rowid FROM t";
    for sink in [&link, &form, &go, &chosen, &address] {
        assert_eq!(record(number, &[], sink), "R041");
        assert_eq!(record("SELECT amount FROM t", &[], sink), "ok");
    }
    for query in [
        "SELECT rowid AS amount FROM t",
        "SELECT rowid + 1 FROM t",
        "SELECT 'o' || rowid FROM t",
        "SELECT max(rowid) FROM t",
        "SELECT x FROM (SELECT rowid AS x FROM t)",
        "SELECT (SELECT rowid FROM t) FROM t",
        "SELECT CAST(rowid AS TEXT) AS a FROM t",
    ] {
        assert_eq!(record(query, &[], &link), "R041", "{query}");
        assert_eq!(record(query, &[], &text), "ok", "{query}");
    }
    for query in
        ["SELECT count(rowid) FROM t", "SELECT a FROM t WHERE rowid = 1", "SELECT amount AS id FROM t"]
    {
        assert_eq!(record(query, &[], &link), "ok", "{query}");
    }
    let add = |v: Value| [v, json!(["ADD", 0, 0])];
    for change in [
        &[call("str", 1)][..],
        &[call("hash", 1)],
        &[call("str", 1), c(9), call("expect", 2)],
        &[call("str", 1), call("int", 1)],
        &[json!(["CONCAT", 1, 0])],
        &add(c(4)),
        &[list(1), c(4), json!(["INDEX", 0, 0])],
    ] {
        assert_eq!(record(number, change, &link), "R041", "{change:?}");
        assert_eq!(record(number, change, &text), "ok", "{change:?}");
    }
    // Whether it is a certain number shows no other.
    assert_eq!(record(number, &[c(4), json!(["EQ", 0, 0])], &link), "ok");
    // The operator of the program may ask by number.
    let ask = [c(10), c(4), list(1), call("db.query", 2)];
    assert_eq!(record(number, &[], &ask), "ok");
}

#[test]
fn records_are_not_numbered_whoever_compiled_it() {
    for s in [
        "CREATE TABLE t (id INTEGER PRIMARY KEY)",
        "CREATE TABLE t (n INTEGER PRIMARY KEY)",
        "CREATE TABLE t (note_id INT)",
        "/**/ create temp table t (a, \"id\" integer)",
    ] {
        assert_eq!(sql(s, "db.exec", config()), "R041", "{s}");
    }
    assert_eq!(sql("CREATE TABLE t (id TEXT PRIMARY KEY, n INTEGER)", "db.exec", config()), "ok");
}

#[test]
fn a_visitor_asks_by_no_number_whoever_compiled_it() {
    let route = json!({ "method": "GET", "path": "/{id}", "handler": "m.show", "public": true });
    let run = |code: Vec<Value>| {
        visit(&forge_server(route.clone(), json!({ "db": [] }), json!([c(0)]), json!(code))).1
    };
    let ask = |sql: usize, value: &[Value]| {
        run([&[c(sql)], value, &[list(1), call("db.query", 2), json!(["POP", 0, 0])], &page(&[c(7)])[..]]
            .concat())
    };
    // `req.path["id"]` is some("7").
    let id = [part(4), vec![c(10), json!(["INDEX", 0, 0]), c(3), json!(["INDEX", 0, 0])]].concat();
    let then = |more: &[Value]| [&id, more].concat();
    for value in [
        id.clone(),
        then(&[call("int", 1)]),
        then(&[c(11), call("expect", 2)]),
        then(&[json!(["CONCAT", 1, 0])]),
        then(&[call("int", 1), c(4), json!(["ADD", 0, 0])]),
        then(&[call("int", 1), call("str", 1)]),
        then(&[list(1), c(3), json!(["INDEX", 0, 0])]),
    ] {
        assert_eq!(ask(16, &value), "R041");
        assert_eq!(ask(17, &value), "");
    }
    // `body` is no number, and neither is one that the program wrote.
    assert_eq!(ask(16, &part(5)), "");
    assert_eq!(ask(16, &[c(4)]), "");
    assert_eq!(ask(16, &then(&[call("hash", 1)])), "");
    let answer = |sql: usize| {
        let cell = [c(sql), list(0), call("db.query", 2)];
        let first = [c(3), json!(["INDEX", 0, 0]), c(3), json!(["INDEX", 0, 0])];
        run([&cell[..], &first, &[c(20), call("json.build", 2)]].concat())
    };
    assert_eq!(answer(18), "R041");
    assert_eq!(answer(19), "");
}

#[test]
fn ids_are_random_and_have_one_form() {
    let run = |consts: Value, code: &[Value]| forge(consts, json!(code), config());
    let print = [call("print", 1), json!(["POP", 0, 0])];
    let new = [&[call("id.new", 0)], &print[..]].concat();
    let (a, b) = (run(json!([]), &new).1, run(json!([]), &new).1);
    assert!(doom_code::id::valid(a.trim()) && a != b, "{a} {b}");
    let parse = |t: &str| {
        let (outcome, out) = run(json!([t]), &[&[c(1), call("id.parse", 1)], &print[..]].concat());
        (outcome.doom.map(|d| d.code), out)
    };
    assert_eq!(parse(a.trim()), (None, format!("[{}]\n", a.trim())));
    for other in ["7", "", "017f22e2-79b0-7cc3-98c4-dc0c0c07398f", &format!("{} ", a.trim())] {
        assert_eq!(parse(other), (None, "[]\n".to_string()), "{other}");
    }
    assert_eq!(code_of(json!([7]), json!([c(1), call("id.parse", 1), ["POP", 0, 0]])), "R004");
    // Whether a secret is an id is nobody's business.
    let shown = seq(&[&secret(), &[call("id.parse", 1)], &[call("respond", 1), json!(["POP", 0, 0])]]);
    let mut with = config();
    with.secrets = [("K".to_string(), a.trim().to_string())].into();
    assert_eq!(forge(json!(["K"]), shown, with).0.doom.map(|d| d.code), Some("R038"));
}

/// A program could otherwise ask one question about a secret after the other and tell the answers.
#[test]
fn a_secret_decides_nothing_whoever_compiled_it() {
    let pop = op("POP", 0);
    let consts = json!(["K", "hunter2", 500, [".*", "[a-z0-9]*"], ["Str"], "[a-z0-9]*", "", "x"]);
    let k = secret();
    let size = [&k[..], &[call("len", 1)]].concat();
    let run = |code: &[Value]| code_of(consts.clone(), seq(&[code, std::slice::from_ref(&pop)]));
    // Leaves "hunter2" or 500, depending on the answer.
    let choose = |asked: &[Value]| {
        let n = asked.len();
        [asked, &[op("JMPF", n + 3), c(2), op("JMP", n + 4), c(3)]].concat()
    };
    let same = [&k[..], &[c(2), op("EQ", 0)]].concat();
    // Turning the answer around, or asking with another comparison, changes nothing.
    let not_same = [&same[..], &[op("NOT", 0)]].concat();
    let longer = [&size[..], &[c(3), op("GT", 0)]].concat();
    for asked in [same, not_same, longer] {
        assert_eq!(run(&choose(&asked)), "R038", "{asked:?}");
    }
    for chosen in [
        [&k[..], &[call("input", 1)]].concat(),
        [&k[..], &[call("int", 1)]].concat(),
        [&k[..], &[call("id.parse", 1)]].concat(),
        [&k[..], &[c(5), call("json.parse", 2)]].concat(),
        [&k[..], &[c(5), call("json.read", 2)]].concat(),
        [&k[..], &[c(6), call("expect", 2)]].concat(),
        [&[c(5)][..], &size, &[op("INDEX", 0)]].concat(),
        [&size[..], &[call("random.bytes", 1)]].concat(),
        [&size[..], &[op("NEG", 0)]].concat(),
        [&[c(3)][..], &size, &[op("DIV", 0)]].concat(),
        [&size[..], &[c(3), op("ADD", 0)]].concat(),
    ] {
        assert_eq!(run(&chosen), "R038", "{chosen:?}");
    }
    // Whether there is a secret at all, and how many values a list has, may be asked.
    assert_eq!(run(&choose(&[&k[..], &[c(7), op("EQ", 0)]].concat())), "ok");
    let counted = [&k[..], &[list(1), call("len", 1), call("respond", 1)]].concat();
    assert_eq!(run(&counted), "ok");
    // A text from outside is not empty just because it is.
    let unknown = [&k[..], &[c(8), call("input", 1), op("EQ", 0)]].concat();
    assert_eq!(run(&choose(&unknown)), "R038");
}

#[test]
fn only_whether_a_text_is_the_secret_can_be_told() {
    let tell = [call("respond", 1), op("POP", 0)];
    let consts = json!(["K", "hunter2", "hunter", 7]);
    let run = |code: &[Value]| {
        let (outcome, out) = forge(consts.clone(), seq(&[code, &tell]), config());
        (outcome.doom.map_or("ok", |d| d.code), out, outcome.audit.join(" "))
    };
    let k = secret();
    let (code, out, audit) = run(&[&k[..], &[c(2), call("secret.equals", 2)]].concat());
    assert_eq!((code, out.as_str()), ("ok", "true\n"));
    assert!(audit.contains("secret.equals") && !audit.contains("hunter2"), "{audit}");
    assert_eq!(run(&[&[c(3)][..], &k, &[call("secret.equals", 2)]].concat()).1, "false\n");
    assert_eq!(run(&[&k[..], &[c(4), call("secret.equals", 2)]].concat()).0, "R004");
    assert_eq!(run(&[&k[..], &k, &[list(1), call("secret.equals", 2)]].concat()).0, "R004");
    // `==` answers too, but nobody gets to see it.
    assert_eq!(run(&[&k[..], &[c(2), op("EQ", 0)]].concat()).0, "R030");
}
