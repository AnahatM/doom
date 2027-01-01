//! `doom test` tries functions with contracts by itself (SPEC.md section 2.5).

mod common;

use common::{Bench, Ran};
use serde_json::{json, Value};
use std::fs;

/// Runs the tests of a program that has a test which passes.
fn tried(b: &Bench, src: &str, args: &[&str]) -> Ran {
    b.write("shop.doom", format!("module shop\n{src}"));
    b.write("a_test.doom", "module a_test\nimport shop\nfn test_a() -> Bool { return true }");
    b.doom(&[&["test", "--seed", "4"], args].concat())
}

#[test]
fn a_broken_promise_is_found_with_small_values() {
    let b = Bench::new("promises");
    let take =
        "fn take(have: Int, n: Int) -> Int requires n > 0 && n <= have ensures result >= 0 { return have - n }";
    for (src, why) in [
        (
            "fn half(n: Int) -> Int ensures result * 2 == n { return n / 2 }".to_string(),
            "FAILED  shop.half\nshop.doom:2: it was stopped: DOOMED[R043]: a function did not keep its contract\n    with n = 1\n",
        ),
        // What `requires` forgot to ask for.
        (
            "fn at(l: List[Int], i: Int) -> Int requires i < len(l) { return l[i] }".into(),
            "DOOMED[R002]: index out of bounds\n    with l = [], i = -1\n",
        ),
        // A call inside that breaks another contract is a mistake, and no reason to try other values.
        (
            format!("{take}\nfn twice(have: Int, n: Int) -> Int requires n > 0 && n <= have {{ return take(take(have, n), n) }}"),
            "FAILED  shop.twice\nshop.doom:3: it was stopped: DOOMED[R042]",
        ),
        // Structs and options are made as well.
        (
            "struct Order { items: List[Str], cents: Int, note: Option[Str] }\nfn first(o: Order) -> Str requires o.cents > 100 { return o.items[0] }".into(),
            "    with o = {\"cents\":101,\"items\":[],\"note\":null}\n",
        ),
    ] {
        let r = tried(&b, &src, &[]);
        r.is(1, "");
        assert!(r.stdout.contains(why) && r.stdout.ends_with("1 passed, 1 failed\n"), "{}", r.stdout);
        assert!(r.stdout.contains("repeat it with --seed 4"), "{}", r.stdout);
        assert_eq!(r.stdout, tried(&b, &src, &[]).stdout);
    }
}

/// Contracts inside a function make it one that is tried, and structs keep their promises.
#[test]
fn contracts_in_loops_and_structs_are_tried_too() {
    let b = Bench::new("promises-inside");
    let src = "struct Range { from: Int, to: Int } keeps small(from) && from <= to
fn small(n: Int) -> Bool { return n >= 0 && n < 50 }
fn sum(l: List[Int]) -> Int { let t = 0 for x in l invariant t <= done * 100 { t = t + x % 100 } return t }
fn ends(n: Int) requires n < 1000 { while n > 0 decreases n { n = n - 3 } }
fn width(r: Range) -> Int { check r.to >= r.from return r.from - r.to }
fn main() { }";
    let r = tried(&b, src, &[]);
    r.is(0, "");
    assert!(r.stdout.contains("ok      contracts of 3 functions  ("), "{}", r.stdout);
    let r = tried(&b, &src.replace("n = n - 3", "if n != 7 { n = n - 3 }"), &[]);
    r.is(1, "");
    assert!(r.stdout.contains("FAILED  shop.ends") && r.stdout.contains("DOOMED[R043]"), "{}", r.stdout);
    assert!(r.stdout.contains("with n = "), "{}", r.stdout);
}

#[test]
fn kept_promises_need_one_line() {
    let b = Bench::new("promises-kept");
    let src = "needs db
fn take(have: Int, n: Int) -> Int requires n > 0 && n <= have ensures result >= 0 { return have - n }
fn odd(kind: Str, n: Int) -> Int requires kind == \"circle\" requires n == 123456 { return n + 1 }
// Its sum is too large for some numbers, and then the call does not begin.
fn most(a: Int, b: Int) -> Int requires a + b < 1000 { return a + b }
// Nothing is asked of the ones below: no contract, nothing to vary, an effect, or a type that is not made.
fn half(n: Int) -> Int { return 1 / n }
fn three() -> Int ensures result == 3 { return 3 }
fn saved(n: Int) -> Int requires n > 0 { return db.exec(\"INSERT INTO t VALUES ({n})\") }
fn shown(h: Html, n: Int) -> Int requires n > 0 { return 1 / (n - n) }
fn main() { print(saved(1)) }";
    let r = tried(&b, src, &[]);
    r.is(0, "");
    let lines: Vec<&str> = r.stdout.lines().collect();
    assert_eq!((lines.len(), lines[0], lines[2]), (3, "ok      test_a", "1 passed, 0 failed"));
    assert!(lines[1].starts_with("ok      contracts of 3 functions  ("), "{}", r.stdout);
    let shown: Value = serde_json::from_str(&tried(&b, src, &["--json", "--runs", "20"]).stdout).unwrap();
    let names: Vec<&str> =
        shown["contracts"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["shop.take", "shop.odd", "shop.most"]);
    assert_eq!(
        (&shown["ok"], &shown["contracts"][0]["runs"], shown["tests"].as_array().unwrap().len()),
        (&json!(true), &json!(20), 1)
    );
    // Values that a contract allows can be too rare. That is no failure, and it is said.
    let r = tried(&b, "fn never(n: Int) -> Int requires n * n == 2 { return 1 / 0 * n }", &[]);
    r.is(0, "");
    assert!(
        r.stdout.contains("untried shop.never  (its 'requires' allowed none of 1000 values)\n"),
        "{}",
        r.stdout
    );
}

#[test]
fn each_module_of_the_package_is_tried_once() {
    let b = Bench::new("promises-modules");
    b.write("shop.doom", "module shop\npub struct Item { cents: Int }\npub fn ok(i: Item) -> Bool { return i.cents >= 0 && i.cents < 1000 }\nfn main() { }");
    b.write(
        "cart.doom",
        "module cart\nimport shop\npub fn sum(i: shop.Item, n: Int) -> Int requires shop.ok(i) && n >= 0 && n < 10 ensures result >= 0 { return i.cents * n }",
    );
    for name in ["a", "b"] {
        b.write(
            &format!("{name}_test.doom"),
            format!("module {name}_test\nimport cart\nfn test_{name}() -> Bool {{ return true }}"),
        );
    }
    let r = b.doom(&["test"]);
    r.is(0, "");
    assert!(r.stdout.contains("ok      contracts of 1 function  ("), "{}", r.stdout);
    // The type can stand in a module that the imported one passes on.
    b.write("goods.doom", b.read("shop.doom").replace("module shop", "module goods"));
    b.write("shop.doom", "module shop\npub import goods");
    let r = b.doom(&["test"]);
    r.is(0, "");
    assert!(r.stdout.contains("ok      contracts of 1 function  ("), "{}", r.stdout);
    // A check of a file with tests runs nothing.
    b.write("cart.doom", "module cart\npub fn half(n: Int) -> Int ensures result * 2 == n { return n / 2 }");
    b.doom(&["check", "a_test.doom"]).is(0, "");
    b.doom(&["test"]).is(1, "");
    fs::remove_file(b.dir.join("b_test.doom")).unwrap();
    assert_eq!(b.doom(&["test"]).stdout.matches("FAILED").count(), 1);
}

/// The `requires` of a test says for which values it is meant.
#[test]
fn a_test_can_have_a_contract() {
    let b = Bench::new("promises-tests");
    let test = |src: &str| {
        b.write("a_test.doom", format!("module a_test\n{src}"));
        b.doom(&["test", "--seed", "4"])
    };
    let r = test("fn test_a(n: Int) -> Bool requires n > 0 && n < 1000 { print(n) return n * n >= n }");
    r.is(0, "");
    assert!(r.stdout.starts_with("ok      test_a  (") && r.stdout.ends_with("1 passed, 0 failed\n"));
    let r = test("fn test_a(n: Int) -> Bool requires n > 0 && n < 1000 { print(\"n: {n}\") return n < 7 }");
    r.is(1, "");
    assert!(r.stdout.contains("it answered false\n    with n = 7\n"), "{}", r.stdout);
    assert!(r.stdout.contains("    | n: 7\n") && r.stdout.lines().count() == 6, "{}", r.stdout);
    // A test that never ran did not pass.
    let r = test("fn test_a(n: Int) -> Bool requires n * n == 2 { return true }");
    r.is(1, "");
    assert!(r.stdout.contains("its 'requires' allowed none of 1000 values"), "{}", r.stdout);
}
