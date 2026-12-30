//! `json.read` (SPEC.md section 14.1): JSON that somebody else wrote, for whom the types of this program are
//! no promise. It does not use a library, because what a number looks like has to be kept.

use crate::doom::{doom, Doom, Res, LIST_LIMIT};
use crate::value::{Heap, Label, Value};
use doom_code::shape::{Shape, Type};
use doom_code::{id, limits};
use std::collections::BTreeMap;

/// Most lists and objects inside each other. `json.parse` has the same limit.
const DEPTH: usize = 127;
const TOO_DEEP: Doom = doom("R012", "the JSON text is nested too deeply");

/// Why reading stopped.
enum Stop {
    /// The text is no JSON, or does not fit the type.
    Misfit,
    Doom(Doom),
}

impl From<Doom> for Stop {
    fn from(d: Doom) -> Stop {
        Stop::Doom(d)
    }
}

type Read<T> = Result<T, Stop>;

/// The value that a JSON text describes, or none if it does not fit `shape`. Everything in it gets `label`.
pub(crate) fn read(text: &str, shape: &Shape, heap: &Heap, label: Label) -> Res<Option<Value>> {
    let mut reader = Reader { text, at: 0, shape, heap, label };
    let whole = reader.value(Some(&shape.root), 0).and_then(|v| {
        reader.space();
        if reader.peek().is_none() {
            Ok(v)
        } else {
            Err(Stop::Misfit)
        }
    });
    match whole {
        Ok(v) => Ok(Some(v)),
        Err(Stop::Misfit) => Ok(None),
        Err(Stop::Doom(d)) => Err(d),
    }
}

struct Reader<'a> {
    text: &'a str,
    /// The next byte.
    at: usize,
    shape: &'a Shape,
    heap: &'a Heap,
    label: Label,
}

impl<'a> Reader<'a> {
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
    fn value(&mut self, ty: Option<&'a Type>, depth: usize) -> Read<Value> {
        let (ty, optional) = match ty {
            Some(Type::Option(inner)) => (Some(&**inner), true),
            ty => (ty, false),
        };
        self.space();
        let made = match self.peek().ok_or(Stop::Misfit)? {
            b'{' | b'[' if depth == DEPTH => return Err(TOO_DEEP.into()),
            b'{' => self.object(ty, depth + 1)?,
            b'[' => self.list(ty, depth + 1)?,
            b'"' => {
                let s = self.string()?;
                match ty {
                    None => Value::none(),
                    Some(Type::Str) => self.heap.str(s, self.label)?,
                    Some(Type::Id) if id::valid(&s) => self.heap.str(s, self.label)?,
                    Some(_) => return Err(Stop::Misfit),
                }
            }
            b'-' | b'0'..=b'9' => {
                let n = self.number()?;
                match ty {
                    None => Value::none(),
                    Some(Type::Str) => self.heap.str(n.into(), self.label)?,
                    // A point or a power is no part of an Int, and neither is what is out of range.
                    Some(Type::Int) => Value::int(n.parse().map_err(|_| Stop::Misfit)?, self.label),
                    Some(_) => return Err(Stop::Misfit),
                }
            }
            _ => match (self.word()?, ty) {
                ("null", _) if optional => return Ok(self.heap.list(Vec::new(), self.label)?),
                (_, None) => Value::none(),
                (word @ ("true" | "false"), Some(Type::Bool)) => Value::bool(word == "true", self.label),
                _ => return Err(Stop::Misfit),
            },
        };
        Ok(if optional { self.heap.list(vec![made], self.label)? } else { made })
    }

    fn word(&mut self) -> Read<&'static str> {
        let rest = self.text.get(self.at..).unwrap_or_default();
        let word = ["null", "true", "false"].into_iter().find(|w| rest.starts_with(w)).ok_or(Stop::Misfit)?;
        self.at += word.len();
        Ok(word)
    }

    fn digits(&mut self) -> Read<()> {
        let from = self.at;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        if self.at == from {
            Err(Stop::Misfit)
        } else {
            Ok(())
        }
    }

    /// A number exactly as it is written.
    fn number(&mut self) -> Read<&'a str> {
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
        self.text.get(from..self.at).ok_or(Stop::Misfit)
    }

    fn string(&mut self) -> Read<String> {
        let from = self.at;
        self.at += 1;
        loop {
            match self.peek().ok_or(Stop::Misfit)? {
                b'"' => break,
                b'\\' => self.at += 2,
                _ => self.at += 1,
            }
        }
        self.at += 1;
        let written = self.text.get(from..self.at).ok_or(Stop::Misfit)?;
        serde_json::from_str(written).map_err(|_| Stop::Misfit)
    }

    /// Whether another item follows. Otherwise `end` was read.
    fn more(&mut self, end: u8) -> Read<bool> {
        self.space();
        if self.accept(b',') {
            Ok(true)
        } else if self.accept(end) {
            Ok(false)
        } else {
            Err(Stop::Misfit)
        }
    }

    /// Whether there is nothing between the brackets, the first of which is next.
    fn empty(&mut self, end: u8) -> bool {
        self.at += 1;
        self.space();
        self.accept(end)
    }

    fn list(&mut self, ty: Option<&'a Type>, depth: usize) -> Read<Value> {
        let of = match ty {
            None => None,
            Some(Type::List(of)) => Some(&**of),
            Some(_) => return Err(Stop::Misfit),
        };
        let mut items = Vec::new();
        let mut count = 0;
        let mut more = !self.empty(b']');
        while more {
            if count == limits::LIST {
                return Err(LIST_LIMIT.into());
            }
            count += 1;
            let item = self.value(of, depth)?;
            if of.is_some() {
                items.push(item);
            }
            more = self.more(b']')?;
        }
        Ok(if of.is_some() { self.heap.list(items, self.label)? } else { Value::none() })
    }

    fn object(&mut self, ty: Option<&'a Type>, depth: usize) -> Read<Value> {
        let shape = self.shape;
        let (fields, all) = match ty {
            None => (None, None),
            Some(Type::Map(of)) => (None, Some(&**of)),
            Some(Type::Struct(s)) => (Some(shape.structs.get(*s).ok_or(Stop::Misfit)?), None),
            Some(_) => return Err(Stop::Misfit),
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
                return Err(Stop::Misfit);
            }
            let key = self.string()?;
            self.space();
            if !self.accept(b':') {
                return Err(Stop::Misfit);
            }
            let named = fields.and_then(|f| f.iter().find(|(name, _)| *name == key)).map(|(_, ty)| ty);
            let value = self.value(all.or(named), depth)?;
            if found.insert(key, value).is_some() {
                return Err(Stop::Misfit);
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
                (None, _) => return Err(Stop::Misfit),
            });
        }
        Ok(self.heap.list(values, self.label)?)
    }
}
