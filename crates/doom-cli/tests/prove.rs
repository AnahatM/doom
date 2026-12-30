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
shop.doom:6: proved   ensures   result >= 250
shop.doom:8: proved   overflow  count * 250
shop.doom:14: checked  division  100 / count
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
