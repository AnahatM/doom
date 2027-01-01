//! `doom new` and `doom check` (SPEC.md sections 2.1 and 2.6).

mod common;

use common::Bench;
use std::fs;

#[test]
fn a_new_package_is_ready() {
    let b = Bench::new("new");
    let made = b.doom(&["new", "my-app_2"]);
    made.is(0, "");
    assert!(made.stdout.contains("created my-app_2/Doomfile"), "{}", made.stdout);
    let at = |args: &[&str]| b.doom_in("my-app_2", args);
    at(&["fmt", "--check"]).is(0, "");
    let tested = at(&["test"]);
    tested.is(0, "");
    assert!(tested.stdout.contains("3 passed, 0 failed"), "{}", tested.stdout);
    at(&["check"]).is(0, "");
    assert!(!b.exists("my-app_2/my-app_2.doomed"));
    at(&["build"]).is(0, "");
    let ran = at(&["run", "my-app_2.doomed", "--input", "name=Ann"]);
    ran.is(0, "");
    assert_eq!(ran.stdout, "Hello, Ann!\n");
    // Nothing is granted until somebody writes it down.
    let main = b.read("my-app_2/src/main.doom").replace("module main\n", "module main\nneeds db\n");
    b.write("my-app_2/src/main.doom", main);
    at(&["check"]).is(1, "error[B010]");
}

/// Each kind is a program that somebody would keep: right, tidy, tested, and with what an agent has to know.
#[test]
fn every_kind_is_ready() {
    let b = Bench::new("new-kinds");
    for (kind, attack) in [
        ("--web", "test_a_script_is_only_text"),
        ("--login", "test_nobody_removes_the_notes_of_others"),
        ("--api", "test_nobody_removes_the_tasks_of_others"),
        ("--tool", "r021_no_way_out_of_the_folder"),
    ] {
        let name = format!("my{kind}");
        b.doom(&["new", &name, kind]).is(0, "");
        let at = |args: &[&str]| b.doom_in(&name, args);
        at(&["check"]).is(0, "");
        at(&["fmt", "--check"]).is(0, "");
        let tested = at(&["test"]);
        tested.is(0, "");
        assert!(tested.stdout.contains(&format!("ok      {attack}")), "{}", tested.stdout);
        at(&["review"]).is(0, "");
        at(&["build"]).is(0, "");
        for file in ["README.md", "AGENTS.md", "Doomfile", "src/main.doom"] {
            assert!(!b.read(&format!("{name}/{file}")).contains("NAME"), "{name}/{file}");
        }
        assert!(b.read(&format!("{name}/AGENTS.md")).lines().count() < 60);
        assert!(b.read(&format!("{name}/README.md")).contains(&name));
    }
    let made = b.doom_in("my--tool", &["run", "my--tool.doomed", "--input", "file=sales"]);
    made.is(0, "");
    assert!(b.read("my--tool/out/sales.md").contains("Together: 30.45"), "{}", made.stdout);
    b.doom(&["new", "two", "--web", "--api"]).is(2, "cannot be used with");
}

#[test]
fn a_new_package_replaces_nothing() {
    let b = Bench::new("new-again");
    b.doom(&["new", "app"]).is(0, "");
    b.write("app/src/main.doom", "mine");
    b.doom(&["new", "app"]).is(1, "already here");
    assert_eq!(b.read("app/src/main.doom"), "mine");
    b.write("file", "mine");
    b.doom(&["new", "file"]).is(1, "already here");
    assert_eq!(b.read("file"), "mine");
    let long = "a".repeat(65);
    for name in ["", ".", "..", "../out", "a/b", "a\\b", "C:x", "1a", "a b", "a\"b", "\u{e4}", &long] {
        b.doom(&["new", name]).is(1, "letters, digits");
    }
    let left: Vec<_> = fs::read_dir(&b.dir).unwrap().map(|f| f.unwrap().file_name()).collect();
    assert_eq!(left.len(), 2, "{left:?}");
}

#[test]
fn check_finds_what_build_finds_and_writes_nothing() {
    let b = Bench::new("check");
    b.write(
        "good.doom",
        "module good\nfn main() {\n    let x = input(\"x\")\n    respond(html(\"<p>{x}</p>\"))\n}\n",
    );
    b.write("bad.doom", "module bad\nfn main() {\n    fs.read(input(\"p\"))\n    launch()\n}\n");
    let ok = b.doom(&["check", "good.doom"]);
    ok.is(0, "");
    assert!(ok.stdout.contains("good.doom:4: hardened: html()"), "{}", ok.stdout);
    assert!(ok.stdout.contains("ok: nothing is wrong  capabilities: none"), "{}", ok.stdout);
    let findings = |command: &str| {
        let r = b.doom(&[command, "bad.doom"]);
        r.is(1, "error[B010]");
        r.stderr.lines().filter(|l| l.contains("error[")).map(String::from).collect::<Vec<_>>()
    };
    assert_eq!(findings("check"), findings("build"));
    let as_json = |file: &str| {
        let r = b.doom(&["check", "--json", file]);
        (r.exit, serde_json::from_str::<serde_json::Value>(&r.stdout).unwrap())
    };
    let (exit, good) = as_json("good.doom");
    assert_eq!((exit, &good["ok"]), (0, &true.into()));
    assert!(good.get("artifact").is_none() && good["hardened"][0]["line"] == 4, "{good}");
    let (exit, bad) = as_json("bad.doom");
    assert_eq!((exit, &bad["findings"][0]["code"]), (1, &"B010".into()));
    assert!(bad["rules"]["B010"]["example"]["right"].is_string(), "{bad}");
    b.doom(&["check"]).is(1, "no Doomfile here");
    b.doom(&["check", "missing.doom"]).is(1, "check failed");
    assert!(!b.exists("good.doomed") && !b.exists("bad.doomed"));
}

#[test]
fn check_takes_a_file_with_tests_and_runs_none() {
    let b = Bench::new("check-tests");
    b.write("a_test.doom", "module a_test\nfn test_no() -> Bool { print(\"ran\") return false }\n");
    let r = b.doom(&["check", "a_test.doom"]);
    r.is(0, "");
    assert!(!r.stdout.contains("ran"));
    b.write("a_test.doom", "module a_test\nfn test_no() -> Int { return 1 }\n");
    b.doom(&["check", "a_test.doom"]).is(1, "error[B004]");
}
