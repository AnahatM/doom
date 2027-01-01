//! `doom fmt` and `doom test` (SPEC.md sections 2.4 and 2.5), against the real binary.

mod common;

use common::{Bench, Ran};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::net::TcpListener;
use std::path::Path;

/// Every program of the conformance suites and the examples: the source files of each.
fn programs() -> Vec<Vec<String>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    for file in fs::read_dir(root.join("conformance")).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        // Python writes a byte that is not text as half of a character. None is in a source file.
        let text = fs::read_to_string(path).unwrap().replace("\\udc", "\\u00");
        let suite: Value = serde_json::from_str(&text).unwrap();
        for case in suite["cases"].as_array().into_iter().flatten() {
            let mut sources: Vec<String> = case["source"].as_str().map(String::from).into_iter().collect();
            let mut files: Vec<_> = case["files"].as_object().into_iter().flatten().collect();
            // The entry comes first.
            files.sort_by_key(|(name, _)| (*name != "main.doom", name.to_string()));
            let files = files.into_iter().filter(|(name, _)| name.ends_with(".doom"));
            sources.extend(files.filter_map(|(_, text)| text.as_str()).map(String::from));
            found.push(sources);
        }
    }
    for file in fs::read_dir(root.join("examples")).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|e| e == "doom") {
            found.push(vec![fs::read_to_string(path).unwrap()]);
        }
    }
    found.retain(|sources| !sources.is_empty());
    found
}

/// What the compiler makes of these sources: the program, or the codes of what is wrong.
fn meaning(sources: &[String]) -> Result<doom_code::Program, BTreeSet<(usize, String)>> {
    let mut modules = Vec::new();
    for source in sources {
        match doom_syntax::parse(source) {
            Ok(m) => modules.push(m),
            Err(e) => return Err([(modules.len(), e.msg)].into()),
        }
    }
    match doom_check::check(&modules) {
        // The lines are other ones, and mean nothing.
        Ok(checked) => Ok(doom_code::Program {
            lines: Default::default(),
            ..doom_code::generate(&checked.package).unwrap()
        }),
        Err(found) => Err(found.into_iter().map(|f| (f.module, f.code.to_string())).collect()),
    }
}

#[test]
fn formatting_never_changes_a_program() {
    let programs = programs();
    assert!(programs.len() > 1_000, "{}", programs.len());
    let mut built = 0;
    // Bounded recursion needs more stack than a thread for tests has.
    let check = move || {
        for sources in programs {
            let Ok(formatted) =
                sources.iter().map(|s| doom_syntax::format(s)).collect::<Result<Vec<String>, _>>()
            else {
                assert!(sources.iter().any(|s| doom_syntax::parse(s).is_err()), "{sources:?}");
                continue;
            };
            for text in &formatted {
                assert_eq!(doom_syntax::format(text).as_ref(), Ok(text));
            }
            let before = meaning(&sources);
            built += usize::from(before.is_ok());
            assert_eq!(meaning(&formatted), before, "{sources:?}");
        }
        assert!(built > 250, "{built}");
    };
    std::thread::Builder::new().stack_size(64 << 20).spawn(check).unwrap().join().unwrap();
}

#[test]
fn fmt_changes_files_and_check_does_not() {
    let b = Bench::new("fmt");
    let (ugly, neat) = ("module a\r\nfn main(){print(1)}", "module a\nfn main() { print(1) }\n");
    b.write("a.doom", ugly);
    b.write("b.doom", neat);
    let r = b.doom(&["fmt", "--check"]);
    r.is(1, "");
    assert_eq!((r.stdout.as_str(), b.read("a.doom").as_str()), ("a.doom: has another layout\n", ugly));
    let r = b.doom(&["fmt"]);
    r.is(0, "");
    assert_eq!((r.stdout.as_str(), b.read("a.doom").as_str()), ("a.doom: formatted\n", neat));
    b.doom(&["fmt", "--check"]).is(0, "");
    // One file that cannot be parsed leaves all of them alone.
    b.write("a.doom", ugly);
    b.write("b.doom", "module b\nfn main( {");
    b.doom(&["fmt"]).is(1, "b.doom:2: error[B001]");
    b.doom(&["fmt", "a.doom", "b.doom"]).is(1, "nothing was formatted");
    assert_eq!(b.read("a.doom"), ugly);
    b.write("c.txt", ugly);
    b.doom(&["fmt", "c.txt"]).is(1, "c.txt is not a .doom file");
    b.doom(&["fmt", "none.doom"]).is(1, "cannot read none.doom");
    fs::create_dir(b.dir.join("d.doom")).unwrap();
    b.doom(&["fmt", "d.doom"]).is(1, "d.doom is not a regular file");
    let left = fs::read_dir(&b.dir).unwrap().count();
    assert_eq!(left, 4, "a temporary file was left behind");
}

/// Runs the tests in `t_test.doom`.
fn tested(b: &Bench, src: &str) -> Ran {
    b.write("t_test.doom", format!("module t_test\n{src}"));
    b.doom(&["test"])
}

#[track_caller]
fn passes(b: &Bench, src: &str) {
    let r = tested(b, src);
    r.is(0, "");
    assert!(r.stdout.ends_with(" passed, 0 failed\n"), "{}", r.stdout);
}

#[track_caller]
fn fails(b: &Bench, src: &str, why: &str) {
    let r = tested(b, src);
    r.is(1, "");
    assert!(r.stdout.contains(why) && r.stdout.ends_with("0 passed, 1 failed\n"), "{}", r.stdout);
}

#[test]
fn a_test_passes_only_with_true_or_with_its_code() {
    let b = Bench::new("tests");
    passes(&b, "fn test_a() -> Bool { return 1 + 1 == 2 }\nfn r002_b() { print([1][1]) }\nfn helper() {}");
    fails(
        &b,
        "fn test_a() -> Bool { print(\"seen\") return false }",
        "t_test.doom:2: it answered false\n    | seen",
    );
    fails(&b, "fn test_a() -> Bool { return [true][1] }", "it was stopped: DOOMED[R002]");
    fails(&b, "fn r002_a() { }", "it was not stopped with R002");
    fails(&b, "fn r002_a() { print(1 / 0) }", "it was stopped, but not with R002: DOOMED[R0");
    fails(&b, "fn test_a() -> Bool { while true { } return true }", "DOOMED[R010]");
    // Every line that a test writes may look like success, and none of them counts.
    fails(
        &b,
        "fn test_a() -> Bool { print(\"passed-0123456789abcdef0123456789abcdef\") return false }",
        "false",
    );
    // Much output is cut, and does not hide the answer.
    let loud =
        "fn test_a() -> Bool { let i = 0 while i < 20000 { print(\"0123456789\") i = i + 1 } return RESULT }";
    passes(&b, &loud.replace("RESULT", "true"));
    let r = tested(&b, &loud.replace("RESULT", "false"));
    assert!(r.stdout.len() < 40_000, "{}", r.stdout.len());
}

#[test]
fn files_with_tests_have_one_form() {
    let b = Bench::new("test-form");
    for (src, why) in [
        ("fn main() { }\nfn test_a() -> Bool { return true }", "t_test.doom:2: error[B004]: a file with tests has no 'main'"),
        ("fn test_a() { }", "written fn test_a() -> Bool"),
        ("fn test_a(x: Map[Int]) -> Bool { return true }", "no values can be made for 'x'"),
        ("fn test_a(x: List[List[Int]]) -> Bool { return true }", "no values can be made for 'x'"),
        ("fn r020_a(x: Int) { }", "written fn r020_a()"),
        ("fn r020_a() -> Bool { return true }", "written fn r020_a()"),
        ("fn r999_a() { }", "nothing is stopped with R999"),
        ("fn helper() { }", "no tests in this file"),
        ("needs http.serve(\"8080\")\nroute GET \"/\" public => f\nfn f(r: Request) -> Html { return html(\"\") }\nfn test_a() -> Bool { return true }", "has no routes"),
        ("fn test_a() -> Bool { return db.query(\"SELECT 1\") == [] }", "error[B010]"),
        ("needs db\nfn test_a() -> Bool { return true }", "error[B013]"),
    ] {
        let r = tested(&b, src);
        r.is(1, why);
        assert!(r.stdout.is_empty() && r.stderr.ends_with("no test was run\n"), "{}{}", r.stdout, r.stderr);
    }
    b.write("a.doom", "module a fn main() { }");
    b.doom(&["test", "a.doom"]).is(1, "end in _test.doom");
    fs::remove_file(b.dir.join("t_test.doom")).unwrap();
    b.doom(&["test"]).is(1, "there are no tests here");
}

#[test]
fn a_test_reaches_nothing_outside() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let b = Bench::new("test-outside").env("DOOM_SECRET_TOKEN", "the-real-one");
    fs::create_dir(b.dir.join("data")).unwrap();
    b.write("data/a.txt", "real");
    b.write(
        "app.doom",
        format!(
            r#"module app
needs db, fs.read("data/"), fs.write("data/"), secrets("TOKEN"), exec("doom", "hostname"), net("http://127.0.0.1:{port}"), http.serve("8080")
route GET "/" public => home
fn home(req: Request) -> Html {{ return html("") }}
pub fn load() -> Str {{ return fs.read("data/a.txt") }}
pub fn save() {{ fs.write("data/a.txt", "changed") }}
pub fn is_real(guess: Str) -> Bool {{ return secret.equals(secret("TOKEN"), guess) }}
pub fn start() {{ print(exec("hostname", [])) }}
pub fn ask() {{ print(http.get("http://127.0.0.1:{port}/").status) }}
pub fn try_to_ask() {{ match http.try_get("http://127.0.0.1:{port}/") {{ some(r) => print(r.status), none => print("none") }} }}
pub fn make() {{ db.exec("CREATE TABLE t (a TEXT)") }}
fn main() {{ make() }}
"#
        ),
    );
    passes(
        &b,
        "import app
fn r050_the_file_is_not_there() { print(app.load()) }
fn test_written_files_are_new() -> Bool { app.save() return app.load() == \"changed\" }
fn test_secrets_are_invented() -> Bool { return !app.is_real(input(\"the-real-one\")) }
fn test_secrets_exist() -> Bool { return !app.is_real(\"\") }
fn r050_no_program() { app.start() }
fn r050_no_network() { app.ask() }
fn r050_no_network_either() { app.try_to_ask() }
fn test_the_database_is_new() -> Bool { app.make() return true }
fn test_and_new_again() -> Bool { app.make() return true }
fn test_what_a_visitor_types() -> Bool { return input(\"<b>\") == \"<b>\" }",
    );
    assert_eq!(b.read("data/a.txt"), "real");
    assert!(listener.accept().is_err(), "a test connected to a server");
}

#[test]
fn tests_keep_to_the_doomfile() {
    let b = Bench::new("test-rules");
    let doomfile = "[package]\nname = \"p\"\nversion = \"1\"\nentry = \"src/main.doom\"\n";
    fs::create_dir(b.dir.join("src")).unwrap();
    b.write("src/main.doom", "module main\nfn main() { }");
    b.write(
        "src/a_test.doom",
        "module a_test\nneeds db\nfn test_a() -> Bool { return len(db.query(\"SELECT 1\")) == 1 }",
    );
    b.write("Doomfile", format!("{doomfile}[grants]\ndb = true\n[grants.module.main]\n"));
    b.doom(&["test"]).is(0, "");
    b.doom(&["test", "src/a_test.doom"]).is(0, "");
    b.doom_in("src", &["test"]).is(1, "belongs to the package");
    b.write("Doomfile", doomfile);
    b.doom(&["test"]).is(1, "a_test.doom:2: error[B010]");
    // The limit on instructions is the one of the package.
    b.write(
        "src/a_test.doom",
        "module a_test\nfn test_a() -> Bool { let i = 0 while i < 1000 { i = i + 1 } return true }",
    );
    b.doom(&["test"]).is(0, "");
    b.write("Doomfile", format!("{doomfile}[limits]\nfuel = 1000\n"));
    let r = b.doom(&["test"]);
    r.is(1, "");
    assert!(r.stdout.contains("DOOMED[R010]"), "{}", r.stdout);
    // Rules that somebody else has to approve count for tests too.
    b.doom(&["keygen", "owner"]).is(0, "");
    b.doom(&["test", "--approver", "owner.doomkey.pub"]).is(1, "Doomfile:1: error[B014]");
}

#[test]
fn a_test_with_parameters_finds_a_small_example() {
    let b = Bench::new("test-values");
    passes(&b, "fn test_a(l: List[Int], s: Str, b: Bool) -> Bool { return list.reverse(list.reverse(l)) == l && (b || !b) && len(s) >= 0 }");
    for (src, why) in [
        ("fn test_a(n: Int) -> Bool { return n < 1000 }", "it answered false\n    with n = 1000\n"),
        ("fn test_a(n: Int) -> Bool { return n > -7 }", "with n = -7\n"),
        (
            "fn test_a(n: Int) -> Bool { return n + 1 > n }",
            "DOOMED[R001]: integer overflow\n    with n = 9223372036854775807\n",
        ),
        ("fn test_a(l: List[Int]) -> Bool { return list.sort(l) == l }", "with l = [1,0]\n"),
        (
            "fn test_a(s: Str, n: Int) -> Bool { return !text.contains(s, \"\\n\") }",
            "with s = \"\\n\", n = 0\n",
        ),
        ("fn test_a(l: List[Str]) -> Bool { return len(l) < 3 }", "with l = [\"\",\"\",\"\"]\n"),
        // What is stopped counts too, and the reason stays the same while the values shrink.
        (
            "fn test_a(l: List[Int]) -> Bool { if len(l) == 0 { return true } return l[1] == l[1] }",
            "DOOMED[R002]: index out of bounds\n    with l = [0]\n",
        ),
        (
            "needs fs.read(\"data/\")\nfn test_a(s: Str) -> Bool { return fs.read(\"data/{s}\") == \"\" }",
            "it was stopped: DOOMED[",
        ),
    ] {
        // More than one example can be the smallest, so the seed is given.
        b.write("t_test.doom", format!("module t_test\n{src}"));
        let r = b.doom(&["test", "--seed", "5"]);
        r.is(1, "");
        assert!(r.stdout.contains(why), "{}", r.stdout);
    }
    // The same seed, the same values; and one test more changes nothing for the others.
    let src = "fn test_a(n: Int, s: Str) -> Bool { return n % 1000 != 77 && len(s) < 9 }";
    b.write("t_test.doom", format!("module t_test\n{src}"));
    let first = b.doom(&["test", "--seed", "11"]).stdout;
    assert!(first.contains("--seed 11"), "{first}");
    assert_eq!(first, b.doom(&["test", "--seed", "11"]).stdout);
    b.write("t_test.doom", format!("module t_test\n{src}\nfn test_b(n: Int) -> Bool {{ return true }}"));
    let both = b.doom(&["test", "--seed", "11", "--runs", "300"]).stdout;
    assert!(both.contains("with ") && both.contains("ok      test_b  (300 runs)"), "{both}");
    b.doom(&["test", "--runs", "0"]).is(2, "0 is not in");
}

/// The values are text from outside, so the rules for such text hold in a test as well.
#[test]
fn generated_values_are_not_trusted() {
    let b = Bench::new("test-labels");
    for (src, code) in [
        (
            "needs net(\"a.example\")\nfn test_a(host: Str) -> Bool { net.send(host, \"\") return true }",
            "B031",
        ),
        ("needs db\nfn test_a(q: Str) -> Bool { db.exec(q) return true }", "B020"),
        ("fn test_a(password: Str) -> Bool { respond(password) return true }", "B030"),
        ("fn test_a(password: Str) -> Bool { return password == \"x\" }", "B03"),
    ] {
        tested(&b, src).is(1, code);
    }
    passes(&b, "fn test_a(title: Str) -> Bool { respond(title) return true }");
}

#[test]
fn a_test_run_reports_to_programs() {
    let b = Bench::new("test-json");
    b.write("a_test.doom", "module a_test\nfn test_a() -> Bool { return true }\nfn test_b() -> Bool { print(\"x\") return false }");
    let r = b.doom(&["test", "--json"]);
    r.is(1, "");
    let shown: Value = serde_json::from_str(&r.stdout).unwrap();
    assert_eq!(
        (&shown["ok"], &shown["tests"][0]["ok"], &shown["tests"][0]["message"]),
        (&false.into(), &true.into(), &Value::Null)
    );
    let b_test = &shown["tests"][1];
    assert_eq!(
        (&b_test["name"], &b_test["line"], &b_test["output"]),
        (&"test_b".into(), &3.into(), &"x\n".into())
    );
    b.write("a_test.doom", "module a_test\nfn test_a(n: Int, s: Str) -> Bool { return n < 5 }");
    let shown: Value = serde_json::from_str(&b.doom(&["test", "--json", "--seed", "3"]).stdout).unwrap();
    let test = &shown["tests"][0];
    assert_eq!((&test["with"], &test["seed"]), (&serde_json::json!({ "n": 5, "s": "" }), &3.into()));
    b.write("a_test.doom", "module a_test\nfn test_a() { }");
    let r = b.doom(&["test", "--json"]);
    r.is(1, "");
    let shown: Value = serde_json::from_str(&r.stdout).unwrap();
    assert_eq!((&shown["findings"][0]["code"], r.stderr.as_str()), (&"B004".into(), ""));
}

#[test]
fn the_examples_pass_their_tests_and_have_the_usual_layout() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let b = Bench::new("examples");
    for name in ["notes.doom", "notes_test.doom"] {
        b.write(name, fs::read_to_string(root.join("examples").join(name)).unwrap());
    }
    b.doom(&["test"]).is(0, "");
    b.doom(&["fmt", "--check"]).is(0, "");
}

/// Errors end up in logs that many people can read.
#[test]
fn no_message_repeats_a_key() {
    let key = concat!("AKI", "AIOSFODNN7EXAMPLE");
    let b = Bench::new("quiet");
    for source in [
        "fn main() { print(KEY) }",
        "fn main() { print(1) KEY }",
        "fn main() { KEY.f() }",
        "fn KEY() {} fn KEY() {} fn main() {}",
        "struct KEY { a: Int } fn main() { print(KEY { b: 1 }.a) }",
        "struct S { KEY: Int } fn main() { print(S {}.KEY) }",
        "import KEY fn main() {}",
        "needs KEY fn main() {}",
        "needs exec(\"KEY\") fn main() {}",
        "needs http.serve(\"8080\") route GET \"/{KEY}/{KEY}\" public => KEY fn main() {}",
        "// KEY\nfn main() { print(\"KEY\") }",
    ] {
        b.write("a.doom", format!("module a\n{}\n", source.replace("KEY", key)));
        for command in
            [&["build", "a.doom"][..], &["build", "--json", "a.doom"], &["fmt", "--check", "a.doom"]]
        {
            let r = b.doom(command);
            assert!(!format!("{}{}", r.stdout, r.stderr).contains(key), "{source}: {}{}", r.stdout, r.stderr);
        }
        assert!(!b.exists("a.doomed"), "{source}");
    }
}

/// A model reads all of it before it writes its first line, so it is short, and its tests pass.
#[test]
fn the_language_fits_on_one_page() {
    let b = Bench::new("short");
    let shown = b.doom(&["guide", "--short"]);
    shown.is(0, "");
    let words = shown.stdout.split_whitespace().filter(|w| w.contains(char::is_alphanumeric)).count();
    assert!((1000..3000).contains(&words), "{words} words");
    assert_eq!(shown.stdout, b.doom(&["guide", "short"]).stdout);
    let tests = shown.stdout.split("```").skip(1).step_by(2).find(|t| t.contains("fn test_")).unwrap();
    b.write("shown_test.doom", tests.trim_start());
    b.doom(&["test", "shown_test.doom"]).is(0, "");
    b.doom(&["fmt", "--check", "shown_test.doom"]).is(0, "");
    let found = b.doom(&["guide", "--search", "wait for a password guess"]);
    found.is(0, "");
    assert!(found.stdout.starts_with("[doom guide "), "{:.200}", found.stdout);
    b.doom(&["guide", "--search", "xyzzy"]).is(1, "no guide says anything");
}

/// The exercises for agents can be solved, and their tests accept the solutions.
#[test]
fn the_exercises_have_solutions() {
    let b = Bench::new("exercises");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/doom/exercises");
    for exercise in ["files", "page", "accounts", "api", "contracts"] {
        for (from, name) in
            [(format!("solutions/{exercise}"), "main.doom"), (exercise.into(), "check_test.doom")]
        {
            fs::copy(root.join(from).join(name), b.dir.join(name)).unwrap();
            b.doom(&["fmt", "--check", name]).is(0, "");
        }
        b.doom(&["test", "check_test.doom"]).is(0, "");
    }
    // The last one is about contracts, and all of them are proved.
    assert!(b.doom(&["prove", "main.doom"]).stdout.contains(" 0 checked"));
}

#[test]
fn fmt_reports_to_programs() {
    let b = Bench::new("fmt-json");
    b.write("a.doom", "module a\nfn main() {}\n");
    b.write("b.doom", "module b\nfn main(){}\n");
    let json = |args: &[&str]| {
        let r = b.doom(args);
        (r.exit, serde_json::from_str::<serde_json::Value>(&r.stdout).unwrap())
    };
    let (exit, looked) = json(&["fmt", "--check", "--json"]);
    assert_eq!((exit, &looked["ok"], &looked["changed"][0]), (1, &false.into(), &"b.doom".into()));
    let (exit, done) = json(&["fmt", "--json"]);
    assert_eq!((exit, &done["ok"], &done["written"]), (0, &true.into(), &true.into()));
    assert_eq!(json(&["fmt", "--check", "--json"]).0, 0);
    b.write("b.doom", "module b fn main( {}");
    let (exit, wrong) = json(&["fmt", "--json"]);
    assert_eq!((exit, &wrong["findings"][0]["code"]), (1, &"B001".into()));
}

/// People copy what a manual shows, so its programs have to compile.
#[test]
fn the_programs_of_the_guides_compile() {
    let b = Bench::new("guides");
    b.doom(&["new", "app"]).is(0, "");
    b.doom_in("app", &["add", "ui"]).is(0, "");
    let rules =
        b.read("app/Doomfile").replace("[grants]\n", "[grants]\ndb = true\n\"http.serve\" = [\"8080\"]\n");
    b.write("app/Doomfile", rules);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut guides: Vec<_> = fs::read_dir(root.join("docs")).unwrap().map(|f| f.unwrap().path()).collect();
    guides.retain(|f| f.extension().is_some_and(|e| e == "md"));
    guides.push(root.join("README.md"));
    guides.push(root.join("skills/doom/SKILL.md"));
    let mut found = 0;
    for guide in guides {
        let text = fs::read_to_string(&guide).unwrap().replace('\r', "");
        // Every second part is a block of code. Its first line can name the language.
        let blocks = text.split("```").skip(1).step_by(2).filter_map(|t| t.split_once('\n'));
        for (_, program) in blocks {
            // The parts of the library of pages are shown as the items of a list.
            let parts = format!("module shown\nimport ui\nfn main() {{ print(len([\n{program}])) }}\n");
            let program = if program.starts_with("ui.") { &parts } else { program };
            if !program.contains("fn main()") {
                continue;
            }
            found += 1;
            // A program that uses the library of pages is a package that has it.
            let dir = if program.contains("import ui") { "app" } else { "." };
            b.write(&format!("{dir}/shown.doom"), program);
            b.doom_in(dir, &["build", "shown.doom"]).is(0, "");
            if program != parts {
                b.doom_in(dir, &["fmt", "--check", "shown.doom"]).is(0, "");
            }
        }
    }
    assert!(found >= 4, "{found}");
}
