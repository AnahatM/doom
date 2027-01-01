//! What `doom review` must not miss: programs that got wider in a way that is easy to overlook, and servers
//! (SPEC.md section 2.10).

mod common;

use common::Bench;
use serde_json::Value;

const APP: &str = r#"module app
needs db, http.serve("8080"), net("https://a.org")

route GET "/" public => home
route GET "/admin/{id}" guard(boss) => admin
route POST "/pay" guard(boss) => pay

fn main() { db.exec("CREATE TABLE IF NOT EXISTS t (owner TEXT, a TEXT)") }

fn home(req: Request) -> Html { return html("<p>Hello</p>") }

fn boss(req: Request) -> Option[Str] {
    let given = match req.headers["x-key"] { some(t) => t, none => "" }
    if given == "x" { return some("boss") }
    return none
}

fn anyone(req: Request) -> Option[Str] { return some("guest") }

fn admin(req: Request, user: Str) -> Html {
    let rows = len(db.query("SELECT a FROM t WHERE owner = {user}"))
    return html("<p>{user} {rows}</p>")
}

fn small(n: Int) -> Bool { return n < 100 }

fn spend(n: Int) -> Int
    requires small(n)
{
    return n
}

fn checked(req: Request) -> Str { return expect(field(req, "a"), "[a-z]+") }

fn field(req: Request, name: Str) -> Str { return match req.form[name] { some(t) => t, none => "" } }

fn pay(req: Request, user: Str) -> Html {
    let word = checked(req)
    let raw = field(req, "b")
    let n = spend(5)
    let status = http.get("https://a.org/{word}").status
    db.exec("INSERT INTO t VALUES ({user}, {raw})")
    return html("<p>{status} {n}</p>")
}
"#;

/// The changed program has to be marked as wider.
#[track_caller]
fn is_wider(name: &str, changes: &[(&str, &str)]) {
    let b = Bench::new(name);
    let mut new = APP.to_string();
    for (from, to) in changes {
        assert!(new.contains(from), "{from}");
        new = new.replacen(from, to, 1);
    }
    b.write("old.doom", APP);
    b.write("new.doom", new);
    let r = b.doom(&["review", "old.doom", "new.doom"]);
    assert_eq!(r.exit, 4, "{}{}", r.stdout, r.stderr);
}

#[test]
fn a_new_name_in_a_path_hides_a_weaker_guard() {
    is_wider("path", &[(r#""/admin/{id}" guard(boss)"#, r#""/admin/{n}" guard(anyone)"#)]);
}

#[test]
fn a_new_page_behind_a_guard_that_lets_everybody_in() {
    is_wider(
        "guard",
        &[(r#"route POST "/pay""#, "route GET \"/all\" guard(anyone) => admin\nroute POST \"/pay\"")],
    );
}

#[test]
fn a_function_of_a_contract_that_does_something_else() {
    is_wider("contract", &[("return n < 100", "return n < 100000")]);
}

#[test]
fn the_same_pattern_in_another_place() {
    is_wider(
        "moved",
        &[
            (r#"return expect(field(req, "a"), "[a-z]+")"#, r#"return field(req, "a")"#),
            (r#"let raw = field(req, "b")"#, r#"let raw = expect(field(req, "b"), "[a-z]+")"#),
        ],
    );
}

#[test]
fn one_old_pattern_stands_for_two_new_places() {
    is_wider(
        "two",
        &[
            (r#""[a-z]+")"#, r#""[a-y]+")"#),
            (r#"let raw = field(req, "b")"#, r#"let raw = expect(field(req, "b"), "[a-x]+")"#),
        ],
    );
}

#[test]
fn a_page_that_takes_files_now() {
    is_wider(
        "upload",
        &[
            (r#""/pay" guard(boss) =>"#, r#""/pay" guard(boss) upload =>"#),
            ("fn pay(req: Request, user: Str)", "fn pay(req: Request, user: Str, files: Map[Upload])"),
        ],
    );
}

/// A package with a key, a dependency and an approval, in the folders `old` and `new`.
fn packages(name: &str) -> Bench {
    let b = Bench::new(name);
    for folder in ["lib/csv", "old/src", "old/keys"] {
        std::fs::create_dir_all(b.dir.join(folder)).unwrap();
    }
    b.doom(&["keygen", "a"]).is(0, "");
    b.doom(&["keygen", "b"]).is(0, "");
    b.write(
        "lib/csv/csv.doom",
        "module csv\n\npub fn first(s: Str) -> Str { return text.split(s, \",\")[0] }\n",
    );
    b.write(
        "old/Doomfile",
        "[package]\nname = \"p\"\nversion = \"1\"\nentry = \"src/main.doom\"\n\n[trust]\nkeys = [\"keys/build.doomkey.pub\"]\n",
    );
    b.write("old/src/main.doom", "module main\nimport csv\n\nfn main() { print(csv.first(\"a,b\")) }\n");
    b.write("old/keys/build.doomkey.pub", b.read("a.doomkey.pub"));
    b.doom_in("old", &["add", "../lib/csv"]).is(0, "");
    b.doom_in("old", &["approve", "--key", "../a.doomkey"]).is(0, "");
    std::fs::create_dir_all(b.dir.join("new/src")).unwrap();
    std::fs::create_dir_all(b.dir.join("new/keys")).unwrap();
    std::fs::create_dir_all(b.dir.join("new/vendor/csv")).unwrap();
    for file in ["Doomfile", "src/main.doom", "keys/build.doomkey.pub", "vendor/csv/csv.doom"] {
        b.write(&format!("new/{file}"), b.read(&format!("old/{file}")));
    }
    b
}

#[test]
fn another_key_in_the_same_file() {
    let b = packages("keys");
    b.write("new/keys/build.doomkey.pub", b.read("b.doomkey.pub"));
    b.doom_in("new", &["approve", "--key", "../b.doomkey"]).is(0, "");
    let r = b.doom(&["review", "old", "new"]);
    assert_eq!(r.exit, 4, "{}{}", r.stdout, r.stderr);
}

#[test]
fn somebody_else_approved_the_rules() {
    let b = packages("approver");
    b.doom_in("new", &["approve", "--key", "../b.doomkey"]).is(0, "");
    let r = b.doom(&["review", "old", "new"]);
    assert_eq!(r.exit, 4, "{}{}", r.stdout, r.stderr);
}

/// It was pinned, and is a file like any other now.
#[test]
fn a_dependency_that_becomes_a_changed_module_of_the_program() {
    let b = packages("own");
    let doomfile = b.read("new/Doomfile");
    b.write("new/Doomfile", doomfile.split("[dependencies").next().unwrap());
    b.write("new/src/csv.doom", b.read("new/vendor/csv/csv.doom").replace("[0]", "[1]"));
    b.doom_in("new", &["approve", "--key", "../a.doomkey"]).is(0, "");
    let r = b.doom(&["review", "old", "new"]);
    assert_eq!(r.exit, 4, "{}{}", r.stdout, r.stderr);
}

/// How often a pattern is used comes from the verdict, which anybody can write, and not from the bytecode.
#[test]
fn a_verdict_that_hides_an_expect() {
    let b = Bench::new("verdict");
    let src = |second: &str| {
        format!("module m\n\nfn main() {{\n    print(expect(input(\"a\"), \"[a-z]+\"))\n    print({second})\n}}\n")
    };
    b.write("one.doom", src("input(\"b\")"));
    b.write("two.doom", src("expect(input(\"b\"), \"[a-z]+\")"));
    b.doom(&["build", "one.doom"]).is(0, "");
    b.doom(&["build", "two.doom"]).is(0, "");
    let mut body = serde_json::from_str::<Value>(&b.read("two.doomed")).unwrap()["body"].take();
    body["verdict"]["accepted"].as_array_mut().unwrap().pop();
    b.write("forged.doomed", doom_code::seal_artifact(body, None).unwrap());
    let r = b.doom(&["review", "one.doomed", "forged.doomed"]);
    assert_eq!(r.exit, 4, "{}{}", r.stdout, r.stderr);
}

const NOTES: &str = r#"module app
needs db, exec("git"), http.serve("8080")

route GET "/" public => home
route GET "/mine" guard(who) => mine
route POST "/mine" guard(who) => add
route POST "/clean" guard(boss) => clean
route GET "/all" guard(boss) shared => all
every "1h" => night

struct Row { text: Str }

fn main() { db.exec("CREATE TABLE IF NOT EXISTS n (owner TEXT, text TEXT)") }

fn home(req: Request) -> Html { return html("<p>Hello</p>") }

fn who(req: Request) -> Option[Str] { return req.headers["x-who"] }

fn boss(req: Request) -> Option[Str] { return req.headers["x-boss"] }

fn mine(req: Request, user: Str) -> Json {
    return json(db.query[Row]("SELECT text FROM n WHERE owner = {user}"))
}

fn all(req: Request, user: Str) -> Json { return json(db.query[Row]("SELECT text FROM n")) }

fn add(req: Request, user: Str) -> Json {
    let given = match req.form["a"] { some(t) => t, none => "" }
    let other = match req.form["b"] { some(t) => t, none => "" }
    let kept = []
    for word in text.split(given, " ") { kept = push(kept, expect(word, "[a-z]+")) }
    let first = if len(kept) > 0 { given } else { "none" }
    let safe = expect(first, "[a-z ]+")
    db.exec("INSERT INTO n VALUES ({user}, {given})")
    print(half(len(kept)))
    print(safe + text.lower(other))
    return json(Row { text: given })
}

fn half(n: Int) -> Int
    requires fits(n)
    ensures result <= n
{
    if n == 0 { return 0 }
    return n / 2
}

fn fits(n: Int) -> Bool { return n < most() }

fn most() -> Int { return 100 }

fn clean(req: Request, user: Str) -> Answer {
    wipe(user)
    return redirect("/")
}

fn wipe(user: Str) { db.exec("DELETE FROM n WHERE owner = {user}") }

fn night() { print(exec("git", ["status"])) }
"#;

/// What a review of two versions says, one change on each line, and its exit code.
fn reviewed(b: &Bench, old: &str, new: &str) -> (i32, String) {
    b.write("old.doom", old);
    b.write("new.doom", new);
    let r = b.doom(&["review", "old.doom", "new.doom"]);
    assert!(r.exit != 1, "{}\n{new}", r.stderr);
    // The same shows in the artifacts, which have no lines and no sources.
    for file in ["old", "new"] {
        b.doom(&["build", &format!("{file}.doom")]).is(0, "");
    }
    let built = b.doom(&["review", "old.doomed", "new.doomed"]);
    assert_eq!(built.exit, r.exit, "{}\n{}", r.stdout, built.stdout);
    (r.exit, r.stdout)
}

/// Ways to do something else that no permission and no route shows.
#[test]
fn what_looks_like_nothing_is_marked() {
    let b = Bench::new("review-fool");
    let changed = |changes: &[(&str, &str)]| {
        let mut new = NOTES.to_string();
        for (from, to) in changes {
            assert_eq!(new.matches(from).count(), 1, "{from}");
            new = new.replacen(from, to, 1);
        }
        new
    };
    for (says, changes) in [
        // Everyone's records instead of those of one person.
        (
            "LOOK   sql        app.mine() runs SQL that is new: SELECT text FROM n",
            &[(" => mine", " shared => mine"), (r#" WHERE owner = {user}"))"#, r#""))"#)][..],
        ),
        ("LOOK   sql        app.mine() runs SQL that is new", &[("WHERE owner = {user}\"))", "WHERE owner = {user} OR 1\"))")]),
        // The same statement with something else in it.
        ("gives other values to: INSERT INTO n VALUES (?, ?)", &[("({user}, {given})", "({user}, {other})")]),
        // The same page asks another function that is there already.
        ("GET /mine is answered by all(), before by mine()", &[("guard(who) => mine", "guard(who) shared => all")]),
        // What only the boss could set off.
        (
            "POST /mine can run this SQL now, which was there before: DELETE FROM n WHERE owner = ?",
            &[("    print(half(len(kept)))", "    wipe(user) print(half(len(kept)))")],
        ),
        ("WIDER  reach      POST /mine can use exec now", &[("    print(half(len(kept)))", "    night() print(half(len(kept)))")]),
        ("main() can run this SQL now", &[("(owner TEXT, text TEXT)\") }", "(owner TEXT, text TEXT)\") wipe(\"ann\") }")]),
        ("POST /more is new, for guard(boss)", &[("every \"1h\"", "route POST \"/more\" guard(boss) shared => add\nevery \"1h\"")]),
        ("GET /mine2 can run this SQL now", &[("every \"1h\"", "route GET \"/mine2\" guard(who) => all2\nevery \"1h\""), ("fn half", "fn all2(req: Request, user: Str) -> Json {\n    drop(user)\n    return json(user)\n}\n\nfn drop(user: Str) { print(len(db.query[Row](\"SELECT text FROM n\"))) }\n\nfn half")]),
        // A contract two functions further down, and one that goes with its function.
        ("a promise of app.half() means something else now, requires", &[("return 100", "return 100000")]),
        (
            "LOOK   code       app.half() is gone, and what it promised with it",
            &[("print(half(", "print(third("), ("fn half(n: Int) -> Int\n    requires fits(n)\n    ensures result <= n\n{", "fn third(n: Int) -> Int {")],
        ),
        // A pattern that vouches for another text: of a list, by way of a variable, and by way of a condition.
        ("app.add() takes another text now if it matches [a-z]+", &[("text.split(given", "text.split(other")]),
        ("app.add() takes another text now if it matches [a-z ]+", &[("{ given } else", "{ other } else")]),
        ("app.add() takes another text now if it matches [a-z ]+", &[("if len(kept) > 0 {", "if len(kept) > 1 {")]),
        // Another job for a program that may be started.
        ("LOOK   exec       app.night() gives other values to: git", &[("[\"status\"]", "[\"push\", \"--force\"]")]),
        ("somebody else decides", &[("GET \"/all\" guard(boss)", "GET \"/all\" guard(who)")]),
    ] {
        let (exit, said) = reviewed(&b, NOTES, &changed(changes));
        assert!(exit == 4 && said.contains(says), "{says} is missing in\n{said}");
    }
}

/// A person who is asked about everything stops to read.
#[test]
fn what_means_the_same_is_no_alarm() {
    let b = Bench::new("review-calm");
    for (from, to) in [
        ("{user}\"))\n}\n\nfn all", "{user}\")) // of one person\n}\n\nfn all"),
        ("let given =", "let nothing = 5\n    let given ="),
        (
            "fn add(req: Request, user: Str) -> Json {",
            "fn add(req: Request, user: Str) -> Json {\n    for i in [1] { print(i) }",
        ),
        ("fn half", "fn more() -> Int { return 1 }\n\nfn half"),
        ("    if n == 0 { return 0 }\n", "    if n == 0 { return 0 }\n    if n == 1 { return 1 }\n"),
        ("\"/mine\" guard(who) => mine", "\"/mine/{word}\" guard(who) => mine"),
        ("<p>Hello</p>", "<p>Good day</p>"),
    ] {
        assert_eq!(NOTES.matches(from).count(), 1, "{from}");
        let (exit, said) = reviewed(&b, NOTES, &NOTES.replacen(from, to, 1));
        assert_eq!(exit, 0, "{said}");
    }
    // Other names for variables, in every function.
    let renamed = NOTES.replace("kept", "held").replace("given", "sent").replace("word", "part");
    let (exit, said) = reviewed(&b, NOTES, &renamed);
    assert_eq!((exit, said.contains("are the same")), (0, true), "{said}");
    // A second module, so that every function gets a longer name.
    b.write("more.doom", "module more\npub fn one() -> Int { return 1 }\n");
    let several = NOTES.replacen("needs db", "import more\nneeds db", 1).replacen(
        "print(safe",
        "print(more.one()) print(safe",
        1,
    );
    let (exit, said) = reviewed(&b, NOTES, &several);
    assert_eq!(exit, 0, "{said}");
}

/// Two servers are compared by what they allow, and a key by what it is.
#[test]
fn the_rules_of_a_server_count_too() {
    let b = Bench::new("review-server");
    for key in ["a", "b"] {
        b.doom(&["keygen", key]).is(0, "");
    }
    const RULES: &str = r#"[server]
key = "s.doomkey.pub"

[trust]
keys = ["d.doomkey.pub"]

[grants]
db = true
net = ["https://a.org"]

[limits]
fuel = 1000
requests_per_minute = 60
workers = 2

[site]
hosts = ["a.org"]
https = true

[files]
root = "site"
log = "effects.log"
"#;
    let server = |name: &str, rules: &str, deployer: &str| {
        std::fs::create_dir_all(b.dir.join(name)).unwrap();
        b.write(&format!("{name}/Deployfile"), rules);
        b.write(&format!("{name}/s.doomkey.pub"), b.read("a.doomkey.pub"));
        b.write(&format!("{name}/d.doomkey.pub"), b.read(&format!("{deployer}.doomkey.pub")));
    };
    server("old", RULES, "a");
    let one = b.doom(&["review", "old"]);
    assert!(one.exit == 0 && one.stdout.contains("requests per minute: 60"), "{}", one.stdout);
    let case = |from: &str, to: &str, exit: i32, says: &str| {
        let rules = RULES.replacen(from, to, 1);
        assert!(rules != RULES || from.is_empty(), "{from}");
        server("new", &rules, "a");
        let r = b.doom(&["review", "old", "new/Deployfile"]);
        assert!(r.exit == exit && r.stdout.contains(says), "{to}: {} {}{}", r.exit, r.stdout, r.stderr);
    };
    case("", "", 0, "the rules are the same");
    case("fuel = 1000\n", "", 4, "WIDER  server     fuel is nothing now, before \"1000\"");
    case("fuel = 1000", "fuel = 900", 0, "fuel is");
    case("db = true", "db = true\nexec = [\"git\"]", 4, "now allows exec(\"git\")");
    case("db = true\n", "", 0, "no longer allows db");
    case("workers = 2", "workers = 4", 4, "workers is 4 now, before 2");
    case("[\"a.org\"]\nhttps", "[\"a.org\", \"b.org\"]\nhttps", 4, "hosts is");
    case("log =", "numbered_tables = true\nlog =", 4, "numbered tables is true now");
    case("log =", "sessions = \"kept\"\nlog =", 4, "sessions is \"kept\" now, before nothing");
    case("root = \"site\"", "root = \"other\"", 4, "root is");
    case("[trust]", "narrow = true\n\n[trust]", 4, "narrow is true now");
    // Another key in the same file, and then another person who approved all of it.
    server("new", RULES, "b");
    b.doom(&["review", "old", "new"]).is(4, "");
    server("new", RULES, "a");
    b.doom_in("old", &["approve", "--key", "../a.doomkey"]).is(0, "");
    let gone = b.doom(&["review", "old", "new"]);
    assert!(gone.exit == 4 && gone.stdout.contains("the approval of the rules is gone"), "{}", gone.stdout);
    b.doom_in("new", &["approve", "--key", "../b.doomkey"]).is(0, "");
    let other = b.doom(&["review", "old", "new"]);
    assert!(other.exit == 4 && other.stdout.contains("somebody else approved"), "{}", other.stdout);
    b.write("a.doom", "module a\nfn main() { print(1) }\n");
    b.doom(&["review", "old", "a.doom"]).is(1, "the Deployfile of a server and the other one a program");
}

/// The verdict of an artifact is only what somebody wrote. The contracts that count are in the bytecode.
#[test]
fn a_verdict_that_claims_a_contract() {
    let b = Bench::new("review-claims");
    let src = |contract: &str| {
        format!("module m\n\nfn f(n: Int) -> Int\n{contract}{{\n    return n\n}}\n\nfn main() {{ print(f(int(input(\"n\")))) }}\n")
    };
    b.write("old.doom", src("    requires n > 0\n"));
    b.write("new.doom", src("    requires n > 0 || true\n").replace("\n    requires n > 0 || true\n{", " {"));
    b.doom(&["build", "old.doom"]).is(0, "");
    b.doom(&["build", "new.doom"]).is(0, "");
    let body = |file: &str| serde_json::from_str::<Value>(&b.read(file)).unwrap()["body"].take();
    let (old, mut new) = (body("old.doomed"), body("new.doomed"));
    new["verdict"]["contracts"] = old["verdict"]["contracts"].clone();
    b.write("claims.doomed", doom_code::seal_artifact(new, None).unwrap());
    let r = b.doom(&["review", "old.doomed", "claims.doomed"]);
    assert!(r.exit == 4 && r.stdout.contains("m.f() lost a promise, requires"), "{}", r.stdout);
    // The other way around, a contract that the verdict hides is shown.
    let mut hides = body("old.doomed");
    hides["verdict"].as_object_mut().unwrap().remove("contracts");
    b.write("hides.doomed", doom_code::seal_artifact(hides, None).unwrap());
    let r = b.doom(&["review", "hides.doomed"]);
    assert!(r.exit == 0 && r.stdout.contains("m.f() requires"), "{}", r.stdout);
}

/// Bytecode that no compiler writes, in which a contract is there and does not count: it is asked too late, only
/// sometimes, or about another value than the one that is given.
#[test]
fn a_contract_that_does_not_count_is_none() {
    let b = Bench::new("review-late");
    b.write(
        "old.doom",
        "module m\n\nfn f(n: Int) -> Int\n    requires n > 0\n    ensures result > 0\n{\n    return n\n}\n\nfn main() { print(f(int(input(\"n\")))) }\n",
    );
    b.doom(&["build", "old.doom"]).is(0, "");
    let body = serde_json::from_str::<Value>(&b.read("old.doomed")).unwrap()["body"].take();
    let code = body["modules"]["m"]["functions"]["f"]["code"].as_array().unwrap().clone();
    let at = |op: &str, what: &str| {
        code.iter()
            .position(|i| i[0] == op && (what.is_empty() || i[1] == what))
            .unwrap_or_else(|| panic!("{op} {what}"))
    };
    let ops = |new: &[Value]| new.to_vec();
    let instr = |op: &str, a: usize| serde_json::json!([op, a, 0]);
    let none = instr("CONST", body["consts"].as_array().unwrap().iter().position(Value::is_null).unwrap());
    let judged = |name: &str, code: Vec<Value>| {
        let mut body = body.clone();
        body["modules"]["m"]["functions"]["f"]["code"] = code.into();
        b.write("new.doomed", doom_code::seal_artifact(body, None).unwrap());
        let r = b.doom(&["review", "old.doomed", "new.doomed"]);
        (name.to_string(), r.exit, r.stdout + &r.stderr)
    };
    let same = judged("the same", code.clone());
    assert_eq!(same.1, 0, "{}", same.2);
    let result = at("RET", "");
    let moved = |by: usize, new: &[Value]| -> Vec<Value> {
        // Jumps go to the same instructions as before.
        let shifted = code.iter().map(|i| {
            let mut i = i.clone();
            if matches!(i[0].as_str(), Some("JMP" | "JMPF")) && i[1].as_u64().unwrap() as usize >= by {
                i[1] = (i[1].as_u64().unwrap() as usize + new.len()).into();
            }
            i
        });
        let mut out: Vec<Value> = shifted.collect();
        out.splice(by..by, ops(new));
        out
    };
    for (name, code) in [
        ("the result is another one", moved(result, &[instr("POP", 0), none.clone()])),
        ("something comes before", moved(0, &[none.clone(), instr("POP", 0)])),
        // Whoever gives nothing jumps over the question.
        ("only sometimes", moved(0, &[instr("LOAD", 0), instr("JMPF", at("CALLB", "fn.requires") + 4)])),
    ] {
        let (name, exit, said) = judged(name, code);
        assert!(exit == 4 && said.contains("lost a promise"), "{name}: {exit} {said}");
    }
}

/// An artifact says itself which functions the compiler made, and what belongs to a dependency. Neither hides anything.
#[test]
fn an_artifact_that_says_it_is_not_its_own_code() {
    let b = Bench::new("review-hides");
    let src = |sql: &str| {
        format!("module main\nimport tools\nneeds db\nstruct R {{ a: Str }}\nfn main() {{ show() }}\nfn show() {{ show_list_1() print(tools.one()) }}\nfn show_list_1() {{ for r in db.query[R](\"{sql}\") {{ print(r.a) }} }}\n")
    };
    b.write("tools.doom", "module tools\npub fn one() -> Int { return 1 }\n");
    b.write("main.doom", src("SELECT a FROM t WHERE b = 1"));
    b.doom(&["build", "main.doom", "-o", "old.doomed"]).is(0, "");
    b.write("main.doom", src("SELECT a FROM t"));
    b.write("tools.doom", "module tools\nneeds log\npub fn one() -> Int { log(\"x\") return 2 }\n");
    b.doom(&["build", "main.doom", "-o", "new.doomed"]).is(0, "");
    let mut body = serde_json::from_str::<Value>(&b.read("new.doomed")).unwrap()["body"].take();
    // A list of a function that begins with 0 says that the compiler made it.
    // They stand by module and name.
    body["verdict"]["lines"]["functions"][2].as_array_mut().unwrap().insert(0, 0.into());
    body["verdict"]["package"] = serde_json::json!({
        "name": "main", "version": "1.0.0", "dependencies": { "tools": "ui" }
    });
    b.write("forged.doomed", doom_code::seal_artifact(body, None).unwrap());
    let r = b.doom(&["review", "old.doomed", "forged.doomed"]);
    assert_eq!(r.exit, 4, "{}{}", r.stdout, r.stderr);
    for says in
        ["main.show() runs SQL that is new: SELECT a FROM t", "module tools may now use log", "tools.one()"]
    {
        assert!(r.stdout.contains(says), "{says}: {}", r.stdout);
    }
    // As a module that was not there before, it stands on the line of the dependency with all that it may use.
    b.write("main.doom", "module main\nfn main() {}\n");
    b.doom(&["build", "main.doom", "-o", "old.doomed"]).is(0, "");
    let r = b.doom(&["review", "old.doomed", "forged.doomed"]);
    let says = "uses ui, which somebody else wrote: 1 module with 1 function, and it may use log";
    assert!(r.exit == 4 && r.stdout.contains(says), "{}", r.stdout);
}
