//! What a program did, step by step, for whoever looks for a mistake on their own computer (SPEC.md
//! section 2.14): calls, results, effects and the ways that were taken, each with its line.
//!
//! A secret is `[REDACTED]`, wherever it is, and so is what a program treats as one: the password that it checks,
//! and the token that it makes. Text from outside is written so that it can neither end a line nor control a terminal.

use crate::doom::Doom;
use crate::records::visible;
use crate::value::{Data, Value};
use doom_code::lines::Place;
use doom_code::Builtin;
use serde_json::json;
use std::collections::VecDeque;
use std::fmt;
use std::io::Write;
use std::sync::{Arc, Mutex};

#[path = "trace_hidden.rs"]
mod hidden;
use hidden::{hides, Hidden};

/// Steps that are written. Whoever needs more looks at a smaller part of the program.
const MOST: u32 = 100_000;
/// Characters of one text, and of all that is shown for one value.
const TEXT: usize = 80;
const VALUE: usize = 400;
/// Items of a list or map, and lists in lists.
const ITEMS: usize = 10;
const DEPTH: u32 = 3;
/// Steps further in than this stand below each other.
const INDENT: usize = 20;
const HIDDEN: &str = "[REDACTED]";
/// Lines that wait for what comes next. All built-ins end, so whoever stops a program loses only so many.
const WAIT: usize = 100;

/// Where the steps go.
#[derive(Clone)]
pub struct Trace {
    to: Arc<Mutex<Sink>>,
    json: bool,
}

struct Sink {
    out: Box<dyn Write + Send>,
    left: u32,
    hidden: Hidden,
    /// The last lines. Only a later step can show that one of their values is a password.
    waiting: VecDeque<String>,
}

impl fmt::Debug for Trace {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Trace")
    }
}

/// One thing that the program did.
pub(crate) enum Step<'v> {
    Call(Vec<&'v Value>),
    Result(&'v Value),
    /// The values are written down before the call takes them.
    Effect(Builtin, Vec<String>, Option<&'v Value>),
    Way(bool),
    Stopped(Doom),
}

/// Whether a built-in does something, asks the outside, or decides something about a value. The others only
/// calculate, and would hide these.
pub(crate) fn shown(b: Builtin) -> bool {
    use Builtin::{
        Expect, Hmac, IdNew, IdParse, Input, JsonParse, JsonRead, PasswordHash, PasswordVerify, Print,
        RandomBytes, Respond, SecretEquals,
    };
    b.cap().is_some()
        || matches!(
            b,
            Input
                | Hmac
                | Print
                | Respond
                | Expect
                | IdNew
                | IdParse
                | JsonParse
                | JsonRead
                | PasswordHash
                | PasswordVerify
                | RandomBytes
                | SecretEquals
        )
}

/// The arguments of a built-in that say something. The others are what the compiler passes along.
fn own_arguments(b: Builtin) -> usize {
    match b {
        Builtin::DbQueryTyped => 2,
        Builtin::JsonParse | Builtin::JsonRead => 1,
        _ => usize::MAX,
    }
}

/// A value in few characters.
fn text(v: &Value, hidden: &Hidden) -> String {
    let mut out = String::new();
    add(&mut out, v, DEPTH, hidden);
    out
}

fn quoted(out: &mut String, s: &str) {
    let end = s.char_indices().nth(TEXT).map_or(s.len(), |(at, _)| at);
    let (start, rest) = s.split_at_checked(end).unwrap_or((s, ""));
    out.push('"');
    out.push_str(&visible(start));
    out.push('"');
    if !rest.is_empty() {
        out.push_str(&format!(" and {} more", rest.chars().count()));
    }
}

/// Writes the first of these, with what is left out as a number.
fn several<T>(
    out: &mut String,
    all: impl ExactSizeIterator<Item = T>,
    depth: u32,
    one: impl Fn(&mut String, T, u32),
) {
    let len = all.len();
    for (i, item) in all.take(ITEMS).enumerate() {
        out.push_str(if i > 0 { ", " } else { "" });
        match depth.checked_sub(1) {
            Some(depth) if out.len() <= VALUE => one(out, item, depth),
            _ => return out.push_str("..."),
        }
    }
    if len > ITEMS {
        out.push_str(&format!(", and {} more", len - ITEMS));
    }
}

fn add(out: &mut String, v: &Value, depth: u32, hidden: &Hidden) {
    if v.label.secret() || v.as_text().is_some_and(|t| hidden.holds(t.as_str())) {
        return out.push_str(HIDDEN);
    }
    match &v.data {
        Data::None => out.push_str("none"),
        Data::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Data::Int(n) => out.push_str(&n.to_string()),
        Data::Str(t) | Data::Html(t) | Data::Json(t) => quoted(out, t.as_str()),
        Data::List(l) => {
            out.push('[');
            several(out, l.items().iter(), depth, |out, item, depth| add(out, item, depth, hidden));
            out.push(']');
        }
        // Which keys there are is something that a secret can decide.
        Data::Map(m) if m.keys().secret() => out.push_str(HIDDEN),
        Data::Map(m) => {
            out.push('{');
            several(out, m.iter(), depth, |out, (key, value), depth| {
                if hidden.holds(key) {
                    out.push_str(HIDDEN);
                } else {
                    quoted(out, key);
                }
                out.push_str(": ");
                add(out, value, depth, hidden);
            });
            out.push('}');
        }
        Data::File(_) => out.push_str("a file"),
        Data::Upload(_) => out.push_str("a file from a visitor"),
    }
}

impl Sink {
    /// Writes the oldest lines until only so many wait. A trace that cannot be written stops nothing.
    fn write(&mut self, wait: usize) {
        while self.waiting.len() > wait {
            let line = self.waiting.pop_front().unwrap_or_default();
            // In one piece, because another line of the program could stand between two parts of it.
            let _ = self.out.write_all(format!("{line}\n").as_bytes()).and_then(|()| self.out.flush());
        }
    }
}

impl Trace {
    /// Writes the steps to `out`, as lines for people or as one JSON object in each line.
    pub fn new(out: Box<dyn Write + Send>, json: bool) -> Trace {
        let (hidden, waiting) = (Hidden::default(), VecDeque::new());
        Trace { to: Arc::new(Mutex::new(Sink { out, left: MOST, hidden, waiting })), json }
    }

    /// The values that a built-in is given, before it takes them.
    pub(crate) fn given<'v>(&self, b: Builtin, args: impl Iterator<Item = &'v Value>) -> Vec<String> {
        let Ok(mut to) = self.to.lock() else { return Vec::new() };
        let Sink { hidden, waiting, .. } = &mut *to;
        let (secret, _) = hides(b);
        let mut one = |(n, v): (usize, &Value)| {
            if secret.contains(&n) {
                if b != Builtin::MailSend {
                    hidden.learn(v, self.json, waiting);
                }
                HIDDEN.into()
            } else {
                text(v, hidden)
            }
        };
        args.take(own_arguments(b)).enumerate().map(&mut one).collect()
    }

    /// Takes down one step.
    pub(crate) fn step(&self, place: Option<Place>, depth: usize, step: Step) {
        let Ok(mut to) = self.to.lock() else { return };
        let Sink { left, hidden, waiting, .. } = &mut *to;
        if let Step::Effect(b, _, Some(v)) = &step {
            if hides(*b).1 {
                hidden.learn(v, self.json, waiting);
            }
        }
        waiting.push_back(match *left {
            0 => return,
            1 if self.json => json!({ "event": "end", "message": "the trace is too long" }).to_string(),
            1 => "trace  the trace is too long and ends here".into(),
            _ if self.json => as_json(place, depth, step, hidden),
            _ => as_text(place, depth, step, hidden),
        });
        *left -= 1;
        to.write(WAIT);
    }

    /// Writes all that waits: the program, or its answer to a request, has come to an end.
    pub(crate) fn end(&self) {
        self.to.lock().iter_mut().for_each(|to| to.write(0));
    }
}

fn list(values: &[&Value], hidden: &Hidden) -> Vec<String> {
    values.iter().map(|v| text(v, hidden)).collect()
}

fn as_text(place: Option<Place>, depth: usize, step: Step, hidden: &Hidden) -> String {
    let (at, function) =
        place.map_or_else(|| (String::new(), "?".into()), |p| (format!("{}:{}", p.file, p.line), p.function));
    let what = match step {
        Step::Call(args) => format!("{function}({})", list(&args, hidden).join(", ")),
        Step::Result(v) => format!("{function} gives {}", text(v, hidden)),
        Step::Effect(b, args, v) => {
            let end = match v {
                Some(Value { data: Data::None, .. }) => String::new(),
                Some(v) => format!(" gives {}", if hides(b).1 { HIDDEN.into() } else { text(v, hidden) }),
                None => " stops".into(),
            };
            format!("{}({}){end}", b.source_name(), args.join(", "))
        }
        Step::Way(yes) => format!("condition is {yes}"),
        Step::Stopped(d) => format!("DOOMED[{}]: {}", d.code, d.msg),
    };
    format!("trace  {at:<20} {}{what}", "  ".repeat(depth.min(INDENT)))
}

fn as_json(place: Option<Place>, depth: usize, step: Step, hidden: &Hidden) -> String {
    let mut out = match step {
        Step::Call(args) => json!({ "event": "call", "args": list(&args, hidden) }),
        Step::Result(v) => json!({ "event": "result", "value": text(v, hidden) }),
        Step::Effect(b, args, v) => {
            let value = v.map(|v| if hides(b).1 { HIDDEN.into() } else { text(v, hidden) });
            json!({ "event": "effect", "name": b.source_name(), "args": args, "value": value })
        }
        Step::Way(yes) => json!({ "event": "condition", "value": yes }),
        Step::Stopped(d) => json!({ "event": "doomed", "code": d.code, "reason": d.msg }),
    };
    let mut also = |key: &str, value| out.as_object_mut().map(|o| o.insert(key.into(), value));
    also("depth", json!(depth));
    if let Some(p) = place {
        also("file", json!(p.file));
        also("line", json!(p.line));
        also("function", json!(p.function));
    }
    doom_code::canonical(&out).unwrap_or_default()
}

#[cfg(test)]
#[path = "trace_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests;
