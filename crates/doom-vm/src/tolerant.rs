//! `json.read` (SPEC.md section 14.1): JSON that somebody else wrote, for whom the types of this program are
//! no promise. It does not use a library, because what a number looks like has to be kept.
//!
//! With [`given`] it also reads what somebody sends to a route or a tool. There the types are what everybody
//! has to keep to, so a number is no text and there is no field that nobody knows.

use crate::doom::{doom, Doom, Res, LIST_LIMIT};
use crate::request::printable;
use crate::value::{Heap, Label, Value};
use doom_code::flaws::names_credential;
use doom_code::shape::{Shape, Type};
use doom_code::{id, limits};
use std::collections::BTreeMap;

/// Most lists and objects inside each other. `json.parse` has the same limit.
const DEPTH: usize = 127;
pub(crate) const TOO_DEEP: Doom = doom("R012", "the JSON text is nested too deeply");

/// Why reading stopped.
pub(crate) enum Stop<'a> {
    /// The text is no JSON, or does not fit the type.
    Misfit(Misfit<'a>),
    Doom(Doom),
}

/// Where a text does not fit its type, and why. It holds nothing of the text.
pub(crate) struct Misfit<'a> {
    /// From the inside out.
    pub path: Vec<Step<'a>>,
    pub why: Why<'a>,
}

pub(crate) enum Step<'a> {
    Field(&'a str),
    Item(usize),
    /// An entry of a map, whose name is a part of the text.
    Entry,
}

pub(crate) enum Why<'a> {
    Broken,
    Type(&'a Type),
    Missing(&'a Type),
    /// An object has a field that is none of these.
    Unknown(&'a [(String, Type)]),
    Twice,
    Control,
}

impl From<Doom> for Stop<'_> {
    fn from(d: Doom) -> Self {
        Stop::Doom(d)
    }
}

impl<'a> From<Why<'a>> for Stop<'a> {
    fn from(why: Why<'a>) -> Self {
        Stop::Misfit(Misfit { path: Vec::new(), why })
    }
}

impl<'a> Stop<'a> {
    fn inside(mut self, step: Step<'a>) -> Self {
        if let Stop::Misfit(misfit) = &mut self {
            misfit.path.push(step);
        }
        self
    }
}

type Read<'a, T> = Result<T, Stop<'a>>;

/// The value that a JSON text describes, or none if it does not fit `shape`. Everything in it gets `label`.
pub(crate) fn read(text: &str, shape: &Shape, heap: &Heap, label: Label) -> Res<Option<Value>> {
    match (Reader { text, at: 0, shape, heap, label, strict: false }).whole() {
        Ok(v) => Ok(Some(v)),
        Err(Stop::Misfit(_)) => Ok(None),
        Err(Stop::Doom(d)) => Err(d),
    }
}

/// The value that a text describes if it is exactly of this type. A field that may be missing is an Option. What
/// has the name of a password or token is a secret.
pub(crate) fn given<'a>(text: &'a str, shape: &'a Shape, heap: &'a Heap, label: Label) -> Read<'a, Value> {
    Reader { text, at: 0, shape, heap, label, strict: true }.whole()
}

struct Reader<'a> {
    text: &'a str,
    /// The next byte.
    at: usize,
    shape: &'a Shape,
    heap: &'a Heap,
    label: Label,
    /// Whether only the type counts, and nothing that comes close to it.
    strict: bool,
}

impl<'a> Reader<'a> {
    fn whole(mut self) -> Read<'a, Value> {
        let shape = self.shape;
        let v = self.value(Some(&shape.root), 0)?;
        self.space();
        if self.peek().is_none() {
            Ok(v)
        } else {
            Err(Why::Broken.into())
        }
    }

    fn byte(&self, at: usize) -> Option<u8> {
        self.text.as_bytes().get(at).copied()
    }

    fn peek(&self) -> Option<u8> {
        self.byte(self.at)
    }

    fn accept(&mut self, b: u8) -> bool {
        let found = self.peek() == Some(b);
        self.at += usize::from(found);
        found
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    /// Reads one value of this type. Without a type nobody asked for it: it has to be JSON and within the
    /// limits all the same, and nothing of it is kept.
    fn value(&mut self, ty: Option<&'a Type>, depth: usize) -> Read<'a, Value> {
        let whole = ty;
        let (ty, optional) = match ty {
            Some(Type::Option(inner)) => (Some(&**inner), true),
            ty => (ty, false),
        };
        self.space();
        // Without a type everything fits, as long as it is JSON.
        let misfit = || Stop::from(whole.map_or(Why::Broken, Why::Type));
        let made = match self.peek().ok_or(Why::Broken)? {
            b'{' | b'[' if depth == DEPTH => return Err(TOO_DEEP.into()),
            b'{' if !matches!(ty, None | Some(Type::Map(_) | Type::Struct(_))) => return Err(misfit()),
            b'{' => self.object(ty, depth + 1)?,
            b'[' if !matches!(ty, None | Some(Type::List(_))) => return Err(misfit()),
            b'[' => self.list(ty, depth + 1)?,
            b'"' => {
                let s = self.string()?;
                match ty {
                    None => Value::none(),
                    Some(Type::Str) if self.strict && !printable(&s) => return Err(Why::Control.into()),
                    Some(Type::Str) => self.heap.str(s, self.label)?,
                    Some(Type::Id) if id::valid(&s) => self.heap.str(s, self.label)?,
                    Some(_) => return Err(misfit()),
                }
            }
            b'-' | b'0'..=b'9' => {
                let n = self.number()?;
                match ty {
                    None => Value::none(),
                    Some(Type::Str) if !self.strict => self.heap.str(n.into(), self.label)?,
                    // A point or a power is no part of an Int, and neither is what is out of range.
                    Some(Type::Int) => Value::int(n.parse().map_err(|_| misfit())?, self.label),
                    Some(_) => return Err(misfit()),
                }
            }
            _ => match (self.word()?, ty) {
                ("null", _) if optional => return Ok(self.heap.list(Vec::new(), self.label)?),
                (_, None) => Value::none(),
                (word @ ("true" | "false"), Some(Type::Bool)) => Value::bool(word == "true", self.label),
                _ => return Err(misfit()),
            },
        };
        Ok(if optional { self.heap.list(vec![made], self.label)? } else { made })
    }

    fn word(&mut self) -> Read<'a, &'static str> {
        let rest = self.text.get(self.at..).unwrap_or_default();
        let word = ["null", "true", "false"].into_iter().find(|w| rest.starts_with(w)).ok_or(Why::Broken)?;
        self.at += word.len();
        Ok(word)
    }

    fn digits(&mut self) -> Read<'a, ()> {
        let from = self.at;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        if self.at == from {
            Err(Why::Broken.into())
        } else {
            Ok(())
        }
    }

    /// A number exactly as it is written.
    fn number(&mut self) -> Read<'a, &'a str> {
        let from = self.at;
        self.accept(b'-');
        if !self.accept(b'0') {
            self.digits()?;
        }
        if self.accept(b'.') {
            self.digits()?;
        }
        if self.accept(b'e') || self.accept(b'E') {
            let _ = self.accept(b'+') || self.accept(b'-');
            self.digits()?;
        }
        Ok(self.text.get(from..self.at).ok_or(Why::Broken)?)
    }

    fn string(&mut self) -> Read<'a, String> {
        let from = self.at;
        self.at += 1;
        loop {
            match self.peek().ok_or(Why::Broken)? {
                b'"' => break,
                b'\\' => self.at += 2,
                _ => self.at += 1,
            }
        }
        self.at += 1;
        let written = self.text.get(from..self.at).ok_or(Why::Broken)?;
        serde_json::from_str(written).map_err(|_| Why::Broken.into())
    }

    /// Whether another item follows. Otherwise `end` was read.
    fn more(&mut self, end: u8) -> Read<'a, bool> {
        self.space();
        if self.accept(b',') {
            Ok(true)
        } else if self.accept(end) {
            Ok(false)
        } else {
            Err(Why::Broken.into())
        }
    }

    /// Whether there is nothing between the brackets, the first of which is next.
    fn empty(&mut self, end: u8) -> bool {
        self.at += 1;
        self.space();
        self.accept(end)
    }

    fn list(&mut self, ty: Option<&'a Type>, depth: usize) -> Read<'a, Value> {
        let of = match ty {
            None => None,
            Some(Type::List(of)) => Some(&**of),
            Some(other) => return Err(Why::Type(other).into()),
        };
        let mut items = Vec::new();
        let mut count = 0;
        let mut more = !self.empty(b']');
        while more {
            if count == limits::LIST {
                return Err(LIST_LIMIT.into());
            }
            count += 1;
            let item = self.value(of, depth).map_err(|s| s.inside(Step::Item(count - 1)))?;
            if of.is_some() {
                items.push(item);
            }
            more = self.more(b']')?;
        }
        Ok(if of.is_some() { self.heap.list(items, self.label)? } else { Value::none() })
    }

    fn object(&mut self, ty: Option<&'a Type>, depth: usize) -> Read<'a, Value> {
        let shape = self.shape;
        let (fields, all) = match ty {
            None => (None, None),
            Some(Type::Map(of)) => (None, Some(&**of)),
            Some(Type::Struct(s)) => (Some(shape.structs.get(*s).ok_or(Why::Broken)?), None),
            Some(other) => return Err(Why::Type(other).into()),
        };
        // Also what nobody asked for, because no key may appear twice.
        let mut found = BTreeMap::new();
        let mut more = !self.empty(b'}');
        while more {
            if found.len() == limits::LIST {
                return Err(LIST_LIMIT.into());
            }
            self.space();
            if self.peek() != Some(b'"') {
                return Err(Why::Broken.into());
            }
            let key = self.string()?;
            self.space();
            if !self.accept(b':') {
                return Err(Why::Broken.into());
            }
            let named = fields.and_then(|f| f.iter().find(|(name, _)| *name == key));
            let step = || named.map_or(Step::Entry, |(name, _)| Step::Field(name));
            let around = self.label;
            if self.strict {
                if let (Some(fields), None) = (fields, named) {
                    return Err(Why::Unknown(fields).into());
                }
                if all.is_some() && !printable(&key) {
                    return Err(Why::Control.into());
                }
                if names_credential(&key) {
                    self.label = around.join(Label::S);
                }
            }
            let value = self.value(all.or(named.map(|(_, ty)| ty)), depth).map_err(|s| s.inside(step()))?;
            self.label = around;
            if found.insert(key, value).is_some() {
                return Err(Stop::from(Why::Twice).inside(step()));
            }
            more = self.more(b'}')?;
        }
        let Some(fields) = fields else {
            return Ok(if all.is_some() { self.heap.map_of(found, self.label)? } else { Value::none() });
        };
        let mut values = Vec::with_capacity(fields.len());
        for (name, ty) in fields {
            values.push(match (found.remove(name), ty) {
                (Some(v), _) => v,
                (None, Type::Option(_)) => self.heap.list(Vec::new(), self.label)?,
                (None, ty) => return Err(Stop::from(Why::Missing(ty)).inside(Step::Field(name))),
            });
        }
        Ok(self.heap.list(values, self.label)?)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn what_nobody_asked_for_has_the_same_limits() {
        let h = Heap::new();
        let shape = |parts: &[&str]| Shape::parse(parts).unwrap();
        let many = |n: usize| (0..n).map(|n| format!("\"{n}\":1")).collect::<Vec<_>>().join(",");
        let asked = |n: usize| {
            let text = format!("{{\"a\":1,\"b\":{{{}}}}}", many(n));
            read(&text, &shape(&["1", "a:Int"]), &h, Label::NONE).map(|v| v.is_some()).map_err(|d| d.code)
        };
        assert_eq!((asked(10), asked(limits::LIST + 1)), (Ok(true), Err("R012")));
        // A key of a map is text from outside too.
        let given = |text: &str| given(text, &shape(&["Map[Int]"]), &h, Label::NONE).is_ok();
        assert!(given(r#"{"a\nb":1}"#) && !given(r#"{"a\u0001b":1}"#));
    }
}
