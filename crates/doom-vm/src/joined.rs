//! Texts that are joined from parts (SPEC.md section 6.5). One with a name in it says who is signed in only if the name
//! can be read out of it in one way: `an` with `n` behind it is `ann` too.

use crate::value::{Data, Label, Value};
use std::borrow::Cow;

/// A part of a joined text.
enum Part<'v> {
    /// Written in the program. Never empty, and never beside another one.
    Fixed(Cow<'v, str>),
    /// Anything else, and whether it says who is signed in.
    Varied(Cow<'v, str>, bool),
}

/// What marks the end of a name: the character of the literal that stands beside it. One that can be in the middle of a
/// word marks nothing, and then it takes the whole literal.
fn mark(literal: &str, behind_name: bool) -> &str {
    let c = if behind_name { literal.chars().next() } else { literal.chars().next_back() };
    match c {
        Some(c) if c.is_ascii() && !c.is_ascii_alphanumeric() => {
            let one = if behind_name { literal.get(..1) } else { literal.get(literal.len() - 1..) };
            one.unwrap_or(literal)
        }
        _ => literal,
    }
}

/// Whether `mark` stands behind `name` for the first time, whatever the end of the name adds to it.
fn ends(name: &str, mark: &str) -> bool {
    [name, mark].concat().find(mark) == Some(name.len())
}

/// The mirror of it in front of the name.
fn begins(name: &str, mark: &str) -> bool {
    [mark, name].concat().rfind(mark) == Some(0)
}

/// Whether the part at `at` can be read out of the text in one way.
fn readable(parts: &[Part], at: usize) -> bool {
    let Some(Part::Varied(name, true)) = parts.get(at) else { return false };
    let varied = |all: &[Part]| all.iter().any(|p| matches!(p, Part::Varied(..)));
    let (front, rest) = parts.split_at(at);
    let behind = rest.get(1..).unwrap_or_default();
    match behind.first() {
        None => {}
        Some(Part::Fixed(literal)) if ends(name, mark(literal, true)) => {}
        Some(_) => return false,
    }
    let before = match front.last() {
        None => return true,
        Some(Part::Fixed(literal)) => mark(literal, false),
        Some(Part::Varied(..)) => return false,
    };
    if !begins(name, before) {
        return false;
    }
    if !varied(front) || !varied(behind) {
        return true;
    }
    // With something on both sides, only the marks in front of the name say where it begins.
    if before.len() == 1 {
        front
            .iter()
            .all(|p| matches!(p, Part::Fixed(_)) || matches!(p, Part::Varied(t, _) if !t.contains(before)))
    } else {
        let front: String = front.iter().map(|(Part::Fixed(t) | Part::Varied(t, _))| t.as_ref()).collect();
        front.find(before) == Some(front.len() - before.len())
    }
}

/// The label of the text that is joined from these values.
pub(crate) fn label<'v>(values: impl Iterator<Item = &'v Value> + Clone) -> Label {
    let label = values.clone().fold(Label::NONE, |l, v| l.join(v.as_text_label()));
    if !label.who() {
        return label;
    }
    let mut parts: Vec<Part> = Vec::new();
    for v in values {
        // Its form is in the text already, so there is one.
        let text = match &v.data {
            Data::Str(t) => Cow::Borrowed(t.as_str()),
            _ => Cow::Owned(v.text_form(false).unwrap_or_default()),
        };
        let own = v.as_text_label();
        match parts.last_mut() {
            _ if !own.clean() => parts.push(Part::Varied(text, own.who())),
            _ if text.is_empty() => {}
            Some(Part::Fixed(before)) => before.to_mut().push_str(&text),
            _ => parts.push(Part::Fixed(text)),
        }
    }
    if (0..parts.len()).any(|at| readable(&parts, at)) {
        // Whoever wrote the rest has a part in it, so it is no address and no account of the person.
        let more = parts.iter().any(|p| matches!(p, Part::Varied(_, false)));
        if more {
            label.join(Label::PERSONAL)
        } else {
            label
        }
    } else {
        label.unsure()
    }
}

/// The same for a page of these texts and values. There other characters than these can be written in another way, and
/// then nothing is known.
pub(crate) fn on_page(texts: &[Value], values: &[Value]) -> Label {
    let label = values.iter().fold(Label::NONE, |l, v| l.join(v.deep()));
    let same = |v: &Value| match &v.data {
        Data::Int(_) => true,
        Data::Str(t) => t.as_str().bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)),
        _ => false,
    };
    if !label.who() || texts.len() != values.len() + 1 || !values.iter().all(same) {
        return label.unsure();
    }
    let after = values.iter().zip(texts.iter().skip(1)).flat_map(|(v, t)| [v, t]);
    self::label(texts.iter().take(1).chain(after))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(parts: &[(&str, char)], at: usize) -> bool {
        let part = |(t, kind): &(&'static str, char)| match kind {
            '=' => Part::Fixed(Cow::Borrowed(*t)),
            kind => Part::Varied(Cow::Borrowed(*t), *kind == 'n'),
        };
        let parts: Vec<Part> =
            parts.iter().map(|(t, k)| part(&(Box::leak(t.to_string().into_boxed_str()), *k))).collect();
        readable(&parts, at)
    }

    #[test]
    fn a_name_has_marks() {
        for (parts, at) in [
            (&[("ann", 'n')][..], 0),
            (&[("ann", 'n'), (":", '='), ("7", 'x')], 0),
            (&[("data/", '='), ("ann", 'n'), ("-", '='), ("b-7", 'x')], 1),
            (&[("7", 'x'), ("/", '='), ("ann", 'n')], 2),
            (&[("p", 'x'), ("/", '='), ("ann", 'n'), ("/", '='), ("b/ann", 'x')], 2),
            (&[("ann", 'n'), ("@example.org", '=')], 0),
            (&[("u", '='), ("ann", 'n')], 1),
        ] {
            assert!(says(parts, at));
        }
        for (parts, at) in [
            (&[("an", 'n'), ("n", 'x')][..], 0),
            (&[("n", 'x'), ("an", 'n')], 1),
            // The four holes: the edge of a longer literal, both sides, only constants, and a name with the mark.
            (&[("ann-", 'n'), ("--", '='), ("x", 'x')], 0),
            (&[("p-ann", 'x'), ("-", '='), ("bob", 'n'), ("-", '='), ("q", 'x')], 2),
            (&[("data/", '='), ("ann-1", 'n'), ("-2", '=')], 1),
            (&[("ann-b", 'n'), ("-", '='), ("1", 'x')], 0),
            (&[("u", '='), ("bus", 'n')], 1),
            (&[("xu", 'x'), ("u", '='), ("ann", 'n'), (":", '='), ("q", 'x')], 2),
        ] {
            assert!(!says(parts, at));
        }
    }
}
