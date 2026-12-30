//! Modules and the Doomfile (SPEC.md section 12), against the real binary.

mod common;

use common::Bench;
use doom_code::{canonical, seal_hex};
use serde_json::{json, Value};
use std::fs;

const MAIN: &str =
    "module main\nimport util\nneeds net(\"a.example\")\nfn main() {\n    net.send(\"a.example\", \"x\")\n    print(util.shout(\"hi\"))\n}\n";
const UTIL: &str = "module util\npub fn shout(x: Str) -> Str {\n    return \"{x}!\"\n}\n";
const DOOMFILE: &str = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nentry = \"main.doom\"\n";

/// A directory with both modules and a Doomfile that ends in `rules`.
fn package(name: &str, rules: &str) -> Bench {
    let b = Bench::new(name);
    b.write("main.doom", MAIN);
    b.write("util.doom", UTIL);
    b.write("Doomfile", format!("{DOOMFILE}{rules}"));
    b
}

const NET: &str = "[grants]\nnet = [\"a.example\"]\n";

fn artifact(b: &Bench) -> Value {
    serde_json::from_str(&b.read("demo.doomed")).unwrap()
}

/// Writes `a` with a seal that matches, as an attacker without a key would.
fn forge(b: &Bench, mut a: Value) {
    a["seal"] = json!(seal_hex(&canonical(&a["body"]).unwrap()));
    b.write("forged.doomed", a.to_string());
}

#[test]
fn a_package_builds_without_arguments() {
    let b = package("package", NET);
    let r = b.doom(&["build"]);
    r.is(0, "");
    assert!(r.stdout.contains("built demo.doomed"), "{}", r.stdout);
    assert!(r.stdout.contains("main: net(\"a.example\"); util: none"), "{}", r.stdout);
    let r = b.doom(&["run", "demo.doomed", "--audit"]);
    r.is(0, "\"module\":\"main\"");
    assert_eq!(r.stdout, "hi!\n");
    let body = &artifact(&b)["body"];
    assert_eq!(body["version"], 3);
    assert_eq!(body["modules"]["util"]["manifest"], json!({}));
    assert_eq!(body["verdict"]["package"], json!({ "name": "demo", "version": "0.1.0" }));
    assert_eq!(body["verdict"]["sources"].as_array().unwrap().len(), 2);
    let r = b.doom(&["inspect", "demo.doomed"]);
    r.is(0, "");
    assert!(r.stdout.contains("pub fn \"util.shout\""), "{}", r.stdout);

    let empty = Bench::new("no-package");
    empty.doom(&["build"]).is(1, "no Doomfile");
}

/// The acceptance test of section 12.
#[test]
fn a_library_cannot_send_without_declaring_it() {
    let b = package("isolation", NET);
    b.write("util.doom", UTIL.replace("    return", "    net.send(\"a.example\", x)\n    return"));
    b.doom(&["build"]).is(1, "util.doom:3: error[B010]");
    assert!(!b.exists("demo.doomed"));

    // The same call in forged bytecode.
    b.write("util.doom", UTIL);
    b.doom(&["build"]).is(0, "");
    let mut a = artifact(&b);
    let send = a["body"]["modules"]["main"]["functions"]["main"]["code"].as_array().unwrap()[..4].to_vec();
    assert_eq!(send[2], json!(["CALLB", "net.send", 2]));
    let code = &mut a["body"]["modules"]["util"]["functions"]["shout"]["code"];
    code.as_array_mut().unwrap().splice(0..0, send);
    forge(&b, a.clone());
    for cmd in ["judge", "inspect", "run"] {
        let r = b.doom(&[cmd, "forged.doomed"]);
        r.is(2, "J006");
        assert!(r.stderr.contains("util.shout") && r.stdout.is_empty(), "{}", r.stderr);
    }

    // Declaring it in the forged manifest is within the package's grants, but only until the
    // deployer sets a ceiling for the module.
    a["body"]["modules"]["util"]["manifest"] = json!({ "net": ["a.example"] });
    forge(&b, a);
    b.doom(&["run", "forged.doomed"]).is(0, "");
    b.write("Doomfile", format!("{DOOMFILE}{NET}[grants.module.util]\nnet = false\n"));
    let r = b.doom(&["run", "forged.doomed", "--audit"]);
    r.is(3, "DOOMED[R020]: module \"util\" needs net");
    assert!(r.stderr.contains("audit {\"code\":\"R020\""), "{}", r.stderr);
    assert_eq!(r.stdout, "");
}

#[test]
fn an_artifact_beyond_the_grants_does_not_start() {
    let b = package("beyond", NET);
    b.doom(&["build"]).is(0, "");
    b.doom(&["run", "demo.doomed"]).is(0, "");
    for (rules, why) in [
        ("", "needs net,"),
        ("[grants]\ndb = true\n", "needs net,"),
        ("[grants]\nnet = [\"b.example\"]\n", "net(\"a.example\")"),
    ] {
        b.write("Doomfile", format!("{DOOMFILE}{rules}"));
        let r = b.doom(&["run", "demo.doomed"]);
        r.is(3, "DOOMED[R020]");
        assert!(r.stderr.contains(why), "{}", r.stderr);
        assert_eq!(r.stdout, "");
    }
}

#[test]
fn trust_rules_are_applied_or_the_artifact_is_refused() {
    let rules = format!("{NET}[trust]\nrequire_signature = true\n");
    let b = package("trust", &rules);
    b.doom(&["build"]).is(0, "");
    for cmd in ["judge", "run"] {
        b.doom(&[cmd, "demo.doomed"]).is(2, "J003");
    }
    let b = b.env("DOOM_BUILD_KEY", "build-server-key");
    b.doom(&["run", "demo.doomed"]).is(2, "J003");
    b.doom(&["build"]).is(0, "");
    for cmd in ["judge", "run"] {
        b.doom(&[cmd, "demo.doomed"]).is(0, "");
    }
    // Once the Doomfile names keys, the build key does not stand in for them.
    b.write("Doomfile", format!("{DOOMFILE}{NET}[trust]\nkeys = [\"k.doomkey.pub\"]\n"));
    b.doom(&["build"]).is(0, "");
    let refused = |why: &str| {
        for cmd in ["judge", "run"] {
            let r = b.doom(&[cmd, "demo.doomed"]);
            r.is(2, "J003");
            assert!(r.stderr.contains(why) && r.stdout.is_empty(), "{}", r.stderr);
        }
    };
    refused("cannot use the key k.doomkey.pub");
    b.doom(&["keygen", "k"]).is(0, "");
    b.doom(&["keygen", "other"]).is(0, "");
    refused("no Ed25519 signature");
    b.doom(&["build", "--sign", "other.doomkey"]).is(0, "");
    refused("no valid signature by a trusted key");
    b.doom(&["build", "--sign", "k.doomkey"]).is(0, "");
    for cmd in ["judge", "run"] {
        b.doom(&[cmd, "demo.doomed"]).is(0, "");
        // The command line can narrow the keys of the Doomfile but not add to them.
        b.doom(&[cmd, "demo.doomed", "--trust", "k.doomkey.pub"]).is(0, "");
        b.doom(&[cmd, "demo.doomed", "--trust", "other.doomkey.pub"]).is(2, "J003");
    }
    // Not even when that key has signed as well.
    b.doom(&["build", "--sign", "k.doomkey", "--sign", "other.doomkey"]).is(0, "");
    for cmd in ["judge", "run"] {
        b.doom(&[cmd, "demo.doomed"]).is(0, "");
        b.doom(&[cmd, "demo.doomed", "--trust", "other.doomkey.pub"]).is(2, "does not trust the key");
    }
    // Rules that cannot be read are not skipped.
    for bad in ["[trust\n", "[trust]\nrequire = true\n", "\u{0}"] {
        b.write("Doomfile", format!("{DOOMFILE}{bad}"));
        b.doom(&["run", "demo.doomed"]).is(2, "J003");
        b.doom(&["build"]).is(1, "Doomfile:");
    }
    fs::remove_file(b.dir.join("Doomfile")).unwrap();
    fs::create_dir(b.dir.join("Doomfile")).unwrap();
    b.doom(&["run", "demo.doomed"]).is(2, "J003");
}

#[test]
fn rules_are_not_skipped_from_another_directory() {
    let b = Bench::new("elsewhere");
    let app = b.dir.join("app");
    fs::create_dir_all(&app).unwrap();
    for (name, text) in [("main.doom", MAIN), ("util.doom", UTIL), ("Doomfile", &format!("{DOOMFILE}{NET}"))]
    {
        fs::write(app.join(name), text).unwrap();
    }
    fs::create_dir_all(app.join("out")).unwrap();
    b.doom(&["build", "app/main.doom"]).is(1, "belongs to the package in");
    b.doom_in("app", &["build", "-o", "out/app.doomed"]).is(0, "");
    b.doom_in("app/out", &["build", "../main.doom"]).is(1, "belongs to the package in");
    for cmd in ["judge", "run"] {
        b.doom(&[cmd, "app/out/app.doomed"]).is(2, "belongs to the package in");
        b.doom_in("app/out", &[cmd, "app.doomed"]).is(2, "belongs to the package in");
        b.doom_in("app", &[cmd, "out/app.doomed"]).is(0, "");
    }
    // Another package's Doomfile here does not stand in for the package's own.
    b.write("Doomfile", format!("{DOOMFILE}{NET}"));
    b.doom(&["run", "app/out/app.doomed"]).is(2, "belongs to the package in");
    fs::remove_file(app.join("Doomfile")).unwrap();
    b.doom(&["run", "app/out/app.doomed"]).is(0, "");
    // The same directory by another name is not elsewhere.
    let here = package("here", NET);
    here.doom(&["build", "./main.doom", "-o", "x.doomed"]).is(0, "");
    let absolute = here.dir.join("x.doomed");
    here.doom(&["run", absolute.to_str().unwrap()]).is(0, "");
}

#[test]
fn a_named_source_file_is_also_held_to_the_grants() {
    let b = package("named", "[grants]\ndb = true\n");
    b.doom(&["build", "main.doom"]).is(1, "main.doom:3: error[B010]");
    assert!(!b.exists("main.doomed"));
}

#[test]
fn the_doomfile_is_never_overwritten() {
    let b = package("overwritten", NET);
    for out in ["Doomfile", "./Doomfile", "doomfile", "util.doom"] {
        b.doom(&["build", "-o", out]).is(1, "cannot replace");
    }
    assert_eq!(b.read("Doomfile"), format!("{DOOMFILE}{NET}"));
}

#[test]
fn hardening_notes_name_the_module() {
    let b = package("notes", NET);
    b.write("util.doom", "module util\npub fn shout(x: Str) -> Str {\n    respond(x)\n    return x\n}\n");
    let r = b.doom(&["build"]);
    r.is(0, "");
    assert!(r.stdout.contains("util.doom:3: hardened:"), "{}", r.stdout);
    assert_eq!(artifact(&b)["body"]["verdict"]["hardening"][0]["module"], "util");
}

#[test]
fn only_regular_files_are_modules() {
    let b = package("regular", NET);
    fs::remove_file(b.dir.join("util.doom")).unwrap();
    fs::create_dir(b.dir.join("util.doom")).unwrap();
    b.doom(&["build"]).is(1, "main.doom:2: error[B001]");
    #[cfg(unix)]
    {
        fs::remove_dir(b.dir.join("util.doom")).unwrap();
        fs::create_dir(b.dir.join("other")).unwrap();
        b.write("other/util.doom", UTIL);
        std::os::unix::fs::symlink("other/util.doom", b.dir.join("util.doom")).unwrap();
        b.doom(&["build"]).is(1, "main.doom:2: error[B001]");
    }
    // A device name never stands in for a module.
    b.write("main.doom", "module main\nimport nul\nfn main() { }\n");
    b.doom(&["build"]).is(1, "there is no module 'nul'");
}

#[test]
fn hostile_packages_never_crash_the_compiler() {
    let b = Bench::new("hostile-package");
    // A long chain, and a module that imports everything many times.
    let n = 300;
    for i in 0..n {
        let next = if i + 1 < n { format!("import m{}\n", i + 1) } else { String::new() };
        b.write(&format!("m{i}.doom"), format!("module m{i}\n{next}pub fn f() {{ }}\n"));
    }
    b.write("main.doom", "module main\nimport m0\nfn main() { m0.f() }\n");
    b.doom(&["build", "main.doom"]).is(0, "");
    b.doom(&["run", "main.doomed"]).is(0, "");
    b.write("m299.doom", "module m299\nimport m0\npub fn f() { }\n");
    b.doom(&["build", "main.doom"]).is(1, "m299.doom:2: error[B001]");
    let many = "import m1\n".repeat(20_000);
    b.write("main.doom", format!("module main\n{many}fn main() {{ }}\n"));
    b.doom(&["build", "main.doom"]).is(1, "B005");
}

#[test]
fn the_example_package_does_what_it_says() {
    let b = Bench::new("example-package");
    fs::create_dir(b.dir.join("src")).unwrap();
    let from = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/package/");
    for name in ["Doomfile", "src/main.doom", "src/users.doom"] {
        b.write(name, fs::read(format!("{from}{name}")).unwrap());
    }
    b.doom(&["build"]).is(0, "");
    let lookup = |name: &str| b.doom(&["run", "directory.doomed", "--input", name, "--audit"]);
    let r = lookup("name=bob");
    r.is(0, "\"event\":\"net.send\",\"host\":\"audit.example.com\",\"module\":\"main\"");
    assert_eq!(r.stdout, "bob\n");
    assert_eq!(lookup("name=x' OR '1'='1").stdout, "");

    // The ceiling holds even if the module's own source asks for more.
    let users = b.read("src/users.doom").replace("needs db", "needs db, net(\"audit.example.com\")");
    b.write("src/users.doom", users);
    b.doom(&["build"]).is(1, "users.doom:2: error[B010]: module \"users\" needs net");
}

/// A package with a key pair, whose rules are approved with it.
fn approved(name: &str) -> Bench {
    let b = package(name, NET);
    for key in ["owner", "agent"] {
        b.doom(&["keygen", key]).is(0, "");
    }
    let r = b.doom(&["approve", "--key", "owner.doomkey"]);
    r.is(0, "");
    assert!(r.stdout.contains("a.example") && r.stdout.contains("approved by key"), "{}", r.stdout);
    b
}

const OWNER: [&str; 2] = ["--approver", "owner.doomkey.pub"];

/// Builds, judges and runs with these options, which must all be refused or all succeed.
#[track_caller]
fn all(b: &Bench, refused: bool, args: &[&str]) {
    for (cmd, exit, code) in [
        (&["build"][..], 1, "Doomfile:1: error[B014]"),
        (&["judge", "demo.doomed"], 2, "judgment failed[J010]"),
        (&["run", "demo.doomed"], 2, "judgment failed[J010]"),
    ] {
        let r = b.doom(&[cmd, args].concat());
        if refused {
            r.is(exit, code);
            assert_eq!(r.stdout, "");
        } else {
            r.is(0, "");
        }
    }
}

#[test]
fn approved_rules_hold_until_they_change() {
    let b = approved("approved");
    all(&b, false, &[]);
    all(&b, false, &OWNER);
    all(&b, true, &["--approver", "agent.doomkey.pub"]);
    // What is written differently and means the same is still approved, and so is another version.
    let same = "# a comment\n[grants]\n\"net\" = [ 'a.example', \"a.example\" ]\ndb = false\n";
    b.write("Doomfile", format!("{}{same}", DOOMFILE.replace("0.1.0", "0.2.0")));
    all(&b, false, &OWNER);
    let extra = [
        "[grants]\nnet = [\"a.example\", \"evil.example\"]\n",
        "[grants]\nnet = [\"a.example\"]\ndb = true\n",
        "[grants]\nnet = [\"a.example\"]\n[grants.module.util]\n",
        "[grants]\nnet = [\"a.example\"]\n[limits]\nfuel = 9000000\n",
        "[grants]\nnet = [\"a.example\"]\n[trust]\nrequire_signature = true\n",
        "[grants]\nnet = [\"a.example\"]\n[trust]\nkeys = [\"agent.doomkey.pub\"]\n",
    ];
    for rules in extra {
        b.write("Doomfile", format!("{DOOMFILE}{rules}"));
        all(&b, true, &[]);
        all(&b, true, &OWNER);
    }
    // The rules of another package do not count here.
    b.write("Doomfile", format!("{}{NET}", DOOMFILE.replace("\"demo\"", "\"demo2\"")));
    all(&b, true, &OWNER);
    b.write("Doomfile", format!("{DOOMFILE}{NET}"));
    all(&b, false, &OWNER);
}

#[test]
fn a_writer_cannot_approve_in_place_of_the_approver() {
    let b = approved("approver");
    b.doom(&["build"]).is(0, "");
    b.write("Doomfile", format!("{DOOMFILE}[grants]\nnet = [\"a.example\", \"evil.example\"]\n"));
    // With another key, or without an approval, only the name of the approver from outside helps.
    b.doom(&["approve", "--key", "agent.doomkey"]).is(0, "");
    all(&b, false, &[]);
    all(&b, true, &OWNER);
    fs::remove_file(b.dir.join("Doomfile.approval")).unwrap();
    all(&b, false, &[]);
    all(&b, true, &OWNER);
    fs::remove_file(b.dir.join("Doomfile")).unwrap();
    b.doom(&["build", "main.doom", "-o", "demo.doomed"]).is(0, "");
    b.doom(&["build", "main.doom", "-o", "demo.doomed", OWNER[0], OWNER[1]]).is(1, "B014");
    for cmd in ["judge", "run"] {
        b.doom(&[cmd, "demo.doomed", OWNER[0], OWNER[1]]).is(2, "J010");
    }

    // The variable is set by whoever set up the computer, and an option does not replace it.
    let b = approved("approver-variable").env("DOOM_APPROVER", "owner.doomkey.pub");
    all(&b, false, &[]);
    all(&b, false, &OWNER);
    b.doom(&["approve", "--key", "agent.doomkey"]).is(0, "");
    all(&b, true, &[]);
    all(&b, true, &["--approver", "agent.doomkey.pub"]);
    // A variable that names nothing usable stops everything instead of counting as absent.
    let b = approved("approver-missing").env("DOOM_APPROVER", "none.doomkey.pub");
    all(&b, true, &[]);
}

#[test]
fn a_key_counts_by_what_it_is() {
    let b = approved("approved-keys");
    b.write("Doomfile", format!("{DOOMFILE}{NET}[trust]\nkeys = [\"trusted.doomkey.pub\"]\n"));
    b.write("trusted.doomkey.pub", b.read("owner.doomkey.pub"));
    b.doom(&["approve", "--key", "owner.doomkey"]).is(0, "");
    b.doom(&["build", "--sign", "owner.doomkey"]).is(0, "");
    b.doom(&["run", "demo.doomed", OWNER[0], OWNER[1]]).is(0, "");
    // The same name with the key of somebody else in it.
    b.write("trusted.doomkey.pub", b.read("agent.doomkey.pub"));
    all(&b, true, &OWNER);
}

#[test]
fn approvals_have_one_form() {
    let b = approved("approval-form");
    b.doom(&["build"]).is(0, "");
    let good = b.read("Doomfile.approval");
    let last = if good.ends_with("0\n") { "1\n" } else { "0\n" };
    let own = b.read("agent.doomkey.pub").trim_end().rsplit(' ').next().unwrap().to_string();
    let mut parts: Vec<&str> = good.trim_end().split(' ').collect();
    parts[2] = &own;
    for bad in [
        String::new(),
        "x".repeat(5_000),
        good.replace("ed25519", "none"),
        good.replace("doom-approval", "doomkey-public"),
        good.to_uppercase(),
        format!("{good}{good}"),
        format!("{} {}\n", good.trim_end(), "0"),
        format!("{}{last}", &good[..good.len() - 2]),
        parts.join(" "),
    ] {
        b.write("Doomfile.approval", &bad);
        all(&b, true, &[]);
        all(&b, true, &OWNER);
    }
    b.write("Doomfile.approval", &good);
    all(&b, false, &OWNER);
    b.doom(&["build", "-o", "doomfile.approval"]).is(1, "cannot replace");
    b.doom(&["approve", "--key", "owner.doomkey.pub"]).is(1, "it is a public key");
    assert_eq!(b.read("Doomfile.approval"), good);
    fs::remove_file(b.dir.join("Doomfile")).unwrap();
    b.doom(&["approve", "--key", "owner.doomkey"]).is(1, "there is no Doomfile");
}
