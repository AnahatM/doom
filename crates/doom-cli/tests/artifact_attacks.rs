//! The artifact attacks SPEC.md section 10 requires, against the real binary.

mod common;

use common::{Bench, Ran};
use doom_code::{canonical, mac_hex, seal_hex};
use serde_json::{json, Value};

const DB: &str = r#"module t
needs db
fn main() {
    db.exec("CREATE TABLE u (name TEXT)")
    db.exec("INSERT INTO u VALUES ('alice')")
    let n = input("n")
    print(len(db.query("SELECT * FROM u WHERE name = '{n}'")))
}"#;
const KEY: &str = "build-server-key";

fn built(name: &str) -> (Bench, Value) {
    let b = Bench::new(name);
    b.build(DB);
    let artifact = serde_json::from_str(&b.read("t.doomed")).unwrap();
    (b, artifact)
}

/// Makes the seal match the body again, as an attacker without the key would.
fn reseal(a: &mut Value) {
    a["seal"] = json!(seal_hex(&canonical(&a["body"]).unwrap()));
}

fn judge(b: &Bench, a: &Value, args: &[&str]) -> Ran {
    b.write("forged.doomed", a.to_string());
    b.doom(&[&["judge", "forged.doomed"], args].concat())
}

fn main_code(a: &mut Value) -> &mut Vec<Value> {
    a["body"]["functions"]["main"]["code"].as_array_mut().unwrap()
}

#[test]
fn an_edited_artifact_is_j002() {
    let (b, mut a) = built("edited");
    judge(&b, &a, &[]).is(0, "");
    a["body"]["manifest"]["net"] = json!(["evil.example"]);
    judge(&b, &a, &[]).is(2, "J002");
    let r = b.doom(&["run", "forged.doomed"]);
    r.is(2, "J002");
    assert_eq!(r.stdout, "");
}

#[test]
fn resealed_forgeries_are_rejected() {
    type Edit = fn(&mut Value);
    let cases: [(&str, Edit); 5] = [
        ("J006", |a| {
            let code = main_code(a);
            for i in code.iter_mut().filter(|i| i[0] == "JMP" || i[0] == "JMPF") {
                i[1] = json!(i[1].as_u64().unwrap() + 4);
            }
            let call = [
                json!(["CONST", 0, 0]),
                json!(["CONST", 0, 0]),
                json!(["CALLB", "net.send", 2]),
                json!(["POP", 0, 0]),
            ];
            code.splice(0..0, call);
        }),
        ("J004", |a| main_code(a)[0] = json!(["JMP", 9999, 0])),
        ("J005", |a| main_code(a).insert(0, json!(["POP", 0, 0]))),
        ("J004", |a| main_code(a)[0] = json!(["SYSCALL", 0, 0])),
        ("J004", |a| main_code(a)[0] = json!(["LOAD", 400, 0])),
    ];
    let (b, good) = built("resealed");
    for (code, edit) in cases {
        let mut a = good.clone();
        edit(&mut a);
        reseal(&mut a);
        judge(&b, &a, &[]).is(2, code);
        b.doom(&["run", "forged.doomed"]).is(2, code);
    }
}

fn concatenated_sql() -> Value {
    let mut a = json!({ "seal": "", "body": {
        "magic": "DOOMED", "version": 1, "module": "forged", "manifest": {"db": []}, "verdict": {},
        "consts": ["CREATE TABLE u (a TEXT)", "q", "SELECT * FROM u WHERE a = '", "'", null],
        "functions": {"main": {"params": 0, "nlocals": 0, "code": [
            ["CONST", 0, 0], ["MKLIST", 0, 0], ["CALLB", "db.exec", 2], ["POP", 0, 0],
            ["CONST", 2, 0], ["CONST", 1, 0], ["CALLB", "input", 1], ["CONST", 3, 0], ["CONCAT", 3, 0],
            ["MKLIST", 0, 0], ["CALLB", "db.query", 2], ["POP", 0, 0], ["CONST", 4, 0], ["RET", 0, 0]]}},
    }});
    reseal(&mut a);
    a
}

#[test]
fn hand_written_sql_concatenation_passes_the_judge_and_is_doomed() {
    let b = Bench::new("concat");
    judge(&b, &concatenated_sql(), &[]).is(0, "");
    b.doom(&["run", "forged.doomed", "--input", "q=x' OR '1'='1"]).is(3, "DOOMED[R031]");
}

#[test]
fn required_signatures_are_enforced() {
    let b = Bench::new("signed").env("DOOM_BUILD_KEY", KEY);
    b.build(DB);
    let signed: Value = serde_json::from_str(&b.read("t.doomed")).unwrap();
    judge(&b, &signed, &["--require-signature"]).is(0, "");
    b.doom(&["run", "t.doomed", "--require-signature", "--input", "n=alice"]).is(0, "");

    let mut unsigned = signed.clone();
    unsigned.as_object_mut().unwrap().remove("signature");
    judge(&b, &unsigned, &["--require-signature"]).is(2, "J003");
    judge(&b, &concatenated_sql(), &["--require-signature"]).is(2, "J003");

    let mut edited = signed.clone();
    edited["body"]["manifest"]["net"] = json!(["evil.example"]);
    reseal(&mut edited);
    judge(&b, &edited, &["--require-signature"]).is(2, "J003");
    judge(&b, &edited, &[]).is(2, "J003");
    edited["signature"] = json!(mac_hex(b"guess", &canonical(&edited["body"]).unwrap()));
    judge(&b, &edited, &["--require-signature"]).is(2, "J003");

    let without_key = Bench::new("no-key");
    judge(&without_key, &signed, &["--require-signature"]).is(2, "J003");
    judge(&without_key, &signed, &[]).is(0, "");
}

#[test]
fn hostile_files_never_crash_the_judge() {
    let b = Bench::new("hostile");
    let deep = "[".repeat(3_000_000);
    let files: [&[u8]; 7] = [
        b"",
        b"\xff\xfe",
        b"null",
        b"{\"body\":{}}",
        b"{\"body\":{\"a\":1,\"a\":1}}",
        deep.as_bytes(),
        b"{\"body\":",
    ];
    for f in files {
        b.write("x.doomed", f);
        for cmd in ["judge", "inspect", "run"] {
            let r = b.doom(&[cmd, "x.doomed"]);
            assert_eq!(r.exit, 2);
            assert!(r.stderr.starts_with("judgment failed[J00"), "{}", r.stderr);
        }
    }
    b.doom(&["judge", "missing.doomed"]).is(2, "J001");
}

#[test]
fn inspect_shows_hostile_names_as_ascii() {
    let b = Bench::new("inspect");
    let mut a = concatenated_sql();
    a["body"]["module"] = json!("x\u{1b}[2J\u{202e}\u{9b}");
    a["body"]["verdict"] = json!({"\u{1b}k": "\u{1b}v"});
    reseal(&mut a);
    b.write("x.doomed", a.to_string());
    let r = b.doom(&["inspect", "x.doomed"]);
    r.is(0, "");
    assert!(r.stdout.bytes().all(|c| c == b'\n' || (b' '..=b'~').contains(&c)), "{}", r.stdout);
}
