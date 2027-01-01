//! Attacks on deployment by someone whose key the server trusts (SPEC.md section 13.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;
use common::{Bench, Ran};
use doom_code::{canonical, hex, key_id, seal_hex, unhex};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};
use std::fs;

const RULES: &str =
    "[server]\nkey = \"server.doomkey.pub\"\n[trust]\nkeys = [\"ann.doomkey.pub\"]\n[grants]\ndb = true\n\
    [files]\nroot = \"site\"\nlog = \"effects.log\"\n";
const HELLO: &str = "module app\nfn main() { print(\"hello\") }\n";

/// A developer in `dev`, a server in `srv`, and the package that was handed over.
fn handed_over(name: &str) -> (Bench, Value) {
    let b = Bench::new(name);
    fs::create_dir_all(b.dir.join("dev")).unwrap();
    fs::create_dir_all(b.dir.join("srv/site")).unwrap();
    b.write("dev/Doomfile", "[package]\nname = \"app\"\nversion = \"1.0.0\"\nentry = \"app.doom\"\n");
    b.write("dev/app.doom", HELLO);
    b.write("srv/Deployfile", RULES);
    b.doom_in("dev", &["keygen", "ann"]).is(0, "");
    b.doom_in("srv", &["keygen", "server"]).is(0, "");
    b.write("srv/ann.doomkey.pub", b.read("dev/ann.doomkey.pub"));
    b.doom_in("dev", &["pack", "--sign", "ann.doomkey", "-o", "../srv/app.doompack"]).is(0, "");
    let pack = serde_json::from_str(&b.read("srv/app.doompack")).unwrap();
    (b, pack)
}

fn key(b: &Bench, file: &str) -> SigningKey {
    let text = b.read(file);
    SigningKey::from_bytes(&unhex(text.trim_end().rsplit(' ').next().unwrap()).unwrap())
}

fn sign(key: &SigningKey, text: &str) -> Value {
    let id = key_id(key.verifying_key().as_bytes());
    json!([{ "alg": "ed25519", "key_id": id, "sig": hex(&key.sign(text.as_bytes()).to_bytes()) }])
}

/// Signs a changed package as the trusted developer would.
fn hand_over(b: &Bench, mut pack: Value) {
    let ann = key(b, "dev/ann.doomkey");
    let text = format!("DOOM PACKAGE 1\n{}", canonical(&pack["body"]).unwrap());
    pack["signatures"] = sign(&ann, &text);
    b.write("srv/app.doompack", canonical(&pack).unwrap());
}

/// Seals and signs a changed artifact.
fn reseal(b: &Bench, artifact: &mut Value) {
    let text = canonical(&artifact["body"]).unwrap();
    artifact["seal"] = json!(seal_hex(&text));
    artifact["signatures"] = sign(&key(b, "dev/ann.doomkey"), &text);
}

fn deploy(b: &Bench) -> Ran {
    b.doom_in("srv", &["deploy", "app.doompack", "--key", "server.doomkey"])
}

fn run(b: &Bench) -> Ran {
    b.doom_in("srv", &["run", "app.deployed"])
}

#[track_caller]
fn refused(b: &Bench, exit: i32, code: &str) {
    deploy(b).is(exit, code);
    assert!(!b.exists("srv/app.deployed"));
}

/// The artifact with another text in place of `hello`.
fn another(b: &Bench, pack: &Value) -> Value {
    let text = canonical(&pack["body"]["artifact"]).unwrap().replace("\"hello\"", "\"other\"");
    let mut artifact = serde_json::from_str(&text).unwrap();
    reseal(b, &mut artifact);
    artifact
}

#[test]
fn an_artifact_that_does_not_come_from_the_source_is_refused() {
    let (b, mut pack) = handed_over("not-from-source");
    pack["body"]["artifact"] = another(&b, &pack);
    hand_over(&b, pack);
    refused(&b, 2, "J011");
}

#[test]
fn what_runs_is_what_the_server_built() {
    let (b, mut pack) = handed_over("built-here");
    let mut artifact = another(&b, &pack);
    artifact["body"]["verdict"]["compiler"] = json!("doom/0.0.9");
    reseal(&b, &mut artifact);
    pack["body"]["artifact"] = artifact;
    hand_over(&b, pack.clone());
    let done = deploy(&b);
    done.is(0, "");
    assert!(done.stdout.contains("another version of doom"), "{}", done.stdout);
    assert_eq!(run(&b).stdout, "hello\n");
    let deployed: Value = serde_json::from_str(&b.read("srv/app.deployed")).unwrap();
    let record = &deployed["body"]["record"];
    assert_eq!(record["identical"], json!(false));
    assert_eq!(record["handed_over"]["compiler"], json!("doom/0.0.9"));
    assert_eq!(record["handed_over"]["seal"], pack["body"]["artifact"]["seal"]);
    // The developer never signed what was built here, and nobody says so.
    assert_eq!(deployed["body"]["artifact"].get("signatures"), None);
}

#[test]
fn a_flaw_that_an_older_compiler_let_through_is_refused() {
    let (b, mut pack) = handed_over("old-flaw");
    let mut artifact = pack["body"]["artifact"].clone();
    artifact["body"]["verdict"]["compiler"] = json!("doom/0.0.9");
    reseal(&b, &mut artifact);
    pack["body"]["artifact"] = artifact;
    pack["body"]["files"]["app.doom"] =
        json!("module app\nneeds db\nfn main() { let q = \"select \" + input(\"x\") db.query(q) }\n");
    hand_over(&b, pack);
    refused(&b, 1, "app.doom:3: error[B020]");
}

#[test]
fn signatures_do_not_move_from_one_kind_of_file_to_another() {
    let (b, pack) = handed_over("kinds");
    // The artifact is signed by a stranger, or by nobody, and only the package by Ann.
    let mut unsigned = pack.clone();
    unsigned["body"]["artifact"].as_object_mut().unwrap().remove("signatures");
    hand_over(&b, unsigned);
    refused(&b, 2, "J003");
    // The signature of the artifact on the package.
    let mut moved = pack.clone();
    moved["signatures"] = pack["body"]["artifact"]["signatures"].clone();
    b.write("srv/app.doompack", canonical(&moved).unwrap());
    refused(&b, 2, "J003");
    // A text without the kind before it.
    moved["signatures"] = sign(&key(&b, "dev/ann.doomkey"), &canonical(&pack["body"]).unwrap());
    b.write("srv/app.doompack", canonical(&moved).unwrap());
    refused(&b, 2, "J003");
    hand_over(&b, pack);
    deploy(&b).is(0, "");
    // Ann makes a deployed program herself.
    let mut own: Value = serde_json::from_str(&b.read("srv/app.deployed")).unwrap();
    let text = format!("DOOM DEPLOYMENT 1\n{}", canonical(&own["body"]).unwrap());
    own["signatures"] = sign(&key(&b, "dev/ann.doomkey"), &text);
    b.write("srv/app.deployed", canonical(&own).unwrap());
    run(&b).is(2, "J003");
}

#[test]
fn a_package_holds_nothing_that_the_program_does_not_use() {
    let (b, pack) = handed_over("unused");
    for name in ["b.doom", "../b.doom", "C:\\b.doom", "server.doomkey", ""] {
        let mut more = pack.clone();
        more["body"]["files"][name] = json!("module b\n");
        hand_over(&b, more);
        refused(&b, 2, "J011");
    }
    assert!(!b.exists("b.doom") && !b.exists("srv/b.doom"));
    let mut less = pack.clone();
    less["body"]["files"] = json!({});
    hand_over(&b, less);
    refused(&b, 1, "B001");
    let mut outside = pack;
    outside["body"]["doomfile"] = json!(b.read("dev/Doomfile").replace("app.doom", "../srv/app.doom"));
    hand_over(&b, outside);
    refused(&b, 1, "B001");
}

#[test]
fn hostile_packages_never_crash_the_server() {
    let (b, pack) = handed_over("hostile");
    let parts = [
        "/body/doomfile",
        "/body/files",
        "/body/files/app.doom",
        "/body/artifact",
        "/body/artifact/body",
        "/body/artifact/body/verdict",
        "/body/artifact/seal",
        "/body/magic",
        "/body/version",
        "/body",
    ];
    for part in parts {
        for value in
            [json!(null), json!([]), json!({}), json!(""), json!(-1), json!("\u{1b}[2J\n"), json!([[[]]])]
        {
            let mut changed = pack.clone();
            *changed.pointer_mut(part).unwrap() = value;
            hand_over(&b, changed);
            let r = deploy(&b);
            assert!(r.exit == 1 || r.exit == 2, "{part}: {}", r.stderr);
            assert!(!r.stderr.contains("panicked") && !r.stderr.contains('\u{1b}'), "{part}: {}", r.stderr);
            assert!(!b.exists("srv/app.deployed"));
        }
    }
    let mut more = pack.clone();
    more["body"]["note"] = json!("hello");
    hand_over(&b, more);
    refused(&b, 2, "J001");
    for part in ["doomfile", "files", "artifact", "magic", "version"] {
        let mut less = pack.clone();
        less["body"].as_object_mut().unwrap().remove(part);
        hand_over(&b, less.clone());
        refused(&b, 2, "J00");
        less["body"]["note"] = json!("hello");
        hand_over(&b, less);
        refused(&b, 2, "J00");
    }
    hand_over(&b, pack);
    let text = b.read("srv/app.doompack");
    for cut in (0..text.len()).step_by(97) {
        b.write("srv/app.doompack", &text[..cut]);
        refused(&b, 2, "J001");
    }
}

#[test]
fn a_deployed_program_changed_by_the_server_itself_is_still_checked() {
    let (b, _) = handed_over("server-key");
    deploy(&b).is(0, "");
    let good: Value = serde_json::from_str(&b.read("srv/app.deployed")).unwrap();
    let server = key(&b, "srv/server.doomkey");
    let start = |change: &dyn Fn(&mut Value)| {
        let mut changed = good.clone();
        change(&mut changed["body"]);
        let text = format!("DOOM DEPLOYMENT 1\n{}", canonical(&changed["body"]).unwrap());
        changed["signatures"] = sign(&server, &text);
        b.write("srv/app.deployed", canonical(&changed).unwrap());
        run(&b)
    };
    assert_eq!(start(&|_| ()).stdout, "hello\n");
    // The seal, the judge and the signature of the developer count as for every artifact.
    start(&|d| d["artifact"]["seal"] = json!("0")).is(2, "J00");
    start(&|d| d["artifact"]["signatures"] = json!([])).is(2, "J003");
    start(&|d| d["artifact"]["body"]["functions"]["main"]["code"] = json!([["JMP", 99, 0]])).is(2, "J00");
    start(&|d| d["controls"]["log"] = json!("other.log")).is(2, "J011");
    for value in [json!(null), json!("x"), json!([]), json!({})] {
        for part in ["record", "controls", "artifact"] {
            let r = start(&|d| d[part] = value.clone());
            assert!(
                r.exit == 2 && r.stdout.is_empty() && !r.stderr.contains("panicked"),
                "{part}: {}",
                r.stderr
            );
        }
        let r = start(&|d| d["record"]["fuel"] = value.clone());
        assert!(value.is_null() || (r.exit == 2 && r.stdout.is_empty()), "{}", r.stderr);
    }
}

#[test]
fn the_log_shows_what_a_program_did() {
    let (b, _) = handed_over("log");
    deploy(&b).is(0, "");
    assert_eq!(b.doom_in("srv", &["run", "app.deployed"]).stderr, "");
    let shown = b.doom_in("srv", &["run", "app.deployed", "--audit"]).stderr;
    assert!(shown.starts_with("audit {\"event\":\"deployment.started\""), "{shown}");
    let log = b.read("srv/effects.log");
    assert_eq!(log.lines().count(), 2, "{log}");
    for line in log.lines() {
        let (time, event) = line.split_once(' ').unwrap();
        assert!(time.parse::<u64>().unwrap() > 1_700_000_000_000 && event.starts_with("audit {"), "{line}");
    }
}

#[test]
fn the_example_server_does_what_it_says() {
    let b = Bench::new("example-server");
    fs::create_dir_all(b.dir.join("package/src")).unwrap();
    fs::create_dir_all(b.dir.join("server")).unwrap();
    let from = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/");
    for name in ["package/Doomfile", "package/src/main.doom", "package/src/users.doom", "server/Deployfile"] {
        b.write(name, fs::read(format!("{from}{name}")).unwrap());
    }
    b.doom_in("package", &["keygen", "ann"]).is(0, "");
    b.doom_in("package", &["pack", "--sign", "ann.doomkey", "-o", "../server/directory.doompack"]).is(0, "");
    b.write("server/ann.doomkey.pub", b.read("package/ann.doomkey.pub"));
    b.doom_in("server", &["keygen", "server"]).is(0, "");
    b.doom_in("server", &["deploy", "directory.doompack", "--key", "server.doomkey"]).is(0, "");
    let run = || b.doom_in("server", &["run", "directory.deployed", "--input", "name=alice"]);
    assert_eq!(run().stdout, "alice\n");
    assert!(b.read("server/effects.log").contains("\"host\":\"audit.example.com\""));
    b.write("server/Deployfile", b.read("server/Deployfile").replace("fuel = 100000", "fuel = 100001"));
    run().is(2, "J011");
}

/// A server compares what it builds with what a developer built with the same version of doom.
#[test]
fn one_version_makes_one_program() {
    const MADE: (&str, &str) = ("0.2.0", "9cb88b5801157b59e98cd382b672768b1b7a41b5abf9e500a16c4fbfd37bdd53");
    let b = Bench::new("one-version");
    let from = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/");
    let mut all = String::new();
    for name in ["hello.doom", "userlookup.doom", "guestbook.doom", "notes.doom"] {
        b.build(&fs::read_to_string(format!("{from}{name}")).unwrap().replace("\r\n", "\n"));
        let artifact: Value = serde_json::from_str(&b.read("t.doomed")).unwrap();
        all.push_str(artifact["seal"].as_str().unwrap());
    }
    let made = (env!("CARGO_PKG_VERSION"), doom_code::sha256_hex(all.as_bytes()));
    assert_eq!((made.0, made.1.as_str()), MADE, "raise the version in Cargo.toml if programs changed");
}
