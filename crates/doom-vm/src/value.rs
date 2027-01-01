//! Values, labels and the memory budget (SPEC.md section 5).

use crate::doom::{doom, Doom, Res, FAULT, HEAP_LIMIT, LIST_LIMIT, TEXT_LIMIT};
use crate::joints::{self, any_moves, on_their_lines, within, Made, Parts};
use crate::room::Room;
use crate::upload::Upload;
use doom_code::label;
use doom_code::limits;
use doom_code::served::Kind;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use subtle::ConstantTimeEq;

/// A set of the labels in `doom_code::label`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Label(label::Bits);

impl Label {
    pub const NONE: Label = Label(0);
    pub const U: Label = Label(label::U);
    pub const S: Label = Label(label::S);
    pub const PERSONAL: Label = Label(label::PERSONAL);
    pub const WHO: Label = Label(label::WHO);
    pub const VISITOR: Label = Label(label::REQUEST);
    pub const NUMBER: Label = Label(label::NUMBER);
    pub const CHECKED: Label = Label(label::CHECKED);
    pub const CONVERTED: Label = Label(label::CONVERTED);
    pub const PRIVATE: Label = Label(label::PRIVATE);
    pub const PARTED: Label = Label(label::PARTED);
    pub const UNSURE: Label = Label(label::UNSURE);
    pub const OWN: Label = Label(label::OWN);
    pub const PERSON: Label = Label(label::PERSON);
    /// What even the length of a text keeps.
    pub const ALONE: Label = Label(label::PERSONAL | label::OWN);

    /// What the functions of the log-in get: the name that somebody typed, and the forms of the runtime. That is about a
    /// person, also before they are signed in.
    pub const BEFORE: Label = Label(label::U | label::PRIVATE);

    /// The request that a guard looks at. It is about whoever is let in, like all that they send. Who that is
    /// becomes known only now, so it is not `PERSONAL`: a query of a guard cannot name them.
    pub const ASKED: Label = Label(label::U | label::PERSON);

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
    /// The label of a number or id that was made from text. If the text held more than the name of a person, it says
    /// nobody's name: `0{x}` with a visitor's x is the number x.
    pub fn converted(self) -> Label {
        let more = self.about() == Self::PERSONAL.join(Self::WHO) || self.only(Self::UNSURE) != Self::NONE;
        let whole = if more { self.derived() } else { self };
        if whole.outside() {
            whole.without(Self::U.join(Self::CHECKED)).join(Self::CONVERTED)
        } else {
            whole
        }
    }
    /// The label of something that was made from parts. A changed name is not the name any more, so it
    /// does not say who is signed in. It is still about that person.
    #[inline]
    pub fn derived(self) -> Label {
        Label(label::derived(self.0))
    }
    /// The label of a text of which the author says that others may read it.
    pub fn shared(self) -> Label {
        Label(label::shared(self.0))
    }
    /// The label of an answer that only depends on a name, such as whether it is another one or what stands under it
    /// in a map. It is not the name, and whoever is signed in cannot choose it.
    #[inline]
    pub fn nameless(self) -> Label {
        Label(label::nameless(self.0))
    }
    /// The label of a text that could be read as one with another name in it.
    pub fn unsure(self) -> Label {
        Label(label::unsure(self.0))
    }
    /// Whether it may not ask for data, because it could be that of somebody else.
    pub fn doubtful(self) -> bool {
        label::doubtful(self.0)
    }
    /// Whether there is a name in it.
    pub fn names(self) -> bool {
        self.only(Self::WHO.join(Self::UNSURE)) != Self::NONE
    }
    pub fn who(self) -> bool {
        self.0 & Self::WHO.0 != 0
    }
    /// Whose data it is, for a question that uses it.
    pub fn about(self) -> Label {
        self.only(Self::PERSONAL.join(Self::WHO))
    }
    /// What stays on a hash or a check code: it still says whose data it is about.
    pub fn kept(self) -> Label {
        self.about().join(self.only(Self::PERSON.join(Self::UNSURE)))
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
    /// Built only by the runtime, from a request with files.
    Upload(Rc<Upload>),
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
    /// At most `limits::TEXT`. It is small because most texts are.
    chars: u32,
    /// Whether it was joined from parts of the program and others. If not, the label of the value says about all of it
    /// whether it came from outside.
    joined: bool,
    /// Where parts from outside could end a line, if it was joined and there are any.
    parts: Parts,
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

    /// What decided which keys there are.
    pub fn keys(&self) -> Label {
        self.keys
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&str, &Value)> {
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
        self.chars as usize
    }
    /// `None` if it was not joined.
    fn parts(&self) -> Option<&[(u32, u32)]> {
        self.joined.then(|| joints::all(&self.parts))
    }
    /// Whether something that was made of it has to be remembered as joined. `was` is its own label.
    fn differs(&self, was: Label, label: Label) -> bool {
        self.joined || label.outside() && !was.outside()
    }
    /// Whether all of it is from outside, if this is its label.
    pub fn whole(&self, label: Label) -> bool {
        self.text.is_empty() || label.outside() && !self.joined
    }
    /// Whether nothing in it could end a line for somebody outside, if this is the label of the text.
    pub fn still(&self, label: Label) -> bool {
        if self.joined {
            self.parts.is_none()
        } else {
            !label.outside() || !any_moves(&self.text)
        }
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
    live: Rc<Live>,
}

/// What one machine uses. It takes memory from the others in pieces, because asking for each value would
/// make the threads wait for each other.
#[derive(Debug)]
struct Live {
    used: Cell<usize>,
    /// Never less than `used`.
    taken: Cell<usize>,
    /// The memory of all machines of one process. The limit is for all of them together.
    all: Room,
}

/// How much a machine takes, and keeps for its next values, at a time.
const PIECE: usize = 256 * 1024;

impl Drop for Live {
    fn drop(&mut self) {
        self.all.give_back(self.taken.get());
    }
}

/// Memory in use; given back when dropped.
#[derive(Debug)]
pub(crate) struct Charge {
    bytes: usize,
    live: Rc<Live>,
}

impl Drop for Charge {
    fn drop(&mut self) {
        let used = self.live.used.get().saturating_sub(self.bytes);
        self.live.used.set(used);
        let spare = self.live.taken.get().saturating_sub(used);
        if spare > PIECE * 2 {
            self.live.taken.set(used + PIECE);
            self.live.all.give_back(spare - PIECE);
        }
    }
}

impl Heap {
    /// One that shares its limit with nobody.
    pub fn new() -> Self {
        Self::of(&Room::new(limits::HEAP))
    }

    pub fn of(all: &Room) -> Self {
        Heap { live: Rc::new(Live { used: Cell::new(0), taken: Cell::new(0), all: all.clone() }) }
    }

    /// Bytes that values hold now.
    pub fn used(&self) -> usize {
        self.live.used.get()
    }

    pub fn charge(&self, bytes: usize) -> Res<Charge> {
        let total = self.live.used.get().saturating_add(bytes).saturating_add(64);
        let short = total.saturating_sub(self.live.taken.get());
        if short > 0 {
            // Near the limit, exactly what is needed.
            let piece = short.max(PIECE);
            let got = [piece, short].into_iter().find(|n| self.live.all.take(*n)).ok_or(HEAP_LIMIT)?;
            self.live.taken.set(self.live.taken.get() + got);
        }
        self.live.used.set(total);
        Ok(Charge { bytes: bytes.saturating_add(64), live: self.live.clone() })
    }

    pub fn text(&self, text: String) -> Res<Rc<Text>> {
        self.known(text, (false, None))
    }

    #[inline]
    fn known(&self, text: String, known: (bool, Parts)) -> Res<Rc<Text>> {
        let chars = if text.is_ascii() { text.len() } else { text.chars().count() };
        Ok(Rc::new(self.counted(text, chars, known)?))
    }

    /// The last ones are whether the text was joined, and its parts then.
    #[inline(always)]
    fn counted(&self, text: String, chars: usize, (joined, parts): (bool, Parts)) -> Res<Text> {
        if chars > limits::TEXT {
            return Err(TEXT_LIMIT);
        }
        let chars = u32::try_from(chars).map_err(|_| TEXT_LIMIT)?;
        let charge = self.charge(text.capacity().saturating_add(joints::room(&parts)))?;
        Ok(Text { text, chars, joined, parts, _charge: charge })
    }

    /// A Str that was made from `old` letter by letter, so that everything has kept its place. `label` can say more
    /// than that of the old one, `was`.
    pub fn as_before(&self, text: String, (old, was): (&Text, Label), label: Label) -> Res<Value> {
        let known = (old.differs(was, label), old.parts.clone());
        Ok(Value::new(Data::Str(self.known(text, known)?), label))
    }

    /// A Str from pieces that are all [`Text::still`]. `whole` says that all of it is from outside.
    pub fn still(&self, text: String, whole: bool, label: Label) -> Res<Value> {
        Ok(Value::new(Data::Str(self.known(text, (label.outside() && !whole, None))?), label))
    }

    /// A piece of a text, by its bytes.
    pub fn piece(&self, (of, was): (&Text, Label), range: Range<usize>, label: Label) -> Res<Value> {
        let text = of.text.get(range.clone()).ok_or(FAULT)?.to_string();
        let known = (of.differs(was, label), within(&of.parts, range));
        Ok(Value::new(Data::Str(self.known(text, known)?), label))
    }

    /// A Str from what was joined. `label` is that of all its pieces together.
    pub fn joined(&self, buf: TextBuf, before: Option<Rc<Text>>, label: Label) -> Res<Value> {
        let new = self.counted(buf.text, buf.chars, buf.made.known(label.outside()))?;
        Ok(Value::new(Data::Str(instead(before, new)?), label))
    }

    /// Markup or JSON that was built. Its characters are counted already. `before` is what `TextBuf::after` kept.
    pub fn built(&self, buf: TextBuf, before: Option<Rc<Text>>) -> Res<Rc<Text>> {
        instead(before, self.counted(buf.text, buf.chars, (false, None))?)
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
                    // Of two equal texts, the one that says more about its parts.
                    let known = if text.joined { text } else { &e.key };
                    *e = Entry { key: known.clone(), label: e.label.join(key.label), value };
                }
            }
            Err(at) => entries.insert(at, Entry { key: text.clone(), label: key.label, value }),
        }
        self.map(entries, map.label)
    }

    /// `map[key]`: a list holding the value, or an empty one. Either answer depends on every key. A value that is found
    /// by the name of a person is not that name.
    pub fn get(&self, map: &Map, label: Label, key: &Value) -> Res<Value> {
        let Data::Str(text) = &key.data else {
            return Err(doom("R004", "a map is indexed by a string"));
        };
        let found = map.find(text.as_str()).ok().and_then(|at| map.entries.get(at));
        let label = label.join(map.keys).join(key.label).nameless();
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

pub(crate) const NESTED: Doom = doom("R012", "values are nested too deeply");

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
        return Err(NESTED);
    }
    Ok((inner, depth + 1))
}

/// Text under construction. Stops at the size limit instead of growing past it.
#[derive(Default)]
pub(crate) struct TextBuf {
    text: String,
    chars: usize,
    /// Which pieces came from outside. Only what is added with [`TextBuf::value`] and [`TextBuf::part`] counts, so this
    /// says nothing about markup and JSON.
    made: Made,
}

/// The new text, at the place of the one that it grew from.
#[inline(always)]
fn instead(before: Option<Rc<Text>>, new: Text) -> Res<Rc<Text>> {
    let Some(mut t) = before else { return Ok(Rc::new(new)) };
    *Rc::get_mut(&mut t).ok_or(FAULT)? = new;
    Ok(t)
}

impl TextBuf {
    pub fn push(&mut self, s: &str) -> Res<()> {
        self.add(s, s.chars().count())
    }

    /// Has room for `bytes` at once, so that a long text is not copied again as it grows.
    pub fn with_room(bytes: usize) -> TextBuf {
        TextBuf { text: String::with_capacity(bytes.min(limits::TEXT)), ..TextBuf::default() }
    }

    /// Appends markup or JSON, whose characters are counted already.
    pub fn text(&mut self, t: &Text) -> Res<()> {
        self.add(&t.text, t.chars())
    }

    /// Appends a text with this label.
    pub fn whole(&mut self, t: &Text, label: Label) -> Res<()> {
        let start = self.text.len();
        self.add(&t.text, t.chars())?;
        self.made.add(&self.text, start, t.parts(), label.outside());
        Ok(())
    }

    /// Appends one character, `n` times.
    pub fn many(&mut self, c: &str, n: usize, label: Label) -> Res<()> {
        let start = self.text.len();
        self.chars = self.chars.saturating_add(n);
        if self.chars > limits::TEXT {
            return Err(TEXT_LIMIT);
        }
        self.text.extend(std::iter::repeat_n(c, n));
        self.made.add(&self.text, start, None, label.outside());
        Ok(())
    }

    /// Appends a piece of a text with this label, by its bytes.
    pub fn part(&mut self, t: &Text, range: Range<usize>, label: Label) -> Res<()> {
        let start = self.text.len();
        self.push(t.text.get(range.clone()).ok_or(FAULT)?)?;
        let parts = within(&t.parts, range);
        self.made.add(&self.text, start, t.joined.then(|| joints::all(&parts)), label.outside());
        Ok(())
    }

    /// Appends something that no visitor wrote.
    fn own(&mut self, s: &str) -> Res<()> {
        let start = self.text.len();
        self.push(s)?;
        self.made.add(&self.text, start, None, false);
        Ok(())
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
        self.form(v, v.label, redact)
    }

    /// `label` is that of the value and of the lists around it.
    fn form(&mut self, v: &Value, label: Label, redact: bool) -> Res<()> {
        if redact && v.label.secret() {
            return self.own("[REDACTED]");
        }
        match &v.data {
            Data::None => self.own("none"),
            Data::Bool(true) => self.own("true"),
            Data::Bool(false) => self.own("false"),
            Data::Int(n) => {
                let before = self.text.len();
                write!(self.text, "{n}").map_err(|_| FAULT)?;
                // Digits and a sign are one byte each.
                self.add("", self.text.len() - before)?;
                self.made.add(&self.text, before, None, false);
                Ok(())
            }
            Data::Str(t) | Data::Html(t) | Data::Json(t) => self.whole(t, label),
            Data::List(l) => {
                self.own("[")?;
                for (i, item) in l.items.iter().enumerate() {
                    if i > 0 {
                        self.own(", ")?;
                    }
                    self.form(item, label.join(item.label), redact)?;
                }
                self.own("]")
            }
            Data::Map(_) => Err(doom("R004", "a map has no text form")),
            Data::File(_) | Data::Upload(_) => Err(doom("R004", "a file has no text form")),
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
    pub fn after(mut t: Rc<Text>, bytes: usize, label: Label) -> (TextBuf, Option<Rc<Text>>) {
        if let Some(own) = Rc::get_mut(&mut t) {
            let made = Made::of(own.joined, own.parts.take(), label.outside(), &own.text);
            let buf = TextBuf { chars: own.chars(), text: std::mem::take(&mut own.text), made };
            return (buf, Some(t));
        }
        let mut buf = TextBuf::with_room(bytes);
        buf.text.push_str(&t.text);
        buf.chars = t.chars();
        buf.made = Made::of(t.joined, t.parts.clone(), label.outside(), &t.text);
        (buf, None)
    }

    pub fn finish(self) -> String {
        self.text
    }

    pub fn len(&self) -> usize {
        self.text.len()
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

    /// The label of its text form. Nothing in that of a list shows where an item ends, so a name there needs a list of
    /// its own.
    pub fn as_text_label(&self) -> Label {
        match &self.data {
            Data::List(l) => match l.items.as_slice() {
                [one] => self.label.join(one.as_text_label()),
                _ => self.deep().unsure(),
            },
            _ => self.deep(),
        }
    }

    pub fn text_form(&self, redact: bool) -> Res<String> {
        let mut buf = TextBuf::default();
        buf.value(self, redact)?;
        Ok(buf.finish())
    }

    /// What `print` writes: the text form without secrets, in which nothing from outside leaves the line that it
    /// shares with something else. Also says whether something had to be kept there. Markup and JSON have rules of
    /// their own for what a value may do in them.
    pub fn printed(&self) -> Res<(String, bool)> {
        let mut buf = TextBuf::default();
        buf.value(self, true)?;
        if matches!(self.data, Data::Html(_) | Data::Json(_)) {
            return Ok((buf.text, false));
        }
        let kept = on_their_lines(&buf.text, joints::all(&buf.made.known(false).1));
        let changed = kept.is_some();
        Ok((kept.unwrap_or(buf.text), changed))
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
            (Data::Upload(_), _) | (_, Data::Upload(_)) => {
                return Err(doom("R004", "a file that a visitor sent cannot be compared"));
            }
            _ => false,
        })
    }
    same(a, b, &mut { MAX_COMPARISONS })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn all_machines_share_one_limit() {
        let all = Room::new(limits::HEAP);
        let (one, two) = (Heap::of(&all), Heap::of(&all));
        let held = one.charge(limits::HEAP - 1_000_000).unwrap();
        let more = two.charge(500_000).unwrap();
        assert!(two.charge(600_000).is_err() && one.charge(600_000).is_err());
        drop(held);
        // What one machine gives back, another one can have.
        let most = two.charge(limits::HEAP - 1_000_000 - PIECE).unwrap();
        drop((more, most, one, two));
        assert_eq!(all.taken(), 0);
        // Alone, a machine can use it to the last byte.
        let alone = Heap::of(&all);
        let first = alone.charge(1_000).unwrap();
        let rest = alone.charge(limits::HEAP - 1_000 - 128).unwrap();
        assert!(alone.charge(0).is_err());
        drop((first, rest));
    }

    #[test]
    fn many_threads_never_take_too_much() {
        let all = Room::new(limits::HEAP);
        std::thread::scope(|s| {
            for thread in 0..8 {
                let all = &all;
                s.spawn(move || {
                    for n in 0..200 {
                        let heap = Heap::of(all);
                        let kept: Vec<_> =
                            (0..40).filter_map(|i| heap.charge((n * 7 + i + thread) * 9_973).ok()).collect();
                        assert!(all.taken() <= limits::HEAP);
                        assert!(heap.used() >= kept.len() * 64);
                    }
                });
            }
        });
        assert_eq!(all.taken(), 0);
    }

    /// Each rule for a label, for the facts that it is about.
    #[test]
    fn labels_say_what_they_are_about() {
        let join = |all: &[Label]| all.iter().fold(Label::NONE, |l, other| l.join(*other));
        let (u, who, personal) = (Label::U, Label::WHO, Label::PERSONAL);
        for (from, to) in [
            (join(&[u, who]), join(&[who, Label::CONVERTED])),
            (join(&[u, personal]), join(&[personal, Label::CONVERTED])),
            // With something else beside it, or in doubt, it is not the name any more, and still about that person.
            (join(&[u, who, personal]), join(&[personal, Label::OWN, Label::CONVERTED])),
            (join(&[u, Label::UNSURE]), join(&[personal, Label::OWN, Label::CONVERTED])),
            (join(&[Label::CHECKED, who]), join(&[who, Label::CONVERTED])),
            (who, who),
        ] {
            assert_eq!(from.converted(), to, "{from:?}");
        }
        let all = [
            u,
            Label::S,
            personal,
            who,
            Label::VISITOR,
            Label::NUMBER,
            Label::CHECKED,
            Label::PRIVATE,
            Label::OWN,
            Label::UNSURE,
        ];
        let those = |of: &dyn Fn(Label) -> bool| all.iter().filter(|l| of(**l)).copied().collect::<Vec<_>>();
        assert_eq!(those(&Label::names), [who, Label::UNSURE]);
        assert_eq!(those(&|l| l.kept() == l), [personal, who, Label::PRIVATE, Label::OWN, Label::UNSURE]);
        assert_eq!(those(&|l| l.about() == l), [personal, who]);
        assert_eq!(those(&Label::outside), [u, Label::CHECKED]);
        assert_eq!(join(&all).kept(), join(&[personal, who, Label::PERSON, Label::UNSURE]));
    }

    /// What is found in a map says something about all of its keys and about the one that was asked for, and a key that
    /// is there twice says why it is there.
    #[test]
    fn a_map_keeps_the_labels_of_its_keys() {
        let h = Heap::new();
        let text = |t: &str, l| h.str(t.into(), l).unwrap();
        let map = |l| h.put(h.empty_map().unwrap(), &text("a", l), text("x", Label::NONE)).unwrap();
        let get = |map: &Value, key: &Value| {
            let Data::Map(m) = &map.data else { unreachable!() };
            h.get(m, map.label, key).unwrap()
        };
        assert_eq!(get(&map(Label::NONE), &text("a", Label::NONE)).label, Label::NONE);
        for key in ["a", "b"] {
            assert_eq!(get(&map(Label::S), &text(key, Label::NONE)).label, Label::S, "{key}");
            assert_eq!(get(&map(Label::NONE), &text(key, Label::U)).label, Label::U, "{key}");
        }
        for (one, other) in [(Label::S, Label::NONE), (Label::NONE, Label::S)] {
            let twice = h.put(map(one), &text("a", other), text("y", Label::NONE)).unwrap();
            assert_eq!(get(&twice, &text("b", Label::NONE)).label, Label::S);
            let keys = h.keys(&twice).unwrap();
            assert_eq!(keys.deep(), Label::S);
        }
        // Maps are the same if their keys and values are.
        let of = |key: &str, value: &str| {
            h.map_of([(key.into(), text(value, Label::NONE))].into(), Label::NONE).unwrap()
        };
        assert!(equal(&of("a", "x"), &of("a", "x")).unwrap());
        assert!(!equal(&of("a", "x"), &of("b", "x")).unwrap());
        assert!(!equal(&of("a", "x"), &of("a", "y")).unwrap());
    }

    #[test]
    fn a_list_and_its_text_have_the_labels_of_the_items() {
        let h = Heap::new();
        let list = |inner, outer| h.list(vec![h.str("ann".into(), inner).unwrap()], outer).unwrap();
        let (u, who) = (Label::U, Label::WHO);
        // One name in a list of its own is still that name.
        assert_eq!(list(who, u).as_text_label(), who.join(u));
        assert_eq!(h.list(vec![list(who, u)], Label::S).unwrap().as_text_label(), who.join(u).join(Label::S));
        let two = h.list(vec![h.str("ann".into(), who).unwrap(), Value::int(1, u)], Label::NONE).unwrap();
        assert_eq!(two.as_text_label(), Label::UNSURE.join(u));
        // Where an item was says so of the item as well.
        let place = |l| crate::number::Number::read(&Value::int(0, l)).unwrap();
        let Data::List(items) = &list(Label::NONE, Label::NONE).data else { unreachable!() };
        for l in [u, Label::S, Label::PERSONAL] {
            assert_eq!(place(l).item(items, Label::NONE).unwrap().label, l);
            assert_eq!(place(Label::NONE).item(items, l).unwrap().label, l);
        }
    }

    /// Nobody can ask for more room at once than a text can have.
    #[test]
    fn a_text_begins_with_little_room() {
        assert!(TextBuf::with_room(usize::MAX).text.capacity() <= 2 * limits::TEXT);
    }
}
