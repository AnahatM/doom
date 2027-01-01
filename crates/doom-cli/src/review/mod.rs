//! `doom review` (SPEC.md section 2.10): what a person has to look at before they trust a program, and what
//! became wider since an older version.

mod changes;
mod claims;
mod code;
mod data;
mod facts;
mod patterns;
mod show;
mod tools;

use crate::finding::{self, Finding};
use crate::{say, tell, tell_document, REFUSED, UNJUDGED};
use changes::{Change, Mark};
use facts::Facts;
use serde_json::{json, Value};
use std::path::Path;

/// The exit code if the new version may do something that the old one could not, or if a person has to look.
pub(crate) const WIDER: u8 = 4;

/// Why there is nothing to show.
pub(crate) enum Refused {
    /// The program would not be built.
    Found(Vec<Finding>),
    /// The judge refused the artifact.
    Judged(String, String),
}

/// The answer to one question about a program.
pub(crate) enum Review {
    One(Box<Facts>),
    Compared { old: Box<Facts>, new: Box<Facts>, changes: Vec<Change> },
}

#[derive(Clone, Copy)]
pub(crate) enum Form {
    Text,
    Json,
    Markdown,
}

/// Looks at one version, or at what changed between two.
pub(crate) fn of(old: Option<&Path>, new: Option<&Path>) -> Result<Review, Refused> {
    // The old one first, so that a wrong path is reported before the new version is built.
    let old = old.map(|old| facts::gather(Some(old))).transpose()?;
    let new = Box::new(facts::gather(new)?);
    Ok(match old {
        None => Review::One(new),
        Some(old) if old.server.is_some() != new.server.is_some() => {
            let why = "one of these is the Deployfile of a server and the other one a program";
            return Err(Refused::Found(vec![Finding::error(why)]));
        }
        Some(old) => {
            let changes = changes::between(&old, &new);
            Review::Compared { old: Box::new(old), new, changes }
        }
    })
}

impl Review {
    pub fn code(&self) -> u8 {
        match self {
            Review::Compared { changes, .. } if changes.iter().any(|c| c.mark.asks()) => WIDER,
            _ => 0,
        }
    }

    pub fn json(&self) -> Value {
        match self {
            Review::One(facts) => {
                let mut out = show::json(facts);
                (out["ok"], out["findings"]) = (json!(true), json!([]));
                out
            }
            Review::Compared { old, new, changes } => json!({
                "ok": self.code() == 0,
                "wider": changes.iter().any(|c| c.mark == Mark::Wider),
                "look": changes.iter().any(|c| c.mark == Mark::Look),
                "old": { "name": old.name, "version": old.version },
                "new": { "name": new.name, "version": new.version },
                "changes": changes.iter().map(Change::json).collect::<Vec<_>>(),
                "findings": [],
            }),
        }
    }
}

impl Refused {
    pub fn json(&self) -> Value {
        match self {
            Refused::Found(found) => finding::refusal(found),
            Refused::Judged(code, msg) => finding::refused(code, msg),
        }
    }
}

/// `first` is the old version if there are two.
pub(crate) fn run(first: Option<&Path>, second: Option<&Path>, form: Form) -> u8 {
    let (old, new) = if second.is_some() { (first, second) } else { (None, first) };
    let review = match (of(old, new), form) {
        (Ok(review), _) => review,
        (Err(why), Form::Json) => {
            tell_document(why.json());
            return if matches!(why, Refused::Found(_)) { REFUSED } else { UNJUDGED };
        }
        (Err(Refused::Found(found)), _) => {
            found.iter().for_each(say);
            say("nothing was reviewed: this program would not be built");
            return REFUSED;
        }
        (Err(Refused::Judged(code, msg)), _) => {
            say(format_args!("judgment failed[{code}]: {msg}"));
            return UNJUDGED;
        }
    };
    match (form, &review) {
        (Form::Json, _) => tell_document(review.json()),
        (Form::Text, Review::One(facts)) => show::text(facts).iter().for_each(tell),
        (Form::Markdown, Review::One(facts)) => show::markdown(facts).iter().for_each(tell),
        (Form::Text, Review::Compared { old, new, changes }) => {
            changes::text(old, new, changes).iter().for_each(tell)
        }
        (Form::Markdown, Review::Compared { old, new, changes }) => {
            changes::markdown(old, new, changes).iter().for_each(tell)
        }
    }
    review.code()
}
