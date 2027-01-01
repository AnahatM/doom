//! What a trace hides although no label says that it is secret: a password that a program calls by another
//! name, and what gives somebody a way in, such as a token.

use super::{quoted, HIDDEN};
use crate::records::visible;
use crate::value::{Data, Value};
use doom_code::Builtin;
use serde_json::json;
use std::collections::VecDeque;

/// Values that are remembered. A program that makes more tokens than this shows only that it does.
const MOST: usize = 200;
/// A shorter text is only hidden where it stands alone, or else it would hide every letter like it.
const LONG: usize = 8;

/// Which arguments of a built-in are hidden, and whether its result is.
pub(super) fn hides(b: Builtin) -> (&'static [usize], bool) {
    match b {
        Builtin::PasswordHash => (&[0], true),
        Builtin::PasswordVerify | Builtin::SecretEquals => (&[0, 1], false),
        Builtin::Hmac => (&[0], true),
        Builtin::RandomBytes => (&[], true),
        Builtin::AccountCreate => (&[1], false),
        // A link in it can let somebody in.
        Builtin::MailSend => (&[2], false),
        _ => (&[], false),
    }
}

/// A text that was hidden once.
struct Known {
    text: String,
    /// It alone, as it stands in a line, and as a part of another text.
    alone: String,
    within: Option<String>,
}

/// The texts that were hidden, which are hidden from then on wherever they are.
#[derive(Default)]
pub(super) struct Hidden(VecDeque<Known>);

impl Hidden {
    /// Whether this text is one of them or has one of them in it.
    pub fn holds(&self, text: &str) -> bool {
        let same = |k: &Known| k.text == text || (k.within.is_some() && text.contains(&k.text));
        self.0.iter().any(same)
    }

    /// Remembers the texts in a value, and takes them out of the lines that are not written yet. One with a label
    /// is hidden by that already.
    pub fn learn(&mut self, v: &Value, is_json: bool, lines: &mut VecDeque<String>) {
        if v.label.secret() {
            return;
        }
        match &v.data {
            Data::List(l) => l.items().iter().for_each(|item| self.learn(item, is_json, lines)),
            Data::Str(t) if !t.as_str().is_empty() && !self.0.iter().any(|k| k.text == t.as_str()) => {
                let known = Known::new(t.as_str(), is_json);
                lines.iter_mut().for_each(|line| known.leave(line));
                self.0.push_back(known);
                if self.0.len() > MOST {
                    self.0.pop_front();
                }
            }
            _ => {}
        }
    }
}

impl Known {
    fn new(text: &str, is_json: bool) -> Known {
        let form = |shown: &str| {
            if is_json {
                // The value is a string in a string.
                let twice = doom_code::canonical(&json!(shown)).unwrap_or_default();
                twice.get(1..twice.len().saturating_sub(1)).unwrap_or_default().to_string()
            } else {
                shown.to_string()
            }
        };
        let mut alone = String::new();
        quoted(&mut alone, text);
        let long = text.chars().count() >= LONG;
        Known { text: text.into(), alone: form(&alone), within: long.then(|| form(&visible(text))) }
    }

    fn leave(&self, line: &mut String) {
        for shown in [Some(&self.alone), self.within.as_ref()].into_iter().flatten() {
            if line.contains(shown.as_str()) {
                *line = line.replace(shown.as_str(), HIDDEN);
            }
        }
    }
}
