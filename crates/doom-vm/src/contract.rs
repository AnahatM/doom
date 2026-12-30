//! The checks of contracts (SPEC.md section 6.9). The compiler puts them where a function begins and where
//! it returns, so they are made for every call, whoever calls.

use crate::builtins::undecided;
use crate::doom::{doom, Res, FAULT};
use crate::value::{Data, Value};
use doom_code::Builtin;

/// Stops the program unless the condition holds. The message says nothing about the values.
pub(crate) fn holds(b: Builtin, args: &[Value]) -> Res<Value> {
    let [condition] = args else { return Err(FAULT) };
    // Whether the program goes on would tell something about a secret.
    undecided(condition)?;
    match condition.data {
        Data::Bool(true) => Ok(Value::none()),
        Data::Bool(false) if b == Builtin::Requires => {
            Err(doom("R042", "a function was called in a way that its contract forbids"))
        }
        Data::Bool(false) => Err(doom("R043", "a function did not keep its contract")),
        _ => Err(doom("R004", "a contract needs a boolean")),
    }
}
