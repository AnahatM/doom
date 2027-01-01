//! `doom check --fix` and the edits in `--json` (SPEC.md section 2.9).

mod common;

use common::Bench;
use serde_json::Value;

/// Checks `src` with these options, and gives the exit code, the document and the file afterwards.
fn check(b: &Bench, src: &str, options: &[&str]) -> (i32, Value, String) {
    b.write("a.doom", src);
    let r = b.doom(&[&["check", "--json", "a.doom"], options].concat());
    let document = serde_json::from_str(&r.stdout).unwrap_or_else(|_| panic!("{}{}", r.stdout, r.stderr));
    (r.exit, document, b.read("a.doom"))
}

fn codes(document: &Value) -> Vec<&str> {
    document["findings"].as_array().unwrap().iter().map(|f| f["code"].as_str().unwrap()).collect()
}

/// `before` has one finding, with this code, and `--fix` makes `after` of it.
#[track_caller]
fn repairs(b: &Bench, code: &str, before: &str, after: &str) {
    let (exit, found, _) = check(b, before, &[]);
    assert_eq!((exit, codes(&found)), (1, vec![code]), "{before}");
    let edits = found["findings"][0]["edits"].as_array().unwrap_or_else(|| panic!("no edits: {before}"));
    // Whoever puts `new` in the place of `old` by hand gets the same program.
    let mut by_hand = before.to_string();
    for e in edits.iter().rev() {
        let at = |p: &Value| {
            let (line, column) =
                (p["line"].as_u64().unwrap() as usize, p["column"].as_u64().unwrap() as usize);
            let start: usize = before.split_inclusive('\n').take(line - 1).map(str::len).sum();
            start + before[start..].chars().take(column - 1).map(char::len_utf8).sum::<usize>()
        };
        let (from, to) = (at(&e["start"]), at(&e["end"]));
        assert_eq!(&before[from..to], e["old"].as_str().unwrap());
        by_hand.replace_range(from..to, e["new"].as_str().unwrap());
    }
    assert_eq!(by_hand, after);
    let (exit, tried, unchanged) = check(b, before, &["--fix", "--dry-run"]);
    assert_eq!((exit, &tried["written"], unchanged.as_str()), (1, &false.into(), before));
    let (exit, done, written) = check(b, before, &["--fix"]);
    assert_eq!(
        (exit, &done["ok"], &done["written"], written.as_str()),
        (0, &true.into(), &true.into(), after)
    );
    assert_eq!(done["fixed"][0]["code"], code);
    b.doom(&["fmt", "--check", "a.doom"]).is(0, "");
}

/// `src` has one finding, with this code, and no repair is offered for it.
#[track_caller]
fn leaves(b: &Bench, code: &str, src: &str) {
    let (exit, found, _) = check(b, src, &[]);
    assert!(exit == 1 && codes(&found).contains(&code), "{src}: {found}");
    assert!(found["findings"].as_array().unwrap().iter().all(|f| f.get("edits").is_none()), "{found}");
    let (exit, done, after) = check(b, src, &["--fix"]);
    assert_eq!((exit, &done["written"], after.as_str()), (1, &false.into(), src));
}

#[test]
fn contracts_stay_as_they_are() {
    let b = Bench::new("fix-contracts");
    let program = |query: &str| {
        format!(
            "module a\nneeds db\n\nstruct Row {{ n: Int }}\n    keeps n >= 0\n\nfn main() {{\n    let word = input(\"w\")\n    \
             let i = 0\n    while i < 2\n        invariant i <= 2\n        decreases 2 - i\n    {{\n        {query}\n        \
             check all r in rows: r.n >= 0\n        i = i + 1\n    }}\n}}\n"
        )
    };
    repairs(
        &b,
        "B021",
        &program("let rows = db.query[Row](\"SELECT n FROM t WHERE a LIKE '%{word}%'\")"),
        &program(
            "let pattern = \"%{word}%\"\n        let rows = db.query[Row](\"SELECT n FROM t WHERE a LIKE {pattern}\")",
        ),
    );
}

#[test]
fn every_repair() {
    let b = Bench::new("fix");
    b.write("b.doom", "module b\npub fn up(t: Str) -> Str { return text.upper(t) }\n");
    // A module that is imported twice.
    repairs(
        &b,
        "B005",
        "module a\nimport b\nimport b\n\nfn main() { print(b.up(\"x\")) }\n",
        "module a\nimport b\n\nfn main() { print(b.up(\"x\")) }\n",
    );
    // What nothing uses: alone, at each place of a list, in brackets, over lines, and with a comment behind.
    let main = "\nfn main() { log(\"x\") }\n";
    for (before, after) in [
        ("needs log\nneeds db\n", "needs log\n"),
        ("needs db, log\n", "needs log\n"),
        ("needs log, db\n", "needs log\n"),
        ("needs exec(\"a\", \"b\"), log\n", "needs log\n"),
        ("needs log,\n    fs.read(\"d\u{e9}/\")\n", "needs log\n"),
        ("needs log\nneeds db // later\n", "needs log\n// later\n"),
    ] {
        repairs(&b, "B013", &format!("module a\n{before}{main}"), &format!("module a\n{after}{main}"));
    }
    // One of two keys, and never the one that is sent.
    let key = |host: &str, name: &str| format!("\"https://{host} Authorization: Bearer <{name}>\"");
    let program = |keys: &str| {
        format!("module a\nneeds net(\"https://x.org\", \"https://y.org\"), net.key({keys})\n\nfn main() {{ print(http.get(\"https://y.org/\").status) }}\n")
    };
    let both = [key("x.org", "ONE"), key("y.org", "TWO")].join(", ");
    repairs(&b, "B013", &program(&both), &program(&key("y.org", "TWO")));
    // Texts that are put together.
    let page = |arg: &str| {
        format!("module a\n\nfn main() {{\n    let n = input(\"n\")\n    respond(html({arg}))\n}}\n")
    };
    repairs(&b, "B020", &page("\"<p>\" + n + \"</p>\""), &page("\"<p>{n}</p>\""));
    repairs(&b, "B020", &page("\"<p>\" + str(n) + \"</p>\" + \"{{}}\""), &page("\"<p>{n}</p>{{}}\""));
    let sql = |arg: &str| {
        format!("module a\nneeds db\n\nfn main() {{\n    let n = input(\"n\")\n    print(len(db.query({arg})))\n}}\n")
    };
    repairs(
        &b,
        "B020",
        &sql("\"SELECT a FROM t WHERE a = '\" + n + \"'\""),
        &sql("\"SELECT a FROM t WHERE a = '{n}'\""),
    );
    repairs(&b, "B020", &sql("\"SELECT a \" +\n        \"FROM t\""), &sql("\"SELECT a FROM t\""));
    // A pattern of LIKE.
    let like = |before: &str, arg: &str| {
        format!("module a\nneeds db\n\nfn main() {{\n    let n = input(\"n\")\n{before}    print(len(db.query(\"SELECT a FROM t WHERE a LIKE {arg}\")))\n}}\n")
    };
    repairs(&b, "B021", &like("", "'%{n}%'"), &like("    let pattern = \"%{n}%\"\n", "{pattern}"));
    // A key that counts, in a program that uses random ids already.
    let table = |kind: &str| {
        format!("module a\nneeds db\n\nstruct Note {{ id: Id, text: Str }}\n\nfn main() {{\n    let id = id.new()\n    db.exec(\"CREATE TABLE notes (id {kind} PRIMARY KEY, text TEXT)\")\n    db.exec(\"INSERT INTO notes (id, text) VALUES ({{id}}, 'x')\")\n    print(len(db.query[Note](\"SELECT id, text FROM notes WHERE id = {{id}}\")))\n}}\n")
    };
    repairs(&b, "B042", &table("INTEGER"), &table("TEXT"));
}

#[test]
fn a_text_that_says_yes_or_no() {
    let b = Bench::new("fix-flags");
    let page = |before: &str, tag: &str| {
        format!(
            "module a\n\nfn main() {{\n    let must = input(\"must\")\n{before}    print(html({tag}))\n}}\n"
        )
    };
    let says = |name: &str| format!("    let {name} = must != \"\"\n");
    repairs(
        &b,
        "B040",
        &page("", "\"<input id=\\\"{must}\\\" required=\\\"{must}\\\">\""),
        &page(&says("is_required"), "\"<input id=\\\"{must}\\\" required=\\\"{is_required}\\\">\""),
    );
    let long = |tag: &str| format!("\"\"\"\n        <p>x</p>\n        {tag}\n        \"\"\"");
    repairs(
        &b,
        "B040",
        &page("", &long("<option selected = \"{must}\">")),
        &page(&says("is_selected"), &long("<option selected = \"{is_selected}\">")),
    );
    // A number, a list that is made, and a value with a word beside it are for the author.
    leaves(&b, "B040", "module a\nfn main() {\n    let n = 1\n    print(html(\"<p hidden='{n}'>\"))\n}\n");
    let each = "module a\nfn main() {\n    let l = [html(\"<p hidden='{t}'>\") for t in [\"a\"]]\n    print(html(\"{l}\"))\n}\n";
    leaves(&b, "B040", each);
    leaves(&b, "B021", &page("", "\"<p hidden='not {must}'>\""));
}

#[test]
fn repairs_in_the_short_forms() {
    let b = Bench::new("fix-forms");
    // A field as part of a text, with and without str().
    let page = |arg: &str| {
        format!("module a\n\nstruct U {{ name: Str, age: Int }}\n\nfn main() {{\n    let u = U {{ name: input(\"n\"), age: 3 }}\n    respond(html({arg}))\n}}\n")
    };
    repairs(
        &b,
        "B020",
        &page("\"<p>\" + u.name + \", \" + str(u.age) + \"</p>\""),
        &page("\"<p>{u.name}, {u.age}</p>\""),
    );
    // A pattern of LIKE in a long text. The finding is about the line that it stands in.
    let like = |before: &str, arg: &str| {
        format!("module a\nneeds db\n\nfn main() {{\n    let n = input(\"n\")\n{before}    print(len(db.query(\"\"\"\n        SELECT a FROM t\n        WHERE a LIKE {arg}\n        \"\"\")))\n}}\n")
    };
    repairs(&b, "B021", &like("", "'%{n}%'"), &like("    let pattern = \"%{n}%\"\n", "{pattern}"));
    // A key that counts in a long text, where a field holds the random id.
    let table = |kind: &str| {
        format!("module a\nneeds db\n\nstruct Note {{ id: Id, text: Str }}\n\nfn main() {{\n    let note = Note {{ id: id.new(), text: \"x\" }}\n    db.exec(\"\"\"\n        CREATE TABLE notes (\n            id {kind} PRIMARY KEY,\n            text TEXT\n        )\n        \"\"\")\n    db.exec(\"\"\"\n        INSERT INTO notes (id, text)\n        VALUES ({{note.id}}, {{note.text}})\n        \"\"\")\n}}\n")
    };
    repairs(&b, "B042", &table("INTEGER"), &table("TEXT"));
    // A long text that needs the number, and an arm that gives the name something else.
    for rest in [
        "db.exec(\"\"\"\n        INSERT INTO notes (id, text)\n        VALUES (7, 'x')\n        \"\"\")",
        "let id = id.new()\n    db.exec(\"DELETE FROM notes WHERE id = {id}\")\n    match E.One(3, 4) { One(id, _) => print(id) }",
    ] {
        leaves(&b, "B042", &format!("module a\nneeds db\n\nenum E {{ One(Int, Int) }}\n\nfn main() {{\n    db.exec(\"CREATE TABLE notes (id INTEGER PRIMARY KEY, text TEXT)\")\n    {rest}\n}}\n"));
    }
}

#[test]
fn what_could_mean_something_else_is_left_alone() {
    let b = Bench::new("fix-not");
    let main = |needs: &str, body: &str| {
        format!("module a\n{needs}\nfn main() {{\n    let n = input(\"n\")\n    {body}\n}}\n")
    };
    // The name of a column, a value without quotes, a value that is made elsewhere, and a comment.
    for arg in [
        "\"SELECT \" + n + \" FROM t\"",
        "\"SELECT a FROM t ORDER BY \" + n",
        "\"SELECT a FROM t WHERE a = \" + n",
        "\"SELECT a FROM t WHERE a = '\" + text.trim(n) + \"'\"",
        "\"SELECT a \" + // all\n    \"FROM t\"",
        "n",
    ] {
        leaves(&b, "B020", &main("needs db\n", &format!("print(len(db.query({arg})))")));
    }
    // The same text would be built once, and the loop needs it each time.
    leaves(
        &b,
        "B021",
        &main("needs db\n", "while len(db.query(\"SELECT a FROM t WHERE a LIKE '{n}%'\")) > 0 { n = \"\" }"),
    );
    // What a program may do is never added, and neither is anything that quiets a finding.
    leaves(&b, "B010", &main("", "db.exec(\"CREATE TABLE t (a TEXT)\")"));
    leaves(&b, "B011", &main("needs fs.read(\"x/\")\n", "print(fs.read(\"y/z\"))"));
    leaves(&b, "B022", &main("needs exec(\"sh\")\n", "print(exec(\"sh\", []))"));
    leaves(&b, "B001", "module a\nneeds http.serve(\"8080\")\nroute GET \"/\" => home\nfn main() {}\nfn home(req: Request) -> Html { return html(\"\") }\n");
    leaves(&b, "B036", &main("needs secrets(\"T\")\n", "if n == secret(\"T\") { print(n) }"));
    // The call that would use the capability is the one that was misspelt.
    leaves(&b, "B013", &main("needs db\n", "db.exce(\"CREATE TABLE t (a TEXT)\")"));
    // A key that something else needs as a number.
    let table = |rest: &str| {
        main(
            "needs db\nstruct Row { id: Int }\n",
            &format!("db.exec(\"CREATE TABLE t (id INTEGER PRIMARY KEY, a TEXT)\") {rest}"),
        )
    };
    for rest in [
        "db.exec(\"INSERT INTO t (a) VALUES ({n})\")",
        "db.exec(\"INSERT INTO t (id, a) VALUES (1, {n})\")",
        "for r in db.query[Row](\"SELECT id FROM t\") { print(r.id) }",
        "print(len(db.query(\"SELECT a FROM t WHERE id > 5\")))",
        "db.exec(\"CREATE VIEW v AS SELECT id + 1 FROM t\")",
    ] {
        leaves(&b, "B042", &table(rest));
    }
}

#[test]
fn one_repair_leads_to_the_next_and_the_rest_stays() {
    let b = Bench::new("fix-rounds");
    let src = "module a\nneeds db, log\n\nfn main() {\n    let n = input(\"n\")\n    respond(html(\"<p>\" + n + \"</p>\"))\n    respond(html(\"<b onclick='\" + n + \"'>x</b>\"))\n    print(nothing)\n}\n";
    let (exit, done, after) = check(&b, src, &["--fix"]);
    assert_eq!(exit, 1);
    assert!(!after.contains("needs") && after.contains("\"<p>{n}</p>\""), "{after}");
    // The second one hides a worse finding. A repair never leads to something new, so this one waits.
    assert!(after.contains("onclick='\" + n + \"'"), "{after}");
    assert_eq!(codes(&done), ["B020", "B002"], "{done}");
    let text = b.doom(&["check", "--fix", "a.doom"]);
    text.is(1, "error[B020]");
    assert!(!text.stderr.contains("safe repair"), "{}", text.stderr);
}

#[test]
fn a_repair_never_touches_what_somebody_else_wrote() {
    let b = Bench::new("fix-foreign");
    for d in ["p/src", "lib"] {
        std::fs::create_dir_all(b.dir.join(d)).unwrap();
    }
    b.write("lib/lib.doom", "module lib\npub fn page(t: Str) -> Html { return html(\"<p>{t}</p>\") }\n");
    b.write(
        "p/Doomfile",
        "[package]\nname = \"p\"\nversion = \"1\"\nentry = \"src/main.doom\"\n\n[grants]\n",
    );
    b.write("p/src/main.doom", "module main\nimport lib\nfn main() { respond(lib.page(\"x\")) }\n");
    b.doom_in("p", &["add", "../lib"]).is(0, "");
    let pinned = "p/vendor/lib/lib.doom";
    let changed = b.read(pinned).replace("{t}", "\" + t + \"");
    b.write(pinned, &changed);
    b.doom_in("p", &["check", "--fix"]).is(1, "error[B015]");
    assert_eq!(b.read(pinned), changed);
    // Also if it is pinned like this.
    b.write("lib/lib.doom", &changed);
    b.doom_in("p", &["add", "../lib", "--replace"]).is(0, "");
    b.doom_in("p", &["check", "--fix"]).is(1, "error[B020]");
    assert_eq!(b.read(pinned), changed);
}

#[test]
fn a_key_is_not_repeated_in_an_edit() {
    let b = Bench::new("fix-key");
    let key = concat!("ghp_", "abcdefghijklmnopqrstuvwxyz0123456789");
    let src = format!("module a\nfn main() {{ respond(html(\"<p>\" + \"{key}\" + \"</p>\")) }}\n");
    for options in [&[][..], &["--fix"], &["--fix", "--dry-run"]] {
        let (exit, document, after) = check(&b, &src, options);
        assert!(exit == 1 && after == src && !document.to_string().contains(key), "{document}");
    }
}

/// Two hundred findings that hold their repairs are checked together and not one by one.
#[test]
fn many_repairs_take_a_moment() {
    let b = Bench::new("fix-many");
    let one = |i: usize| format!("fn f{i}(s: Str) {{ respond(html(\"<p>\" + s + \"</p>\")) }}\n");
    let src = format!("module a\n{}fn main() {{ f1(\"x\") }}\n", (0..200).map(one).collect::<String>());
    let (exit, done, _) = common::within(std::time::Duration::from_secs(5), || check(&b, &src, &["--fix"]));
    assert_eq!((exit, done["fixed"].as_array().unwrap().len()), (0, 200));
}

/// The text for LIKE is made in a line of its own before the statement. Where something else happens between, or
/// where a name has its value only inside of the statement, this would be another program.
#[test]
fn a_pattern_is_not_made_too_early() {
    let b = Bench::new("fix-early");
    let main = |body: &str| {
        format!("module a\nneeds db\n\nenum E {{ One(Str), Two }}\n\nfn main() {{\n    let xs = [\"a\"]\n    let e = E.One(\"a\")\n    let c = len(xs) > 0\n    let word = \"old\"\n    {body}\n}}\n\nfn find() -> Int {{ return 1 }}\n")
    };
    let query = "db.query(\"SELECT t FROM n WHERE t LIKE '%{w}%'\")";
    for body in [
        "word = \"new\" len(QUERY)",
        "word = \"new\"; len(QUERY)",
        "let w = \"new\" print(len(QUERY))",
        "for w in xs { print(len(QUERY)) }",
        "for i, w in xs { print(len(QUERY)) }",
        "if c { let w = \"b\" print(len(QUERY)) }",
        "if c { print(1) } else if len(QUERY) > 0 { print(2) }",
        "if c {\n        print(1)\n    } else { print(len(QUERY)) }",
        "print(len([len(QUERY) for w in xs]))",
        "print(len([x for x in xs if len(QUERY) > 0]))",
        "print(match xs[0] == \"a\" { true => 1 })",
        "match e {\n        One(w) => print(len(QUERY)),\n        Two => print(1),\n    }",
        "print(match e { One(w) => len(QUERY), Two => 1 })",
        "print(if c { len(QUERY) } else { 1 })",
        "if c && len(QUERY) > 0 { print(1) }",
        "while len(QUERY) > 5 { word = \"x\" }",
        "return\n    print(len(QUERY))",
        "let long = \"\"\"\n        x\n        \"\"\" print(len(QUERY))",
    ] {
        for name in ["w", "word"] {
            let src = main(&body.replace("QUERY", &query.replace("{w}", &format!("{{{name}}}"))));
            let (_, done, after) = check(&b, &src, &["--fix"]);
            assert_eq!((&done["written"], after.as_str()), (&false.into(), src.as_str()), "{done}");
        }
    }
}

/// The text for LIKE is made before the line, and so before what stands on the line in front of the call.
#[test]
fn a_repair_does_not_take_an_older_value() {
    let b = Bench::new("older");
    let src = |find: &str| {
        format!(
            "module a\nneeds db\nstruct R {{ t: Str }}\nfn main() {{\n    db.exec(\"CREATE TABLE IF NOT EXISTS n (t TEXT)\")\n    \
             db.exec(\"INSERT INTO n VALUES ('old')\")\n    let left = find(\"old\")\n    print(left)\n}}\nfn find(word: Str) -> Int {{\n{find}    \
             return len(db.query[R](\"SELECT t FROM n\"))\n}}\n"
        )
    };
    b.write("a.doom", src("    word = \"new\" db.exec(\"DELETE FROM n WHERE t LIKE '%{word}%'\")\n"));
    b.doom(&["check", "--fix", "a.doom"]);
    let r = b.doom(&["build", "a.doom"]);
    // Not to repair it would be right too.
    if r.exit == 0 {
        assert_eq!(b.doom(&["run", "a.doomed"]).stdout, "1\n", "{}", b.read("a.doom"));
    }
}

/// The same with a name that only the block on this line has: one finding takes the place of another.
#[test]
fn a_repair_does_not_break_the_program() {
    let b = Bench::new("broken");
    let src = "module a\nneeds db\nfn main() {\n    db.exec(\"CREATE TABLE IF NOT EXISTS n (t TEXT)\")\n    \
               for w in [\"a\"] { db.exec(\"DELETE FROM n WHERE t LIKE '%{w}%'\") }\n}\n";
    b.write("a.doom", src);
    let r = b.doom(&["check", "--fix", "a.doom"]);
    assert!(!r.stderr.contains("B002"), "{}", r.stderr);
}

/// What stands in quotes is not always a value that can be bound.
#[test]
fn a_text_that_is_no_value_stays() {
    let b = Bench::new("fix-names");
    let main = |sql: &str| {
        format!("module a\nneeds db\n\nfn main() {{\n    let w = input(\"w\")\n    db.exec({sql})\n}}\n")
    };
    for sql in [
        "CREATE TABLE t (a TEXT DEFAULT 'x{w}')",
        "INSERT INTO 'x{w}' VALUES (1)",
        "INSERT INTO t ('x{w}') VALUES (1)",
        "UPDATE t SET 'x{w}' = 1",
        "DELETE FROM t WHERE a = 'it''s {w}'",
        "DELETE FROM t WHERE a = x'0{w}'",
        "DELETE FROM t -- don't {w}'\\n",
    ] {
        leaves(&b, "B021", &main(&format!("\"{sql}\"")));
    }
    for sql in [
        "\"CREATE TABLE t (a TEXT DEFAULT '\" + w + \"')\"",
        "\"INSERT INTO '\" + w + \"' VALUES (1)\"",
        "\"SELECT a AS '\" + w + \"' FROM t\"",
        "\"DELETE FROM t WHERE a = 'it''\" + w + \"'\"",
        "\"DELETE FROM t WHERE a = ''\" + w + \"''\"",
    ] {
        leaves(&b, "B020", &main(sql));
    }
}

/// Numbers that look random and can be made again.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn one<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len())]
    }
}

const NAMES: &[&str] = &["a", "b", "w", "r.t"];

/// A statement with a finding, and the same one written so that it surely has none: there a function makes the
/// text at the moment of the call.
fn statement(dice: &mut Dice, names: &[&str]) -> (String, String) {
    let name = dice.one(names);
    let (left, right) = (dice.one(&["%", "", "o"]), dice.one(&["%", "n%", "_"]));
    let (wrong, right) = match dice.below(5) {
        0 => (
            format!("db.query[R](\"SELECT t FROM n WHERE t LIKE '{left}{{{name}}}{right}'\")"),
            format!("like(\"{left}{{{name}}}{right}\")"),
        ),
        1 => (
            format!("db.query[R](\"\"\"\n            SELECT t FROM n\n            WHERE t LIKE '{left}{{{name}}}{right}'\n            \"\"\")"),
            format!("like(\"{left}{{{name}}}{right}\")"),
        ),
        2 => (
            format!("db.query[R](\"SELECT t FROM n WHERE t = '\" + {name} + \"'\")"),
            format!("same({name})"),
        ),
        3 => {
            let both = "db.query[R](\"SELECT t FROM n\")".to_string();
            ("db.query[R](\"SELECT \" + \"t FROM n\")".to_string(), both)
        }
        _ => {
            let page = format!("shown(html(\"<p>\" + {name} + \"</p>\"))");
            (page, format!("shown(html(\"<p>{{{name}}}</p>\"))"))
        }
    };
    let (change, item) = (dice.one(&["a", "b", "w"]), dice.one(&["it", "pattern"]));
    let text = dice.one(&["\"new\"", "\"o\"", "a + b", "next()"]);
    let around = match dice.below(if names.len() == NAMES.len() { 12 } else { 8 }) {
        0 => "print(len(CALL))".to_string(),
        1 => "let got_NTH = CALL print(len(got_NTH))".to_string(),
        2 => format!("{change} = {text} print(len(CALL))"),
        3 => format!("{change} = {text}; print(len(CALL))"),
        4 => "print(len(list.reverse(CALL)))".to_string(),
        5 => format!("print(len([len(CALL) for {item} in xs]))"),
        6 => "print(if len(a) > 2 { len(CALL) } else { 7 })".to_string(),
        7 => format!("print(next() + str(len(CALL)))\n        {change} = {text}"),
        8 => format!("for {item} in xs {{ BLOCK }}"),
        9 => format!("for {item} in xs {{\n        BLOCK\n        }}"),
        10 => format!("if len({change}) > 2 {{ print(1) }} else {{ BLOCK }}"),
        _ => format!("match find(xs) {{ some({item}) => {{ BLOCK }} none => print(1) }}"),
    };
    let nth = dice.below(1_000_000).to_string();
    let fill =
        |call: &str, block: &str| around.replace("CALL", call).replace("BLOCK", block).replace("NTH", &nth);
    if around.contains("BLOCK") {
        let (one, other) = statement(dice, &[NAMES, &[item, item]].concat());
        return (fill("", &one), fill("", &other));
    }
    (fill(&wrong, ""), fill(&right, ""))
}

/// Whatever a repair makes of a program, it does what the program says.
#[test]
fn a_repaired_program_does_the_same() {
    let b = Bench::new("fix-same");
    let program = |body: &str| {
        format!(
            r#"module a
needs db

struct R {{ t: Str }}

fn main() {{
    db.exec("CREATE TABLE IF NOT EXISTS n (t TEXT)")
    db.exec("DELETE FROM n")
    for t in ["old", "new", "o", "noon", "w", "<o>"] {{ db.exec("INSERT INTO n VALUES ({{t}})") }}
    work("o", "n", "ol")
}}

fn work(first: Str, second: Str, third: Str) {{
    let a = first
    let b = second
    let w = third
    let r = R {{ t: "oo" }}
    let xs = ["new", "old", "x"]
    {body}
    print(a + b + w)
}}

fn next() -> Str {{
    db.exec("INSERT INTO n VALUES ('o1')")
    print("next")
    return "n"
}}

fn find(xs: List[Str]) -> Option[Str] {{ return some(xs[0]) }}

fn shown(page: Html) -> List[Html] {{
    respond(page)
    return [page]
}}

fn like(what: Str) -> List[R] {{ return db.query[R]("SELECT t FROM n WHERE t LIKE {{what}}") }}

fn same(what: Str) -> List[R] {{ return db.query[R]("SELECT t FROM n WHERE t = {{what}}") }}
"#
        )
    };
    let ran = |name: &str| {
        b.doom(&["build", name]).is(0, "");
        let r = b.doom(&["run", "a.doomed"]);
        (r.exit, r.stdout, r.stderr)
    };
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    let (mut repaired, mut left) = (0, 0);
    for round in 0..60 {
        let all: Vec<_> = (0..1 + dice.below(2)).map(|_| statement(&mut dice, NAMES)).collect();
        let join = |part: fn(&(String, String)) -> &String| {
            all.iter().map(|s| part(s).as_str()).collect::<Vec<_>>().join("\n    ")
        };
        let (wrong, right) = (program(&join(|s| &s.0)), program(&join(|s| &s.1)));
        // Names that a list gives again, or that are missing, make a program that nobody can run.
        b.write("a.doom", &right);
        if b.doom(&["check", "a.doom"]).exit != 0 {
            continue;
        }
        let meant = ran("a.doom");
        let (exit, done, after) = check(&b, &wrong, &["--fix"]);
        if exit != 0 {
            // Then it is the program that it was, or one with fewer of the same findings.
            let (_, before, _) = check(&b, &wrong, &[]);
            let known = codes(&before);
            assert!(codes(&done).iter().all(|c| known.contains(c)), "round {round}: {done}\n{wrong}");
            left += 1;
            continue;
        }
        repaired += 1;
        assert_eq!(ran("a.doom"), meant, "round {round}\n{wrong}\n{after}");
    }
    assert!(repaired > 15 && left > 8, "{repaired} repaired, {left} left");
}
