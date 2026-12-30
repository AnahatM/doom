use crate::check;

const CAPS: &str =
    "needs secrets(\"K\"), net(\"a.example\"), db, exec(\"echo\"), fs.read(\"data/\"), fs.write(\"out\")";

/// Uses them, because a permission that nothing uses is B013.
const ALL: &str =
    "fn all() { print(secret(\"K\")) net.send(\"a.example\", \"\") db.exec(\"\") exec(\"echo\", []) \
                   fs.read(\"data/x\") fs.write(\"out/x\", \"\") }";

fn codes(src: &str) -> Vec<&'static str> {
    match check(&[doom_syntax::parse(src).unwrap()]) {
        Ok(_) => Vec::new(),
        Err(f) => f.into_iter().map(|f| f.code).collect(),
    }
}

/// Codes for the body of `main`, with every capability declared.
fn body(src: &str) -> Vec<&'static str> {
    codes(&format!("module t {CAPS} {ALL} fn id(x: Str) -> Str {{ return x }} fn main() {{ {src} }}"))
}

fn notes(src: &str) -> usize {
    let count = |src: &str| {
        let src = format!("module t {CAPS} {ALL}\nfn main() {{ {src} }}");
        check(&[doom_syntax::parse(&src).unwrap()]).unwrap().notes.len()
    };
    count(src) - count("")
}

#[test]
fn every_sink_refuses_secrets() {
    let ok: [&str; 0] = [];
    for sink in [
        "respond(k)",
        "net.send(\"a.example\", k)",
        "net.send(k, \"x\")",
        "exec(\"echo\", [k])",
        "fs.read(k)",
        "fs.write(\"out/x\", k)",
        "fs.write(k, \"x\")",
        "db.exec(\"INSERT INTO t VALUES ({k})\")",
        "db.query(\"SELECT {k}\")",
        "print(html(\"{k}\"))",
    ] {
        assert_eq!(body(&format!("let k = secret(\"K\") {sink}")), ["B030"], "{sink}");
    }
    for fine in ["print(k)", "print(hash(k))", "net.send(\"a.example\", hash(k))"] {
        assert_eq!(body(&format!("let k = secret(\"K\") {fine}")), ok, "{fine}");
    }
}

#[test]
fn secrets_are_followed_through_every_expression() {
    for e in [
        "id(k)",
        "\"v={k}\"",
        "[1, k]",
        "[k][0]",
        "k + \"a\"",
        "str(k)",
        "len(k)",
        "push([], k)",
        "k == \"a\"",
        "!(k == \"a\")",
    ] {
        assert_eq!(body(&format!("let k = secret(\"K\") respond({e})")), ["B030"], "{e}");
    }
    for e in ["int(k)", "expect(k, \"[a-z]+\")", "[1, 2][len(k)]", "-len(k)"] {
        assert_eq!(body(&format!("let k = secret(\"K\") respond({e})")), ["B036", "B030"], "{e}");
    }
}

#[test]
fn labels_join_across_branches_and_loops() {
    let secret_in =
        |code: &str| body(&format!("let k = secret(\"K\") let a = \"1\" let b = \"1\" let c = \"1\" {code}"));
    assert_eq!(secret_in("if a == b { a = k } respond(a)"), ["B030"]);
    assert_eq!(secret_in("if a == b { } else { a = k } respond(a)"), ["B030"]);
    // The label needs several rounds to travel from k to a.
    assert_eq!(secret_in("while true { a = b b = c c = k } respond(a)"), ["B030"]);
    assert_eq!(secret_in("while true { respond(a) a = k }"), ["B030"]);
    assert_eq!(secret_in("a = k a = b respond(a)"), [""; 0]);
}

#[test]
fn labels_cross_mutual_recursion() {
    let src = |leak: &str| {
        format!(
            "module t {CAPS} {ALL} fn even(x: Str, n: Int) -> Str {{ if n == 0 {{ return x }} return odd(x, n - 1) }}
         fn odd(x: Str, n: Int) -> Str {{ if n == 0 {{ return \"0\" }} return even(x, n - 1) }}
         fn main() {{ respond(even({leak}, 4)) }}"
        )
    };
    assert_eq!(codes(&src("secret(\"K\")")), ["B030"]);
    assert_eq!(codes(&src("\"1\"")), [""; 0]);
}

#[test]
fn untrusted_values_never_pick_a_destination() {
    for h in [
        "input(\"h\")",
        "id(input(\"h\"))",
        "fs.read(\"data/x\")",
        "exec(\"echo\", [])",
        "net.send(\"a.example\", 1)",
        "str(db.query(\"SELECT 1\")[0][0])",
        "\"x{u}\"",
        "\"{h}\"",
    ] {
        assert_eq!(
            body(&format!("let u = input(\"u\") let h = html(\"{{u}}\") net.send({h}, 1)")),
            ["B031"],
            "{h}"
        );
    }
    assert_eq!(body("net.send(expect(input(\"h\"), \"[a-z.]+\"), 1)"), [""; 0]);
}

#[test]
fn definite_assignment() {
    assert_eq!(body("print(x)"), ["B002"]);
    assert_eq!(body("x = 1"), ["B002"]);
    assert_eq!(body("if true { let x = 1 } print(x)"), ["B002"]);
    assert_eq!(body("while true { let x = 1 } print(x)"), ["B002"]);
    assert_eq!(body("if true { let x = 1 } else { let x = 2 } print(x)"), [""; 0]);
    assert_eq!(body("print(\"{x}\")"), ["B002"]);
    assert_eq!(body("db.query(\"SELECT {x}\")"), ["B002"]);
}

#[test]
fn names_and_arity() {
    assert_eq!(body("nope(1)"), ["B003"]);
    assert_eq!(body("id()"), ["B003"]);
    assert_eq!(body("print(1, 2)"), ["B003"]);
    assert_eq!(codes("module t fn f() { }"), ["B004"]);
    assert_eq!(codes("module t fn main(x: Int) { }"), ["B004"]);
    assert_eq!(codes("module t fn main() { } fn main() { }"), ["B005"]);
    assert_eq!(codes("module t fn main() { } fn len(x: Int) { }"), ["B005"]);
    assert_eq!(codes("module t fn main() { } fn f(a: Int, a: Int) { }"), ["B005"]);
}

#[test]
fn capabilities_and_literal_resources() {
    assert_eq!(codes("module t needs power fn main() { }"), ["B001"]);
    for (call, cap) in [
        ("secret(\"K\")", true),
        ("db.query(\"SELECT 1\")", false),
        ("exec(\"echo\", [])", true),
        ("fs.read(\"data/x\")", true),
        ("fs.write(\"out\", 1)", true),
        ("net.send(\"a.example\", 1)", true),
    ] {
        let want: &[&str] = if cap { &["B010", "B011"] } else { &["B010"] };
        assert_eq!(codes(&format!("module t fn main() {{ {call} }}")), want, "{call}");
    }
    for call in [
        "secret(\"X\")",
        "exec(\"rm\", [])",
        "fs.read(\"data/../x\")",
        "fs.write(\"output\", 1)",
        "net.send(\"b\", 1)",
    ] {
        assert_eq!(body(call), ["B011"], "{call}");
    }
    for root in ["/etc", "../x", "C:/x", "a/../../b"] {
        assert_eq!(
            codes(&format!(
                "module t needs fs.read(\"{root}\") fn main() {{ print(fs.read(input(\"p\"))) }}"
            )),
            ["B011"],
            "{root}"
        );
    }
}

#[test]
fn code_positions_need_literals() {
    for call in [
        "html(x)",
        "db.query(x)",
        "db.exec(\"a\" + \"b\")",
        "exec(x, [])",
        "secret(x)",
        "expect(x, x)",
        "expect(x, \"{x}\")",
    ] {
        assert_eq!(body(&format!("let x = \"echo\" {call}")), ["B020"], "{call}");
    }
    assert_eq!(body("expect(\"a\", \"(a\")"), ["B021"]);
    assert_eq!(body("expect(\"a\", \"\\\\d\")"), ["B021"]);
}

#[test]
fn unreachable_functions_are_checked_and_every_finding_is_reported() {
    assert_eq!(codes("module t fn main() { } fn f(x: Str) { net.send(input(\"h\"), x) }"), ["B010", "B031"]);
    let f = check(&[
        doom_syntax::parse("module t fn main() {\n print(b)\n print(a)\n print(a) print(a) }").unwrap()
    ])
    .unwrap_err();
    assert_eq!(f.iter().map(|f| f.line).collect::<Vec<_>>(), [2, 3, 4]);
}

#[test]
fn hardening_is_noted() {
    assert_eq!(notes("let x = input(\"x\") db.exec(\"INSERT INTO t VALUES ('{x}')\")"), 1);
    assert_eq!(notes("print(secret(\"K\")) respond(1)"), 2);
    assert_eq!(notes("let x = 1 respond(html(\"{x}\"))"), 1);
    assert_eq!(notes("print(fs.read(input(\"p\"))) exec(\"echo\", [input(\"a\")])"), 2);
    assert_eq!(notes("print(1) respond(html(\"x\")) fs.read(\"data/x\")"), 0);
}

#[test]
fn hostile_programs_are_refused_not_hung() {
    // Without shared results this call graph would be analysed 2^60 times.
    let mut src = format!(
        "module t {CAPS} {ALL} fn main() {{ if f0(1) {{ }} }} fn f60(x: Int) -> Bool {{ return f0(x) }}"
    );
    for i in 0..60 {
        src += &format!(" fn f{i}(x: Int) -> Bool {{ return f{}(x) == f{}(x) }}", i + 1, i + 1);
    }
    assert_eq!(codes(&src), [""; 0]);
    let vars: String = (0..=150).map(|i| format!("let v{i} = \"\" ")).collect();
    let moves: String = (0..150).map(|i| format!("v{i} = v{} ", i + 1)).collect();
    let src =
        format!("{vars} v150 = input(\"x\") {} {moves} {}", "while true { ".repeat(150), "} ".repeat(150));
    let found = body(&src);
    assert!(found.is_empty() || found == ["B001"], "{found:?}");
}

// Every typing rule has an accepted and a refused program in conformance/types.json. These are the
// cases a program written by hand would not show.

#[test]
fn hostile_types_are_refused_not_hung() {
    // Each statement wraps the last type once more, past the depth any value can have.
    for wrap in ["[x]", "some(x)", "put(map(), \"k\", x)"] {
        let src = format!("let x = 1 {}", format!("let x = {wrap} ").repeat(5_000));
        assert!(body(&src).iter().all(|c| *c == "B040"), "{wrap}");
        assert!(!body(&src).is_empty(), "{wrap}");
    }
    // Unknown types chained in both directions, then joined into one that would hold itself.
    let lists: String = (0..300).map(|i| format!("let l{i} = [] ")).collect();
    let up: String = (0..299).map(|i| format!("l{i} = push(l{i}, l{}) ", i + 1)).collect();
    let down: String = (0..299).rev().map(|i| format!("l{i} = push(l{i}, l{}) ", i + 1)).collect();
    for chain in [up, down] {
        let found = body(&format!("{lists}{chain} l299 = push(l299, l0) print(l0 == l1)"));
        assert!(!found.is_empty() && found.iter().all(|c| *c == "B040"), "{found:?}");
    }
    let same: String = (0..299).map(|i| format!("if l{i} == l{} {{ }} ", i + 1)).collect();
    assert_eq!(body(&format!("{lists}{same} l0 = push(l0, 1) print(l299[0] + 1)")), [""; 0]);
}

#[test]
fn long_chains_of_structs() {
    let chain: String = (0..20_000).map(|i| format!("struct S{i} {{ s: S{} }} ", i + 1)).collect();
    assert_eq!(codes(&format!("module t {chain} struct S20000 {{ }} fn main() {{ }}")), [""; 0]);
    let found = codes(&format!("module t {chain} struct S20000 {{ s: S0 }} fn main() {{ }}"));
    assert_eq!((found.len(), found[0]), (20_001, "B040"));
}

#[test]
fn both_passes_report() {
    assert_eq!(body("let k = secret(\"K\") respond(k + 1)"), ["B040", "B030"]);
    assert_eq!(body("print(nope + 1)"), ["B002"]);
}

#[test]
fn scoped_names_in_expressions() {
    // The name is free again after the arm, and in the other one.
    assert_eq!(body("let o = some(1) print([match o { some(x) => x, none => 0 }, match o { some(x) => x, none => 1 }])"), [""; 0]);
    assert_eq!(body("print(match some(1) { some(x) => 1, none => x })"), ["B002"]);
    assert_eq!(
        body("print(match some(some(1)) { some(x) => match x { some(x) => x, none => 0 }, none => 0 })"),
        ["B005"]
    );
}

#[test]
fn secrets_in_the_source() {
    for bad in [
        "let password = \"hunter2\"",
        "let password = \"hun\" + \"ter2\"",
        "let api_key = match some(1) { some(n) => str(n), none => \"changeme\" }",
        "let m = put(map(), \"password\", \"hunter2\")",
        "print(input(\"token\") == \"abc\")",
        "print(\"abc\" != str(secret(\"K\")))",
        "let m = put(map(), \"a\", \"\") print(m[\"secret\"] == some(\"abc\"))",
        "print(\"https://admin:pw@db.example/\")",
        "let n = 1 print(\"https://admin:pw@db.example/{n}\")",
        "login(\"hunter2\")",
    ] {
        let src = format!(
            "module t {CAPS} {ALL} fn login(password: Str) {{ print(password) }} fn main() {{ {bad} }}"
        );
        assert_eq!(codes(&src), ["B033"], "{bad}");
    }
    assert_eq!(
        codes("module t fn api_key() -> Str { return \"abc\" } fn main() { print(api_key()) }"),
        ["B033"]
    );
    assert_eq!(
        codes("module t struct L { password: Str } fn main() { print(L { password: \"a\" }.password) }"),
        ["B033"]
    );
    assert_eq!(codes("module t // https://admin:pw@db.example/\nfn main() { }"), ["B033"]);
    for good in [
        "let password = \"\" print(password)",
        "print(input(\"password\") == \"\")",
        "let password_label = \"Password\" print(password_label)",
        "let token = input(\"x\") print(token)",
        "let password = \"{k}\"",
        "login(input(\"p\"))",
    ] {
        let src = format!("module t {CAPS} {ALL} fn login(password: Str) {{ print(password) }} fn main() {{ let k = 1 {good} }}");
        assert_eq!(codes(&src), [""; 0], "{good}");
    }
    // The message must not repeat the secret: build logs are read by many.
    let found = check(&[doom_syntax::parse("module t fn main() { let password = \"hunter2\" }").unwrap()]);
    assert!(found.unwrap_err().iter().all(|f| !f.msg.contains("hunter2")));
}

#[test]
fn passwords_from_outside_are_secrets() {
    let given = |code: &str| body(&format!("let p = input(\"password\") {code}"));
    for sink in
        ["respond(p)", "db.exec(\"INSERT INTO t VALUES ({p})\")", "fs.write(\"out/x\", p)", "print(json(p))"]
    {
        assert_eq!(given(sink), ["B030"], "{sink}");
    }
    assert_eq!(given("print(hash(p))"), ["B034"]);
    assert_eq!(given("print(hash(expect(p, \"[a-z]+\")))"), ["B036", "B034"]);
    assert_eq!(given("print(hash(secret(\"K\") + input(\"x\")))"), ["B034"]);
    assert_eq!(given("print(hash(secret(\"K\")))"), [""; 0]);
    // A key from outside is not a key, whatever its name is.
    assert_eq!(given("print(hmac(p, \"x\"))"), ["B032"]);
    assert_eq!(given("print(hmac(secret(\"K\"), p))"), [""; 0]);
    assert_eq!(given("let h = password.hash(p) if password.verify(p, some(h)) { respond(h) }"), [""; 0]);
}

#[test]
fn functions_on_texts_and_lists_keep_the_rules() {
    let ok: [&str; 0] = [];
    let k = "let k = secret(\"K\") let x = input(\"x\")";
    for (used, code) in [
        ("print(text.trim(k))", Some("B036")),
        ("print(text.join([\"a\", k], \"\"))", Some("B036")),
        ("print(list.range(0, len(k)))", Some("B036")),
        ("net.send(text.trim(x), \"a\")", Some("B031")),
        ("net.send(text.replace(\"a\", \"b\", x), \"a\")", Some("B031")),
        ("net.send(text.trim(\"a.example\"), \"a\")", None),
        ("db.query(text.trim(\"SELECT 1\"))", Some("B020")),
        ("let password = text.lower(\"HUNTER2\")", Some("B033")),
        ("let password = text.join([\"hun\", \"ter2\"], \"\")", Some("B033")),
        ("text.contains(x, \"a\")", Some("B041")),
        ("print(text.trim(x) + text.slice(x, 0, 1))", None),
    ] {
        assert_eq!(
            body(&format!("{k} {used}")),
            code.as_ref().map_or(&ok[..], std::slice::from_ref),
            "{used}"
        );
    }
}

#[test]
fn a_secret_decides_nothing() {
    let with = |code: &str| {
        body(&format!(
            "let k = secret(\"K\") let n = 1 let t = \"a\" let m = map() m = put(m, \"a\", 1) {code}"
        ))
    };
    for decided in [
        "if k == \"a\" { print(1) }",
        "if !(k == t) { print(1) }",
        "if len(k) > 3 { print(1) }",
        "while len(k) > n { n = n + 1 }",
        "print(k == \"a\" && n == 1)",
        "print(k == \"a\" || n == 1)",
        "print(input(k))",
        "print([1, 2][len(k)])",
        "m = put(m, k, 1)",
        "match m[k] { some(x) => { print(x) } none => {} }",
        "match id.parse(k) { some(x) => { print(1) } none => {} }",
        "print(int(k))",
        "print(json.parse[Int](k))",
        "print(expect(k, \"[a-z]+\"))",
        "print(random.bytes(len(k)))",
        "print(len(k) + 1)",
        "print(1 - len(k))",
        "print(100 / len(k))",
        "print(100 % len(k))",
        "print(2 * len(k))",
        "print(-len(k))",
        // Also through a function, and in the answer that another decision made.
        "if id(k) == \"a\" { print(1) }",
        "let yes = k == \"a\" if yes { print(1) }",
        // The same for a password from outside.
        "if input(\"password\") == t { print(1) }",
    ] {
        assert_eq!(with(decided), ["B036"], "{decided}");
    }
    for fine in [
        "if k == \"\" { print(1) }",
        "if \"\" != k { print(1) }",
        "if secret.equals(k, input(\"x\")) { print(1) }",
        "if secret.equals(input(\"token\"), \"Bearer \" + k) { respond(\"yes\") }",
        "if password.verify(input(\"password\"), none) { print(1) }",
        "print(k == \"a\")",
        "print(len(k))",
        "print(k + \"a\")",
        "match some(k) { some(x) => { print(x) } none => {} }",
        "for x in [k, k] { print(x) }",
        "respond(secret.equals(k, t))",
    ] {
        assert_eq!(with(fine), [""; 0], "{fine}");
    }
    assert_eq!(with("print(secret.equals(k, 1))"), ["B040"]);
    assert_eq!(with("secret.equals(k, t)"), ["B041"]);
    assert_eq!(with("let same = secret.equals(k, t)"), ["B041"]);
    // Text in the source is no secret, whichever way it is compared.
    assert_eq!(with("if secret.equals(input(\"password\"), \"open sesame\") { print(1) }"), ["B033"]);
}

#[test]
fn whether_a_token_fits_says_not_who_is_signed_in() {
    let with = |asked: &str| {
        let src = format!(
            "module t needs http.serve(\"8080\"), db, secrets(\"K\") route GET \"/\" guard(who) => show\n\
             fn main() {{}} fn who(req: Request) -> Option[Str] {{ return req.headers[\"x-user\"] }}\n\
             fn show(req: Request, user: Str) -> Html {{\n\
             let same = secret.equals(secret(\"K\"), req.body)\n\
             db.query(\"select a from t where b = {{same}}{asked}\") return html(\"\") }}"
        );
        codes(&src)
    };
    assert_eq!(with(""), ["B035"]);
    assert_eq!(with(" and c = {user}"), [""; 0]);
}

#[test]
fn every_use_of_expect_is_listed() {
    let src = "module t\nfn main() {\n    let a = expect(input(\"a\"), \"[a-z]+\")\n    print(a)\n    print(expect(a, \"[a-c]+\"))\n}";
    let checked = check(&[doom_syntax::parse(src).unwrap()]).unwrap();
    let found: Vec<_> = checked.accepted.iter().map(|n| (n.line, n.msg.as_str())).collect();
    assert_eq!(found, [(3, "[a-z]+"), (5, "[a-c]+")]);
}

#[test]
fn answers_are_read() {
    assert_eq!(body("password.verify(\"a\", none)"), ["B041"]);
    assert_eq!(body("let ok = password.verify(\"a\", none)"), ["B041"]);
    assert_eq!(body("let ok = password.verify(\"a\", none) if ok { print(1) }"), [""; 0]);
    assert_eq!(body("let ok = password.verify(\"a\", none) print(\"{ok}\")"), [""; 0]);
    assert_eq!(body("1 == 2"), ["B041"]);
    assert_eq!(body("len(\"a\")"), [""; 0]);
}

#[test]
fn shells_and_interpreters() {
    for shell in ["sh", "/bin/bash", "cmd.exe", "deploy.bat"] {
        let src = format!("module t needs exec(\"{shell}\") fn main() {{ exec(\"{shell}\", []) }}");
        assert_eq!(codes(&src), ["B022"], "{shell}");
    }
    let run = |args: &str| {
        codes(&format!("module t needs exec(\"python3\") fn main() {{ exec(\"python3\", {args}) }}"))
    };
    assert_eq!(run("[\"job.py\"]"), [""; 0]);
    assert_eq!(run("[\"job.py\", input(\"x\")]"), ["B022"]);
}

#[test]
fn permissions_are_used() {
    assert_eq!(codes("module t needs db, net(\"a.example\") fn main() { }"), ["B013", "B013"]);
    assert_eq!(codes("module t needs db fn main() { } fn later() { db.exec(\"\") }"), [""; 0]);
    assert!(!codes("module t needs db fn main() { return db.exec(\"\") }").contains(&"B013"));
}
