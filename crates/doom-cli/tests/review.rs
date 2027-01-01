//! `doom review` (SPEC.md section 2.10): what a person sees, and that nothing becomes wider in silence.

mod common;

use common::Bench;
use serde_json::Value;

const APP: &str = r#"module app
needs db, http.serve("8080"), net("https://a.org"), secrets("KEY")

route GET "/" public => home
route GET "/mine" guard(who) => mine
route POST "/mine" guard(who) => add

struct Row { a: Str }

fn main() { db.exec("CREATE TABLE IF NOT EXISTS t (owner TEXT, a TEXT)") }

fn home(req: Request) -> Html { return html("<p>Hello</p>") }

fn token(text: Str) -> Str { return hmac(secret("KEY"), text) }

fn who(req: Request) -> Option[Str] {
    let given = match req.headers["authorization"] { some(t) => t, none => "" }
    if token(given) == "x" { return some("ann") }
    return none
}

fn mine(req: Request, user: Str) -> Json {
    return json(db.query[Row]("SELECT a FROM t WHERE owner = {user}"))
}

fn half(n: Int) -> Int
    requires n >= 0 && n < 100
    ensures result <= n
{
    return n / 2
}

const MOST = 9

struct Span { from: Int, to: Int }
    keeps from <= to
    keeps to < MOST

fn even(n: Int) -> Bool { return n % 2 == 0 }

fn total(l: List[Int], span: Span) -> Int
    requires even(len(l))
{
    let sum = 0
    for n in l
        invariant sum >= 0
    {
        check span.to != 7
        if n > 0 && n < 9 && sum < 99 { sum = sum + n }
    }
    return sum
}

fn add(req: Request, user: Str) -> Answer {
    let given = match req.form["n"] { some(t) => t, none => "" }
    let word = expect(given, "[a-z]+")
    let size = half(int(given))
    let status = http.get("https://a.org/size/{size}").status
    db.exec("INSERT INTO t VALUES ({user}, {word})")
    log_it(status)
    return redirect("/mine")
}

fn log_it(status: Int) { print(status) }
"#;

fn compared(b: &Bench, old: &str, new: &str) -> (i32, Value) {
    b.write("old.doom", old);
    b.write("new.doom", new);
    let r = b.doom(&["review", "old.doom", "new.doom", "--json"]);
    (r.exit, serde_json::from_str(&r.stdout).unwrap_or_else(|_| panic!("{}{}", r.stdout, r.stderr)))
}

#[track_caller]
fn wider(b: &Bench, from: &str, to: &str, kind: &str, says: &str) {
    let mut new = APP.replacen(from, to, 1);
    assert_ne!(new, APP, "{from}");
    // What a module may use it has to use, and a route needs its functions.
    for (sign, call) in
        [("needs db, log", "log(\"x\")"), ("b.org", "print(http.get(\"https://b.org/\").status)")]
    {
        if to.contains(sign) {
            new = new.replace("{ print(status) }", &format!("{{ {call} }}"));
        }
    }
    if to.contains("guard(other)") {
        new += "\nfn other(req: Request) -> Option[Str] { return some(\"ann\") }\n";
    }
    let (exit, found) = compared(b, APP, &new);
    assert_eq!((exit, &found["ok"], &found["wider"]), (4, &false.into(), &true.into()), "{to}: {found}");
    let all = found["changes"].as_array().unwrap();
    let here =
        |c: &&Value| c["wider"] == true && c["kind"] == kind && c["what"].as_str().unwrap().contains(says);
    assert!(all.iter().any(|c| here(&c)), "{to}: {found}");
}

/// The other way around, nothing may be marked.
#[track_caller]
fn narrower(b: &Bench, from: &str, to: &str) {
    let new = APP.replacen(from, to, 1);
    assert_ne!(new, APP, "{from}");
    let (exit, found) = compared(b, APP, &new);
    assert_eq!((exit, &found["ok"]), (0, &true.into()), "{to}: {found}");
    assert!(!found["changes"].as_array().unwrap().is_empty(), "{to}: {found}");
}

#[test]
fn everything_that_becomes_wider_is_marked() {
    let b = Bench::new("review-wider");
    let route = "route GET \"/mine\" guard(who) => mine\n";
    wider(
        &b,
        route,
        &format!("{route}route GET \"/new\" public => home\n"),
        "page",
        "GET /new is new and open to everyone",
    );
    wider(&b, "\"/mine\" guard(who) => mine", "\"/mine\" guard(who) shared => mine", "page", "is now shared");
    wider(
        &b,
        "\"/mine\" guard(who) => mine",
        "\"/mine\" guard(other) => mine",
        "page",
        "somebody else decides",
    );
    wider(
        &b,
        "return some(\"ann\")",
        "return some(\"bob\")",
        "page",
        "who(), which decides who may open pages",
    );
    // Also in a function that the guard calls.
    wider(
        &b,
        "hmac(secret(\"KEY\"), text)",
        "hmac(secret(\"KEY\"), \"x\" + text)",
        "page",
        "who(), which decides",
    );
    wider(&b, "needs db,", "needs db, log,", "permission", "app may now use log, in log_it");
    wider(
        &b,
        "net(\"https://a.org\")",
        "net(\"https://a.org\", \"https://b.org\")",
        "permission",
        "net(\"https://b.org\")",
    );
    wider(&b, "[a-z]+", "[a-z0-9]+", "expect", "takes [a-z0-9]+ now, before [a-z]+");
    wider(&b, "print(status)", "print(expect(input(\"x\"), \"[a-z]+\"))", "expect", "in one more place");
    wider(&b, "    ensures result <= n\n", "", "contract", "half() lost a promise, ensures");
    wider(&b, "requires n >= 0 && n < 100", "requires n >= 0", "contract", "half() lost a promise, requires");
    for (from, to, says) in [
        ("    keeps from <= to\n", "", "app.Span lost a promise, keeps: from <= to"),
        ("keeps from <= to", "keeps from <= to + 1", "keeps: from <= to; now it says from <= to + 1"),
        ("MOST = 9", "MOST = 99", "to < MOST, where MOST = 9; now it says to < MOST, where MOST = 99"),
        ("n % 2 == 0", "n % 2 >= 0", "a promise of app.total() means something else now, requires"),
        ("        invariant sum >= 0\n", "", "app.total() lost a promise, invariant: sum >= 0"),
        (
            "check span.to != 7",
            "check span.to != 6",
            "app.total() lost a promise, check: span.to != 7; now it",
        ),
        (
            "even(len(l))\n",
            "even(len(l))\n    requires len(l) > 0\n",
            "asks for more than before, requires: len(l)",
        ),
        ("== 0 }", "== 0 && \"b\" != \"a\" }", "a promise of app.total() means something else now, requires"),
        ("(status: Int)", "(status: Int) requires status > 0", "app.log_it() asks for more than before"),
    ] {
        wider(&b, from, to, "contract", says);
    }
}

/// A script in a page is something new, although nobody but Doom writes it.
#[test]
fn live_pages_are_seen() {
    let b = Bench::new("review-live");
    let old = "module a\nneeds http.serve(\"8080\")\nroute GET \"/\" public => home\nfn main() {}\nfn home(req: Request) -> Html { return html(\"hi\") }\n";
    let with = |live: &str| old.replace("public =>", &format!("public {live} =>"));
    for (before, after, wider, says) in [
        (
            old.to_string(),
            with("live"),
            true,
            "GET / is live: the script of Doom changes it after a link or a form",
        ),
        (old.to_string(), with("live \"10s\""), true, "also by itself every 10s"),
        (with("live"), with("live \"1m\""), false, "also by itself every 1m"),
        (with("live"), old.to_string(), false, "GET / loads as a whole"),
    ] {
        let (exit, found) = compared(&b, &before, &after);
        assert_eq!(exit, if wider { 4 } else { 0 }, "{found}");
        assert!(found["changes"][0]["what"].as_str().is_some_and(|w| w.contains(says)), "{found}");
    }
    b.write("a.doom", with("live \"90s\""));
    let shown = b.doom(&["review", "a.doom"]).stdout;
    assert!(shown.contains("GET /  everyone, live every 90s"), "{shown}");
    b.doom(&["build", "a.doom", "--verdict", "a.verdict.json"]).is(0, "");
    let found: Value = serde_json::from_str(&b.doom(&["review", "--json", "a.doomed"]).stdout).unwrap();
    assert_eq!(found["pages"][0]["live"], "90s");
    let verdict: Value = serde_json::from_str(&b.read("a.verdict.json")).unwrap();
    assert_eq!(verdict["routes"][0]["live"], "90s");
}

/// Nobody asks for what a job does, so nobody would notice a new one.
#[test]
fn jobs_are_seen() {
    let b = Bench::new("review-jobs");
    let with = |jobs: &str| {
        APP.replace(
            "struct Row",
            &format!("{jobs}\nfn tidy() {{ db.exec(\"DELETE FROM t\") }}\nfn more() {{ }}\nstruct Row"),
        )
    };
    let old = with("every \"10m\" => tidy");
    for (jobs, wider, says) in [
        ("every \"10m\" => tidy\nevery \"10m\" => more", true, "more() is new and runs every 10m"),
        ("every \"9m\" => tidy", true, "tidy() runs every 9m, before every 10m"),
        ("every \"1h\" => tidy", false, "tidy() runs every 1h, before every 10m"),
        ("daily \"03:00\" => tidy", true, "tidy() runs daily 03:00, before every 10m"),
        ("every \"10m\" => more", true, "more() is new and runs every 10m"),
        ("", false, "tidy() no longer runs every 10m"),
    ] {
        let (exit, found) = compared(&b, &old, &with(jobs));
        assert_eq!(exit, if wider { 4 } else { 0 }, "{jobs}: {found}");
        let changes = found["changes"].as_array().unwrap();
        let named = |c: &&Value| c["kind"] == "job" && c["what"].as_str().is_some_and(|w| w.contains(says));
        assert_eq!(changes.iter().find(named).map(|c| c["wider"] == wider), Some(true), "{says}: {found}");
    }
    // The same time in another form is the same time.
    let (exit, found) = compared(&b, &old, &with("every \"600s\" => tidy"));
    assert!(exit == 0 && found["changes"].as_array().unwrap().is_empty(), "{found}");
    b.write("a.doom", &old);
    let shown = b.doom(&["review", "a.doom"]).stdout;
    assert!(shown.contains("every 10m  tidy()  (a.doom:"), "{shown}");
    b.doom(&["build", "a.doom"]).is(0, "");
    let found: Value = serde_json::from_str(&b.doom(&["review", "--json", "a.doomed"]).stdout).unwrap();
    assert_eq!(found["jobs"], serde_json::json!([{ "every": "10m", "handler": "tidy" }]));
}

/// A text in a contract could be a key, so a review says only that it is another one.
#[test]
fn a_text_in_a_contract_is_not_shown() {
    let b = Bench::new("review-text");
    let with = |text: &str| APP.replace("check span.to != 7", &format!("check str(span.to) != \"{text}\""));
    let (exit, found) = compared(&b, &with("blue-one"), &with("green-two"));
    let shown = found.to_string();
    assert!(exit == 4 && shown.contains("now it says another text"), "{shown}");
    assert!(!shown.contains("blue") && !shown.contains("green"), "{shown}");
}

/// An artifact has no text, but its bytecode shows how much is checked.
#[test]
fn artifacts_show_contracts_that_are_gone() {
    let b = Bench::new("review-built");
    let built = |name: &str, src: &str| {
        b.write(&format!("{name}.doom"), src);
        b.doom(&["build", &format!("{name}.doom")]).is(0, "");
    };
    built("old", APP);
    let same = b.doom(&["review", "old.doom", "old.doomed"]);
    assert!(same.exit == 0 && !same.stdout.contains("contract"), "{}", same.stdout);
    for (from, to, says) in [
        ("        invariant sum >= 0\n", "", "app.total() lost a promise, one that it checks on the way"),
        ("        check span.to != 7\n", "", "app.total() lost a promise, one that it checks on the way"),
        ("(status: Int)", "(status: Int) requires status > 0", "app.log_it() asks for more than before"),
    ] {
        built("new", &APP.replacen(from, to, 1));
        for old in ["old.doom", "old.doomed"] {
            let r = b.doom(&["review", old, "new.doomed"]);
            assert!(r.exit == 4 && r.stdout.contains(says), "{old}: {}", r.stdout);
        }
    }
}

#[test]
fn less_is_no_alarm() {
    let b = Bench::new("review-less");
    narrower(&b, "[a-z]+", "[a-f]+");
    narrower(&b, "    ensures result <= n\n", "    ensures result <= n\n    ensures result >= 0\n");
    narrower(&b, "route GET \"/\" public => home\n", "");
    narrower(&b, "    keeps from <= to\n", "    keeps from <= to\n    keeps from >= 0\n");
    narrower(
        &b,
        "        invariant sum >= 0\n",
        "        invariant sum >= 0\n        invariant sum <= 108\n",
    );
    // Who calls a new function knows what it asks for.
    narrower(&b, "fn token(", "fn third(n: Int) -> Int requires n != 0 { return 9 / n }\n\nfn token(");
    let private = "fn home(req: Request, user: Str)";
    let old = APP.replace("fn home(req: Request)", private).replace("\"/\" public", "\"/\" guard(who)");
    b.write("private.doom", old);
    b.write("public.doom", APP);
    let r = b.doom(&["review", "private.doom", "public.doom"]);
    r.is(4, "");
    assert!(
        r.stdout.contains("WIDER  page       GET / is now open to everyone; it was for guard(who)"),
        "{}",
        r.stdout
    );
    b.doom(&["review", "public.doom", "private.doom"]).is(0, "");
    let (exit, found) = compared(&b, APP, APP);
    assert_eq!((exit, found["changes"].as_array().unwrap().len()), (0, 0));
}

#[test]
fn one_version_shows_all_that_counts() {
    let b = Bench::new("review-one");
    b.write("a.doom", APP);
    let r = b.doom(&["review", "a.doom"]);
    r.is(0, "");
    for part in [
        "GET /  everyone  (a.doom:4)",
        "GET /mine  whom who() lets in  (a.doom:5)",
        "app: db, http.serve(\"8080\"), net(\"https://a.org\"), secrets(\"KEY\")",
        "db         db.exec(\"INSERT INTO t VALUES ({user}, {word})\")",
        "secrets    fn token(text: Str) -> Str { return hmac(secret(\"KEY\"), text) }  (a.doom:14)",
        "Servers that it can reach\n    https://a.org",
        "Secrets that it is given\n    KEY",
        "app: [a-z]+",
        "app.half() requires n >= 0 && n < 100",
    ] {
        assert!(r.stdout.contains(part), "{part} is missing in\n{}", r.stdout);
    }
    // The compiler proved this one.
    assert!(!r.stdout.contains("ensures"), "{}", r.stdout);
    // The artifact has the same facts, without lines.
    b.doom(&["build", "a.doom"]).is(0, "");
    let json =
        |file: &str| -> Value { serde_json::from_str(&b.doom(&["review", "--json", file]).stdout).unwrap() };
    let (source, built) = (json("a.doom"), json("a.doomed"));
    for same in ["servers", "secrets", "proved"] {
        assert_eq!(source[same], built[same], "{same}");
    }
    assert_eq!(
        (built["from"].as_str(), built["expect"][0]["pattern"].as_str()),
        (Some("artifact"), Some("[a-z]+"))
    );
    b.doom(&["review", "a.doomed", "a.doom"]).is(0, "");
    b.write("b.doom", APP.replace("[a-z]+", "[a-z ]+"));
    b.doom(&["review", "a.doomed", "b.doom"]).is(4, "");
}

/// A permission is used in a list that is made, and what a long text says is shown.
#[test]
fn the_short_forms_are_seen_too() {
    let b = Bench::new("review-forms");
    let src = |more: &str| {
        format!("module a\nneeds db, secrets(\"KEY\")\n\nstruct R {{ a: Str }}\n{more}\nfn main() {{\n    db.exec(\"\"\"\n        CREATE TABLE t (\n            a TEXT\n        )\n        \"\"\")\n    print([db.exec(\"INSERT INTO t VALUES ({{a}})\") for a in [\"x\"]])\n    let given = [hmac(secret(\"KEY\"), r.a) for r in db.query[R](\"SELECT a FROM t\")]\n    print(given)\n}}\n")
    };
    b.write("a.doom", src(""));
    let shown = b.doom(&["review", "a.doom"]).stdout;
    for line in [
        "db.exec(\"\"\"CREATE TABLE t ( a TEXT )\"\"\")",
        "print([db.exec(\"INSERT INTO t VALUES ({a})\") for a in [\"x\"]])",
        "for r in db.query[R](\"SELECT a FROM t\")]",
    ] {
        assert!(shown.contains(line), "{line}: {shown}");
    }
    // Another function changes nothing of what the lists do.
    b.doom(&["build", "a.doom", "-o", "old.doomed"]).is(0, "");
    b.write("a.doom", src("\nfn other() -> List[Int] { return [n for n in [1]] }\n"));
    b.doom(&["build", "a.doom", "-o", "new.doomed"]).is(0, "");
    let r = b.doom(&["review", "old.doomed", "new.doomed"]);
    assert!(r.exit == 0 && !r.stdout.contains("WIDER"), "{}", r.stdout);
}

#[test]
fn the_rules_of_a_package_count_too() {
    let b = Bench::new("review-package");
    let package = |name: &str, rest: &str| {
        std::fs::create_dir_all(b.dir.join(name)).unwrap();
        b.write(&format!("{name}/main.doom"), "module main\nfn main() { print(1) }\n");
        let head = "[package]\nname = \"p\"\nversion = \"1\"\nentry = \"main.doom\"\n";
        b.write(&format!("{name}/Doomfile"), format!("{head}{rest}"));
    };
    package("old", "[grants]\ndb = true\n\"fs.read\" = [\"data/x/\"]\n[grants.module.main]\n[limits]\nfuel = 1000\n[trust]\nrequire_signature = true\n");
    let case = |rest: &str, says: &str| {
        package("new", rest);
        let r = b.doom(&["review", "old", "new"]);
        r.is(if says.is_empty() { 0 } else { 4 }, "");
        assert!(
            r.stdout.lines().any(|l| l.starts_with("WIDER") != says.is_empty() && l.contains(says)),
            "{}",
            r.stdout
        );
    };
    let trust = "[trust]\nrequire_signature = true\n";
    let limits = "[grants.module.main]\n[limits]\nfuel = 1000\n";
    case(&format!("[grants]\n{limits}{trust}"), "");
    case(&format!("[grants]\nnet = [\"https://x.org\"]\n{limits}{trust}"), "net(\"https://x.org\")");
    case(&format!("[grants]\n\"fs.read\" = [\"data/\"]\n{limits}{trust}"), "fs.read(\"data/\")");
    case(&format!("[grants]\n\"fs.read\" = [\"data/x/y/\"]\n{limits}{trust}"), "");
    case(&format!("[grants]\n[limits]\nfuel = 1000\n{trust}"), "[grants.module.main] is gone");
    case(
        &format!("[grants]\n[grants.module.main]\n{trust}"),
        "may run for 2000000 instructions, before 1000",
    );
    case(&format!("[grants]\n{limits}workers = 2\n{trust}"), "");
    case(&format!("[grants]\n{limits}"), "need no signature");
    package("old", &format!("[grants]\n{limits}workers = 2\n{trust}"));
    case(
        &format!("[grants]\n{limits}workers = 3\n{trust}"),
        "at most 3 requests at the same time, before at most 2",
    );
    case(
        &format!("[grants]\n{limits}{trust}"),
        "the usual number of requests at the same time, before at most 2",
    );
    std::fs::remove_file(b.dir.join("new/Doomfile")).unwrap();
    b.doom(&["review", "old", "new"]).is(1, "there is no Doomfile in new");
    b.doom(&["review", "old", "new/main.doom"]).is(4, "");
}

#[test]
fn a_hostile_program_cannot_forge_the_report() {
    let b = Bench::new("review-forged");
    let src = "module a\nneeds db\nfn main() { db.exec(\"CREATE TABLE t (a TEXT)\") print(expect(input(\"x\"), \"a`|b``c\")) } // ``` <b> @all\n";
    b.write("a.doom", src);
    let r = b.doom(&["review", "--markdown", "a.doom"]);
    r.is(0, "");
    // Everything from the program is inside of longer fences than it has itself.
    assert!(r.stdout.contains("````db         fn main() {"), "{}", r.stdout);
    assert!(r.stdout.contains("```a: a`|b``c  (a.doom:3)```"), "{}", r.stdout);
    b.write("a.doomed", "{\"body\": 1}");
    b.doom(&["review", "a.doomed"]).is(2, "judgment failed[J001]");
    b.write("bad.doom", "module a\nfn main() { print(x) }\n");
    b.doom(&["review", "bad.doom"]).is(1, "error[B002]");
    b.doom(&["review", "a.doom", "bad.doom"]).is(1, "error[B002]");
    b.doom(&["review", "nothing"]).is(1, "not something to review");
    let json = b.doom(&["review", "--json", "a.doomed"]);
    let document: Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(
        (json.exit, &document["ok"], &document["findings"][0]["code"]),
        (2, &false.into(), &"J001".into())
    );
}

/// A promise that says all that it did, and more, is no lost one. Whatever only looks like that still is.
#[test]
fn a_stricter_promise_is_not_wider() {
    let b = Bench::new("review-stricter");
    let half = "    ensures result <= n\n";
    for (from, to) in [
        (half, "    ensures result <= n && result >= 0\n"),
        (half, "    ensures result >= 0 && result <= n\n"),
        (half, "    ensures result <= n\n    ensures result >= 0\n"),
        ("    keeps from <= to\n", "    keeps from <= to && from >= -5\n"),
        ("const MOST = 9", "const MOST = 8"),
        ("invariant sum >= 0", "invariant sum >= 0 && sum < 999"),
    ] {
        let new = APP.replacen(from, to, 1);
        let (_, found) = compared(&b, APP, &new);
        let all = found["changes"].as_array().unwrap();
        let contracts: Vec<&Value> = all.iter().filter(|c| c["kind"] == "contract").collect();
        assert!(!contracts.is_empty() && contracts.iter().all(|c| c["wider"] == false), "{to}: {found}");
        assert!(
            contracts.iter().any(|c| c["what"].as_str().unwrap().contains("promises more")),
            "{to}: {found}"
        );
    }
    for (from, to) in [
        (half, "    ensures result <= n || result >= 0\n"),
        (half, "    ensures result <= n + 1 && result >= 0\n"),
        (half, "    ensures result < 60 && result >= 0\n"),
        ("    keeps from <= to\n", "    keeps from < to || from >= -5\n"),
        ("invariant sum >= 0", "invariant sum >= -1 && sum < 999"),
        ("requires n >= 0 && n < 100", "requires n >= 0 && n < 50"),
    ] {
        wider(&b, from, to, "contract", "");
    }
    // The words are the same or more, and mean something else.
    let two = "module a\nfn main() { print(least(1, 2)) }\nfn least(a: Int, b: Int) -> Int\n    ensures result <= a\n{ return if a < b { a } else { b } }\n";
    let turned = two.replace("a: Int, b: Int", "b: Int, a: Int").replace("<= a", "<= a && result <= 999");
    let same = "module a\nfn main() { print(f(1)) }\nfn low(n: Int) -> Bool { return n < 5 }\nfn f(n: Int) -> Int\n    ensures low(result)\n{ return 1 }\n";
    let other = same.replace("n < 5", "n < 50").replace("low(result)", "low(result) && result > 0");
    for (old, new) in [(two, turned.as_str()), (same, other.as_str())] {
        let (exit, found) = compared(&b, old, new);
        assert_eq!((exit, &found["wider"]), (4, &true.into()), "{new}: {found}");
    }
}

/// Nobody knows the name of a function that the compiler made.
#[test]
fn a_loop_of_a_list_belongs_to_its_function() {
    let b = Bench::new("review-made");
    let old = "module a\nneeds db\nstruct R { a: Str }\nfn main() { show([1]) }\nfn show(l: List[Int]) {\n    print([n + 1 for n in l])\n}\nfn read(l: List[Int]) -> List[Str] { return [db.query[R](\"SELECT a FROM t WHERE b = {n}\")[0].a for n in l] }\n";
    let new = old.replace(
        "print([n + 1 for n in l])",
        "print([m * 2 for m in l if m > 0])\n    print([n + 1 for n in l])",
    );
    let (exit, found) = compared(&b, old, &new);
    let all = found["changes"].as_array().unwrap();
    assert_eq!((exit, all.len()), (0, 1), "{found}");
    assert_eq!(all[0]["what"], "a.show() does something else now");
    // What such a part may do and which statements it runs is said of its function too.
    let (exit, found) = compared(&b, old, &old.replace("WHERE b", "WHERE c"));
    assert_eq!(exit, 4, "{found}");
    assert!(
        found["changes"][0]["what"].as_str().unwrap().starts_with("a.read() runs SQL that is new"),
        "{found}"
    );
    let shown = b.doom(&["review", "old.doom"]).stdout;
    assert!(!shown.contains("_list_"), "{shown}");
}
