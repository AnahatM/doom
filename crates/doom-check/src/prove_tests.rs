//! What the prover says about programs, and that it never says too much.

use crate::{check, prove, Found, Kind, Proof};
use doom_syntax::Module;

fn parsed(src: &str) -> Module {
    doom_syntax::parse(src).unwrap_or_else(|e| panic!("{}: {}\n{src}", e.line, e.msg))
}

fn proofs(src: &str) -> Vec<Proof> {
    let module = parsed(&format!("module t\n{src}\n"));
    prove(&[module]).unwrap_or_else(|e| panic!("{e:?}\n{src}"))
}

/// What was found out about each `kind` in the program, in order.
fn found(src: &str, kind: Kind) -> Vec<Found> {
    proofs(src).into_iter().filter(|p| p.kind == kind).map(|p| p.found).collect()
}

fn codes(src: &str) -> Vec<&'static str> {
    match check(&[parsed(&format!("module t\n{src}\n"))]) {
        Ok(_) => Vec::new(),
        Err(f) => f.into_iter().map(|f| f.code).collect(),
    }
}

use Found::{Broken, Checked, Proved};

#[test]
fn contracts_of_an_account() {
    let src = |body: &str| {
        format!(
            "fn take(balance: Int, amount: Int) -> Int
                 requires amount > 0
                 requires amount <= balance
                 ensures result >= 0
                 ensures result < balance
             {{ {body} }}
             fn main() {{ let b = 100 let n = int(input(\"n\")) if n > 0 && n <= b {{ print(take(b, n)) }} }}"
        )
    };
    let good = src("return balance - amount");
    assert_eq!(found(&good, Kind::Requires), [Proved, Proved]);
    assert_eq!(found(&good, Kind::Ensures), [Proved, Proved]);
    assert_eq!(found(&good, Kind::Overflow), [Proved]);
    assert_eq!(found(&src("return amount - balance"), Kind::Ensures), [Checked, Proved]);
    assert_eq!(found(&src("balance = 0 amount = 1 return amount"), Kind::Ensures), [Proved, Checked]);
    assert_eq!(codes(&src("return 0 - amount")), ["B043"]);
    assert_eq!(codes(&good.replace("take(b, n)", "take(5, 6)")), ["B043"]);
    assert_eq!(codes(&good.replace("take(b, n)", "take(5, n)")), [""; 0]);
    // What a program never does is no error.
    assert_eq!(codes(&good.replace("take(b, n)", "0) if n > n { print(take(5, 6)) } print(0")), [""; 0]);
}

#[test]
fn calculations_that_cannot_stop_the_program() {
    for (body, kind, want) in [
        ("print(a + 1)", Kind::Overflow, Checked),
        ("if a < 10 { print(a + 1) }", Kind::Overflow, Proved),
        ("if a < 10 || a > 20 { print(a + 1) }", Kind::Overflow, Checked),
        ("if a > 5 && a < 10 { print(a * 1000) }", Kind::Overflow, Proved),
        ("if a > 0 && a < 1000 && b > 0 && b < 1000 { print(a * b) }", Kind::Overflow, Proved),
        ("print(-a)", Kind::Overflow, Checked),
        ("print(a / b)", Kind::Division, Checked),
        ("print(a / 2)", Kind::Division, Proved),
        ("print(a / 0)", Kind::Division, Broken),
        ("if b != 0 { print(a % b) }", Kind::Division, Proved),
        ("if b != 0 { print(a / b) }", Kind::Division, Checked),
        ("if b > 0 { print(a / b) }", Kind::Division, Proved),
        ("let l = [1, 2, 3] print(l[a % 3])", Kind::Index, Proved),
        ("let l = [1, 2, 3] print(l[a % 4])", Kind::Index, Checked),
        ("let l = [1, 2, 3] print(l[3])", Kind::Index, Broken),
        ("let l = push([], a) print(l[0])", Kind::Index, Proved),
        (
            "let l = list.range(0, 9) let i = 0 while i < len(l) { print(l[i]) i = i + 1 }",
            Kind::Index,
            Proved,
        ),
        ("let l = list.range(0, 9) for i in list.range(0, len(l)) { print(l[i]) }", Kind::Index, Proved),
        ("if a >= 0 { if a < len(s) { print(text.slice(s, 0, a)) } }", Kind::Index, Proved),
        ("print(text.slice(s, 0, a))", Kind::Index, Checked),
        ("let x = 0 while x < 10 { x = x + 1 }", Kind::Overflow, Proved),
        ("let x = 0 while x != 10 { x = x + 1 }", Kind::Overflow, Proved),
        // Dates have a form of a known length, and their parts are small.
        ("print(text.slice(time.text(a), 0, 16))", Kind::Index, Proved),
        ("print(text.slice(time.day(a), 0, 11))", Kind::Index, Broken),
        ("print(text.slice(time.format(a, \"DD.MM. hh:mm\"), 7, 12))", Kind::Index, Proved),
        ("let t = time.parts(a) print(t.year * 366 + t.month * 31 + t.day)", Kind::Overflow, Proved),
        ("print(time.add_months(a, b) + 1000)", Kind::Overflow, Proved),
        ("match time.parse(s) { some(t) => print(t + 86400000), none => {} }", Kind::Overflow, Proved),
        ("print(a + 1000)", Kind::Overflow, Checked),
        ("let p = text.pad(s, 8, \" \") print(text.slice(p, 0, 8))", Kind::Index, Proved),
        ("let p = text.pad(s, 8, \" \") print(text.slice(p, 0, 9))", Kind::Index, Checked),
        ("print(text.count(s, \"a\") * 1000)", Kind::Overflow, Proved),
        ("print(list.sum([a, b]))", Kind::Overflow, Checked),
        ("let l = [a, b] match list.index(l, 5) { some(i) => print(l[i]), none => {} }", Kind::Index, Proved),
        (
            "let l = [a, b] match list.index([a], 5) { some(i) => print(l[i]), none => print(l[2]) }",
            Kind::Index,
            Proved,
        ),
        ("let l = [a] match list.index([], 5) { some(i) => {}, none => print(l[1]) }", Kind::Index, Broken),
        (
            "let l = [a, b] match list.max(l) { some(n) => print(l[0]), none => print(l[7]) }",
            Kind::Index,
            Proved,
        ),
        ("let u = list.unique([a, b]) print(u[1])", Kind::Index, Checked),
        ("let x = 0 while x != 10 { x = x + 3 }", Kind::Overflow, Checked),
        ("let x = 0 while x < a { x = x + 1 }", Kind::Overflow, Proved),
        ("let x = 0 while x < a { x = x + 2 }", Kind::Overflow, Checked),
        ("let x = 0 while x * x < a { x = x + 1 }", Kind::Overflow, Checked),
        ("let n = 0 for c in text.split(s, \",\") { n = n + 1 }", Kind::Overflow, Proved),
        ("let n = 1 for c in text.split(s, \",\") { n = n + n }", Kind::Overflow, Checked),
        ("let n = 0 for c in text.split(s, \",\") { if c != \"\" { n = n + 1000 } }", Kind::Overflow, Proved),
        ("let n = 0 for c in text.split(s, \",\") { n = n + a }", Kind::Overflow, Checked),
        ("if a >= 0 && a <= 10000 && b >= -5 && b <= 1000000 { print(a * b) }", Kind::Overflow, Proved),
        (
            "if a >= 0 && a <= 10000000000 && b >= 0 && b <= 10000000000 { print(a * b) }",
            Kind::Overflow,
            Checked,
        ),
        ("print(a * a)", Kind::Overflow, Checked),
        ("if b > 3 && a >= 0 { print([1, 2, 3, 4][a / b / a]) }", Kind::Index, Checked),
        ("if b > 3 && a >= 0 && a < 16 { print([1, 2, 3, 4][a / b]) }", Kind::Index, Proved),
        ("if b > 0 && b < 4 { print([1, 2, 3][a % b]) }", Kind::Index, Proved),
        ("let i = 0 while i < 6 { print([1, 2, 3, 4, 5, 6][i + 1]) i = i + 2 }", Kind::Index, Proved),
        ("let i = 0 while i < 5 { print([1, 2, 3, 4, 5][i + 1]) i = i + 2 }", Kind::Index, Checked),
        ("let l = [] for i in list.range(0, 3) { l = push(l, i) } print(l[2])", Kind::Index, Proved),
        ("let l = [] for i in list.range(0, 3) { l = push(l, i) } print(l[3])", Kind::Index, Broken),
        (
            "match text.find(s, \"ab\") { some(i) => { print(text.slice(s, i, i + 2)) } none => { } }",
            Kind::Index,
            Proved,
        ),
        (
            "match text.find(s, \"ab\") { some(i) => { print(text.slice(s, i, i + 3)) } none => { } }",
            Kind::Index,
            Checked,
        ),
        ("print(text.split(s, \",\")[0])", Kind::Index, Proved),
        ("print(text.split(s, \",\")[1])", Kind::Index, Checked),
        ("print(time.monotonic() - time.now())", Kind::Overflow, Proved),
    ] {
        let src = format!(
            "fn f(a: Int, b: Int, s: Str) {{ {body} }} fn main() {{ f(int(input(\"a\")), 1, \"\") }}"
        );
        assert_eq!(found(&src, kind).first(), Some(&want), "{body}: {:?}", proofs(&src));
    }
}

#[test]
fn short_forms() {
    for (body, kind, want) in [
        ("print(a / (if a > b { a - b } else { 1 }))", Kind::Division, Proved),
        ("print(a / (if a > b { b - a + 1 } else { 1 }))", Kind::Division, Checked),
        ("print(10 / (o ?? 0))", Kind::Division, Checked),
        ("print(10 / (o ?? 1))", Kind::Division, Checked),
        ("print(10 / (none ?? 1))", Kind::Division, Proved),
        ("let n = o else { return } if n > 0 { print(10 / n) }", Kind::Division, Proved),
        ("let n = some(2) else { return } print(10 / n)", Kind::Division, Proved),
        ("print(a / TWO)", Kind::Division, Proved),
        ("print(a / ZERO)", Kind::Division, Broken),
        ("let l = [x + 1 for x in list.range(0, 5)] print(l[4])", Kind::Overflow, Proved),
        ("let l = [x + 1 for x in list.range(0, 5)] print(l[4])", Kind::Index, Proved),
        ("let l = [x for x in list.range(0, 5) if x > 2] print(l[4])", Kind::Index, Checked),
        ("print([10 / x for x in list.range(0, 5)])", Kind::Division, Checked),
        ("print([10 / x for x in list.range(0, 5) if x > 0])", Kind::Division, Proved),
        ("print(match s { Open => 1, Paid(n) => 10 / n })", Kind::Division, Checked),
        ("match s { Open => {} Paid(n) => { if n > 0 { print(10 / n) } } }", Kind::Division, Proved),
        (
            "let n = 1 match s { Open => { n = 0 } Paid(d) => { n = 2 } } print(10 / n)",
            Kind::Division,
            Checked,
        ),
        (
            "let n = 1 match s { Open => { n = 3 } Paid(d) => { n = 2 } } print(10 / n)",
            Kind::Division,
            Proved,
        ),
        // What holds after a loop is not only what its condition says.
        ("let n = 1 while n != 0 { n = a } print(10 / n)", Kind::Division, Broken),
        ("let n = 1 while n != 0 { n = a break } print(10 / n)", Kind::Division, Checked),
        ("let n = 0 while n < 9 { if b > 5 { n = 0 break } n = 9 } print([1][n])", Kind::Index, Checked),
        (
            "let n = 1 while true { if a > 5 { n = 2 break } n = 0 continue } print(10 / n)",
            Kind::Division,
            Proved,
        ),
        ("let n = 1 for x in [1, 2] { if a > 5 { n = 0 break } } print(10 / n)", Kind::Division, Checked),
        ("let n = 1 for x in [1, 2] { if a > 5 { n = 0 continue } } print(10 / n)", Kind::Division, Checked),
    ] {
        let src = format!(
            "enum S {{ Open, Paid(Int) }} const TWO = 2 const ZERO = 0
             fn f(a: Int, b: Int, o: Option[Int], s: S) {{ {body} }}
             fn main() {{ f(int(input(\"a\")), 1, none, S.Open) }}"
        );
        assert_eq!(found(&src, kind).first(), Some(&want), "{body}: {:?}", proofs(&src));
    }
    let shown = proofs(
        "enum S { Open, Paid(Int) } const TOP = 9
         fn f(a: Option[Int], s: S) requires (a ?? TOP) + 1 < (if s == S.Paid(3) { TOP } else { 4 }) {}
         fn main() {}",
    );
    assert_eq!(shown[0].what, "(a ?? TOP) + 1 < if s == S.Paid(3) { TOP } else { 4 }");
}

#[test]
fn structs_options_and_helpers() {
    let src = "struct Account { owner: Str, balance: Int }
        fn valid(a: Account) -> Bool { return a.balance >= 0 && a.owner != \"\" }
        fn least(a: Int, b: Int) -> Int
            ensures result <= a && result <= b
            ensures result == a || result == b
        { if a < b { return a } return b }
        fn paid(a: Account, amount: Int) -> Account
            requires valid(a) && amount > 0 && amount < 1000
            requires a.balance < 1000000
            ensures valid(result) && result.balance == a.balance + amount
        { return a with { balance: a.balance + amount } }
        fn first(l: List[Int]) -> Option[Int]
            ensures match result { some(x) => len(l) > 0 && x == l[0], none => len(l) == 0 }
        { if len(l) == 0 { return none } return some(l[0]) }
        fn main() {
            let a = Account { owner: \"ann\", balance: least(5, int(input(\"n\"))) }
            if a.balance >= 0 { print(paid(a, 7).balance) }
            print(match first([1]) { some(x) => x, none => 0 })
        }";
    let all = proofs(src);
    assert!(all.iter().filter(|p| p.kind.contract()).all(|p| p.found == Proved), "{all:#?}");
}

#[test]
fn a_recursive_function_keeps_its_own_promise() {
    let src = "fn sum(n: Int) -> Int requires n >= 0 && n <= 1000 ensures result >= n
        { if n == 0 { return 0 } return n + sum(n - 1) } fn main() { print(sum(9)) }";
    assert_eq!(found(src, Kind::Requires), [Proved]);
    assert_eq!(found(src, Kind::Ensures), [Proved]);
    // The sum could be any number that is large enough.
    assert_eq!(found(src, Kind::Overflow), [Proved, Checked]);
}

/// The body of a function with a number, a text and a list, and what is found out about each claim in it.
fn claims(body: &str) -> Vec<Found> {
    let src = format!(
        "struct R {{ x: Int, y: Int }} keeps x <= y
         fn f(n: Int, s: Str, l: List[Int]) requires n >= 0 && n <= 1000 {{ {body} }} fn main() {{ }}"
    );
    let kinds = [Kind::Check, Kind::Invariant, Kind::Decreases, Kind::Keeps];
    proofs(&src).into_iter().filter(|p| kinds.contains(&p.kind)).map(|p| p.found).collect()
}

#[test]
fn invariants_carry_what_a_loop_does() {
    for (body, want) in [
        // At the start, after each round, and with the end of the condition afterwards.
        ("let i = 0 while i < n invariant i <= n { i = i + 1 } check i == n", [Proved, Proved].as_slice()),
        ("let i = 0 while i < n { i = i + 1 } check i == n", &[Proved]),
        ("let i = 0 while i < n invariant i < n { i = i + 1 }", &[Checked]),
        ("let i = 5 while i < n invariant i <= 4 { i = i + 1 }", &[Broken]),
        (
            "let t = 0 let i = 0 while i < n invariant t == i * 7 { t = t + 7 i = i + 1 } check t == n * 7",
            &[Proved, Proved],
        ),
        (
            "let t = 0 for x in l invariant t == done * n { t = t + n } check t == len(l) * n",
            &[Proved, Proved],
        ),
        ("let t = 0 for x in l invariant t <= done { t = t + 1 } check t <= len(l)", &[Proved, Proved]),
        ("let t = 0 for x in l invariant t == done { if x > 0 { t = t + 1 } }", &[Checked]),
        // It always ends, sometimes does, or never gets smaller.
        ("let i = n while i > 0 decreases i { i = i - 1 }", &[Proved]),
        ("let i = n while i != 0 decreases i { i = i / 2 }", &[Proved]),
        ("let i = n while i > 0 decreases i { if s != \"\" { i = i - 1 } }", &[Checked]),
        ("let i = 0 while i < n decreases i { i = i + 1 }", &[Checked]),
        ("let i = n while i > -5 decreases i { i = i - 1 }", &[Checked]),
        ("let i = n while i > -5 decreases i + 5 { i = i - 1 }", &[Proved]),
        // Nobody comes to the end of a round, or into it.
        ("while true { return }", &[]),
        ("while false invariant n >= 0 { check false }", &[Proved, Proved]),
        // A loop inside a loop.
        (
            "let t = 0 for i in list.range(0, 10) invariant t == done * 10 {
                 let j = 0 while j < 10 invariant t == i * 10 + j && j <= 10 { t = t + 1 j = j + 1 } }
             check t == 100",
            &[Proved, Proved, Proved],
        ),
    ] {
        assert_eq!(claims(body), want, "{body}");
    }
}

#[test]
fn all_and_any_know_their_items() {
    for (body, want) in [
        ("check all x in []: x > 9", Proved),
        ("check any x in []: x > 9", Broken),
        ("check all x in [1, n]: x >= 0", Proved),
        ("check any x in [1, n]: x == n", Proved),
        ("check any x in [1, n]: x == 2", Checked),
        ("if all x in l: x > 0 { if len(l) > n { check l[n] > 0 } }", Proved),
        ("if all x in l: x > 0 { check all y in l: y >= 1 }", Proved),
        ("if all x in l: x > 0 { check all y in l: y >= 2 }", Checked),
        ("if all x in l: x > 0 { check all y in push(l, n + 1): y > 0 }", Proved),
        ("if all x in l: x > 0 { check all y in push(l, n): y > 0 }", Checked),
        ("if all x in l: x > 0 { for x in l { check x > 0 } }", Proved),
        ("if all x in l: x > 0 { check all y in list.reverse(l): y > 0 }", Proved),
        ("if all x in l: x > 0 { check all y in list.sort(l): y > 0 }", Proved),
        ("if len(l) > n && all x in l: x > 0 { check all y in list.slice(l, 0, n): y > 0 }", Proved),
        ("if !(any x in l: x < 0) { check all y in l: y >= 0 }", Proved),
        ("if any x in l: x < 0 { check len(l) > 0 }", Proved),
        ("if any x in l: x < 0 { check !(all y in l: y >= 0) }", Proved),
        ("if len(l) > 0 { check any x in l: x == l[0] }", Proved),
        ("check all i in list.range(0, len(l)): i < len(l)", Proved),
        ("check all i in list.range(0, len(l)): l[i] >= l[i]", Proved),
        ("if all i in list.range(1, len(l)): l[i - 1] <= l[i] { if len(l) > 3 { check l[2] <= l[3] } }", Proved),
        // This needs one step after the other for each item, which nobody follows here.
        ("if all i in list.range(1, len(l)): l[i - 1] <= l[i] { if len(l) > 3 { check l[1] <= l[3] } }", Checked),
        ("let o = [] for x in l invariant all y in o: y > n { if x > n { o = push(o, x) } } check all y in o: y >= n", Proved),
        ("let m = 0 for x in l invariant all y in list.slice(l, 0, done): y <= m { if x > m { m = x } } check all y in l: y <= m", Proved),
        ("check all p in [[1], [2, 3]]: all x in p: x > 0", Proved),
        ("for t in [\"a\", \"b\"] { check list.contains([\"b\", \"a\"], t) }", Proved),
        ("if s == \"a\" { check s != \"b\" && len(s) == 1 }", Proved),
        ("check list.contains([\"b\", \"a\"], s)", Checked),
    ] {
        assert_eq!(claims(body).last(), Some(&want), "{body}");
    }
}

#[test]
fn structs_keep_their_promises() {
    for (body, want) in [
        ("let r = R { x: 1, y: n + 1 }", [Proved].as_slice()),
        ("let r = R { x: 5, y: n }", &[Checked]),
        ("let r = R { x: 5, y: 1 }", &[Broken]),
        ("let r = R { x: 1, y: 2 } with { x: 3 }", &[Proved, Broken]),
        ("let r = R { x: 1, y: 2 } with { x: 3, y: 4 }", &[Proved, Proved]),
        ("let r = json.parse[R](s) check r.x <= r.y", &[Proved]),
        (
            "match json.read[List[R]](s) { some(all) => { for r in all { check r.x <= r.y } } none => { } }",
            &[Proved],
        ),
        ("let r = json.parse[R](s) check r.x < r.y", &[Checked]),
        ("let r = R { x: 1, y: 2 } check r == R { y: 2, x: 1 }", &[Proved, Proved]),
        ("check some(n) == some(n) && some(n) != none", &[Proved]),
    ] {
        assert_eq!(claims(body), want, "{body}");
    }
    // An option that holds nothing says nothing about what it could hold.
    let src = "struct No { x: Int } keeps x > 0 && x < 0
        fn f(o: Option[No], l: List[No]) { match o { some(n) => { } none => { check 1 == 2 - len(l) } } } fn main() { }";
    assert_eq!(found(src, Kind::Check), [Checked]);
    // The machine calls what a promise needs for every value from outside.
    let src = "struct S { x: Int } keeps half(x) > 0
        fn half(x: Int) -> Int requires x > 9 { return x / 2 } fn main() { print(json.parse[S](input(\"s\")).x) }";
    assert_eq!(found(src, Kind::Requires), [Checked]);
}

#[test]
fn what_never_holds_is_an_error() {
    for (body, code) in [
        ("check 1 > 2", "B043"),
        ("let i = 3 while i > 0 invariant i < 3 { i = i - 1 }", "B043"),
        ("print(R { x: 2, y: 1 }.x)", "B043"),
        ("while n > 0 decreases 0 - 1 { n = n - 1 }", "B043"),
        // Whoever writes this says that nothing leads here.
        ("if n > 2 { check false }", ""),
        ("check n > 2", ""),
        ("if n > n { check 1 > 2 }", ""),
    ] {
        let src =
            format!("struct R {{ x: Int, y: Int }} keeps x <= y fn f(n: Int) {{ {body} }} fn main() {{ }}");
        assert_eq!(codes(&src), Vec::from_iter((!code.is_empty()).then_some(code)), "{body}");
    }
    let never = "fn f(n: Int) { if n > 5 { if n < 5 { check false } } } fn main() { }";
    assert_eq!(found(never, Kind::Check), [Proved]);
}

/// The advice for the first place that is only checked, and where there is something to write.
fn advice(src: &str) -> crate::Advice {
    let all: Vec<_> = proofs(src).into_iter().filter_map(|p| p.advice).collect();
    let first = all.iter().find(|a| a.suggest.is_some()).or(all.first());
    first.cloned().unwrap_or_else(|| panic!("{src}"))
}

#[test]
fn answers_say_why_and_what_to_write() {
    for (src, with, write) in [
        ("fn f(a: Int, b: Int) -> Int { return a / b }", "0, 0", "requires b > 0"),
        ("fn f(l: List[Int], i: Int) -> Int { return l[i] }", "[], 0", "requires i >= 0 && i < len(l)"),
        ("fn f(l: List[Int]) -> Int { return l[0] }", "[]", "requires len(l) > 0"),
        (
            "fn f(s: Str, n: Int) -> Str requires n >= 0 { return text.slice(s, 0, n) }",
            "\"\", 1",
            "requires n <= len(s)",
        ),
        ("fn f(a: Int) -> Int { return a * a }", "3037000500", "requires a >= 0 && a <= 1000000000"),
        ("fn f(a: Int, b: Int) -> Int ensures result >= 0 { return a - b }", "0, 1", "requires a - b >= 0"),
        (
            "struct P { n: Int } fn f(l: List[P]) -> Int { let t = 0 for p in l { t = t + p.n } return t }",
            "",
            "keeps n >= 0 && n <= 1000000000000",
        ),
        (
            "fn f(n: Int, p: Int) -> Int requires n >= 0 && n < 99 && p > 0 && p < 99 ensures result == n * p
             { let t = 0 let i = 0 while i < n { t = t + p i = i + 1 } return t }",
            "",
            "invariant t == i * p",
        ),
        (
            "fn f(l: List[Int]) -> Int requires len(l) > 0 ensures all x in l: x >= result
             { let t = l[0] for x in l { if x < t { t = x } } return t }",
            "",
            "invariant all x in list.slice(l, 0, done): x >= t",
        ),
        ("fn f(a: Int) requires a > 7 { } fn g(b: Int) { f(b) }", "0", "requires b > 7"),
        // Not one that nobody could meet, although that would prove everything.
        ("fn f(a: Int, b: Int) -> Int requires b < 1 && a > -9 { return a / b }", "0, 0", "requires b != 0"),
        ("fn f(a: Int) requires a > 7 { } fn g() { let b = int(input(\"b\")) f(b) }", "", "if b > 7 { ... }"),
    ] {
        let a = advice(&format!("{src} fn main() {{ }}"));
        let found = a.example.map(|e| e.with.into_iter().map(|w| w.1).collect::<Vec<_>>().join(", "));
        if !with.is_empty() {
            assert_eq!(found.as_deref(), Some(with), "{src}");
        }
        assert_eq!(a.suggest.map(|s| s.write).as_deref(), Some(write), "{src}: {}", a.why);
    }
    let never = "fn f(l: List[Int], i: Int) -> Int requires i < 0 { return l[i] } fn main() { }";
    assert_eq!(advice(never).suggest, None);
    assert!(advice("fn f(a: Int) requires a > 7 { } fn main() { }")
        .why
        .starts_with("nothing in this program calls"));
}

#[test]
fn contracts_only_look() {
    for (contract, code) in [
        ("requires print(a) == print(a)", "B044"),
        ("requires db.exec(\"DELETE FROM t\") == 0", "B044"),
        ("requires input(\"x\") == \"\"", "B044"),
        ("requires says(a)", "B044"),
        ("requires f(a) == 1", "B044"),
        ("requires around(a) == 1", "B044"),
        ("requires a", "B040"),
        ("requires result == 1", "B002"),
        ("ensures local == 1", "B002"),
        ("ensures a == 1 && nope(a)", "B003"),
        ("requires len([1 for x in [a] if says(x)]) == 1", "B044"),
        ("requires (none ?? input(\"x\")) == \"\"", "B044"),
        ("requires if says(a) { true } else { true }", "B044"),
        ("requires len([x for x in [1]]) == x", "B002"),
        ("requires all x in [a]: says(x)", "B044"),
    ] {
        let src = format!(
            "needs db fn says(a: Int) -> Bool {{ print(a) return true }} fn around(a: Int) -> Int {{ return f(a) }}
             fn f(a: Int) -> Int {contract} {{ let local = 1 return local }} fn main() {{ db.exec(\"\") print(f(1)) }}"
        );
        let found = codes(&src);
        assert!(
            found.contains(&code) && found.iter().all(|c| *c == code || *c == "B040"),
            "{contract}: {found:?}"
        );
    }
    let secret =
        "needs secrets(\"K\") fn f(k: Str) requires len(k) > 3 { print(k) } fn main() { f(secret(\"K\")) }";
    assert_eq!(codes(secret), ["B036"]);
    let secret = "needs secrets(\"K\") fn f() -> Str ensures result == \"a\" { return secret(\"K\") } fn main() { f() }";
    assert_eq!(codes(secret), ["B036"]);
    assert_eq!(codes("fn f(result: Int) ensures result > 0 { } fn main() { f(1) }"), ["B005"]);
    // The words stay free everywhere else.
    let free = "fn requires(ensures: Int) -> Int { let result = ensures return result } fn main() { let requires = 1 print(requires(requires)) }";
    assert_eq!(codes(free), [""; 0]);
}
