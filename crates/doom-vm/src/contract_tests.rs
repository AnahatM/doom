//! Attacks with the checks of contracts, written by hand.

use super::{c, call, code_of, forge, list, pop, secret, seq};
use serde_json::{json, Value};

const BOTH: [(&str, &str); 2] = [("fn.requires", "R042"), ("fn.ensures", "R043")];

/// Checks what `made` leaves on the stack.
fn checked(name: &str, consts: Value, made: &[Value]) -> &'static str {
    code_of(consts, seq(&[made, &[call(name, 1), pop()]]))
}

#[test]
fn only_true_goes_on() {
    for (name, code) in BOTH {
        assert_eq!(checked(name, json!([true]), &[c(1)]), "ok");
        assert_eq!(checked(name, json!([false]), &[c(1)]), code);
        // Nothing else counts as true, whoever wrote the bytecode.
        for other in [json!(1), json!("true"), json!(["true"])] {
            assert_eq!(checked(name, json!([other]), &[c(1)]), "R004");
        }
        assert_eq!(checked(name, json!([]), &[c(0)]), "R004");
    }
}

#[test]
fn a_secret_does_not_decide_whether_it_goes_on() {
    for (name, _) in BOTH {
        // Compared with the right text, with a wrong one, and by its length.
        for other in ["value-of-K", "x"] {
            let same = [&secret()[..], &[c(2), json!(["EQ", 0, 0])]].concat();
            assert_eq!(checked(name, json!(["K", other]), &same), "R038", "{name}");
        }
        let long = [&secret()[..], &[call("len", 1), c(2), json!(["EQ", 0, 0])]].concat();
        assert_eq!(checked(name, json!(["K", 3]), &long), "R038", "{name}");
        // Also inside something that is no boolean.
        assert_eq!(checked(name, json!(["K"]), &[&secret()[..], &[list(1)]].concat()), "R038", "{name}");
    }
}

#[test]
fn a_check_changes_no_label() {
    // Text from outside that a contract approved is still text from outside.
    let consts = json!(["q", "SELECT 1"]);
    let store = json!(["STORE", 0, 0]);
    let load = json!(["LOAD", 0, 0]);
    let compare = [load.clone(), load.clone(), json!(["EQ", 0, 0]), call("fn.requires", 1), pop()];
    let query = [load, list(0), call("db.query", 2), pop()];
    let code = seq(&[&[c(1), call("input", 1), store], &compare, &query]);
    assert_eq!(code_of(consts, code), "R031");
}

#[test]
fn the_message_says_nothing_about_the_values() {
    for (name, _) in BOTH {
        let code = seq(&[&[c(1), c(2), json!(["EQ", 0, 0]), call(name, 1), pop()]]);
        let (outcome, _) = forge(json!(["apple", "pear"]), code, super::config());
        let doom = outcome.doom.unwrap();
        assert!(!doom.msg.contains("apple") && !doom.msg.contains("pear"));
    }
}
