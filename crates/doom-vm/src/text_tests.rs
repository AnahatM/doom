//! Attacks with the functions on texts and lists.

use super::{c, code_of, config, forge, forge_server, list, page, part, pop, secret, seq, visit};
use doom_code::Builtin;
use serde_json::{json, Value};

fn call(b: Builtin) -> Value {
    json!(["CALLB", b.name(), b.runtime_arity()])
}

fn all() -> impl Iterator<Item = Builtin> {
    Builtin::ALL.iter().copied().filter(|b| b.takes_apart())
}

#[test]
fn none_of_them_takes_a_secret() {
    assert_eq!(all().count(), 36);
    for b in all() {
        let n = b.runtime_arity();
        for at in 0..n {
            // The secret itself, one in a list, and its length.
            for hide in [&[][..], &[list(1)], &[json!(["CALLB", "len", 1])]] {
                let mut code = Vec::new();
                for i in 0..n {
                    if i == at {
                        code.extend(secret());
                        code.extend_from_slice(hide);
                    } else {
                        code.push(c(2));
                    }
                }
                code.extend([call(b), pop()]);
                assert_eq!(code_of(json!(["K", "a"]), json!(code)), "R038", "{} {at}", b.name());
            }
        }
    }
}

/// Calls each function in a way that works, with the input `q` as argument `at`, and gives the calls.
fn with_input(b: Builtin, input: &[Value]) -> Vec<Vec<Value>> {
    // Constants: 2 is "a", 3 is 0, 4 is 1, 6 is a form of a date.
    let (a, zero, one) = (vec![c(2)], vec![c(3)], vec![c(4)]);
    let of = |x: &[Value]| [x, &[list(1)]].concat();
    let x = input.to_vec();
    let args: Vec<Vec<Vec<Value>>> = match b {
        Builtin::TextTrim | Builtin::TextLower | Builtin::TextUpper | Builtin::TextLine => vec![vec![x]],
        Builtin::TextJoin => vec![vec![of(&x), a.clone()], vec![[c(2), c(2), list(2)].to_vec(), x]],
        Builtin::TextReplace => {
            vec![
                vec![x.clone(), a.clone(), a.clone()],
                vec![a.clone(), a.clone(), x.clone()],
                vec![a.clone(), x, a],
            ]
        }
        Builtin::TextSlice => vec![vec![x, zero, one]],
        Builtin::TextDecimal => vec![vec![x, zero]],
        Builtin::ListSlice => vec![vec![of(&x), zero, one]],
        Builtin::ListReverse | Builtin::ListSort => vec![vec![of(&x)]],
        Builtin::ListContains => vec![vec![of(&x), a.clone()], vec![of(&a), x]],
        Builtin::ListRange => return Vec::new(),
        Builtin::TimeParse | Builtin::TextLines => vec![vec![x]],
        Builtin::ListUnique => vec![vec![of(&x)]],
        Builtin::ListJoin => vec![vec![of(&x), of(&a)], vec![of(&a), of(&x)]],
        Builtin::ListIndex => vec![vec![of(&x), a.clone()], vec![of(&a), x]],
        Builtin::TextRepeat | Builtin::TextPad | Builtin::TextPadEnd => numbers(b, x),
        Builtin::TimeText | Builtin::TimeDay => numbers(b, x),
        Builtin::TimeParts | Builtin::TimeOf | Builtin::TimeFormat | Builtin::TimeAddMonths => numbers(b, x),
        Builtin::ListSum | Builtin::ListMin | Builtin::ListMax => numbers(b, x),
        _ => vec![vec![x.clone(), a.clone()], vec![a, x]],
    };
    args.into_iter().map(|args| [args.concat(), vec![call(b)]].concat()).collect()
}

/// The arguments of a function that takes numbers, with one that was counted in the input.
fn numbers(b: Builtin, x: Vec<Value>) -> Vec<Vec<Vec<Value>>> {
    let n = [&x[..], &[c(2), call(Builtin::TextCount)]].concat();
    let (a, zero, one) = (vec![c(2)], vec![c(3)], vec![c(4)]);
    match b {
        Builtin::TextRepeat => vec![vec![x, one], vec![a, n]],
        Builtin::TextPad | Builtin::TextPadEnd => {
            vec![vec![x.clone(), one.clone(), a.clone()], vec![a.clone(), n, a]]
        }
        Builtin::TimeText | Builtin::TimeDay | Builtin::TimeParts => vec![vec![n]],
        Builtin::TimeOf => {
            (0..3).map(|at| (0..3).map(|i| if i == at { &n } else { &one }.clone()).collect()).collect()
        }
        Builtin::TimeFormat => vec![vec![n, vec![c(6)]]],
        Builtin::TimeAddMonths => vec![vec![n.clone(), zero.clone()], vec![zero, n]],
        _ => vec![vec![[n, vec![list(1)]].concat()]],
    }
}

#[test]
fn untrusted_text_stays_untrusted() {
    let consts = json!(["q", "a", 0, 1, "SELECT 1", "YYYY"]);
    let input = [c(1), json!(["CALLB", "input", 1])];
    for b in all() {
        for made in with_input(b, &input) {
            // The result, or an item of it, as a statement: whatever it is, it is no constant.
            let query = [list(0), json!(["CALLB", "db.query", 2]), pop()];
            assert_eq!(code_of(consts.clone(), seq(&[&made, &query])), "R031", "{}", b.name());
        }
    }
}

#[test]
fn a_changed_name_is_not_who_is_signed_in() {
    let mine = json!({ "method": "GET", "path": "/{id}", "handler": "m.show", "guard": "m.who" });
    // The person is `x`, and the body is `body`.
    let run = |asked: Vec<Value>| {
        let query = [c(1)].into_iter().chain(asked).chain([list(1), json!(["CALLB", "db.query", 2]), pop()]);
        let code: Vec<Value> = query.chain(page(&[c(7)])).collect();
        visit(&forge_server(mine.clone(), json!({ "db": [] }), json!([c(7), list(1)]), json!(code))).1
    };
    let user = || vec![json!(["LOAD", 1, 0])];
    let item = |at: usize| vec![c(at), json!(["INDEX", 0, 0])];
    assert_eq!(run(user()), "");
    let all_of_it = |b: Builtin, args: &[Vec<Value>]| [args.concat(), vec![call(b)]].concat();
    assert_eq!(run(all_of_it(Builtin::TextTrim, &[user()])), "R037");
    assert_eq!(run(all_of_it(Builtin::TextReplace, &[user(), user(), part(5)])), "R037");
    let both = [user(), part(5), vec![list(2)]].concat();
    assert_eq!(run(all_of_it(Builtin::TextJoin, &[both.clone(), vec![c(7)]])), "R037");
    for b in [Builtin::ListSort, Builtin::ListReverse] {
        // First comes the body, which must not look like the person beside it.
        let sorted = all_of_it(b, std::slice::from_ref(&both));
        assert_eq!(run([sorted.clone(), item(3)].concat()), "R037", "{}", b.name());
        assert_eq!(run([sorted, item(4)].concat()), "", "{}", b.name());
    }
    let joined =
        all_of_it(Builtin::ListJoin, &[[user(), vec![list(1)]].concat(), [part(5), vec![list(1)]].concat()]);
    assert_eq!(run([joined.clone(), item(3)].concat()), "");
    assert_eq!(run([joined, item(4)].concat()), "R037");
}

#[test]
fn wrong_values_are_refused() {
    let consts = json!(["q", "a", 0, ["", ""], -1, 9223372036854775807_i64]);
    let markup = [c(4), c(1), list(1), json!(["CALLB", "html", 2])];
    for b in all() {
        let n = b.runtime_arity();
        for wrong in [&[c(0)][..], &markup, &[json!(["CALLB", "map", 0])]] {
            let args: Vec<Value> = (0..n).flat_map(|_| wrong.to_vec()).collect();
            let found = code_of(consts.clone(), seq(&[&args, &[call(b), pop()]]));
            assert_eq!(found, "R004", "{}", b.name());
        }
    }
    let range = [c(5), c(6), call(Builtin::ListRange), pop()];
    assert_eq!(code_of(consts.clone(), seq(&[&range])), "R012");
    // A list that shares one long text many times is paid for before it is compared.
    let mut config = config();
    config.fuel = 2_000;
    config.inputs = [("q".to_string(), "x".repeat(100_000))].into();
    let long = [c(1), json!(["CALLB", "input", 1]), json!(["STORE", 0, 0])];
    let shared: Vec<Value> = (0..50).map(|_| json!(["LOAD", 0, 0])).chain([list(50)]).collect();
    let code = seq(&[&long, &shared, &[call(Builtin::ListSort), pop()]]);
    assert_eq!(forge(consts, code, config).0.doom.map(|d| d.code), Some("R010"));
}
