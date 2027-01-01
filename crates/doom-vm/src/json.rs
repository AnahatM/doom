//! `json` and `json.parse` (SPEC.md section 14.1). Both follow a shape that the compiler wrote.

use crate::builtins::INVALID;
use crate::doom::{doom, Doom, Res, LIST_LIMIT};
use crate::value::{Data, Heap, Label, TextBuf, Value};
use doom_code::shape::{Shape, Type};
use doom_code::{id, limits};
use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fmt;

const MISFIT: Doom = doom("R004", "value does not have the shape that was given for it");

/// The JSON text of a value.
pub(crate) fn build(v: &Value, shape: &Shape) -> Res<String> {
    let mut buf = TextBuf::default();
    write(&mut buf, v, &shape.root, shape)?;
    Ok(buf.finish())
}

/// Whether the name of a person stands at one place in the text of `v`, whoever is signed in. The items of a list and
/// the entries of a map can stand in another order, so all of them have to be the name.
pub(crate) fn says(v: &Value, shape: &Shape) -> bool {
    fn at(v: &Value, ty: &Type, shape: &Shape) -> bool {
        match (ty, &v.data) {
            (_, _) if !v.deep().who() => false,
            (Type::List(ty), Data::List(l)) => l.items().iter().all(|v| at(v, ty, shape)),
            (Type::Map(ty), Data::Map(m)) => m.iter().all(|(_, v)| at(v, ty, shape)),
            (Type::Option(ty), Data::List(l)) => l.items().iter().any(|v| at(v, ty, shape)),
            (Type::Struct(s), Data::List(l)) => {
                let fields = shape.structs.get(*s).into_iter().flatten();
                fields.zip(l.items()).any(|((_, ty), v)| at(v, ty, shape))
            }
            _ => v.label.who(),
        }
    }
    at(v, &shape.root, shape)
}

fn write(buf: &mut TextBuf, v: &Value, ty: &Type, shape: &Shape) -> Res<()> {
    match (ty, &v.data) {
        (Type::Int, Data::Int(_)) | (Type::Bool, Data::Bool(_)) => buf.value(v, false),
        (Type::Str, Data::Str(s)) => string(buf, s.as_str()),
        (Type::Json, Data::Json(s)) => buf.text(s),
        (Type::Id, Data::Str(s)) if id::valid(s.as_str()) => string(buf, s.as_str()),
        (Type::List(ty), Data::List(l)) => {
            buf.push("[")?;
            for (i, item) in l.items().iter().enumerate() {
                if i > 0 {
                    buf.push(",")?;
                }
                write(buf, item, ty, shape)?;
            }
            buf.push("]")
        }
        (Type::Map(ty), Data::Map(m)) => object(buf, m.iter().map(|(k, v)| (k, v, &**ty)), shape),
        (Type::Option(ty), Data::List(l)) => match l.items() {
            [] => buf.push("null"),
            [v] => write(buf, v, ty, shape),
            _ => Err(MISFIT),
        },
        (Type::Struct(s), Data::List(l)) => {
            let fields = shape.structs.get(*s).filter(|f| f.len() == l.items().len()).ok_or(MISFIT)?;
            let mut members: Vec<_> =
                fields.iter().zip(l.items()).map(|((name, ty), v)| (name.as_str(), v, ty)).collect();
            members.sort_by_key(|(name, _, _)| *name);
            object(buf, members.into_iter(), shape)
        }
        _ => Err(MISFIT),
    }
}

fn object<'v>(
    buf: &mut TextBuf,
    members: impl Iterator<Item = (&'v str, &'v Value, &'v Type)>,
    shape: &Shape,
) -> Res<()> {
    buf.push("{")?;
    for (i, (key, v, ty)) in members.enumerate() {
        if i > 0 {
            buf.push(",")?;
        }
        string(buf, key)?;
        buf.push(":")?;
        write(buf, v, ty, shape)?;
    }
    buf.push("}")
}

/// Leaves nothing in the text that a browser could take for markup or for the end of a line.
fn string(buf: &mut TextBuf, s: &str) -> Res<()> {
    buf.push("\"")?;
    let special = |c: char| c.is_control() || "\"\\<>&\u{2028}\u{2029}".contains(c);
    let mut rest = s;
    while let Some(at) = rest.find(special) {
        let (plain, tail) = rest.split_at(at);
        buf.push(plain)?;
        let mut chars = tail.chars();
        match chars.next() {
            Some(c @ ('"' | '\\')) => buf.push(&format!("\\{c}"))?,
            Some(c) => buf.push(&format!("\\u{:04x}", u32::from(c)))?,
            None => {}
        }
        rest = chars.as_str();
    }
    buf.push(rest)?;
    buf.push("\"")
}

/// The value a JSON text describes. Everything in it gets `label`.
pub(crate) fn parse(text: &str, shape: &Shape, heap: &Heap, label: Label) -> Res<Value> {
    let cx = Context { shape, heap, label, doom: Cell::new(None) };
    let mut reader = serde_json::Deserializer::from_str(text);
    let value = Reader { cx: &cx, ty: &shape.root }.deserialize(&mut reader);
    let value = value.and_then(|v| reader.end().map(|()| v));
    value.map_err(|_| cx.doom.get().unwrap_or(INVALID))
}

struct Context<'a> {
    shape: &'a Shape,
    heap: &'a Heap,
    label: Label,
    /// Why reading stopped, if the text itself was not the reason.
    doom: Cell<Option<Doom>>,
}

struct Reader<'a> {
    cx: &'a Context<'a>,
    ty: &'a Type,
}

impl<'a> Reader<'a> {
    /// The type without the Option around it.
    fn inner(&self) -> &'a Type {
        match self.ty {
            Type::Option(ty) => ty,
            ty => ty,
        }
    }

    fn made<E: Error>(&self, made: Res<Value>) -> Result<Value, E> {
        let some = |v| match self.ty {
            Type::Option(_) => self.cx.heap.list(vec![v], self.cx.label),
            _ => Ok(v),
        };
        made.and_then(some).map_err(|d| self.stop(d))
    }

    fn stop<E: Error>(&self, why: Doom) -> E {
        self.cx.doom.set(Some(why));
        E::custom(why.msg)
    }

    fn wrong<T, E: Error>(&self) -> Result<T, E> {
        Err(E::custom("wrong type"))
    }
}

impl<'de> DeserializeSeed<'de> for Reader<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        d.deserialize_any(self)
    }
}

/// What has no method here, such as a number with a fraction, is refused by the trait.
impl<'de> Visitor<'de> for Reader<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a value of the declared type")
    }

    fn visit_unit<E: Error>(self) -> Result<Value, E> {
        match self.ty {
            Type::Option(_) => self.cx.heap.list(Vec::new(), self.cx.label).map_err(|d| self.stop(d)),
            _ => self.wrong(),
        }
    }

    fn visit_bool<E: Error>(self, b: bool) -> Result<Value, E> {
        match self.inner() {
            Type::Bool => self.made(Ok(Value::bool(b, self.cx.label))),
            _ => self.wrong(),
        }
    }

    fn visit_i64<E: Error>(self, n: i64) -> Result<Value, E> {
        match self.inner() {
            Type::Int => self.made(Ok(Value::int(n, self.cx.label))),
            _ => self.wrong(),
        }
    }

    fn visit_u64<E: Error>(self, n: u64) -> Result<Value, E> {
        i64::try_from(n).map_or_else(|_| Err(E::custom("out of range")), |n| self.visit_i64(n))
    }

    fn visit_str<E: Error>(self, s: &str) -> Result<Value, E> {
        match self.inner() {
            Type::Str => self.made(self.cx.heap.str(s.into(), self.cx.label)),
            Type::Id if id::valid(s) => self.made(self.cx.heap.str(s.into(), self.cx.label)),
            _ => self.wrong(),
        }
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let Type::List(ty) = self.inner() else { return self.wrong() };
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(Reader { cx: self.cx, ty })? {
            if items.len() == limits::LIST {
                return Err(self.stop(LIST_LIMIT));
            }
            items.push(item);
        }
        self.made(self.cx.heap.list(items, self.cx.label))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let fields = match self.inner() {
            Type::Map(_) => None,
            Type::Struct(s) => self.cx.shape.structs.get(*s),
            _ => return self.wrong(),
        };
        let mut found = BTreeMap::new();
        while let Some(key) = map.next_key::<String>()? {
            let ty = match (self.inner(), fields) {
                (Type::Map(ty), _) => Some(&**ty),
                (_, Some(fields)) => fields.iter().find(|(name, _)| *name == key).map(|(_, ty)| ty),
                _ => None,
            };
            let ty = ty.ok_or_else(|| A::Error::custom("unknown field"))?;
            if found.len() == limits::LIST {
                return Err(self.stop(LIST_LIMIT));
            }
            let value = map.next_value_seed(Reader { cx: self.cx, ty })?;
            if found.insert(key, value).is_some() {
                return Err(A::Error::custom("duplicate key"));
            }
        }
        let made = match fields {
            None => self.cx.heap.map_of(found, self.cx.label),
            Some(fields) => {
                let values = fields.iter().map(|(name, _)| found.remove(name));
                let values: Option<Vec<Value>> = values.collect();
                let values = values.ok_or_else(|| A::Error::custom("missing field"))?;
                self.cx.heap.list(values, self.cx.label)
            }
        };
        self.made(made)
    }
}
