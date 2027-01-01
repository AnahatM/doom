//! What a line of the log looks like (SPEC.md section 13.6): for people, or as one JSON object for each line.

use crate::doom::Doom;
use crate::machine::Outcome;
use crate::password;
use doom_code::canonical;
use doom_code::lines::{self, Place};
use serde_json::{json, Value};
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LogFormat {
    #[default]
    Text,
    /// Every line is a JSON object with `kind`, `level` and `time`, and `request` if it belongs to one.
    Json,
}

/// Names one request, in the log and to the visitor. It is random, so it says nothing about how many there were.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Id([u8; 8]);

impl Id {
    /// `None` if the system gives no random bytes.
    pub fn new() -> Option<Id> {
        // Without letters that look or sound like others, because people read it to each other.
        const LETTERS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
        let mut random = [0; 8];
        password::random(&mut random).ok()?;
        Some(Id(random.map(|b| LETTERS.get(usize::from(b & 31)).copied().unwrap_or(b'0'))))
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{}", char::from(*b)))
    }
}

/// Milliseconds since 1970, or 0 with a clock that shows an earlier time.
fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

/// How much an event asks for the attention of a person.
fn level(line: &Value) -> &'static str {
    match line.get("event").and_then(Value::as_str).unwrap_or_default() {
        "doomed" | "job.doomed" => "error",
        // Somebody asks for more links than there may be, or an account has less protection now.
        "account.link" if line.get("refused").is_some() => "warn",
        "account.factor" if line.get("on") == Some(&json!(false)) => "warn",
        "db.undone"
        | "fs.undone"
        | "http.failed"
        | "http.refused"
        | "link.replaced"
        | "login.failed"
        | "login.recovery"
        | "login.slowed"
        | "mail.failed"
        | "server.stop_refused" => "warn",
        _ => "info",
    }
}

fn stamped(mut line: Value, kind: &str, level: &str, id: Option<Id>) -> String {
    if let Some(fields) = line.as_object_mut() {
        fields.insert("kind".into(), json!(kind));
        fields.insert("level".into(), json!(level));
        fields.insert("time".into(), json!(now()));
        fields.extend(id.map(|id| ("request".into(), json!(id.to_string()))));
    }
    // It has no canonical form only with a number that is no integer, and there is none.
    canonical(&line).unwrap_or_default()
}

/// The fields of a stop. The first of `calls` is where it happened.
fn doomed(d: Doom, what: &str, calls: &[Place]) -> Value {
    let calls = calls.iter().take(lines::SHOWN);
    let calls: Vec<Value> =
        calls.map(|p| json!({ "file": p.file, "function": p.function, "line": p.line })).collect();
    json!({ "calls": calls, "code": d.code, "message": d.msg, "what": what })
}

impl LogFormat {
    /// An audit event as a line has it, without the word that text has before it.
    pub(crate) fn event(self, event: Value, id: Option<Id>) -> Option<String> {
        match self {
            LogFormat::Text => canonical(&event),
            LogFormat::Json => {
                let level = level(&event);
                Some(stamped(event, "audit", level, id))
            }
        }
    }

    /// The line for such an event.
    pub fn audited(self, event: &str) -> String {
        match self {
            LogFormat::Text => format!("audit {event}\n"),
            LogFormat::Json => format!("{event}\n"),
        }
    }

    /// The line for an event that no program caused.
    pub fn happened(self, event: Value) -> String {
        self.audited(&self.event(event, None).unwrap_or_default())
    }

    /// Something that the server says about itself.
    pub fn said(self, message: &str) -> String {
        match self {
            LogFormat::Text => format!("{message}\n"),
            LogFormat::Json => stamped(json!({ "message": message }), "server", "info", None) + "\n",
        }
    }

    /// Why and where a program ended, if it was stopped.
    pub fn ended(self, outcome: &Outcome) -> String {
        match (self, outcome.doom) {
            (_, None) => String::new(),
            (LogFormat::Text, _) => outcome.told().join("\n") + "\n",
            (LogFormat::Json, Some(d)) => {
                let mut line = doomed(d, "program", &outcome.calls);
                if let (Some(fields), Some(about)) = (line.as_object_mut(), &outcome.about) {
                    fields.insert("about".into(), json!(about));
                }
                stamped(line, "doomed", "error", None) + "\n"
            }
        }
    }

    /// Why and where a request or a job was stopped, in one piece, because other machines write too.
    pub(crate) fn stopped(self, d: Doom, what: &str, id: Option<Id>, calls: &[Place]) -> String {
        match self {
            LogFormat::Text => {
                let first = format!("DOOMED[{}]: {} (this {what} was stopped, fail-closed)", d.code, d.msg);
                let lines: Vec<String> = [first].into_iter().chain(lines::told(calls)).collect();
                lines.join("\n") + "\n"
            }
            LogFormat::Json => stamped(doomed(d, what, calls), "doomed", "error", id) + "\n",
        }
    }

    /// A request or job that took longer than the operator wants.
    pub(crate) fn slow(self, line: Value, id: Option<Id>) -> String {
        match self {
            LogFormat::Text => format!("slow {}\n", canonical(&line).unwrap_or_default()),
            LogFormat::Json => stamped(line, "slow", "warn", id) + "\n",
        }
    }

    /// What the program wrote with `log`. `cut` is how many characters are missing.
    pub(crate) fn message(self, message: &str, module: &str, cut: usize, id: Option<Id>) -> String {
        match self {
            LogFormat::Text => {
                let cut = if cut == 0 { String::new() } else { format!("\"cut\":{cut},") };
                format!(
                    "log {{{cut}\"message\":\"{}\",\"module\":\"{}\",\"time\":{}}}\n",
                    visible(message),
                    visible(module),
                    now()
                )
            }
            LogFormat::Json => {
                let line = match cut {
                    0 => json!({ "message": message, "module": module }),
                    _ => json!({ "cut": cut, "message": message, "module": module }),
                };
                stamped(line, "log", "info", id) + "\n"
            }
        }
    }
}

/// Text for a JSON string in the log. Characters that end a line, control a terminal, or are
/// invisible or turn the direction of text around are written as escapes, so that what a visitor
/// sends can neither look like another record nor hide.
pub(crate) fn visible(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if doom_code::hidden(c) {
            for unit in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        } else {
            if matches!(c, '"' | '\\') {
                out.push('\\');
            }
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_one_object_whatever_is_in_it() {
        let id = Id::new();
        let hostile = "a\r\n{\"kind\":\"audit\"}\u{2028}\u{1b}[2J\u{202e}\0\"\\";
        let doom = crate::doom::doom("R003", "division by zero");
        let place = [Place { file: hostile.into(), line: 1, function: hostile.into() }];
        for line in [
            LogFormat::Json.message(hostile, "m", 3, id),
            LogFormat::Json.said(hostile),
            LogFormat::Json.stopped(doom, "request", id, &place),
            LogFormat::Json.slow(json!({ "route": hostile }), id),
            LogFormat::Json.audited(&LogFormat::Json.event(json!({ "event": hostile }), id).unwrap()),
        ] {
            let text = line.strip_suffix('\n').unwrap();
            assert!(text.bytes().all(|b| (b' '..=b'~').contains(&b)), "{text}");
            let found: Value = serde_json::from_str(text).unwrap();
            for key in ["kind", "level", "time"] {
                assert!(!found[key].is_null(), "{key} {text}");
            }
        }
        // What a program writes cannot change the fields that every line has.
        let own = json!({ "event": "x", "kind": "log", "level": "info", "time": 1, "request": "y" });
        let found: Value = serde_json::from_str(&LogFormat::Json.event(own, id).unwrap()).unwrap();
        assert_eq!((&found["kind"], &found["request"]), (&json!("audit"), &json!(id.unwrap().to_string())));
        assert_ne!(found["time"], json!(1));
    }

    #[test]
    fn ids_are_short_and_differ() {
        let all: std::collections::BTreeSet<String> =
            (0..1_000).map(|_| Id::new().unwrap().to_string()).collect();
        assert_eq!(all.len(), 1_000);
        assert!(all.iter().all(|id| id.len() == 8 && id.bytes().all(|b| b.is_ascii_alphanumeric())));
    }
}
