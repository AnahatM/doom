//! The built-ins for JSON answers, for schemas and for texts about people that go to a model (SPEC.md sections
//! 14.1, 14.3 and 14.18).

use crate::builtins::{code, no_secret, text_list};
use crate::doom::{doom, Doom, Res};
use crate::machine::Machine;
use crate::value::{Data, Label, Value};
use doom_code::described::{Described, Reader};
use doom_code::{status, Builtin};
use serde_json::json;

#[cfg(test)]
#[path = "connected_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests;

const STATUS: Doom = doom("R004", "json.answer() needs JSON and one of its statuses");
const TEXT: Doom = doom("R004", "this function needs a string");
const PERSONAL: Doom = doom(
    "R044",
    "a text about somebody who is signed in would go to an AI model, and nothing says that it may",
);

/// What a built-in gives back is about the same person as what it was asked with.
pub(crate) fn about(b: Builtin, args: &[Value]) -> Label {
    let asks = b.requests()
        || matches!(
            b,
            Builtin::DbQuery
                | Builtin::DbQueryTyped
                | Builtin::FsRead
                | Builtin::FsExists
                | Builtin::FsList
                | Builtin::FsLines
                | Builtin::Exec
        );
    // Another server or program can repeat what a visitor had sent to it.
    let repeats = b.requests() || b == Builtin::Exec;
    let kept = if repeats { Label::PERSON.join(Label::PERSONAL) } else { Label::PERSON };
    if asks {
        args.iter().fold(Label::NONE, |l, v| l.join(v.deep())).only(kept)
    } else {
        Label::NONE
    }
}

/// JSON without the characters that a browser could take for markup. They only stand in strings.
fn harmless(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        match c {
            '<' | '>' | '&' | '\u{2028}' | '\u{2029}' => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out
}

impl Machine<'_> {
    pub(crate) fn connected(&mut self, b: Builtin, x: Value, y: Option<Value>) -> Res<Value> {
        match (b, y) {
            (Builtin::JsonAnswer, Some(y)) => {
                code(&x)?;
                no_secret(&y)?;
                match (&x.data, &y.data) {
                    (Data::Int(n), Data::Json(_)) if status::given(*n).is_some() => {
                        self.heap.list(vec![x, y], Label::NONE)
                    }
                    _ => Err(STATUS),
                }
            }
            (Builtin::JsonSchema, Some(y)) => {
                const WRONG: Doom = doom("R004", "malformed JSON shape");
                code(&x)?;
                code(&y)?;
                let (shape, about) = (text_list(&x)?, text_list(&y)?);
                let described = Described::parse(&shape, &about).ok_or(WRONG)?;
                let text = harmless(&described.schema(Reader::Model).to_string());
                self.spend(text.len())?;
                Ok(Value::new(Data::Json(self.heap.text(text)?), Label::NONE))
            }
            (Builtin::PersonalShare, _) => {
                x.as_text().ok_or(TEXT)?;
                self.audit(json!({ "event": b.name() }))?;
                Ok(Value { label: x.label.shared(), ..x })
            }
            (Builtin::PersonalRefuse, _) => {
                x.as_text().ok_or(TEXT)?;
                if x.label.only(Label::PRIVATE) != Label::NONE {
                    return Err(PERSONAL);
                }
                Ok(x)
            }
            _ => Err(crate::doom::FAULT),
        }
    }
}
