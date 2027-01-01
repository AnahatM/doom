//! Command-line behaviour (SPEC.md section 2) and whole programs.

mod common;

use common::Bench;

#[test]
fn a_refused_build_writes_nothing_and_reports_every_finding() {
    let b = Bench::new("refused");
    b.write("t.doom", "module t\nfn main() {\n    fs.read(input(\"p\"))\n    launch()\n}");
    let r = b.doom(&["build", "t.doom"]);
    r.is(1, "t.doom:3: error[B010]:");
    r.is(1, "t.doom:4: error[B003]:");
    r.is(1, "build refused: no artifact was produced");
    assert!(!b.exists("t.doomed"));
    for (src, code) in [
        (&b"module t fn main() { \xff }"[..], "error[B001]"),
        (b"module t\nfn main( {", "t.doom:2: error[B001]"),
    ] {
        b.write("t.doom", src);
        b.doom(&["build", "t.doom"]).is(1, code);
    }
    b.doom(&["build", "missing.doom"]).is(1, "build refused");
    assert!(!b.exists("t.doomed"));
}

#[test]
fn building_never_overwrites_source() {
    let b = Bench::new("overwrite");
    b.write("t.doom", "module t fn main() { }");
    b.write("notes", "module t fn main() { }");
    b.doom(&["build", "t.doom", "-o", "t.doom"]).is(1, "source");
    b.doom(&["build", "notes", "-o", "other.DOOM"]).is(1, "source");
    b.doom(&["build", "notes", "-o", "notes"]).is(1, "source");
    assert_eq!(b.read("t.doom"), "module t fn main() { }");
}

#[test]
fn source_is_never_executed_directly() {
    let b = Bench::new("source");
    b.write("t.doom", "module t fn main() { print(1) }");
    for cmd in ["run", "judge", "inspect"] {
        let r = b.doom(&[cmd, "t.doom"]);
        r.is(2, "refused");
        assert_eq!(r.stdout, "");
    }
}

#[test]
fn usage_errors_exit_2() {
    let b = Bench::new("usage");
    b.build("module t fn main() { }");
    b.doom(&["run", "t.doomed", "--input", "novalue"]).is(2, "NAME=VALUE");
    b.doom(&["run", "t.doomed", "--fuel", "-1"]).is(2, "");
    b.doom(&["run"]).is(2, "");
    b.doom(&["launch"]).is(2, "");
}

#[test]
fn hardening_is_printed_and_recorded() {
    let b = Bench::new("hardening");
    b.write("t.doom", "module t\nneeds secrets(\"K\")\nfn main() {\n print(secret(\"K\"))\n}");
    let r = b.doom(&["build", "t.doom"]);
    assert!(r.stdout.starts_with("t.doom:4: hardened: print()"), "{}", r.stdout);
    let shown = b.doom(&["inspect", "t.doomed"]).stdout;
    assert!(shown.contains("\"line\":4") && shown.contains("\"compiler\": \"doom/"), "{shown}");
}

#[test]
fn secrets_never_reach_the_terminal_or_the_audit_log() {
    let b = Bench::new("secrets").env("DOOM_SECRET_K", "hunter2");
    let src =
        |body: &str| format!("module t needs secrets(\"K\") fn main() {{ let k = secret(\"K\") {body} }}");
    let r = b.run(&src("print([k, 1]) print(hash(k))"), &["--audit"]);
    r.is(0, "\"event\":\"secret.read\"");
    r.is(0, "\"event\":\"redacted\"");
    let silent = |r: &common::Ran| {
        assert!(!r.stdout.contains("hunter2") && !r.stderr.contains("hunter2"), "{}", r.stderr);
    };
    // Dooms of a program that holds a secret must not echo it.
    for body in ["print([k][1])", "print(password.hash(k))"] {
        let r = b.run(&src(body), &["--audit"]);
        r.is(3, "\"event\":\"doomed\"");
        silent(&r);
    }
    // These would stop or go on depending on the secret, so there is no program at all.
    for body in [
        "print([1][len(k)])",
        "print(int(k))",
        "print(expect(k, \"[0-9]\"))",
        "print(int([1, k][1]))",
        "print(1 / (len(k) - len(k)))",
    ] {
        std::fs::write(b.dir.join("t.doom"), src(body)).unwrap();
        let r = b.doom(&["build", "t.doom"]);
        r.is(1, "B036");
        silent(&r);
    }
}

#[test]
fn a_missing_secret_is_r050() {
    let b = Bench::new("missing-secret");
    b.run("module t needs secrets(\"K\") fn main() { print(secret(\"K\")) }", &[]).is(3, "R050");
}

#[test]
fn budgets_are_exact() {
    let b = Bench::new("budgets");
    // CONST CALLB POP CONST RET
    let src = "module t fn main() { print(1) }";
    b.run(src, &["--fuel", "5"]).is(0, "");
    b.run(src, &["--fuel", "4"]).is(3, "R010");
    let depth = |n: u32| {
        format!("module t fn f(n: Int) -> Int {{ if n == 0 {{ return 0 }} return f(n - 1) }} fn main() {{ f({n}) }}")
    };
    // main is at depth 0, so f(199) reaches depth 200.
    b.run(&depth(199), &[]).is(0, "");
    b.run(&depth(200), &[]).is(3, "R011");
}

#[test]
fn the_database_persists_between_runs() {
    let b = Bench::new("persist");
    b.run("module t needs db fn main() { print(db.exec(\"CREATE TABLE t (n INTEGER)\")) print(db.exec(\"INSERT INTO t VALUES (7)\")) }", &["--db", "app.db"]).is(0, "");
    let r =
        b.run("module t needs db fn main() { print(db.query(\"SELECT n FROM t\")) }", &["--db", "app.db"]);
    assert_eq!(r.stdout, "[[7]]\n");
}

#[test]
fn programs_over_a_machine_limit_are_refused_at_build() {
    let b = Bench::new("limits");
    let items = "1,".repeat(1_100);
    let vars: String = (0..4_100).map(|i| format!("let v{i} = 0 ")).collect();
    for body in [format!("let a = [{items}]"), vars] {
        b.write("t.doom", format!("module t fn main() {{ {body} }}"));
        b.doom(&["build", "t.doom"]).is(1, "error[B001]");
        assert!(!b.exists("t.doomed"));
    }
}

#[test]
fn hostile_source_never_crashes_the_compiler() {
    let b = Bench::new("nesting");
    for body in [
        "(".repeat(500_000),
        "-".repeat(500_000) + "1",
        "1".to_string() + &" + 1".repeat(200_000),
        "if true { ".repeat(200_000),
    ] {
        b.write("t.doom", format!("module t fn main() {{ {body} }}"));
        b.doom(&["build", "t.doom"]).is(1, "error[B001]");
    }
    // The deepest program the parser accepts must also survive every later pass.
    let deep = format!(
        "module t fn main() {{ print(1{}) {} print({}2{}) {} }}",
        " + 1".repeat(990),
        "if true { ".repeat(75),
        "(".repeat(40),
        ")".repeat(40),
        "} ".repeat(75)
    );
    let r = b.run(&deep, &[]);
    r.is(0, "");
    assert_eq!(r.stdout, "991\n2\n");
    let loops: String = (0..80).map(|i| format!("for x{i} in [{i}] {{ ")).collect();
    let arms: String = (0..60).map(|i| format!("match some({i}) {{ none => 0, some(y{i}) => ")).collect();
    let options = format!("{}1{}", "some(".repeat(90), ")".repeat(90));
    let deep = format!(
        "module t fn main() {{ {loops} print(x79) {} print({arms} y59 {}) print({options} == {options}) }}",
        "} ".repeat(80),
        "}".repeat(60),
    );
    let r = b.run(&deep, &[]);
    r.is(0, "");
    assert_eq!(r.stdout, "79\n59\ntrue\n");
}

#[test]
fn a_program_needs_the_oldest_runtime_that_is_safe() {
    let b = Bench::new("version");
    let version = |src: &str| {
        b.build(src);
        serde_json::from_str::<serde_json::Value>(&b.read("t.doomed")).unwrap()["body"]["version"].clone()
    };
    let types = "module t struct P { x: Int } fn main() { for p in [some(P { x: 1 })] { match p { some(q) => print(q.x), none => print(0) } } }";
    assert_eq!(version(types), 1);
    assert_eq!(version("module t fn main() { print(len(map())) }"), 2);
    assert_eq!(version("module t fn main() { print(time.now()) }"), 4);
    assert_eq!(version("module t fn main() { print(id.new()) }"), 5);
    for new in ["json.read[Int](\"1\")", "text.decimal(\"1\", 0)"] {
        assert_eq!(
            version(&format!("module t fn main() {{ match {new} {{ some(n) => print(n), none => {{}} }} }}")),
            9
        );
    }
    for new in ["time.day(0)", "list.sum([1])", "text.repeat(\"a\", 2)", "len(text.lines(\"a\"))"] {
        assert_eq!(version(&format!("module t fn main() {{ print({new}) }}")), 10);
    }
    let upload = "module t needs http.serve(\"8080\") route POST \"/\" public upload => f fn main() {} \
                  fn f(req: Request, files: Map[Upload]) -> Json { return json(len(files)) }";
    assert_eq!(version(upload), 10);
    assert_eq!(
        version(
            &upload
                .replace(" upload =>", " =>")
                .replace(", files: Map[Upload]", "")
                .replace("len(files)", "1")
        ),
        4
    );
    let ids = "module t needs db struct R { id: Id } fn main() ";
    assert_eq!(version(&format!(r#"{ids} {{ db.query[R]("select 'x' where 1 = 0") }}"#)), 5);
    // Older runtimes would let `javascript:` through.
    assert_eq!(version(r#"module t fn main() { let u = input("u") respond(html("<p title='{u}'>")) }"#), 1);
    assert_eq!(version(r#"module t fn main() { let u = input("u") respond(html("<a href='{u}'>")) }"#), 4);
}

#[test]
fn the_examples_do_what_they_say() {
    let b = Bench::new("examples").env("DOOM_SECRET_API_KEY", "sk-123");
    let example = |name: &str| {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/");
        std::fs::read_to_string(format!("{path}{name}.doom")).unwrap()
    };
    assert_eq!(b.run(&example("hello"), &[]).stdout, "fib: [0, 1, 1, 2, 3, 5, 8, 13, 21, 34]\n");

    std::fs::create_dir_all(b.dir.join("data")).unwrap();
    b.write("data/notes.txt", "notes");
    let lookup = |name: &str| {
        let r = b.run(&example("userlookup"), &["--input", name, "--input", "page=notes.txt"]);
        r.is(0, "");
        assert!(!r.stdout.contains("sk-123"));
        r.stdout
    };
    assert!(lookup("name=alice").contains("<li>likes &lt;b&gt;bold&lt;/b&gt; claims</li>"));
    assert!(lookup("name=bob").contains("<li>no bio</li>"));
    assert!(lookup("name=x' OR '1'='1").contains("0 match(es)"));

    // These run until they are stopped; `server.json` has the same kind of program with visitors.
    b.build(&example("guestbook"));
    b.build(&example("notes"));

    b.write("t.doom", example("exfiltrate"));
    let r = b.doom(&["build", "t.doom"]);
    r.is(1, "error[B030]");
    assert_eq!(r.stderr.matches("error[").count(), 7, "{}", r.stderr);
}

#[test]
fn a_build_reports_to_programs() {
    let b = Bench::new("json");
    b.write("t.doom", "module t\nneeds db\nfn main() {\n    let q = input(\"q\")\n    db.query(\"SELECT \" + q)\n    print(1 + \"a\")\n}\n");
    let json = |args: &[&str], exit: i32| {
        let r = b.doom(args);
        r.is(exit, "");
        assert_eq!(r.stderr, "", "everything is in the document");
        serde_json::from_str::<serde_json::Value>(&r.stdout).unwrap()
    };
    let refused = json(&["build", "t.doom", "--json"], 1);
    assert_eq!((&refused["ok"], &refused["artifact"]), (&false.into(), &serde_json::Value::Null));
    let found = refused["findings"].as_array().unwrap();
    let codes: Vec<_> =
        found.iter().map(|f| (f["code"].as_str().unwrap(), f["line"].as_u64().unwrap())).collect();
    assert_eq!(codes, [("B020", 5), ("B040", 6)]);
    assert_eq!(found[0]["file"], "t.doom");
    assert!(found.iter().all(|f| f["message"].is_string() && f["title"].is_string()));
    assert!(found[0]["fix"].as_str().unwrap().contains("{name}"));
    let rules = refused["rules"].as_object().unwrap();
    assert_eq!(rules.keys().collect::<Vec<_>>(), ["B020", "B040"]);
    assert!(rules["B020"]["example"]["right"].as_str().unwrap().contains("WHERE name = {name}"));
    assert!(!b.dir.join("t.doomed").exists());

    let missing = json(&["build", "none.doom", "--json"], 1);
    assert!(missing["findings"][0]["message"].as_str().unwrap().contains("none.doom"));
    assert_eq!(missing["findings"][0].get("code"), None);

    b.write("t.doom", "module t\nfn main() { respond(input(\"q\")) }\n");
    let built = json(&["build", "t.doom", "--json"], 0);
    assert_eq!((&built["ok"], &built["artifact"]), (&true.into(), &"t.doomed".into()));
    assert_eq!((&built["findings"], &built["capabilities"]), (&serde_json::json!([]), &"none".into()));
    assert_eq!(built["hardened"][0]["line"], 2);
    assert!(b.dir.join("t.doomed").exists());
}

#[test]
fn a_report_repeats_no_secret() {
    let b = Bench::new("json-secret");
    b.write(
        "t.doom",
        "module t\nfn main() {\n    let password = \"my-own-word-7\"\n    print(len(password))\n}\n",
    );
    for args in [&["build", "t.doom", "--json"][..], &["build", "t.doom"]] {
        let r = b.doom(args);
        assert!(r.stdout.contains("B033") || r.stderr.contains("B033"));
        assert!(
            !r.stdout.contains("my-own-word-7") && !r.stderr.contains("my-own-word-7"),
            "{} {}",
            r.stdout,
            r.stderr
        );
    }
}

#[test]
fn codes_are_explained() {
    let b = Bench::new("explain");
    let r = b.doom(&["explain", "b020"]);
    r.is(0, "");
    for part in ["B020: ", "What to do: ", "\nWrong:\n", "\nRight:\n", "CWE-89"] {
        assert!(r.stdout.contains(part), "{part}: {}", r.stdout);
    }
    let one: serde_json::Value =
        serde_json::from_str(&b.doom(&["explain", "R041", "--json"]).stdout).unwrap();
    assert_eq!((&one["code"], one.get("example")), (&"R041".into(), None));
    let all: serde_json::Value = serde_json::from_str(&b.doom(&["explain", "--json"]).stdout).unwrap();
    assert_eq!(all.as_array().unwrap().len(), b.doom(&["explain"]).stdout.lines().count());
    b.doom(&["explain", "B999"]).is(1, "there is no code");
}
