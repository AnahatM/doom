//! `doom prove`, and what `build` and `check` say about contracts (SPEC.md sections 2.8 and 6.9).

mod common;

use common::Bench;
use serde_json::{json, Value};

const SHOP: &str = "module shop

fn price(count: Int) -> Int
    requires count > 0
    requires count < 1000
    ensures result >= 250
{
    return count * 250
}

fn main() {
    let count = int(input(\"count\"))
    if count > 0 { print(price(count)) }
    print(100 / count)
}
";

fn read(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn each_contract_and_calculation_has_a_line() {
    let b = Bench::new("prove");
    b.write("shop.doom", SHOP);
    let r = b.doom(&["prove", "shop.doom"]);
    let want = "shop.doom:4: proved   requires  count > 0
shop.doom:5: checked  requires  count < 1000
    the call in line 13, in 'main', does not show it: too little is known about 'count'
    write around line 13:
        if count < 1000 { ... }
shop.doom:6: proved   ensures   result >= 250
shop.doom:8: proved   overflow  count * 250
shop.doom:14: checked  division  100 / count
    too little is known about 'count'
    write around line 14:
        if count > 0 { ... }
3 proved, 2 checked at run time
";
    assert_eq!((r.exit, r.stdout.as_str(), r.stderr.as_str()), (0, want, ""));
    assert!(!b.exists("shop.doomed"));
    let r = b.doom(&["prove", "shop.doom", "--json"]);
    let v = read(&r.stdout);
    assert_eq!(
        (&v["ok"], &v["proved"], &v["checked"], &v["fails"]),
        (&json!(true), &json!(3), &json!(2), &json!(0))
    );
    let first = json!({ "file": "shop.doom", "line": 4, "function": "price", "kind": "requires", "what": "count > 0", "found": "proved" });
    assert_eq!(v["proofs"][0], first);
}

/// What an agent reads: why, with which values, and what to write.
#[test]
fn an_answer_that_is_only_checked_teaches() {
    let b = Bench::new("prove-why");
    b.write(
        "shop.doom",
        "module shop\nfn at(l: List[Str], i: Int) -> Str\n{\n    return l[i]\n}\nfn main() { }\n",
    );
    let r = b.doom(&["prove", "shop.doom", "--json"]);
    let v = read(&r.stdout);
    let want = json!({
        "file": "shop.doom", "line": 4, "function": "at", "kind": "index", "what": "l[i]", "found": "checked",
        "why": "there is nothing at this position with l = [], i = 0",
        "example": { "function": "at", "with": { "l": [], "i": 0 } },
        "suggest": { "file": "shop.doom", "line": 2, "place": "below", "write": "requires i >= 0 && i < len(l)" },
    });
    assert_eq!((r.exit, &v["ok"], &v["proofs"][0]), (0, &json!(true), &want));
    // For a pipeline that wants everything proved.
    let r = b.doom(&["prove", "shop.doom", "--fail-on-checked", "--json"]);
    assert_eq!((r.exit, &read(&r.stdout)["ok"]), (1, &json!(false)));
    let right = "module shop\nfn at(l: List[Str], i: Int) -> Str\n    requires i >= 0 && i < len(l)\n{\n    return l[i]\n}\nfn main() { print(at([\"a\"], 0)) }\n";
    b.write("shop.doom", right);
    let r = b.doom(&["prove", "shop.doom", "--fail-on-checked"]);
    assert_eq!(
        (r.exit, r.stdout.lines().last()),
        (0, Some("2 proved, 0 checked at run time")),
        "{}",
        r.stdout
    );
}

/// The guide shows a program without its `main`, and below it some lines of the answer.
#[test]
fn the_answers_in_the_guide_are_real() {
    let b = Bench::new("prove-guide");
    let guide = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/contracts.md");
    let guide = std::fs::read_to_string(guide).unwrap().replace('\r', "");
    let blocks = guide.split("```").skip(1).step_by(2).map(|t| t.split_once('\n').unwrap().1);
    let (mut programs, mut answers, mut last) = (0, 0, (String::new(), String::new()));
    for block in blocks {
        if block.starts_with("module ") {
            let name = block.lines().next().unwrap().strip_prefix("module ").unwrap().to_string() + ".doom";
            let main = if block.contains("fn main()") { "" } else { "fn main() { }\n" };
            b.write(&name, block);
            b.doom(&["fmt", "--check", &name]).is(0, "");
            last = (name, format!("{block}{main}"));
            b.write(&last.0, &last.1);
            b.doom(&["check", &last.0]).is(0, "");
            programs += 1;
        } else if let Some((command, shown)) =
            block.split_once('\n').filter(|(c, _)| c.starts_with("$ doom prove "))
        {
            assert_eq!(command, format!("$ doom prove {}", last.0));
            let answer = b.doom(&["prove", &last.0]).stdout;
            let mut lines = answer.lines();
            for line in shown.lines() {
                assert!(lines.any(|l| l == line), "{line:?} is not in its place in\n{answer}");
            }
            answers += 1;
        }
    }
    assert!(programs >= 16 && answers >= 9, "{programs} programs, {answers} answers");
    // The sentence that the sixth pattern adds.
    let more = "    ensures result.from + result.to == b.from + b.to\n{\n    return b with";
    let short = guide.split("```").find(|t| t.contains("return b with")).unwrap().split_once('\n').unwrap().1;
    b.write("bank.doom", short.replace("{\n    return b with", more) + "fn main() { }\n");
    b.doom(&["check", "bank.doom"]).is(1, "error[B043]");
}

/// The checker finds its examples with an interpreter of its own. Here the machine has the last word: it is
/// stopped with every one of them, and with the code that belongs to the place.
#[test]
fn every_example_stops_the_machine() {
    let b = Bench::new("prove-examples");
    const PROGRAM: &str = r#"module p
struct Item { name: Str, cents: Int, tags: List[Str], next: Option[Int] }
    keeps cents >= 0
struct Range { from: Int, to: Int }
    keeps from <= to
fn half(n: Int) -> Int requires n % 2 == 0 { return n / 2 }
fn f01(a: Int, b: Int) -> Int { return a / b }
fn f02(a: Int, b: Int) -> Int { return a % b }
fn f03(a: Int, b: Int) -> Int { return a - b * 3 }
fn f04(a: Int) -> Int { return -a }
fn f05(l: List[Int], i: Int) -> Int { return l[i] + 1 }
fn f06(s: Str, i: Int) -> Str { return text.slice(s, i, i + 1) }
fn f07(l: List[Str], i: Int) -> List[Str] { return list.slice(list.reverse(l), 0, i) }
fn f08(s: Str) -> Str { return text.split(text.trim(s), ".")[1] }
fn f09(i: Item) -> Int { return match i.next { some(n) => i.cents * n, none => 0 } }
fn f10(i: Item) -> Str { return i.tags[len(i.name)] }
fn f11(n: Int) -> Int { return half(n) }
fn f12(a: Int, b: Int) -> Int { return Range { from: a, to: b }.from }
fn f13(r: Range, n: Int) -> Int { let s = r with { to: n } return s.to }
fn f14(l: List[Int]) -> Int ensures all x in l: x < result { let m = 0 for x in l { if x > m { m = x } } return m }
fn f15(l: List[Int]) { check any x in l: x > 5 }
fn f16(n: Int) { let i = n while i != 0 decreases i { i = i - 2 } }
fn f17(l: List[Int]) { let t = 0 for x in l invariant t <= done { t = t + x % 3 } }
fn f18(m: Map[Int], k: Str) -> Int { return match m[k] { some(n) => 10 / n, none => len(keys(m)) } }
fn f19(s: Str) { check !text.contains(text.upper(s), "A") || text.starts_with(s, "a") }
fn f20(s: Str) { check match text.find(s, "b") { some(i) => i > 9, none => true } }
fn f21(l: List[Int]) { check list.sort(l) == l }
fn f22(l: List[Int], n: Int) { check !list.contains(push(l, n), 100) }
fn f23(n: Int) { check len(str(n)) < 19 && "{n}" != "-1" && text.join(["a", str(n)], "-") != "a-3" }
fn f24(a: Bool, b: Option[Bool]) { check match b { some(x) => x == a, none => a } }
fn f25(s: Str) { check text.replace(text.lower(s), "a", "bb") != "bb" }
fn main() { }
"#;
    b.write("p.doom", PROGRAM);
    let r = b.doom(&["prove", "p.doom", "--json"]);
    let v = read(&r.stdout);
    let mut seen = std::collections::BTreeSet::new();
    for p in v["proofs"].as_array().unwrap_or_else(|| panic!("{}{}", r.stdout, r.stderr)) {
        let Some(e) = p.get("example") else { continue };
        let function = e["function"].as_str().unwrap();
        let head = PROGRAM.lines().find(|l| l.starts_with(&format!("fn {function}("))).unwrap();
        let params = &head[head.find('(').unwrap() + 1..head.find(") ").unwrap()];
        let mut args = Vec::new();
        let mut command = vec!["run".to_string(), "t.doomed".to_string()];
        for (name, ty) in params.split(", ").filter_map(|p| p.split_once(": ")) {
            args.push(format!("json.parse[{ty}](input(\"x {name}\"))"));
            command.extend(["--input".into(), format!("x {name}={}", e["with"][name])]);
        }
        let main = format!("fn main() {{ {function}({}) }}", args.join(", "));
        b.build(&PROGRAM.replace("fn main() { }", &main).replace("module p", "module t"));
        let r = b.doom(&command.iter().map(String::as_str).collect::<Vec<_>>());
        let codes: &[&str] = match p["kind"].as_str().unwrap() {
            "overflow" => &["R001"],
            "division" => &["R001", "R003"],
            "index" => &["R002"],
            "requires" => &["R042"],
            _ => &["R043"],
        };
        assert_eq!(r.exit, 3, "{p}: {}{}", r.stdout, r.stderr);
        assert!(codes.iter().any(|c| r.stderr.contains(&format!("DOOMED[{c}]"))), "{p}: {}", r.stderr);
        seen.insert(function.to_string());
    }
    let all: Vec<String> = (1..=25).map(|n| format!("f{n:02}")).collect();
    let missing: Vec<&String> = all.iter().filter(|f| !seen.contains(*f)).collect();
    assert!(missing.is_empty(), "no example for {missing:?}");
}

#[test]
fn what_always_fails_is_a_failure() {
    let b = Bench::new("prove-fails");
    b.write("shop.doom", SHOP.replace("print(price(count))", "print(price(5000))"));
    let r = b.doom(&["prove", "shop.doom"]);
    r.is(1, "");
    assert!(r.stdout.contains("shop.doom:5: fails    requires  count < 1000\n"), "{}", r.stdout);
    assert!(r.stdout.ends_with("3 proved, 1 checked at run time, 1 always fail\n"), "{}", r.stdout);
    // The compiler refuses the call, and says with which value.
    let r = b.doom(&["build", "shop.doom"]);
    r.is(1, "error[B043]");
    assert!(r.stderr.contains("shop.doom:13: ") && r.stderr.contains("count is 5000"), "{}", r.stderr);
    // A calculation that always fails is no reason to refuse a program. The machine stops it.
    b.write("zero.doom", "module zero fn main() { let a = 0 print(1 / a) }");
    b.doom(&["prove", "zero.doom"]).is(1, "");
    b.doom(&["build", "zero.doom"]).is(0, "");
    b.doom(&["run", "zero.doomed"]).is(3, "DOOMED[R003]");
}

#[test]
fn a_program_that_is_wrong_is_not_proved() {
    let b = Bench::new("prove-wrong");
    b.write("a.doom", "module a fn main() { print(b) }");
    b.doom(&["prove", "a.doom"]).is(1, "error[B002]");
    let v = read(&b.doom(&["prove", "a.doom", "--json"]).stdout);
    assert_eq!((&v["ok"], &v["findings"][0]["code"]), (&json!(false), &json!("B002")));
    b.doom(&["prove", "none.doom"]).is(1, "");
}

#[test]
fn a_build_counts_the_contracts() {
    let b = Bench::new("prove-build");
    b.write("shop.doom", SHOP);
    for command in ["build", "check"] {
        let r = b.doom(&[command, "shop.doom"]);
        assert!(r.stdout.ends_with("  contracts: 2 proved, 1 checked at run time\n"), "{}", r.stdout);
        let v = read(&b.doom(&[command, "shop.doom", "--json"]).stdout);
        assert_eq!(v["contracts"], json!({ "proved": 2, "checked": 1 }));
    }
    // Nothing is said where there are none.
    b.write("plain.doom", "module plain fn main() { print(1) }");
    assert!(!b.doom(&["build", "plain.doom"]).stdout.contains("contracts"));
    assert_eq!(read(&b.doom(&["check", "plain.doom", "--json"]).stdout).get("contracts"), None);
}

#[test]
fn a_package_is_proved_as_a_whole() {
    let b = Bench::new("prove-package");
    b.write("Doomfile", "[package]\nname = \"p\"\nversion = \"1.0\"\nentry = \"main.doom\"\n");
    b.write("main.doom", "module main\nimport shop\nfn main() { print(shop.price(3)) }");
    b.write(
        "shop.doom",
        "module shop\npub fn price(count: Int) -> Int\n    requires count == 3\n{\n    return count\n}\n",
    );
    let r = b.doom(&["prove"]);
    assert_eq!((r.exit, r.stdout.lines().last()), (0, Some("1 proved, 0 checked at run time")));
    assert!(r.stdout.contains("shop.doom:3: proved   requires  count == 3"), "{}", r.stdout);
}

/// A test can ask for the stop, and a contract that a test breaks makes it fail.
#[test]
fn tests_meet_contracts_too() {
    let b = Bench::new("prove-test");
    b.write("shop.doom", SHOP.replace("fn price", "pub fn price"));
    let tests = "module shop_test\nimport shop\nfn n() -> Int { return int(\"0\") }
fn test_a_price() -> Bool { return shop.price(2) == 500 }
fn r042_nothing_is_not_sold() { shop.price(n()) }
fn test_broken() -> Bool { return shop.price(n()) == 0 }\n";
    b.write("shop_test.doom", tests);
    let r = b.doom(&["test"]);
    assert_eq!(r.exit, 1);
    assert!(
        r.stdout.contains("ok      test_a_price\nok      r042_nothing_is_not_sold\nFAILED  test_broken\n"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("DOOMED[R042]"), "{}", r.stdout);
}

/// The line is that of the contract. For what a struct keeps it is the one that makes the value, because the
/// struct can stand in another file.
#[test]
fn a_broken_contract_is_told_with_its_line() {
    let b = Bench::new("prove-lines");
    b.write("lib.doom", LIB);
    b.write("main.doom", LINES);
    b.doom(&["build", "main.doom"]).is(0, "");
    for (kind, n, json, code, line) in [
        ("keeps", "0", "", "R043", 8),
        ("keeps", "9223372036854775807", "", "R001", 8),
        ("cart", "1", "", "R043", 12),
        ("cart", "9223372036854775807", "", "R001", 12),
        ("json", "1", "{\"all\":[]}", "R040", 16),
        ("json", "1", "{\"all\":[9223372036854775807]}", "R001", 16),
        ("x", "2", "", "R043", 21),
        ("continue", "0", "", "R043", 21),
        ("x", "3", "", "R043", 26),
        ("x", "-100", "", "R043", 22),
        ("x", "-9223372036854775807", "", "R001", 22),
    ] {
        let given = [format!("k={kind}"), format!("n={n}"), format!("j={json}")];
        let inputs = given.iter().flat_map(|g| ["--input", g]);
        let r = b.doom(&["run", "main.doomed"].into_iter().chain(inputs).collect::<Vec<_>>());
        r.is(3, code);
        assert!(
            r.stderr.contains(&format!("\n    at main.doom:{line} in main\n")),
            "{given:?}: {}",
            r.stderr
        );
        assert!(!r.stderr.contains("called at"), "{given:?}: {}", r.stderr);
    }
}

#[test]
fn an_item_that_one_path_knows_is_no_item_of_another_path() {
    let b = Bench::new("rb-items");
    b.write(
        "t.doom",
        "module t\nfn f(n: Int, i: Int) -> Int\n    requires n >= 0 && n < 50 && i >= 0 && i <= n\n{\n    \
         let ys = push(list.range(0, n), 100)\n    let zs = [y for y in ys]\n    if i < n { check zs[i] == i }\n    \
         check zs[i] == i\n    return zs[i]\n}\nfn main() { print(f(int(input(\"n\")), int(input(\"i\")))) }\n",
    );
    let proved = b.doom(&["prove", "t.doom"]).stdout;
    b.doom(&["build", "t.doom"]).is(0, "");
    // The last check fails with these values.
    b.doom(&["run", "t.doomed", "--input", "n=3", "--input", "i=3"]).is(3, "R043");
    let line = proved.lines().find(|l| l.starts_with("t.doom:8:")).unwrap();
    assert!(!line.contains("proved"), "{line}");
}

#[test]
fn the_server_calls_what_a_promise_calls() {
    let b = Bench::new("rb-promise");
    b.write(
        "t.doom",
        "module t\nneeds http.serve(\"9840\")\nroute POST \"/p\" public json => add\nstruct P { x: Int }\n    \
         keeps good(x)\nfn good(x: Int) -> Bool\n    requires x > 0\n{\n    return 100 / x < 50\n}\n\
         fn add(req: Request, p: P) -> Json { return json(p) }\nfn main() { print(P { x: 5 }.x) }\n",
    );
    // A visitor who sends {\"x\":-1} breaks it (R042).
    let proved = b.doom(&["prove", "t.doom"]).stdout;
    let line = proved.lines().find(|l| l.contains("requires")).unwrap();
    assert!(!line.contains("proved"), "{line}");
}

#[test]
fn a_contract_that_calls_a_function_that_can_stop_is_not_proved() {
    let b = Bench::new("rb-stops");
    b.write(
        "t.doom",
        "module t\nfn big(x: Int) -> Int\n    ensures result >= 0\n{\n    let y = x * x\n    return y\n}\n\
         fn f(x: Int) -> Int\n    ensures big(x) >= 0\n{\n    return x\n}\nfn main() { print(f(int(input(\"x\")))) }\n",
    );
    b.doom(&["build", "t.doom"]).is(0, "");
    b.doom(&["run", "t.doomed", "--input", "x=9223372036854775807"]).is(3, "t.doom:9 in f");
    let proved = b.doom(&["prove", "t.doom"]).stdout;
    let line = proved.lines().find(|l| l.contains("big(x) >= 0")).unwrap();
    assert!(!line.contains("proved"), "{line}");
}

const LIB: &str = r#"module lib
// 2
// 3
pub struct Span { from: Int, to: Int }
    keeps from <= to
    keeps to * to < 1000 ||
        to * to > 5000
pub struct Cart { all: List[Int] }
    keeps len([x for x in all if x * x > 3]) > 0 && fine(all)
fn fine(l: List[Int]) -> Bool { return len(l) < 9 }
"#;

const LINES: &str = r#"module main
import lib

fn main() {
    let n = int(input("n"))
    let kind = input("k")
    if kind == "keeps" {
        let s = lib.Span { from: 1, to: n }
        print(s.to)
    }
    if kind == "cart" {
        let c = lib.Cart { all: [n] }
        print(len(c.all))
    }
    if kind == "json" {
        let c = json.parse[lib.Cart](input("j"))
        print(len(c.all))
    }
    let i = 0
    while i < 3
        invariant i != n
        decreases 5 - i * n
    {
        i = i + 1
        if kind == "continue" { continue }
        check i * 3
            != n
    }
    print(i)
}
"#;
