//! Values, labels and the memory budget (SPEC.md section 5).

use crate::doom::{doom, Doom, Res, FAULT, HEAP_LIMIT, LIST_LIMIT, TEXT_LIMIT};
use doom_code::limits;
use doom_code::served::Kind;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::rc::Rc;
use std::sync::Arc;
use subtle::ConstantTimeEq;

/// A subset of {untrusted, secret, personal, who, visitor, number, checked, converted}.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Label(u8);

impl Label {
    pub const NONE: Label = Label(0);
    pub const U: Label = Label(1);
    pub const S: Label = Label(2);
    /// From a request of someone who signed in, for a route that is not `shared`. It may ask for
    /// data of somebody else, so a query that uses it must also use a `WHO`.
    pub const PERSONAL: Label = Label(4);
    /// Says who is signed in.
    pub const WHO: Label = Label(8);
    /// Part of a request, also after a check made it trusted.
    pub const VISITOR: Label = Label(16);
    /// The number of a record. Whoever sees one can guess the others.
    pub const NUMBER: Label = Label(32);
    /// Text from outside that passed `expect`. It has the form that the author asked for, and is
    /// still nothing that may run as code.
    pub const CHECKED: Label = Label(64);
    /// A number or id made from such text. It cannot be a command or an option, and it is still no
    /// constant.
    pub const CONVERTED: Label = Label(128);

    pub fn join(self, other: Label) -> Label {
        Label(self.0 | other.0)
    }
    pub fn only(self, other: Label) -> Label {
        Label(self.0 & other.0)
    }
    pub fn untrusted(self) -> bool {
        self.0 & Self::U.0 != 0
    }
    pub fn secret(self) -> bool {
        self.0 & Self::S.0 != 0
    }
    pub fn without(self, other: Label) -> Label {
        Label(self.0 & !other.0)
    }
    pub fn visitor(self) -> bool {
        self.0 & Self::VISITOR.0 != 0
    }
    pub fn number(self) -> bool {
        self.0 & Self::NUMBER.0 != 0
    }
    /// Whether it is text that somebody outside wrote, also if it passed a check.
    pub fn outside(self) -> bool {
        self.untrusted() || self.only(Self::CHECKED) != Self::NONE
    }
    /// The label of text that passed `expect`.
    pub fn checked(self) -> Label {
        if self.untrusted() {
            self.without(Self::U).join(Self::CHECKED)
        } else {
            self
        }
    }
    /// The label of a number or id that was made from text.
    pub fn converted(self) -> Label {
        if self.outside() {
            self.without(Self::U.join(Self::CHECKED)).join(Self::CONVERTED)
        } else {
            self
        }
    }
    /// The label of something that was made from parts. A changed name is not the name any more, so it
    /// does not say who is signed in. It is still about that person.
    pub fn derived(self) -> Label {
        if self.only(Self::WHO) != Self::NONE {
            self.without(Self::WHO).join(Self::PERSONAL)
        } else {
            self
        }
    }
    /// What stays on a hash or a check code: it still says whose data it is about.
    pub fn about(self) -> Label {
        self.only(Self::PERSONAL.join(Self::WHO))
    }
    /// Whether it could ask for data of someone else, and nothing says who is asking.
    pub fn anonymous(self) -> bool {
        self.about() == Self::PERSONAL
    }
    pub fn clean(self) -> bool {
        self == Self::NONE
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Value {
    pub data: Data,
    pub label: Label,
}

#[derive(Debug, Clone)]
pub(crate) enum Data {
    None,
    Bool(bool),
    Int(i64),
    Str(Rc<Text>),
    /// Built only by `html()`: markup from literals, everything else escaped.
    Html(Rc<Text>),
    /// Built only by `json()`.
    Json(Rc<Text>),
    List(Rc<List>),
    Map(Rc<Map>),
    /// Built only by `file()`, as part of an answer.
    File(Rc<Content>),
}

/// A file that a visitor gets. Nothing tells a program what is in it.
#[derive(Debug)]
pub(crate) struct Content {
    /// Its normalised path, by which it is compared.
    pub path: String,
    pub kind: Kind,
    /// Shared with the thread that sends it.
    pub bytes: Arc<Vec<u8>>,
    pub _charge: Charge,
}

/// Immutable text within the size limit.
#[derive(Debug)]
pub(crate) struct Text {
    text: String,
    chars: usize,
    _charge: Charge,
}

/// An immutable list. The deep label is kept so that sinks need not walk shared structure.
#[derive(Debug)]
pub(crate) struct List {
    items: Vec<Value>,
    inner: Label,
    depth: u32,
    /// Which constant of the program it is, if it is one.
    constant: Option<usize>,
    _charge: Charge,
}

/// An immutable map from text to values, sorted by key. Which keys exist is information too, so
/// keys carry labels.
#[derive(Debug)]
pub(crate) struct Map {
    entries: Vec<Entry>,
    keys: Label,
    inner: Label,
    depth: u32,
    _charge: Charge,
}

#[derive(Debug, Clone)]
struct Entry {
    key: Rc<Text>,
    label: Label,
    value: Value,
}

impl Map {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.entries.iter().map(|e| (e.key.as_str(), &e.value))
    }

    /// The position of `key`, or where it would go.
    fn find(&self, key: &str) -> Result<usize, usize> {
        self.entries.binary_search_by(|e| e.key.as_str().cmp(key))
    }
}

impl Text {
    pub fn as_str(&self) -> &str {
        &self.text
    }
    pub fn chars(&self) -> usize {
        self.chars
    }
}

impl List {
    pub fn items(&self) -> &[Value] {
        &self.items
    }
    pub fn constant(&self) -> Option<usize> {
        self.constant
    }
}

/// Accounts for the memory values hold, so that a program dooms before the process runs out.
#[derive(Debug, Clone)]
pub(crate) struct Heap {
    live: Rc<Cell<usize>>,
}

/// Memory in use; given back when dropped.
#[derive(Debug)]
pub(crate) struct Charge {
    bytes: usize,
    live: Rc<Cell<usize>>,
}

impl Drop for Charge {
    fn drop(&mut self) {
        self.live.set(self.live.get().saturating_sub(self.bytes));
    }
}

impl Heap {
    pub fn new() -> Self {
        Heap { live: Rc::new(Cell::new(0)) }
    }

    pub fn charge(&self, bytes: usize) -> Res<Charge> {
        let total = self.live.get().saturating_add(bytes).saturating_add(64);
        if total > limits::HEAP {
            return Err(HEAP_LIMIT);
        }
        self.live.set(total);
        Ok(Charge { bytes: bytes.saturating_add(64), live: self.live.clone() })
    }

    pub fn text(&self, text: String) -> Res<Rc<Text>> {
        let chars = if text.is_ascii() { text.len() } else { text.chars().count() };
        if chars > limits::TEXT {
            return Err(TEXT_LIMIT);
        }
        Ok(Rc::new(Text { _charge: self.charge(text.capacity())?, text, chars }))
    }

    /// The text that was built. Its characters are counted already. `before` is what `TextBuf::after` kept.
    pub fn built(&self, buf: TextBuf, before: Option<Rc<Text>>) -> Res<Rc<Text>> {
        let TextBuf { text, chars } = buf;
        let new = Text { _charge: self.charge(text.capacity())?, text, chars };
        if let Some(mut t) = before {
            if let Some(own) = Rc::get_mut(&mut t) {
                *own = new;
                return Ok(t);
            }
            return Err(FAULT);
        }
        Ok(Rc::new(new))
    }

    pub fn str(&self, text: String, label: Label) -> Res<Value> {
        Ok(Value { data: Data::Str(self.text(text)?), label })
    }

    pub fn list(&self, items: Vec<Value>, label: Label) -> Res<Value> {
        if items.len() > limits::LIST {
            return Err(LIST_LIMIT);
        }
        let (inner, depth) = around(items.iter())?;
        let bytes = items.capacity().saturating_mul(std::mem::size_of::<Value>());
        let list = List { _charge: self.charge(bytes)?, items, inner, depth, constant: None };
        Ok(Value { data: Data::List(Rc::new(list)), label })
    }

    /// The constant with this number, a list of texts.
    pub fn constant(&self, number: usize, texts: &[String]) -> Res<Value> {
        let items = texts.iter().map(|s| self.str(s.clone(), Label::NONE)).collect::<Res<Vec<_>>>()?;
        let bytes = items.capacity().saturating_mul(std::mem::size_of::<Value>());
        let (inner, depth) = around(items.iter())?;
        let list = List { _charge: self.charge(bytes)?, items, inner, depth, constant: Some(number) };
        Ok(Value { data: Data::List(Rc::new(list)), label: Label::NONE })
    }

    /// `list` with one more item. If nobody else has the list, it grows instead of being copied.
    pub fn push(&self, list: Rc<List>, item: Value, label: Label) -> Res<Value> {
        if list.items.len() >= limits::LIST {
            return Err(LIST_LIMIT);
        }
        let (more, depth) = around(std::iter::once(&item))?;
        let (inner, depth) = (list.inner.join(more), list.depth.max(depth));
        let (mut items, _before) = match Rc::try_unwrap(list) {
            Ok(list) => (list.items, Some(list._charge)),
            Err(list) => {
                let mut items = Vec::with_capacity(list.items.len() + 1);
                items.extend_from_slice(&list.items);
                (items, None)
            }
        };
        items.push(item);
        let bytes = items.capacity().saturating_mul(std::mem::size_of::<Value>());
        let list = List { _charge: self.charge(bytes)?, items, inner, depth, constant: None };
        Ok(Value { data: Data::List(Rc::new(list)), label })
    }

    fn map(&self, entries: Vec<Entry>, label: Label) -> Res<Value> {
        if entries.len() > limits::LIST {
            return Err(LIST_LIMIT);
        }
        let keys = entries.iter().fold(Label::NONE, |l, e| l.join(e.label));
        let (values, depth) = around(entries.iter().map(|e| &e.value))?;
        let bytes = entries.capacity().saturating_mul(std::mem::size_of::<Entry>());
        let map = Map { _charge: self.charge(bytes)?, entries, keys, inner: keys.join(values), depth };
        Ok(Value { data: Data::Map(Rc::new(map)), label })
    }

    pub fn empty_map(&self) -> Res<Value> {
        self.map(Vec::new(), Label::NONE)
    }

    /// A map of values that all came from one place.
    pub fn map_of(&self, values: BTreeMap<String, Value>, label: Label) -> Res<Value> {
        let entry = |(key, value)| Ok(Entry { key: self.text(key)?, label, value });
        self.map(values.into_iter().map(entry).collect::<Res<_>>()?, label)
    }

    /// `map` with `key` set to `value`. If nobody else has the map, it changes instead of being copied.
    pub fn put(&self, map: Value, key: &Value, value: Value) -> Res<Value> {
        let (Data::Map(m), Data::Str(text)) = (map.data, &key.data) else {
            return Err(doom("R004", "put() needs a map and a string key"));
        };
        let at = m.find(text.as_str());
        let (mut entries, _before) = match Rc::try_unwrap(m) {
            Ok(m) => (m.entries, Some(m._charge)),
            Err(m) => {
                let mut entries = Vec::with_capacity(m.len() + 1);
                entries.extend_from_slice(&m.entries);
                (entries, None)
            }
        };
        match at {
            // The key was already there, so both its labels say why it is.
            Ok(at) => {
                if let Some(e) = entries.get_mut(at) {
                    *e = Entry { key: e.key.clone(), label: e.label.join(key.label), value };
                }
            }
            Err(at) => entries.insert(at, Entry { key: text.clone(), label: key.label, value }),
        }
        self.map(entries, map.label)
    }

    /// `map[key]`: a list holding the value, or an empty one. Either answer depends on every key.
    pub fn get(&self, map: &Map, label: Label, key: &Value) -> Res<Value> {
        let Data::Str(text) = &key.data else {
            return Err(doom("R004", "a map is indexed by a string"));
        };
        let found = map.find(text.as_str()).ok().and_then(|at| map.entries.get(at));
        let label = label.join(map.keys).join(key.label);
        self.list(found.map(|e| e.value.clone()).into_iter().collect(), label)
    }

    pub fn keys(&self, map: &Value) -> Res<Value> {
        let Data::Map(m) = &map.data else {
            return Err(doom("R004", "keys() needs a map"));
        };
        let keys = m.entries.iter().map(|e| Value::new(Data::Str(e.key.clone()), e.label)).collect();
        self.list(keys, map.label)
    }
}

/// The joined labels of what a container holds, and the depth of the container.
fn around<'v>(values: impl Iterator<Item = &'v Value>) -> Res<(Label, u32)> {
    let mut inner = Label::NONE;
    let mut depth = 0;
    for v in values {
        inner = inner.join(v.deep());
        depth = depth.max(match &v.data {
            Data::List(l) => l.depth,
            Data::Map(m) => m.depth,
            _ => 0,
        });
    }
    if depth >= limits::NESTING {
        return Err(doom("R012", "values are nested too deeply"));
    }
    Ok((inner, depth + 1))
}

/// Text under construction. Stops at the size limit instead of growing past it.
#[derive(Default)]
pub(crate) struct TextBuf {
    text: String,
    chars: usize,
}

impl TextBuf {
    pub fn push(&mut self, s: &str) -> Res<()> {
        self.add(s, s.chars().count())
    }

    /// Has room for `bytes` at once, so that a long text is not copied again as it grows.
    pub fn with_room(bytes: usize) -> TextBuf {
        TextBuf { text: String::with_capacity(bytes.min(limits::TEXT)), chars: 0 }
    }

    /// Appends a text whose characters are counted already.
    pub fn text(&mut self, t: &Text) -> Res<()> {
        self.add(&t.text, t.chars)
    }

    fn add(&mut self, s: &str, chars: usize) -> Res<()> {
        self.chars = self.chars.saturating_add(chars);
        if self.chars > limits::TEXT {
            return Err(TEXT_LIMIT);
        }
        self.text.push_str(s);
        Ok(())
    }

    /// Appends the text form of `v`; with `redact`, secret values become `[REDACTED]`.
    pub fn value(&mut self, v: &Value, redact: bool) -> Res<()> {
        if redact && v.label.secret() {
            return self.push("[REDACTED]");
        }
        match &v.data {
            Data::None => self.push("none"),
            Data::Bool(true) => self.push("true"),
            Data::Bool(false) => self.push("false"),
            Data::Int(n) => {
                let before = self.text.len();
                write!(self.text, "{n}").map_err(|_| FAULT)?;
                // Digits and a sign are one byte each.
                self.add("", self.text.len() - before)
            }
            Data::Str(t) | Data::Html(t) | Data::Json(t) => self.text(t),
            Data::List(l) => {
                self.push("[")?;
                for (i, item) in l.items.iter().enumerate() {
                    if i > 0 {
                        self.push(", ")?;
                    }
                    self.value(item, redact)?;
                }
                self.push("]")
            }
            Data::Map(_) => Err(doom("R004", "a map has no text form")),
            Data::File(_) => Err(doom("R004", "a file has no text form")),
        }
    }

    /// Appends the text form of `v` with everything escaped that means something in HTML.
    pub fn escaped_value(&mut self, v: &Value) -> Res<()> {
        match (v.as_text(), &v.data) {
            (Some(t), _) => self.escaped(t.as_str()),
            (None, Data::Int(_)) => self.value(v, false),
            _ => self.escaped(&v.text_form(false)?),
        }
    }

    pub fn escaped(&mut self, s: &str) -> Res<()> {
        let mut rest = s;
        // All of them are one byte, which stands for nothing else in UTF-8.
        while let Some(at) = rest.bytes().position(|b| matches!(b, b'&' | b'<' | b'>' | b'"' | b'\'')) {
            let (plain, tail) = rest.split_at(at);
            self.push(plain)?;
            let mut chars = tail.chars();
            self.push(match chars.next() {
                Some('&') => "&amp;",
                Some('<') => "&lt;",
                Some('>') => "&gt;",
                Some('"') => "&quot;",
                Some('\'') => "&#x27;",
                _ => return Err(FAULT),
            })?;
            rest = chars.as_str();
        }
        self.push(rest)
    }

    /// Goes on writing behind `t`, for about `bytes` in all. If nobody else has this text, it grows instead of
    /// being copied. The second result keeps its share of the memory until the new text has its own.
    pub fn after(mut t: Rc<Text>, bytes: usize) -> (TextBuf, Option<Rc<Text>>) {
        if let Some(own) = Rc::get_mut(&mut t) {
            let buf = TextBuf { text: std::mem::take(&mut own.text), chars: own.chars };
            return (buf, Some(t));
        }
        let mut buf = TextBuf::with_room(bytes);
        buf.text.push_str(&t.text);
        buf.chars = t.chars;
        (buf, None)
    }

    pub fn finish(self) -> String {
        self.text
    }
}

impl Value {
    pub fn new(data: Data, label: Label) -> Self {
        Value { data, label }
    }
    pub fn none() -> Self {
        Value::new(Data::None, Label::NONE)
    }
    pub fn int(n: i64, label: Label) -> Self {
        Value::new(Data::Int(n), label)
    }
    pub fn bool(b: bool, label: Label) -> Self {
        Value::new(Data::Bool(b), label)
    }

    /// The same as `clone`, which has to tell all kinds of data apart. Most values are numbers.
    #[inline]
    pub fn copy(&self) -> Self {
        match self.data {
            Data::Int(n) => Value::int(n, self.label),
            _ => self.clone(),
        }
    }

    /// The value's label joined with those of everything inside it.
    pub fn deep(&self) -> Label {
        match &self.data {
            Data::List(l) => self.label.join(l.inner),
            Data::Map(m) => self.label.join(m.inner),
            _ => self.label,
        }
    }

    pub fn text_form(&self, redact: bool) -> Res<String> {
        let mut buf = TextBuf::default();
        buf.value(self, redact)?;
        Ok(buf.finish())
    }

    /// The text of a Str, Html or Json, as something that can move.
    pub fn into_text(self) -> Option<Rc<Text>> {
        match self.data {
            Data::Str(t) | Data::Html(t) | Data::Json(t) => Some(t),
            _ => None,
        }
    }

    /// The text of a Str, Html or Json.
    pub fn as_text(&self) -> Option<&Text> {
        match &self.data {
            Data::Str(t) | Data::Html(t) | Data::Json(t) => Some(t),
            _ => None,
        }
    }

    /// Takes the markup out of a list of values that nobody else has.
    pub fn take_markup(&mut self, i: usize) -> Option<Rc<Text>> {
        let Data::List(l) = &mut self.data else { return None };
        let data = &mut Rc::get_mut(l)?.items.get_mut(i)?.data;
        match std::mem::replace(data, Data::None) {
            Data::Html(t) => Some(t),
            other => {
                *data = other;
                None
            }
        }
    }

    pub fn as_list(&self) -> Option<&List> {
        match &self.data {
            Data::List(l) => Some(l),
            _ => None,
        }
    }
}

/// Comparisons one `==` may make before it dooms. Shared lists can describe far more elements
/// than they occupy in memory.
const MAX_COMPARISONS: u32 = 10_000_000;

/// Structural equality. Values of different types are unequal; Str, Html and Json compare as text,
/// and files by their paths.
pub(crate) fn equal(a: &Value, b: &Value) -> Res<bool> {
    fn same(a: &Value, b: &Value, left: &mut u32) -> Result<bool, Doom> {
        *left = left.checked_sub(1).ok_or(doom("R012", "values are too large to compare"))?;
        Ok(match (&a.data, &b.data) {
            (Data::None, Data::None) => true,
            (Data::Bool(x), Data::Bool(y)) => x == y,
            (Data::Int(x), Data::Int(y)) => x == y,
            (Data::Str(x) | Data::Html(x) | Data::Json(x), Data::Str(y) | Data::Html(y) | Data::Json(y)) => {
                // As long as it takes for texts of this length, wherever they differ: programs
                // compare signatures and tokens this way.
                x.text.as_bytes().ct_eq(y.text.as_bytes()).into()
            }
            (Data::List(x), Data::List(y)) => {
                if x.items.len() != y.items.len() {
                    return Ok(false);
                }
                if !Rc::ptr_eq(x, y) {
                    for (x, y) in x.items.iter().zip(&y.items) {
                        if !same(x, y, left)? {
                            return Ok(false);
                        }
                    }
                }
                true
            }
            (Data::Map(x), Data::Map(y)) => {
                if x.len() != y.len() {
                    return Ok(false);
                }
                if !Rc::ptr_eq(x, y) {
                    for (x, y) in x.entries.iter().zip(&y.entries) {
                        if x.key.text != y.key.text || !same(&x.value, &y.value, left)? {
                            return Ok(false);
                        }
                    }
                }
                true
            }
            // Not by what is in them, which the program would learn with one question after the other.
            (Data::File(x), Data::File(y)) => x.path == y.path,
            _ => false,
        })
    }
    same(a, b, &mut { MAX_COMPARISONS })
}
