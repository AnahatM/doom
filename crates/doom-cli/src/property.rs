//! Values for tests that take parameters and for functions with contracts (SPEC.md section 2.5): the awkward
//! ones first, then random ones, and smaller ones when a test failed.
//!
//! A test gets them as a program gets anything from outside, so that they carry the labels of input.

use doom_syntax::{Module, Param, TypeExpr};
use serde_json::{json, Value};
use std::fmt;

/// How often a test runs unless `--runs` says something else.
pub(crate) const RUNS: u32 = 100;
/// How many smaller values are tried after a failure.
pub(crate) const TRIES: u32 = 500;
/// Longest text and list that is made.
const LONGEST: u64 = 40;

const INTS: [i64; 14] =
    [0, 1, -1, 2, 3, -2, 10, 100, 255, 65_536, -2_147_483_649, 4_294_967_296, i64::MAX, i64::MIN];
/// What programs trip over: nothing, blanks, quotes and brackets of other languages, ways out of a folder,
/// lines, letters of more than one byte, and characters that turn the direction of text around.
const TEXTS: [&str; 20] = [
    "",
    "a",
    " ",
    "0",
    "-1",
    "A b",
    "'",
    "\"",
    "\\",
    "' OR '1'='1",
    "<script>",
    "&amp;",
    "{x}",
    "%s%00",
    "../x",
    "a\nb",
    "\u{e9}",
    "\u{1f600}",
    "\u{202e}x",
    "\0",
];
/// How far each parameter goes in its list at a time. None divides the length of a list.
const STEPS: [usize; 6] = [1, 3, 11, 13, 17, 19];
const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCXYZ0123456789 _-.,:;/\\'\"<>&{}%=+#@!?()[]\n\t";

/// How deep structs, lists and options may stand in each other.
const DEEPEST: usize = 4;

/// What a parameter can be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kind {
    Int,
    Bool,
    Str,
    List(Box<Kind>),
    Option(Box<Kind>),
    /// The name as the parameter has it, and the fields.
    Struct(String, Vec<(String, Kind)>),
}

impl Kind {
    /// What `t` means in the module at this position, if values of it can be made.
    fn of(t: &TypeExpr, modules: &[Module], at: usize, depth: usize) -> Option<Kind> {
        let depth = depth.checked_sub(1)?;
        let inner = |of: &TypeExpr| Kind::of(of, modules, at, depth).map(Box::new);
        Some(match (t.name.as_str(), &t.arg) {
            ("Int", None) => Kind::Int,
            ("Bool", None) => Kind::Bool,
            ("Str", None) => Kind::Str,
            ("List", Some(of)) => Kind::List(inner(of)?),
            ("Option", Some(of)) => Kind::Option(inner(of)?),
            (name, None) => {
                let (at, short) = match name.split_once('.') {
                    Some((module, short)) => (modules.iter().position(|m| m.name == module)?, short),
                    None => (at, name),
                };
                let named =
                    |at: usize| Some((at, modules.get(at)?.structs.iter().find(|s| s.name == short)?));
                // Or in a module that this one passes on.
                let passed = || doom_check::passed_on(modules).get(at)?.iter().find_map(|at| named(*at));
                let (at, found) = named(at).or_else(passed)?;
                let field = |p: &Param| Some((p.name.clone(), Kind::of(&p.ty, modules, at, depth)?));
                Kind::Struct(name.into(), found.fields.iter().map(field).collect::<Option<_>>()?)
            }
            _ => return None,
        })
    }
}

/// As a program writes the type.
impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Kind::Int => f.write_str("Int"),
            Kind::Bool => f.write_str("Bool"),
            Kind::Str => f.write_str("Str"),
            Kind::List(of) => write!(f, "List[{of}]"),
            Kind::Option(of) => write!(f, "Option[{of}]"),
            Kind::Struct(name, _) => f.write_str(name),
        }
    }
}

/// A parameter of a test, or of a function with a contract.
#[derive(Debug, Clone)]
pub(crate) struct Wish {
    pub name: String,
    pub kind: Kind,
}

impl Wish {
    /// For a parameter of a test. `None` if it is no Int, Bool or Str and no list of these.
    pub fn new(p: &Param) -> Option<Wish> {
        let kind = Kind::of(&p.ty, &[], 0, 2)?;
        (!matches!(kind, Kind::Option(_))).then(|| Wish { name: p.name.clone(), kind })
    }

    /// For a parameter of a function in the module at this position, which can also have structs and options.
    pub fn within(p: &Param, modules: &[Module], at: usize) -> Option<Wish> {
        Some(Wish { name: p.name.clone(), kind: Kind::of(&p.ty, modules, at, DEEPEST)? })
    }

    /// Under which name the program reads the value. A text keeps the name of the parameter in it, because
    /// `password` from outside is a secret and `title` is not.
    pub fn input(&self, at: usize) -> String {
        match &self.kind {
            Kind::Str => format!("generated {at} {}", self.name),
            _ => format!("generated {at}"),
        }
    }

    /// The expression that reads the value.
    pub fn read(&self, at: usize) -> String {
        self.read_as(&self.input(at))
    }

    /// The expression that reads the value from the input with this name.
    pub fn read_as(&self, name: &str) -> String {
        let input = format!("input(\"{name}\")");
        match &self.kind {
            Kind::Int => format!("int({input})"),
            Kind::Bool => format!("({input} == \"true\")"),
            Kind::Str => input,
            _ => format!("json.parse[{}]({input})", self.kind),
        }
    }
}

/// How a value is written into the input.
pub(crate) fn typed(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), String::from)
}

/// A small generator of random numbers: the same seed gives the same tests on every computer. Nothing here
/// has to be unpredictable.
pub(crate) struct Dice(u64);

impl Dice {
    /// For one test, so that adding another test does not change its values.
    pub fn new(seed: u32, test: &str) -> Dice {
        let mix = |h: u64, b: u8| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        Dice(test.bytes().fold(0xcbf2_9ce4_8422_2325 ^ (u64::from(seed) << 17), mix))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    fn pick<T: Copy>(&mut self, all: &[T]) -> Option<T> {
        all.get(usize::try_from(self.below(all.len() as u64)).ok()?).copied()
    }

    /// The values for run number `run`. The first runs go through the awkward ones, and later ones grow.
    pub fn values(&mut self, wishes: &[Wish], run: u32) -> Vec<Value> {
        let size = 2 + u64::from(run).min(LONGEST - 2);
        wishes.iter().enumerate().map(|(i, w)| self.value(&w.kind, run, i, size)).collect()
    }

    /// Changes some parts of a value to what stands in the program, or to something beside it: most of what
    /// is possible is far from what a contract allows.
    pub fn nearer(&mut self, v: Value, numbers: &[i64], texts: &[String]) -> Value {
        match v {
            Value::Number(_) if self.below(4) > 0 => match self.pick(numbers) {
                Some(n) if self.below(2) == 0 => json!(n.saturating_add(self.below(3) as i64 - 1)),
                _ => json!(self.below(100)),
            },
            Value::String(old) if self.below(3) == 0 => {
                let at = usize::try_from(self.below(texts.len() as u64)).unwrap_or(0);
                json!(texts.get(at).unwrap_or(&old))
            }
            Value::Array(all) => all.into_iter().map(|v| self.nearer(v, numbers, texts)).collect(),
            Value::Object(all) => {
                let near = |(name, v)| (name, self.nearer(v, numbers, texts));
                Value::Object(all.into_iter().map(near).collect())
            }
            other => other,
        }
    }

    fn value(&mut self, kind: &Kind, run: u32, at: usize, size: u64) -> Value {
        // Each parameter goes through its list at another pace, so that they do not always meet in pairs.
        let turn =
            usize::try_from(run).unwrap_or(0).wrapping_mul(STEPS.get(at % STEPS.len()).copied().unwrap_or(1));
        let early = run < 24;
        match kind {
            Kind::Int if early => json!(INTS.get(turn % INTS.len())),
            Kind::Str if early => json!(TEXTS.get(turn % TEXTS.len())),
            Kind::Bool if early => json!(turn % 2 == 1),
            Kind::Int | Kind::Bool | Kind::Str => self.item(kind, size),
            Kind::List(_) if run == 0 => json!([]),
            Kind::List(item) => {
                let len = self.below(size.min(u64::from(run) + 1) + 1);
                (0..len).map(|_| self.item(item, 8)).collect()
            }
            Kind::Option(_) if turn % 3 == 0 => Value::Null,
            Kind::Option(of) => self.value(of, run, at, size),
            Kind::Struct(_, fields) => {
                let field = |(i, (name, kind)): (usize, &(String, Kind))| {
                    (name.clone(), self.value(kind, run, at + i, size))
                };
                Value::Object(fields.iter().enumerate().map(field).collect())
            }
        }
    }

    fn item(&mut self, item: &Kind, size: u64) -> Value {
        let awkward = self.below(6) == 0;
        match item {
            Kind::Bool => json!(self.below(2) == 1),
            Kind::Int if awkward => json!(self.pick(&INTS)),
            // As many small numbers as large ones.
            Kind::Int => {
                let bits = 1 + self.below(63);
                let n = (self.next() >> (64 - bits)) as i64;
                json!(if self.below(2) == 0 { n } else { -n })
            }
            Kind::Str if awkward => json!(self.pick(&TEXTS)),
            Kind::Str => {
                let len = self.below(size + 1);
                let letter = |d: &mut Dice| match d.below(12) {
                    0 => d.pick(&['\u{e9}', '\u{df}', '\u{3b1}', '\u{4e2d}', '\u{1f600}']).unwrap_or('a'),
                    _ => d.pick(LETTERS).map_or('a', char::from),
                };
                json!((0..len).map(|_| letter(self)).collect::<String>())
            }
            Kind::List(item) => {
                let len = self.below(4);
                (0..len).map(|_| self.item(item, size)).collect()
            }
            Kind::Option(_) if awkward => Value::Null,
            Kind::Option(of) => self.item(of, size),
            Kind::Struct(_, fields) => Value::Object(
                fields.iter().map(|(name, kind)| (name.clone(), self.item(kind, size))).collect(),
            ),
        }
    }
}

/// Values that are a little simpler than this one, the simplest first.
pub(crate) fn smaller(v: &Value) -> Vec<Value> {
    match v {
        Value::Bool(true) => vec![json!(false)],
        Value::Number(n) => {
            let n = n.as_i64().unwrap_or(0);
            // Towards zero in ever smaller steps, and from below to above.
            let mut out: Vec<i64> = if n == 0 { Vec::new() } else { vec![0] };
            out.extend((n < 0).then(|| n.checked_neg()).flatten());
            let mut step = n / 2;
            while step != 0 {
                out.push(n - step);
                step /= 2;
            }
            out.dedup();
            out.into_iter().filter(|m| *m != n).map(|m| json!(m)).collect()
        }
        Value::String(s) => {
            let all: Vec<char> = s.chars().collect();
            let mut out: Vec<Value> =
                shorter(&all).into_iter().map(|c| json!(String::from_iter(c))).collect();
            for (i, c) in all.iter().enumerate().filter(|(_, c)| **c != 'a') {
                let plain = if c.is_ascii_digit() && *c != '0' { '0' } else { 'a' };
                let changed = all.iter().enumerate().map(|(j, old)| if i == j { plain } else { *old });
                out.push(json!(changed.collect::<String>()));
            }
            out
        }
        Value::Array(all) => {
            let mut out: Vec<Value> = shorter(all).into_iter().map(Value::Array).collect();
            for (i, item) in all.iter().enumerate() {
                out.extend(smaller(item).into_iter().map(|less| {
                    let mut changed = all.clone();
                    changed.splice(i..=i, [less]);
                    Value::Array(changed)
                }));
            }
            out
        }
        // A field stays, and `null` is for those that are options. Other types do not take it.
        Value::Object(all) => {
            let mut out = Vec::new();
            for (name, field) in all.iter().filter(|(_, field)| !field.is_null()) {
                out.extend([Value::Null].into_iter().chain(smaller(field)).map(|less| {
                    let mut changed = all.clone();
                    changed.insert(name.clone(), less);
                    Value::Object(changed)
                }));
            }
            out
        }
        _ => Vec::new(),
    }
}

/// The same without some of its parts: without all, one half, then one part each.
fn shorter<T: Clone>(all: &[T]) -> Vec<Vec<T>> {
    let (first, last) = all.split_at(all.len() / 2);
    let mut out = Vec::new();
    if !all.is_empty() {
        out.push(Vec::new());
    }
    if all.len() > 2 {
        out.extend([first.to_vec(), last.to_vec()]);
    }
    if all.len() > 1 {
        let without =
            |i: usize| all.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, x)| x.clone()).collect();
        out.extend((0..all.len()).map(without));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_repeats_its_values_and_every_kind_varies() {
        let kinds = [
            Kind::Int,
            Kind::Bool,
            Kind::Str,
            Kind::List(Kind::Int.into()),
            Kind::List(Kind::Str.into()),
            Kind::Struct("A".into(), vec![("n".into(), Kind::Option(Kind::Int.into()))]),
        ];
        let wishes: Vec<Wish> = kinds.map(|kind| Wish { name: "x".into(), kind }).into();
        let all = |seed| {
            let mut dice = Dice::new(seed, "test_a");
            (0..200).map(|run| dice.values(&wishes, run)).collect::<Vec<_>>()
        };
        assert_eq!(all(7), all(7));
        assert_ne!(all(7), all(8));
        for i in 0..wishes.len() {
            let different: std::collections::HashSet<String> =
                all(7).iter().map(|v| v[i].to_string()).collect();
            assert!(different.len() >= if i == 1 { 2 } else { 60 }, "{:?} {}", wishes[i], different.len());
        }
    }

    #[test]
    fn what_is_smaller_never_goes_in_a_circle() {
        for start in [
            json!(-5),
            json!("aB9\u{e9}"),
            json!([3, -4, 9]),
            json!(["xy", ""]),
            json!(true),
            json!({ "a": 3, "b": ["c"] }),
        ] {
            // The first candidate each time, and the last: both paths have to end.
            assert_eq!(smaller(&json!(i64::MIN)).first(), Some(&json!(0)));
            for last in [false, true] {
                let mut now = start.clone();
                for step in 0.. {
                    assert!(step < 10_000, "{start}");
                    let all = smaller(&now);
                    assert!(!all.contains(&now), "{now}");
                    match if last { all.last() } else { all.first() } {
                        Some(next) => now = next.clone(),
                        None => break,
                    }
                }
            }
        }
    }
}
