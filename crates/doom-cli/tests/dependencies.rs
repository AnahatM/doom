//! Attacks through dependencies (SPEC.md section 12.5) that need more than a case file can say.

mod common;
use common::Bench;
use doom_code::{canonical, hex, key_id, unhex};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};
use std::fs;

const CSV: &str =
    "module csv\nneeds db\npub fn cells(s: Str) -> List[Str] {\n    db.exec(\"CREATE TABLE t (a TEXT)\")\n    return text.split(s, \",\")\n}\n";
const MAIN: &str = "module main\nimport csv\nfn main() { print(len(csv.cells(\"a,b\"))) }\n";

/// A package in `app` that uses the module `csv` of somebody else.
fn package(name: &str) -> Bench {
    let b = Bench::new(name);
    b.doom(&["new", "app"]).is(0, "");
    fs::remove_file(b.dir.join("app/src/main_test.doom")).unwrap();
    fs::create_dir(b.dir.join("csv")).unwrap();
    b.write("csv/csv.doom", CSV);
    b.write("csv/LICENSE", "MIT");
    b.write("csv/notes.txt", "not for others");
    b.write("app/src/main.doom", MAIN);
    b.write("app/Doomfile", b.read("app/Doomfile") + "db = true\n");
    b
}

#[test]
fn what_is_copied_and_what_is_said() {
    let b = package("dependency-copy");
    let before = b.read("app/Doomfile");
    let r = b.doom_in("app", &["add", "../csv"]);
    r.is(0, "");
    assert!(r.stdout.contains("it asks for: db\nit may use:  none\n"), "{}", r.stdout);
    assert_eq!(
        (b.read("app/vendor/csv/csv.doom").as_str(), b.read("app/vendor/csv/LICENSE").as_str()),
        (CSV, "MIT")
    );
    assert_eq!(fs::read_dir(b.dir.join("app/vendor")).unwrap().count(), 1);
    assert_eq!(fs::read_dir(b.dir.join("app/vendor/csv")).unwrap().count(), 2);
    assert!(b.read("app/Doomfile").starts_with(before.trim_end()));
    // Whatever stands around the entry stays, and only its own sections are replaced.
    let more = b.read("app/Doomfile") + "\n[limits] # ours\nfuel = 9_000\n";
    b.write("app/Doomfile", &more);
    b.doom_in("app", &["add", "../csv", "--replace", "--grant"]).is(0, "");
    let after = b.read("app/Doomfile");
    assert!(after.contains("[limits] # ours\nfuel = 9_000\n") && after.contains("\"db\" = true"), "{after}");
    assert_eq!(after.matches("[dependencies.csv]").count(), 1);
    b.doom_in("app", &["build", "--verdict", "v.verdict.json"]).is(0, "");
    let verdict: Value = serde_json::from_str(&b.read("app/v.verdict.json")).unwrap();
    assert_eq!(verdict["verdict"]["package"]["dependencies"], json!({ "csv": "csv" }));
    // A Doomfile that writes its entries in another way is left alone.
    let inline = format!(
        "{before}\n[dependencies]\ncsv = {{ path = \"vendor/csv\", sha256 = {{ csv = \"{}\" }} }}\n",
        "0".repeat(64)
    );
    b.write("app/Doomfile", &inline);
    b.doom_in("app", &["add", "../csv", "--replace"]).is(1, "Doomfile");
    assert_eq!(b.read("app/Doomfile"), inline);
    assert_eq!(b.read("app/vendor/csv/csv.doom"), CSV);
}

#[test]
fn ends_of_lines_do_not_count_and_everything_else_does() {
    let b = package("dependency-lines");
    b.doom_in("app", &["add", "../csv", "--grant"]).is(0, "");
    b.write("app/vendor/csv/csv.doom", CSV.replace('\n', "\r\n"));
    b.doom_in("app", &["build"]).is(0, "");
    for changed in [
        CSV.replace("a TEXT", "b TEXT"),
        CSV.replace('\n', "\n\n"),
        format!("{CSV} "),
        CSV.replace(' ', "\t"),
    ] {
        b.write("app/vendor/csv/csv.doom", changed);
        b.doom_in("app", &["build"]).is(1, "vendor/csv/csv.doom:1: error[B015]");
        b.doom_in("app", &["check"]).is(1, "B015");
    }
}

/// The developer signs a package whose dependency has another text than its Doomfile says.
#[test]
fn a_server_checks_the_digests_again() {
    let b = package("dependency-pack");
    b.doom_in("app", &["add", "../csv", "--grant"]).is(0, "");
    b.doom_in("app", &["keygen", "ann"]).is(0, "");
    b.doom_in("app", &["pack", "--sign", "ann.doomkey", "-o", "app.doompack"]).is(0, "");
    fs::create_dir_all(b.dir.join("srv/site")).unwrap();
    b.write("srv/Deployfile", "[server]\nkey = \"server.doomkey.pub\"\n[trust]\nkeys = [\"ann.doomkey.pub\"]\n[grants]\ndb = true\n[files]\nroot = \"site\"\nlog = \"effects.log\"\n");
    b.write("srv/ann.doomkey.pub", b.read("app/ann.doomkey.pub"));
    b.doom_in("srv", &["keygen", "server"]).is(0, "");
    let deploy = |b: &Bench| b.doom_in("srv", &["deploy", "app.doompack", "--key", "server.doomkey"]);

    let pack: Value = serde_json::from_str(&b.read("app/app.doompack")).unwrap();
    let hand_over = |change: &dyn Fn(&mut Value)| {
        let mut pack = pack.clone();
        change(&mut pack["body"]);
        let secret = b.read("app/ann.doomkey");
        let ann = SigningKey::from_bytes(&unhex(secret.trim_end().rsplit(' ').next().unwrap()).unwrap());
        let text = format!("DOOM PACKAGE 1\n{}", canonical(&pack["body"]).unwrap());
        let id = key_id(ann.verifying_key().as_bytes());
        pack["signatures"] =
            json!([{ "alg": "ed25519", "key_id": id, "sig": hex(&ann.sign(text.as_bytes()).to_bytes()) }]);
        b.write("srv/app.doompack", canonical(&pack).unwrap());
    };
    hand_over(&|body| body["files"]["csv.doom"] = json!(CSV.replace("a TEXT", "b TEXT")));
    deploy(&b).is(1, "vendor/csv/csv.doom:1: error[B015]");
    // Without its ceiling a dependency may do nothing.
    hand_over(&|body| {
        let rules = body["doomfile"].as_str().unwrap().replace("\"db\" = true", "");
        body["doomfile"] = json!(rules);
    });
    deploy(&b).is(1, "[dependencies.csv.grants]");
    hand_over(&|_| {});
    deploy(&b).is(0, "");
    assert_eq!(b.doom_in("srv", &["run", "app.deployed"]).stdout, "2\n");
}

#[test]
fn the_example_with_a_dependency() {
    let from = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/dependency");
    let b = Bench::new("dependency-example");
    fs::create_dir_all(b.dir.join("src")).unwrap();
    fs::create_dir_all(b.dir.join("vendor/csv")).unwrap();
    for file in ["Doomfile", "src/main.doom", "src/csv_test.doom", "vendor/csv/csv.doom"] {
        b.write(file, fs::read(from.join(file)).unwrap());
    }
    b.doom(&["test"]).is(0, "");
    b.doom(&["build"]).is(0, "");
    b.doom(&["fmt", "--check"]).is(0, "");
    b.doom(&["fmt", "--check", "vendor/csv/csv.doom"]).is(0, "");
    assert_eq!(
        b.doom(&["run", "addresses.doomed", "--input", "line=a,\"b,\"\"c\"\"\""]).stdout,
        "1: a\n2: b,\"c\"\n"
    );
}

#[test]
#[cfg(unix)]
fn a_link_is_no_module() {
    let b = package("dependency-link");
    b.doom_in("app", &["add", "../csv", "--grant"]).is(0, "");
    fs::remove_file(b.dir.join("app/vendor/csv/csv.doom")).unwrap();
    std::os::unix::fs::symlink(b.dir.join("csv/csv.doom"), b.dir.join("app/vendor/csv/csv.doom")).unwrap();
    b.doom_in("app", &["build"]).is(1, "is not a regular file");
    fs::remove_file(b.dir.join("csv/csv.doom")).unwrap();
    std::os::unix::fs::symlink("/etc/passwd", b.dir.join("csv/csv.doom")).unwrap();
    b.doom_in("app", &["add", "../csv", "--replace"]).is(1, "there is no file");
}
