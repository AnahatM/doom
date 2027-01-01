//! Ed25519 keys, signatures and the verdict file (SPEC.md section 13), against the real binary.

mod common;

use common::{Bench, Ran};
use doom_code::{canonical, hex, key_id, seal_hex, unhex};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};
use std::fs;

const DB: &str = r#"module t
needs db
fn main() {
    db.exec("CREATE TABLE u (name TEXT)")
    db.exec("INSERT INTO u VALUES ('alice')")
    let n = input("n")
    print(len(db.query("SELECT * FROM u WHERE name = '{n}'")))
}"#;
const TRUST: [&str; 3] = ["--require-signature", "--trust", "build.doomkey.pub"];

/// A directory with two key pairs and `t.doomed`, signed with the first.
fn signed(name: &str) -> (Bench, Value) {
    let b = Bench::new(name);
    for key in ["build", "other"] {
        b.doom(&["keygen", key]).is(0, "");
    }
    b.write("t.doom", DB);
    b.doom(&["build", "t.doom", "--sign", "build.doomkey"]).is(0, "");
    let artifact = serde_json::from_str(&b.read("t.doomed")).unwrap();
    (b, artifact)
}

fn reseal(a: &mut Value) {
    a["seal"] = json!(seal_hex(&canonical(&a["body"]).unwrap()));
}

/// Seals and signs whatever `a` contains, as someone who has the private key could.
fn resign(b: &Bench, a: &mut Value) {
    reseal(a);
    let line = b.read("build.doomkey");
    let key = SigningKey::from_bytes(&unhex(line.trim_end().rsplit(' ').next().unwrap()).unwrap());
    let sig = key.sign(canonical(&a["body"]).unwrap().as_bytes()).to_bytes();
    let id = key_id(key.verifying_key().as_bytes());
    a["signatures"] = json!([{ "alg": "ed25519", "key_id": id, "sig": hex(&sig) }]);
}

fn check(b: &Bench, cmd: &str, a: &Value, args: &[&str]) -> Ran {
    b.write("forged.doomed", a.to_string());
    b.doom(&[&[cmd, "forged.doomed"], args].concat())
}

#[test]
fn a_signed_artifact_is_accepted_by_its_key_only() {
    let (b, a) = signed("accepted");
    for cmd in ["judge", "run"] {
        check(&b, cmd, &a, &TRUST).is(0, "");
        // Naming a key is enough to require its signature.
        check(&b, cmd, &a, &TRUST[1..]).is(0, "");
        check(&b, cmd, &a, &["--trust", "other.doomkey.pub", "--trust", "build.doomkey.pub"]).is(0, "");
        for args in [
            &["--trust", "other.doomkey.pub"][..],
            &["--require-signature"],
            &["--trust", "build.doomkey"],
            &["--trust", "missing.doomkey.pub"],
            &["--trust", "t.doom"],
            &["--trust", "build.doomkey.pub", "--trust", "missing.doomkey.pub"],
        ] {
            let r = check(&b, cmd, &a, args);
            r.is(2, "J003");
            assert_eq!(r.stdout, "");
        }
    }
    let secret = b.read("build.doomkey");
    let secret = secret.trim_end().rsplit(' ').next().unwrap();
    assert!(!check(&b, "judge", &a, &["--trust", "build.doomkey"]).stderr.contains(secret));
}

/// The attacks of section 10 against an artifact that must be signed.
#[test]
fn forged_artifacts_do_not_keep_their_signature() {
    let (b, good) = signed("forged");
    let mut edited = good.clone();
    edited["body"]["manifest"]["net"] = json!(["evil.example"]);
    check(&b, "judge", &edited, &TRUST).is(2, "J002");
    reseal(&mut edited);
    check(&b, "judge", &edited, &TRUST).is(2, "J003");
    // Without a trusted key the seal alone is satisfied, as in Part A.
    check(&b, "judge", &edited, &[]).is(2, "J009");
    let mut edited = good.clone();
    edited["body"]["verdict"] = json!({});
    reseal(&mut edited);
    check(&b, "judge", &edited, &TRUST).is(2, "J003");
    check(&b, "judge", &edited, &[]).is(0, "");

    let mut unsigned = good.clone();
    unsigned.as_object_mut().unwrap().remove("signatures");
    check(&b, "judge", &unsigned, &TRUST).is(2, "J003");

    // The signature of another program by the same key.
    b.write("u.doom", "module u fn main() { }");
    b.doom(&["build", "u.doom", "--sign", "build.doomkey"]).is(0, "");
    let other: Value = serde_json::from_str(&b.read("u.doomed")).unwrap();
    edited["signatures"] = other["signatures"].clone();
    check(&b, "judge", &edited, &TRUST).is(2, "J003");

    // Another key that claims the id of the trusted one.
    b.doom(&["build", "t.doom", "--sign", "other.doomkey", "-o", "o.doomed"]).is(0, "");
    let mut claimed: Value = serde_json::from_str(&b.read("o.doomed")).unwrap();
    claimed["signatures"][0]["key_id"] = good["signatures"][0]["key_id"].clone();
    check(&b, "judge", &claimed, &TRUST).is(2, "J003");
}

/// A signature says who built an artifact, not that it is sound: every other check still applies.
#[test]
fn a_trusted_signature_excuses_nothing() {
    type Edit = fn(&mut Vec<Value>);
    let edits: [(&str, Edit); 5] = [
        ("J006", |c| {
            for i in c.iter_mut().filter(|i| i[0] == "JMP" || i[0] == "JMPF") {
                i[1] = json!(i[1].as_u64().unwrap() + 4);
            }
            let call = [
                json!(["CONST", 0, 0]),
                json!(["CONST", 0, 0]),
                json!(["CALLB", "net.send", 2]),
                json!(["POP", 0, 0]),
            ];
            c.splice(0..0, call);
        }),
        ("J004", |c| c[0] = json!(["JMP", 9999, 0])),
        ("J005", |c| c.insert(0, json!(["POP", 0, 0]))),
        ("J004", |c| c[0] = json!(["SYSCALL", 0, 0])),
        ("J004", |c| c[0] = json!(["LOAD", 400, 0])),
    ];
    let (b, good) = signed("excuses");
    for (code, edit) in edits {
        let mut a = good.clone();
        edit(a["body"]["functions"]["main"]["code"].as_array_mut().unwrap());
        reseal(&mut a);
        check(&b, "judge", &a, &TRUST).is(2, "J003");
        resign(&b, &mut a);
        check(&b, "judge", &a, &TRUST).is(2, code);
        check(&b, "run", &a, &TRUST).is(2, code);
    }

    // Hand-written bytecode that concatenates input into SQL, signed with the trusted key.
    let mut a = json!({ "body": {
        "magic": "DOOMED", "version": 1, "module": "forged", "manifest": {"db": []}, "verdict": {},
        "consts": ["q", "SELECT '", "'", null],
        "functions": {"main": {"params": 0, "nlocals": 0, "code": [
            ["CONST", 1, 0], ["CONST", 0, 0], ["CALLB", "input", 1], ["CONST", 2, 0], ["CONCAT", 3, 0],
            ["MKLIST", 0, 0], ["CALLB", "db.query", 2], ["POP", 0, 0], ["CONST", 3, 0], ["RET", 0, 0]]}},
    }});
    resign(&b, &mut a);
    check(&b, "judge", &a, &TRUST).is(0, "");
    check(&b, "run", &a, &TRUST).is(3, "DOOMED[R031]");
}

#[test]
fn an_hmac_does_not_stand_in_for_a_trusted_key() {
    let (b, _) = signed("hmac");
    let b = b.env("DOOM_BUILD_KEY", "build-server-key");
    b.doom(&["build", "t.doom"]).is(0, "");
    b.doom(&["judge", "t.doomed", "--require-signature"]).is(0, "");
    b.doom(&["judge", "t.doomed", "--trust", "build.doomkey.pub"]).is(2, "J003");
    b.doom(&["build", "t.doom", "--sign", "build.doomkey", "--sign", "other.doomkey"]).is(0, "");
    let both: Value = serde_json::from_str(&b.read("t.doomed")).unwrap();
    assert!(both["signature"].is_string());
    assert_eq!(both["signatures"].as_array().unwrap().len(), 2);
    for key in ["build.doomkey.pub", "other.doomkey.pub"] {
        b.doom(&["judge", "t.doomed", "--trust", key]).is(0, "");
    }
    b.doom(&["judge", "t.doomed", "--require-signature"]).is(0, "");
}

#[test]
fn keys_are_never_overwritten_or_confused() {
    let b = Bench::new("keys");
    let r = b.doom(&["keygen", "k"]);
    r.is(0, "");
    let (private, public) = (b.read("k.doomkey"), b.read("k.doomkey.pub"));
    let secret = private.strip_prefix("doomkey-private ed25519 ").and_then(|l| l.strip_suffix('\n')).unwrap();
    assert_eq!(secret.len(), 64);
    assert!(!r.stdout.contains(secret) && !public.contains(secret));
    let shown = public.strip_prefix("doomkey-public ed25519 ").and_then(|l| l.strip_suffix('\n')).unwrap();
    assert!(r.stdout.contains(&key_id(&unhex(shown).unwrap())));

    b.doom(&["keygen", "k"]).is(1, "k.doomkey");
    fs::remove_file(b.dir.join("k.doomkey")).unwrap();
    b.doom(&["keygen", "k"]).is(1, "k.doomkey.pub");
    assert!(!b.exists("k.doomkey"), "a private key without its public half was left behind");
    assert_eq!(b.read("k.doomkey.pub"), public);
    b.write("k.doomkey", &private);
    b.doom(&["keygen", "l"]).is(0, "");
    assert_ne!(b.read("l.doomkey"), private);
    for bad in ["k.doomkey", "k.doomkey.pub", ".."] {
        b.doom(&["keygen", bad]).is(1, "error");
    }
    // An empty name does not get past the command line.
    b.doom(&["keygen", ""]).is(2, "error");
    b.doom(&["keygen", "missing/k"]).is(1, "error");

    b.write("t.doom", "module t fn main() { }");
    for (sign, why) in [
        ("k.doomkey.pub", "public key"),
        ("t.doom", "not a key file"),
        ("missing.doomkey", "cannot use the key"),
    ] {
        b.doom(&["build", "t.doom", "--sign", sign]).is(1, why);
    }
    b.doom(&["build", "t.doom", "--sign", "k.doomkey", "--sign", "k.doomkey"]).is(1, "twice");
    for out in ["k.doomkey", "k.doomkey.pub", "K.DOOMKEY", "x.verdict.json"] {
        b.doom(&["build", "t.doom", "-o", out]).is(1, "cannot replace");
    }
    assert!(!b.exists("t.doomed"));
    assert_eq!(b.read("k.doomkey"), private);
    // A checkout that changes line ends does not break a key, but nothing else is tolerated.
    b.write("k.doomkey.pub", public.replace('\n', "\r\n"));
    b.doom(&["build", "t.doom", "--sign", "k.doomkey"]).is(0, "");
    b.doom(&["judge", "t.doomed", "--trust", "k.doomkey.pub"]).is(0, "");
    for bad in [
        public.to_uppercase(),
        public.replace("ed25519", "rsa"),
        format!("{public}{public}"),
        public.replace(' ', "  "),
        public.trim_end()[..80].to_string(),
        format!("doomkey-public ed25519 01{}\n", "00".repeat(31)),
        String::new(),
        "x".repeat(5_000),
    ] {
        b.write("k.doomkey.pub", &bad);
        b.doom(&["judge", "t.doomed", "--trust", "k.doomkey.pub"]).is(2, "J003");
    }
}

#[test]
fn a_private_key_is_readable_by_its_owner_only() {
    let b = Bench::new("private");
    b.doom(&["keygen", "k"]).is(0, "");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(b.dir.join("k.doomkey")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    #[cfg(windows)]
    {
        let list = |file: &str| {
            let tool =
                std::path::Path::new(&std::env::var_os("SystemRoot").unwrap()).join("System32/icacls.exe");
            let out = std::process::Command::new(tool).arg(b.dir.join(file)).output().unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let user = std::env::var("USERNAME").unwrap().to_lowercase();
        let found = list("k.doomkey");
        assert_eq!(found.matches(":(").count(), 1, "{found}");
        assert!(found.to_lowercase().contains(&format!("\\{user}:(f)")), "{found}");
        assert!(list("k.doomkey.pub").matches(":(").count() > 1);
    }
}

/// Checks `v` against the part of JSON Schema that `verdict.schema.json` uses.
fn matches(schema: &Value, v: &Value, at: &str) -> Result<(), String> {
    let fail = |why: String| Err(format!("{at}: {why}"));
    for key in schema.as_object().unwrap().keys() {
        let known = [
            "$schema",
            "$id",
            "title",
            "description",
            "type",
            "required",
            "properties",
            "additionalProperties",
            "propertyNames",
            "items",
            "enum",
            "pattern",
            "minimum",
            "minProperties",
            "minItems",
            "maxItems",
            "uniqueItems",
            "oneOf",
        ];
        assert!(known.contains(&key.as_str()), "the test does not know the schema keyword {key}");
    }
    let alternatives = schema.get("oneOf").and_then(Value::as_array);
    if alternatives.is_some_and(|all| all.iter().filter(|s| matches(s, v, at).is_ok()).count() != 1) {
        return fail("not exactly one of the alternatives".into());
    }
    let kind = match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "integer",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    if schema.get("type").is_some_and(|t| t != kind) {
        return fail(format!("{kind} instead of {}", schema["type"]));
    }
    if schema.get("enum").is_some_and(|e| !e.as_array().unwrap().contains(v)) {
        return fail(format!("{v} is not allowed"));
    }
    if let (Some(p), Some(s)) = (schema.get("pattern"), v.as_str()) {
        if !regex::Regex::new(p.as_str().unwrap()).unwrap().is_match(s) {
            return fail(format!("{s:?} does not match {p}"));
        }
    }
    if let (Some(least), Some(n)) = (schema.get("minimum"), v.as_i64()) {
        if n < least.as_i64().unwrap() {
            return fail(format!("{n} is too small"));
        }
    }
    if let Some(items) = v.as_array() {
        if schema.get("minItems").is_some_and(|n| items.len() < n.as_u64().unwrap() as usize) {
            return fail("too few items".into());
        }
        if schema.get("maxItems").is_some_and(|n| items.len() > n.as_u64().unwrap() as usize) {
            return fail("too many items".into());
        }
        for (i, item) in items.iter().enumerate() {
            if let Some(s) = schema.get("items") {
                matches(s, item, &format!("{at}[{i}]"))?;
            }
            if schema.get("uniqueItems").is_some() && items[..i].contains(item) {
                return fail(format!("{item} is repeated"));
            }
        }
    }
    let Some(object) = v.as_object() else { return Ok(()) };
    for key in schema.get("required").and_then(Value::as_array).into_iter().flatten() {
        if !object.contains_key(key.as_str().unwrap()) {
            return fail(format!("{key} is missing"));
        }
    }
    if schema.get("minProperties").is_some_and(|n| object.len() < n.as_u64().unwrap() as usize) {
        return fail("too few entries".into());
    }
    for (key, value) in object {
        if let Some(s) = schema.get("propertyNames") {
            matches(s, &json!(key), &format!("{at} name"))?;
        }
        match (schema.get("properties").and_then(|p| p.get(key)), schema.get("additionalProperties")) {
            (Some(s), _) | (None, Some(s @ Value::Object(_))) => matches(s, value, &format!("{at}.{key}"))?,
            (None, Some(Value::Bool(false))) => return fail(format!("{key:?} is unknown")),
            _ => {}
        }
    }
    Ok(())
}

fn schema() -> Value {
    serde_json::from_str(include_str!("../../../conformance/verdict.schema.json")).unwrap()
}

#[test]
fn the_verdict_file_matches_its_schema() {
    let (b, a) = signed("verdict");
    b.doom(&["build", "t.doom", "--sign", "build.doomkey", "--verdict", "t.verdict.json"]).is(0, "");
    let read = |name: &str| -> Value { serde_json::from_str(&b.read(name)).unwrap() };
    let v = read("t.verdict.json");
    matches(&schema(), &v, "verdict").unwrap();
    assert_eq!(v["seal"], a["seal"]);
    assert_eq!(v["signatures"], a["signatures"]);
    assert_eq!(v["module"], "t");
    assert_eq!(v["manifest"], json!({ "db": [] }));
    assert_eq!(v["verdict"], a["body"]["verdict"]);
    assert_eq!(v["verdict"]["hardening"].as_array().unwrap().len(), 1);

    // Unsigned, without capabilities.
    b.write("u.doom", "module u fn main() { }");
    b.doom(&["build", "u.doom", "--verdict", "u.verdict.json"]).is(0, "");
    let v = read("u.verdict.json");
    matches(&schema(), &v, "verdict").unwrap();
    assert_eq!((&v["manifest"], &v["signatures"]), (&json!({}), &json!([])));

    // What functions promise, and whether that is known already.
    let kept = "fn f(n: Int) -> Int\n    requires n > 0\n    ensures result > 1\n{\n    return n + 1\n}\n";
    b.write("c.doom", format!("module c\n{kept}fn main() {{ print(f(int(input(\"n\")))) }}"));
    b.doom(&["build", "c.doom", "--verdict", "c.verdict.json"]).is(0, "");
    let v = read("c.verdict.json");
    matches(&schema(), &v, "verdict").unwrap();
    let contract = |kind: &str, line: u32, proved: bool| json!({ "function": "f", "kind": kind, "line": line, "proved": proved });
    assert_eq!(
        v["verdict"]["contracts"],
        json!([contract("requires", 3, false), contract("ensures", 4, true)])
    );

    // A package lists what it may do as a whole, and for each module.
    b.write(
        "app.doom",
        "module app\nimport lib\nneeds net(\"b\", \"a\")\nfn main() { net.send(\"a\", \"x\") lib.f() }",
    );
    b.write("lib.doom", "module lib\nneeds net(\"c\", \"a\"), db\npub fn f() { net.send(\"a\", \"x\") db.exec(\"DELETE FROM t\") }");
    b.write("Doomfile", "[package]\nname = \"p\"\nversion = \"1.0\"\nentry = \"app.doom\"\n[grants]\ndb = true\nnet = [\"a\", \"b\", \"c\"]\n");
    b.doom(&["build", "--verdict", "p.verdict.json"]).is(0, "");
    let v = read("p.verdict.json");
    matches(&schema(), &v, "verdict").unwrap();
    let mut held = v.clone();
    held["verdict"]["package"]["dependencies"] = json!({ "lib": "lib" });
    matches(&schema(), &held, "verdict").unwrap();
    assert_eq!(v["manifest"], json!({ "db": [], "net": ["a", "b", "c"] }));
    assert_eq!(v["modules"], json!({ "app": { "net": ["a", "b"] }, "lib": { "db": [], "net": ["a", "c"] } }));
}

/// Whoever reads the verdict of a server sees which pages are open, and to whom.
#[test]
fn the_verdict_of_a_server_matches_its_schema() {
    let b = Bench::new("server-verdict");
    b.write(
        "t.doom",
        r#"module t
needs http.serve("8080"), log
login "/login" => account, sign_in
route GET "/" public => home
route GET "/mine" login => mine
route GET "/all" login shared => mine
route GET "/api" guard(who) => mine
every "10m" => tidy
daily "03:00" => tidy
fn main() { log("start") }
fn tidy() { log("tidy") }
fn account(name: Str) -> Option[Str] { return none }
fn sign_in(form: Html) -> Html { return form }
fn who(req: Request) -> Option[Str] { return none }
fn home(req: Request) -> Html { return html("") }
fn mine(req: Request, user: Str) -> Html { return html("{user}") }
"#,
    );
    b.doom(&["build", "t.doom", "--verdict", "t.verdict.json"]).is(0, "");
    let v: Value = serde_json::from_str(&b.read("t.verdict.json")).unwrap();
    matches(&schema(), &v, "verdict").unwrap();
    let jobs = json!([{ "every": "10m", "handler": "t.tidy" }, { "daily": "03:00", "handler": "t.tidy" }]);
    assert_eq!(v["jobs"], jobs);
    let mut both = v.clone();
    both["jobs"][0]["daily"] = json!("03:00");
    assert!(matches(&schema(), &both, "verdict").is_err());
    assert_eq!(v["login"], json!({ "path": "/login", "account": "t.account", "page": "t.sign_in" }));
    let access: Vec<_> = v["routes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (&r["public"], &r["login"], &r["shared"], &r["guard"]))
        .collect();
    let (yes, no) = (&json!(true), &json!(null));
    assert_eq!(
        access,
        [(yes, no, no, no), (no, yes, no, no), (no, yes, yes, no), (no, no, no, &json!("t.who"))]
    );
    let shown = b.doom(&["inspect", "t.doomed"]);
    shown.is(0, "");
    assert!(shown.stdout.contains("login    {\"account\":\"t.account\""), "{}", shown.stdout);
    b.write(
        "u.doom",
        r#"module u
needs http.serve("8080")
tools "/mcp"
/// Says a word.
tool word guard(who) shared reads => word
/// Counts.
tool count public aside => count
route POST "/a" public aside json => a
route POST "/b" public upload => b
struct Item { name: Str }
    keeps name != ""
fn main() {}
fn who(req: Request) -> Option[Str] { return none }
fn word(user: Str) -> Str { return "x" }
fn count(items: List[Item]) -> Str { return str(len(items)) }
fn a(req: Request, item: Item) -> Json { return json(item) }
fn b(req: Request, files: Map[Upload]) -> Json { return json(len(files)) }
"#,
    );
    b.doom(&["build", "u.doom", "--verdict", "u.verdict.json"]).is(0, "");
    let v: Value = serde_json::from_str(&b.read("u.verdict.json")).unwrap();
    matches(&schema(), &v, "verdict").unwrap();
    assert_eq!(v["tools"]["list"][0]["guard"], "u.who");
    let shown = b.doom(&["inspect", "u.doomed"]);
    assert_eq!(shown.stdout.matches("\ntool     ").count(), 2, "{}", shown.stdout);
    // Every capability has its place in the schema.
    for key in
        [&schema()["properties"]["manifest"], &schema()["properties"]["modules"]["additionalProperties"]]
    {
        let names: Vec<_> = doom_code::Cap::ALL.iter().map(|c| c.name()).collect();
        assert_eq!(key["propertyNames"]["enum"], json!(names));
    }
}

#[test]
fn the_schema_refuses_what_a_pipeline_should_not_accept() {
    let (b, _) = signed("schema");
    b.doom(&["build", "t.doom", "--sign", "build.doomkey", "--verdict", "t.verdict.json"]).is(0, "");
    let good: Value = serde_json::from_str(&b.read("t.verdict.json")).unwrap();
    let edits: [fn(&mut Value); 9] = [
        |v| drop(v.as_object_mut().unwrap().remove("manifest")),
        |v| drop(v.as_object_mut().unwrap().remove("signatures")),
        |v| v["seal"] = json!("abc"),
        |v| v["manifest"]["root"] = json!([]),
        |v| v["manifest"]["db"] = json!(true),
        |v| v["extra"] = json!(1),
        |v| v["signatures"][0]["alg"] = json!("none"),
        |v| v["signatures"][0]["key_id"] = json!("x"),
        |v| v["verdict"]["hardening"][0]["line"] = json!("1"),
    ];
    for (i, edit) in edits.into_iter().enumerate() {
        let mut v = good.clone();
        edit(&mut v);
        assert!(matches(&schema(), &v, "verdict").is_err(), "edit {i}");
    }
}

#[test]
fn a_refused_build_leaves_no_verdict() {
    let b = Bench::new("no-verdict");
    b.write("t.doom", "module t fn main() { db.exec(\"DROP TABLE t\") }");
    b.doom(&["build", "t.doom", "--verdict", "t.verdict.json"]).is(1, "B010");
    b.write("t.doom", "module t fn main() { }");
    for name in ["t.json", "t.doom", "Doomfile", "verdict.json"] {
        b.doom(&["build", "t.doom", "--verdict", name]).is(1, ".verdict.json");
    }
    // The artifact cannot be written, so the verdict must not stay either.
    fs::create_dir(b.dir.join("out.doomed")).unwrap();
    b.doom(&["build", "t.doom", "-o", "out.doomed", "--verdict", "t.verdict.json"]).is(1, "cannot write");
    b.doom(&["build", "t.doom", "--verdict", "missing/t.verdict.json"]).is(1, "cannot write");
    assert!(!b.exists("t.verdict.json") && !b.exists("t.doomed"));
}
