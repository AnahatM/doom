//! Databases, their migrations and traces, where a case of `conformance/data.json` cannot show it: programs that
//! are killed or start together, artifacts that somebody forged, and runs that differ only in their secrets.

mod common;

use common::Bench;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const COUNT: &str = "module c
needs db
struct N { n: Int }
fn main() { for r in db.query[N](\"SELECT count(*) AS n FROM t\") { print(r.n) } }
";

/// Starts `doom` without waiting for it.
fn start(b: &Bench, args: &[&str]) -> Child {
    let mut command = Command::new(env!("CARGO_BIN_EXE_doom"));
    command.args(args).current_dir(&b.dir).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap()
}

fn wait_for(what: &str, ready: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(120);
    while !ready() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

const ROWS: &str =
    "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1500000) SELECT i FROM n";

#[test]
fn a_migration_that_is_killed_leaves_nothing() {
    let b = Bench::new("killed");
    b.build(&format!(
        "module t\nneeds db\nmigrate \"1\" {{ db.exec(\"CREATE TABLE a (n INTEGER)\") }}\nmigrate \"2\" {{\n    \
         db.exec(\"CREATE TABLE b (n INTEGER)\")\n    db.exec(\"INSERT INTO b {ROWS}\")\n    \
         db.exec(\"INSERT INTO a SELECT count(*) FROM b\")\n}}\nfn main() {{ print(db.query(\"SELECT n FROM a\")) }}\n"
    ));
    let mut killed = 0;
    for _ in 0..3 {
        let mut run = start(&b, &["run", "t.doomed", "--db", "app.db"]);
        // The first migration is done, and the second one has begun to write.
        wait_for("the second migration", || {
            // What does not fit into the memory of the engine is beside the database before the end.
            let long = |name| std::fs::metadata(b.dir.join(name)).is_ok_and(|f| f.len() > 1_000_000);
            long("app.db") || long("app.db-wal")
        });
        let _ = run.kill();
        let _ = run.wait();
        killed += usize::from(ran(&b) == ["1"]);
    }
    assert!(killed > 0, "the migration was always faster");
    let done = b.doom(&["run", "t.doomed", "--db", "app.db"]);
    done.is(0, "");
    assert_eq!(done.stdout, "[[1500000]]\n");
    assert_eq!(ran(&b), ["1", "2"]);
}

/// The migrations on record.
fn ran(b: &Bench) -> Vec<String> {
    let status = b.doom(&["db", "status", "--db", "app.db", "--json"]);
    let document: Value = serde_json::from_str(&status.stdout).unwrap_or_default();
    let names = document["ran"].as_array().into_iter().flatten();
    names.map(|m| m["name"].as_str().unwrap().to_string()).collect()
}

#[test]
fn programs_that_start_together_migrate_once() {
    let b = Bench::new("together");
    let more: String = (0..10)
        .map(|i| format!("migrate \"more {i}\" {{ db.exec(\"INSERT INTO a (n) VALUES ({i})\") }}\n"))
        .collect();
    b.build(&format!(
        "module t\nneeds db\nmigrate \"first\" {{ db.exec(\"CREATE TABLE a (n INTEGER)\") }}\n{more}fn main() {{ \
         print(db.query(\"SELECT count(*) FROM a\")) }}\n"
    ));
    let all: Vec<Child> = (0..8).map(|_| start(&b, &["run", "t.doomed", "--db", "app.db"])).collect();
    for mut one in all {
        assert_eq!(one.wait().unwrap().code(), Some(0));
    }
    assert_eq!(b.doom(&["run", "t.doomed", "--db", "app.db"]).stdout, "[[10]]\n");
    assert_eq!(ran(&b).len(), 11);
}

#[test]
fn a_copy_while_somebody_writes_shows_one_moment() {
    let b = Bench::new("copy");
    b.build(
        "module t\nneeds db\nmigrate \"1\" {\n    db.exec(\"CREATE TABLE a (n INTEGER)\")\n    \
         db.exec(\"INSERT INTO a VALUES (0), (0)\")\n}\nfn main() {\n    let i = 0\n    while i < 400 {\n        \
         db.exec(\"UPDATE a SET n = n + 1\")\n        i = i + 1\n    }\n}\n",
    );
    let mut run = start(&b, &["run", "t.doomed", "--db", "app.db"]);
    wait_for("the first migration", || ran(&b).len() == 1);
    b.write("look.doom", "module look\nneeds db\nfn main() { print(db.query(\"SELECT count(DISTINCT n), count(*) FROM a\")) }\n");
    b.doom(&["build", "look.doom"]).is(0, "");
    for i in 0..4 {
        let copy = format!("copy{i}.db");
        b.doom(&["db", "backup", &copy, "--db", "app.db"]).is(0, "");
        assert_eq!(b.doom(&["run", "look.doomed", "--db", &copy]).stdout, "[[1, 2]]\n");
    }
    assert_eq!(run.wait().unwrap().code(), Some(0));
    let left = std::fs::read_dir(&b.dir)
        .unwrap()
        .filter(|f| f.as_ref().unwrap().file_name().to_string_lossy().starts_with("doom-copy"));
    assert_eq!(left.count(), 0);
    #[cfg(unix)]
    {
        let mode = std::fs::metadata(b.dir.join("copy0.db")).unwrap();
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&mode.permissions()) & 0o077, 0);
    }
}

/// A server keeps new rows beside the database for a while. They belong to a copy as well, also after it was
/// killed.
#[test]
fn a_copy_has_what_a_server_wrote_last() {
    let b = Bench::new("copy-server");
    b.build(
        "module t\nneeds db, http.serve(\"9711\")\nroute POST \"/\" public => add\nmigrate \"1\" { \
         db.exec(\"CREATE TABLE a (n INTEGER NOT NULL)\") }\nfn main() {}\nfn add(req: Request) -> Answer {\n    \
         db.exec(\"INSERT INTO a (n) VALUES (1)\")\n    return redirect(\"/\")\n}\n",
    );
    b.write(
        "look.doom",
        "module look\nneeds db\nfn main() { print(db.query(\"SELECT count(*) FROM a\")) }\n",
    );
    b.doom(&["build", "look.doom"]).is(0, "");
    let mut run = start(&b, &["run", "t.doomed", "--db", "app.db"]);
    let post = || -> std::io::Result<String> {
        let mut to = std::net::TcpStream::connect("127.0.0.1:9711")?;
        let head = "POST / HTTP/1.1\r\nHost: localhost:9711\r\nSec-Fetch-Site: same-origin\r\nContent-Length: 0\r\n\r\n";
        std::io::Write::write_all(&mut to, head.as_bytes())?;
        let mut answer = String::new();
        std::io::Read::read_to_string(&mut to, &mut answer)?;
        Ok(answer)
    };
    wait_for("the server", || post().is_ok_and(|a| a.starts_with("HTTP/1.1 303")));
    let count = |copy: &str| {
        b.doom(&["db", "backup", copy, "--db", "app.db"]).is(0, "");
        b.doom(&["run", "look.doomed", "--db", copy]).stdout
    };
    assert!(b.exists("app.db-wal"));
    assert_eq!(count("one.db"), "[[1]]\n");
    post().unwrap();
    assert_eq!(count("two.db"), "[[2]]\n");
    let _ = run.kill();
    let _ = run.wait();
    assert_eq!(ran(&b), ["1"]);
    assert_eq!(count("three.db"), "[[2]]\n");
}

/// Changes the body of `t.doomed` and seals it again, as somebody without a key could.
fn forge(b: &Bench, edit: impl FnOnce(&mut Value)) {
    let mut artifact: Value = serde_json::from_str(&b.read("t.doomed")).unwrap();
    let mut body = artifact["body"].take();
    edit(&mut body);
    b.write("t.doomed", doom_code::seal_artifact(body, None).unwrap());
}

#[test]
fn a_forged_table_of_lines_names_a_wrong_line_and_no_more() {
    let b = Bench::new("lines");
    let source = "module t\nfn main() {\n    print(1 / len(\"\"))\n}\n";
    let table = |body: &mut Value, file: &str| {
        let len = body["functions"]["main"]["code"].as_array().unwrap().len();
        body["verdict"]["lines"] = json!({ "files": [file], "functions": [[len, 4_000_000_000u32]] });
    };
    b.build(source);
    forge(&b, |body| table(body, "somewhere/else.doom"));
    b.doom(&["run", "t.doomed"]).is(3, "    at somewhere/else.doom:4000000000 in main\n");
    for file in ["\u{1b}[2J.doom", "a\naudit {}.doom", "\u{202e}.doom", "../t.doom", "C:\\t.doom"] {
        b.build(source);
        forge(&b, |body| table(body, file));
        for command in ["run", "judge", "inspect"] {
            let r = b.doom(&[command, "t.doomed"]);
            r.is(2, "J001");
            assert!(!format!("{}{}", r.stdout, r.stderr).contains(file), "{file:?}");
        }
    }
    // Without a table there is no line, and an older artifact has none.
    b.build(source);
    forge(&b, |body| drop(body["verdict"].as_object_mut().unwrap().remove("lines")));
    let r = b.doom(&["run", "t.doomed"]);
    r.is(3, "DOOMED[R003]");
    assert_eq!(r.stderr.lines().count(), 1, "{}", r.stderr);
}

/// Whoever reads a trace learns nothing about a secret: not from a value, and not from the steps.
#[test]
fn two_secrets_give_one_trace() {
    let b = Bench::new("two-secrets");
    let programs = [
        "struct User { name: Str, key: Str }\nfn main() {\n    let k = secret(\"KEY\")\n    let u = User { name: input(\"name\"), key: k }\n    \
         print(show(u, [k, \"x\"], put(map(), \"k\", k), some(k)))\n}\nfn show(u: User, l: List[Str], m: Map[Str], o: Option[Str]) -> Str {\n    \
         let all = [u.name, \"{u.key}\", l[0], l[1], (m[\"k\"] ?? \"\"), (o ?? \"none\")]\n    print(all)\n    print(\"{u.key}!\")\n    return u.name\n}",
        "fn main() {\n    let p = input(\"password\")\n    let r = Request { method: \"POST\", path: map(), query: map(), form: put(map(), \"password\", p), headers: \
         put(map(), \"cookie\", p), body: \"\" }\n    ask(r)\n    print(secret(\"KEY\"))\n}\nfn ask(r: Request) -> Request { return r }",
        "fn main() {\n    let k = secret(\"KEY\")\n    if secret.equals(k, input(\"token\")) { print(\"yes\") } else { print(\"no\") }\n    let e = k == \"\"\n    print(e)\n}",
        "fn main() {\n    let all = [\"{n} {secret(\"KEY\")}\" for n in [1, 2]]\n    print(all)\n}",
    ];
    for (nth, program) in programs.iter().enumerate() {
        let program = program
            .replace("{secret(\"KEY\")}", "{k}")
            .replace("    let all = [\"{n}", "    let k = secret(\"KEY\")\n    let all = [\"{n}");
        b.build(&format!("module t\nneeds secrets(\"KEY\")\n{program}\n"));
        for flag in ["--trace", "--trace-json"] {
            let run = |secret: &str| {
                let given = [format!("password={secret}"), format!("token=no{secret}")];
                let args = [
                    "run", "t.doomed", flag, "--input", "name=Ann", "--input", &given[0], "--input",
                    &given[1],
                ];
                let r = b.doom_with(&args, &[("DOOM_SECRET_KEY", secret)]);
                assert!(r.stderr.contains("REDACTED") && !r.stderr.contains(secret), "{nth}: {}", r.stderr);
                (r.exit, r.stdout, r.stderr)
            };
            assert_eq!(run("hunter2"), run("correct horse battery staple"), "{nth}");
        }
    }
}

/// The tools for agents and editors know the tables too.
#[test]
fn every_tool_finds_a_wrong_statement() {
    let b = Bench::new("tools");
    let source = "module t\nneeds db\nmigrate \"1\" { db.exec(\"CREATE TABLE a (name TEXT NOT NULL)\") }\nfn main() { print(len(db.query(\"SELECT nmae FROM a\"))) }\n";
    b.write("t.doom", source);
    b.doom(&["check", "t.doom"]).is(1, "t.doom:4: error[B046]: no column 'nmae' in a; did you mean 'name'?");
    let r = b.doom(&["check", "t.doom", "--json"]);
    let found: Value = serde_json::from_str(&r.stdout).unwrap();
    assert_eq!((&found["findings"][0]["line"], &found["findings"][0]["code"]), (&json!(4), &json!("B046")));
    // A build says it too, and the machine refuses the statement.
    let r = b.doom(&["build", "t.doom"]);
    r.is(0, "t.doom:4: warning[B046]");
    b.doom(&["run", "t.doomed"]).is(3, "    at t.doom:4 in main");
}

/// A password that a program calls by another name is hidden from the call that shows what it is, and in the
/// lines shortly before. So is what gives somebody a way in.
#[test]
fn a_trace_shows_no_password_and_no_token() {
    let b = Bench::new("trace-hidden");
    b.build(
        "module t\nneeds db, secrets(\"KEY\")\nfn main() {\n    let pw = typed(input(\"pw\"))\n    let h = password.hash(pw)\n    \
         if password.verify(pw, some(h)) && !secret.equals(input(\"other\"), \"x\") { print(\"yes\") }\n    \
         let token = random.bytes(32)\n    print(len(greeting(\"Bearer {token}\")))\n    \
         let mark = hmac(secret(\"KEY\"), token)\n    \
         db.exec(\"CREATE TABLE a (hash TEXT, mark TEXT, name TEXT)\")\n    \
         db.exec(\"INSERT INTO a VALUES ({h}, {mark}, 'ann')\")\n    \
         print(len(db.query(\"SELECT hash, mark, name FROM a\")))\n}\nfn typed(x: Str) -> Str { return x }\n\
         fn greeting(x: Str) -> Str { return x }\n",
    );
    for flag in ["--trace", "--trace-json"] {
        let args = [
            "run",
            "t.doomed",
            flag,
            "--input",
            "pw=correct \"horse\" battery",
            "--input",
            "other=guessed by eve",
        ];
        let r = b.doom_with(&args, &[("DOOM_SECRET_KEY", "the key")]);
        r.is(0, "password.hash");
        assert_eq!(r.stdout, "yes\n71\n1\n");
        for hidden in ["horse", "guessed by eve", "argon2", "the key"] {
            assert!(!r.stderr.contains(hidden), "{hidden}: {}", r.stderr);
        }
        // Neither a token nor a mark: nothing in hex is that long.
        let hex = |w: &str| w.len() >= 32 && w.bytes().all(|b| b.is_ascii_hexdigit());
        assert!(!r.stderr.split(|c: char| !c.is_ascii_alphanumeric()).any(hex), "{}", r.stderr);
        assert!(r.stderr.contains("ann"), "{}", r.stderr);
    }
}

/// Neither many statements nor short ones that stand for long ones hold anybody up.
#[test]
fn no_program_holds_up_the_check_of_its_sql() {
    let b = Bench::new("sql-slow");
    let columns: Vec<String> = (0..20).map(|i| format!("c{i}")).collect();
    let each = |form: &dyn Fn(&String) -> String| columns.iter().map(form).collect::<Vec<_>>().join(", ");
    let (all, fields) = (columns.join(", "), each(&|c| format!("{c}: Str")));
    let made = each(&|c| format!("{c} TEXT"));
    let mut many = format!(
        "module t\nneeds db\nstruct R {{ {fields} }}\nfn main() {{\n db.exec(\"CREATE TABLE t ({made})\")\n"
    );
    for i in 0..200 {
        let values = each(&|_| format!("'{i}'"));
        many += &format!(" db.exec(\"INSERT INTO t ({all}) VALUES ({values})\")\n");
        many += &format!(" print(len(db.query[R](\"SELECT {all} FROM t WHERE c0 = '{i}'\")))\n");
    }
    let doubled = |i: usize| format!("CREATE VIEW v{i} AS SELECT x.a FROM v{0} x, v{0} y", i - 1);
    let views: String =
        (1..16).map(|i| format!("migrate \"{i}\" {{ db.exec(\"{}\") }}\n", doubled(i))).collect();
    let uses: String = (0..5)
        .map(|i| format!("db.exec(\"DELETE FROM v0 WHERE a IN (SELECT a FROM v15) OR a = '{i}'\") "))
        .collect();
    let chain: String = (1..2_000)
        .rev()
        .map(|i| format!(" db.exec(\"CREATE VIEW v{i} AS SELECT a FROM v{}\")\n", i - 1))
        .collect();
    let head = "module t\nneeds db\n";
    for (name, src, exit, said) in [
        ("many statements", many + "}\n", 0, ""),
        (
            "views of views",
            format!("{head}migrate \"t\" {{ db.exec(\"CREATE TABLE v0 (a TEXT)\") }}\n{views}fn main() {{ {uses} }}\n"),
            1,
            "too many FROM clause terms",
        ),
        ("a long chain", format!("{head}fn main() {{\n{chain} db.exec(\"CREATE TABLE v0 (a TEXT)\")\n}}\n"), 0, "are not checked"),
    ] {
        b.write("t.doom", src);
        for command in ["check", "build"] {
            let r = common::within(Duration::from_secs(4), || b.doom(&[command, "t.doom"]));
            r.is(if command == "check" { exit } else { 0 }, said);
            assert_eq!(r.stderr.contains("not checked"), said.contains("not checked"), "{name}: {}", r.stderr);
        }
    }
}

/// Reading a statement is work too, also one that is wrong in the end.
#[test]
fn reading_a_statement_costs_fuel() {
    let b = Bench::new("sql-fuel");
    let with: String = (1..15)
        .map(|i| format!(", c{i} AS (SELECT DISTINCT x.a FROM c{0} x, c{0} y LIMIT 1)", i - 1))
        .collect();
    let views: String = (1..15)
        .map(|i| {
            format!(
                "    db.exec(\"CREATE VIEW v{i} AS SELECT DISTINCT x.a FROM v{0} x, v{0} y LIMIT 1\")\n",
                i - 1
            )
        })
        .collect();
    let with = |end: &str| format!("WITH c0 AS (SELECT a FROM t){with} {end}");
    for statement in
        [with("SELECT a FROM c14 WHERE 0"), with("SELECT nothing FROM c14"), "SELECT a FROM v14".into()]
    {
        b.build(&format!(
            "module t\nneeds db\nfn main() {{\n    db.exec(\"CREATE TABLE t (a TEXT)\")\n    \
             db.exec(\"CREATE VIEW v0 AS SELECT a FROM t\")\n{views}    for i in list.range(0, 100) {{\n        \
             print(len(db.query(\"{statement}\")))\n    }}\n}}\n"
        ));
        let r = common::within(Duration::from_secs(1), || b.doom(&["run", "t.doomed", "--fuel", "3000"]));
        r.is(3, "DOOMED[R010]");
        assert_eq!(r.stdout, "", "{statement:.60}");
    }
}

const INSERTS: &str = "module t
needs db
struct N { n: Int }
fn main() {
    db.exec(\"CREATE TABLE IF NOT EXISTS t (n INTEGER)\")
    for i in list.range(0, 1000) { db.exec(\"INSERT INTO t (n) VALUES ({i})\") }
    print(\"a thousand\")
    for i in list.range(0, 100000) { db.exec(\"INSERT INTO t (n) VALUES ({i})\") }
}
";

fn rows(b: &Bench) -> usize {
    let r = b.doom(&["run", "count.doomed", "--db", "app.db"]);
    r.is(0, "");
    r.stdout.trim().parse().unwrap()
}

/// `main` keeps its changes some at a time. Whoever hears of them finds them, whatever happens then.
#[test]
fn what_was_said_is_kept_when_the_program_is_killed() {
    let b = Bench::new("killed-main");
    b.build(INSERTS);
    b.write("count.doom", COUNT);
    b.doom(&["build", "count.doom"]).is(0, "");
    let mut command = Command::new(env!("CARGO_BIN_EXE_doom"));
    command.args(["run", "t.doomed", "--db", "app.db", "--fuel", "100000000"]).current_dir(&b.dir);
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut said = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut said).unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(said.trim(), "a thousand");
    assert!((1000..=101_000).contains(&rows(&b)), "{}", rows(&b));
}

/// Another program changes the same database while a long `main` goes on. It must not wait for its end.
#[test]
fn a_long_main_lets_others_in() {
    let b = Bench::new("long-main");
    // It goes on until it is stopped.
    b.build(
        &INSERTS
            .replace(
                "    for i in list.range(0, 100000) {",
                "    while true { for i in list.range(0, 1000) {",
            )
            .replace("({i})\") }\n}", "({i})\") } }\n}"),
    );
    let other = "module o\nneeds db\nfn main() { db.exec(\"INSERT INTO t (n) VALUES (-1)\") }\n";
    b.write("other.doom", other);
    b.write("count.doom", COUNT.replace("FROM t", "FROM t WHERE n = -1"));
    for file in ["other.doom", "count.doom"] {
        b.doom(&["build", file]).is(0, "");
    }
    // The first run makes the table.
    b.write("make.doom", "module m\nneeds db\nfn main() { db.exec(\"CREATE TABLE t (n INTEGER)\") }\n");
    b.doom(&["build", "make.doom"]).is(0, "");
    b.doom(&["run", "make.doomed", "--db", "app.db"]).is(0, "");
    let mut long = start(&b, &["run", "t.doomed", "--db", "app.db", "--fuel", "100000000000"]);
    for _ in 0..10 {
        b.doom(&["run", "other.doomed", "--db", "app.db"]).is(0, "");
    }
    let goes_on = long.try_wait().unwrap().is_none();
    long.kill().unwrap();
    long.wait().unwrap();
    assert!(goes_on, "the long program ended");
    assert_eq!(rows(&b), 10);
}
