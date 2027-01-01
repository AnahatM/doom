//! Random programs, followed by the prover and run by [`Play`]. Nothing that is proved may go wrong, and what
//! is always broken may never go well.
//!
//! `DOOM_PROVE_ROUNDS` and `DOOM_PROVE_SEED` say how many programs, and from which one on.

use super::{Found, Key, Kind, Proof};
use crate::play::{Play, Stop, Value};
use crate::scope::{self, Scope};
use crate::types::Facts;
use crate::{contracts, named, routes, types, Report};
use doom_code::{Cap, Manifest};
use std::collections::{BTreeMap, BTreeSet};

/// What the random functions use beside their own values.
const HELPERS: &str = "enum E { One, Two(Int, Int), Three(Int), Row(R), Many(List[Int]) }
enum Tag { On, Off }
const TOP = 9223372036854775807
const LOW = -9223372036854775807
const TWO = 2
";
const FUNCTIONS: &str = "fn small(a: Int) -> Option[Int] { if a > 2 { return none } return some(a) }
fn big(a: Int) -> Int ensures result >= 0 { let b = a * a return b }
fn deep(a: Int) -> Int { let b = big(a) % 7 return b }
fn near(a: Int) -> Bool requires a > 0 { return 100 / a < 50 }
fn half(a: Int) -> Int ensures result * 2 == a { let b = a / 2 return b }
fn last(a: Int) -> Int ensures result >= 0 { let b = a % 10 return b }
fn item(l: List[Int], a: Int) -> Int { let b = l[a] return b }
fn read(t: Str) -> Int { return int(t) }
fn many(t: Str, a: Int) -> Int { let b = text.repeat(t, a) return len(b) }
fn made(a: Int) -> E { return if a > 2 { E.Two(a, 1) } else { if a == 0 { E.One } else { E.Three(a) } } }
";

struct Dice(u64);

/// The variables at a place of a program.
#[derive(Clone, Default)]
struct Vars {
    ints: Vec<String>,
    lists: Vec<String>,
    structs: Vec<String>,
    /// Lists of structs.
    rows: Vec<String>,
    texts: Vec<String>,
    /// Counters of loops around it, which only the loop itself changes.
    fixed: Vec<String>,
    /// Values of `enum E`.
    enums: Vec<String>,
    calls: bool,
    /// Whether a loop is around it.
    inside: bool,
}

impl Dice {
    fn roll(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }

    fn pick<'t>(&mut self, from: &[&'t str]) -> &'t str {
        from.get(self.roll(from.len() as u64) as usize).copied().unwrap_or_default()
    }

    fn one(&mut self, from: &[String]) -> String {
        from.get(self.roll(from.len() as u64) as usize).cloned().unwrap()
    }

    fn name(&mut self, v: &Vars) -> String {
        let at = self.roll((v.ints.len() + v.fixed.len()) as u64) as usize;
        v.ints.iter().chain(&v.fixed).nth(at).cloned().unwrap()
    }

    fn int(&mut self, deep: u64, v: &Vars) -> String {
        let less = deep.saturating_sub(1);
        match self.roll(if deep == 0 { 6 } else { 33 }) {
            0 | 1 => self.name(v),
            2 | 3 => self.roll(6).to_string(),
            4 => self.pick(&["9223372036854775807", "4611686018427387904", "1000000", "100", "3"]).into(),
            5 if !v.lists.is_empty() => {
                let of = if self.roll(3) == 0 { self.text(v) } else { self.one(&v.lists) };
                format!("len({of})")
            }
            5 => self.roll(3).to_string(),
            6 | 7 => format!("({} + {})", self.int(less, v), self.int(less, v)),
            8 => format!("({} - {})", self.int(less, v), self.int(less, v)),
            9 | 10 => format!("({} * {})", self.int(less, v), self.int(less, v)),
            11 => format!("({} / {})", self.int(less, v), self.int(less, v)),
            12 => format!("({} % {})", self.int(less, v), self.int(less, v)),
            13 if v.calls => {
                let (a, b, l, t) = (self.int(less, v), self.int(less, v), self.list(1, v), self.text(v));
                format!("g({a}, {b}, {l}, {t}, {}, {})", self.rows(v), self.variant(1, v))
            }
            13 => format!("(-{})", self.name(v)),
            14 if !v.rows.is_empty() && self.roll(2) == 0 => {
                format!("{}[{}].{}", self.one(&v.rows), self.int(0, v), self.pick(&["x", "y"]))
            }
            14 if !v.structs.is_empty() => format!("{}.{}", self.one(&v.structs), self.pick(&["x", "y"])),
            15 => format!("[{}, 2, {}][{}]", self.name(v), self.name(v), self.int(less, v)),
            16 => format!("match {} {{ some(o) => o, none => {} }}", self.option(v), self.roll(4)),
            20 | 21 => {
                let (test, a, b) = (self.test(0, v), self.int(less, v), self.int(less, v));
                format!("(if {test} {{ {a} }} else {{ {b} }})")
            }
            22 | 23 => format!("({} ?? {})", self.option(v), self.int(less, v)),
            24 | 25 => {
                let value = self.variant(less, v);
                let arms = self.arms(v, ", ", |d, v| d.int(less, v));
                format!("(match ({value}) {{ {arms} }})")
            }
            26 => format!("len({})", self.made(less, v)),
            27 => {
                let at = if self.roll(2) == 0 { self.roll(3).to_string() } else { self.int(less, v) };
                format!("{}[{at}]", self.made(less, v))
            }
            28 => self.pick(&["TOP", "LOW", "TWO", "TWO"]).into(),
            29 => self.library(v),
            30..=32 => self.helper(v),
            _ => format!("{}[{}]", self.list(less, v), self.int(less, v)),
        }
    }

    /// A call of a function that can stop the program, or never does.
    fn helper(&mut self, v: &Vars) -> String {
        match self.roll(8) {
            0 if !v.lists.is_empty() => format!("item({}, {})", self.one(&v.lists), self.int(0, v)),
            1 if !v.texts.is_empty() => format!("read({})", self.text(v)),
            2 if !v.texts.is_empty() => format!("many({}, {})", self.text(v), self.name(v)),
            3 => format!("last({})", self.int(1, v)),
            _ => format!("{}({})", self.pick(&["big", "deep", "half", "last"]), self.name(v)),
        }
    }

    /// A number from one of the later functions on texts, lists and dates.
    fn library(&mut self, v: &Vars) -> String {
        let n = self.name(v);
        match self.roll(8) {
            0 => format!("list.sum({})", self.list(1, v)),
            1 => format!("({} ?? {n})", self.pick(&["list.min([])", "list.max([1, 2])"])),
            2 => format!("len(list.unique({}))", self.list(1, v)),
            3 => format!("text.count({}, \"a\")", self.text(v)),
            4 => format!(
                "len(text.pad{}({}, {n}, \".\"))",
                self.one(&["".into(), "_end".into()]),
                self.text(v)
            ),
            5 => format!("time.parts({n}).{}", self.pick(&["year", "month", "day", "weekday"])),
            6 => format!("len(Tag.name({}))", self.pick(&["Tag.On", "Tag.Off"])),
            _ => format!("len(text.lines({}))", self.text(v)),
        }
    }

    /// `[value for item in list]`, often with a condition.
    fn made(&mut self, deep: u64, v: &Vars) -> String {
        let less = deep.saturating_sub(1);
        let item = format!("k{}", v.fixed.len());
        let mut inner = v.clone();
        inner.fixed.push(item.clone());
        if !v.rows.is_empty() && self.roll(4) == 0 {
            let cond = if self.roll(2) == 0 {
                format!(" if {item}.{} >= {}", self.pick(&["x", "y"]), self.name(v))
            } else {
                String::new()
            };
            return format!("[{item}.{} for {item} in {}{cond}]", self.pick(&["x", "y"]), self.rows(v));
        }
        if self.roll(4) == 0 {
            // Its items are known, but not which of them are left.
            let [a, b, c, n] = [4; 4].map(|n| self.roll(n));
            let op = self.pick(&["<", ">=", "!="]);
            return format!("[{item} for {item} in [{a}, {b}, {c}] if {item} {op} {n}]");
        }
        let over = if deep > 0 && self.roll(4) == 0 { self.made(less, v) } else { self.list(less, v) };
        let value = self.int(deep.min(1), &inner);
        let cond = if self.roll(2) == 0 { format!(" if {}", self.test(0, &inner)) } else { String::new() };
        format!("[{value} for {item} in {over}{cond}]")
    }

    fn variant(&mut self, deep: u64, v: &Vars) -> String {
        match self.roll(9) {
            0..=2 if !v.enums.is_empty() => self.one(&v.enums),
            3 => "E.One".into(),
            4 => format!("E.Two({}, {})", self.int(deep, v), self.name(v)),
            5 => format!("E.Row({})", self.structure(v)),
            6 => format!("E.Many({})", self.list(deep, v)),
            7 => format!("made({})", self.int(deep, v)),
            _ => format!("E.Three({})", self.int(deep, v)),
        }
    }

    /// The arms of a `match` on such a value, in any order, each with what `f` makes of the names there.
    fn arms(&mut self, v: &Vars, between: &str, mut f: impl FnMut(&mut Self, &Vars) -> String) -> String {
        let at = v.fixed.len() + v.structs.len() + v.lists.len();
        let (one, two) = (format!("y{at}"), format!("z{at}"));
        let mut arms = Vec::new();
        for variant in ["One", "Two", "Three", "Row", "Many"] {
            let mut own = v.clone();
            let head = match variant {
                "Two" => {
                    own.fixed.extend([one.clone(), two.clone()]);
                    format!("Two({one}, {two})")
                }
                "Three" => {
                    own.fixed.push(one.clone());
                    format!("Three({one})")
                }
                "Row" => {
                    own.structs.push(one.clone());
                    format!("Row({one})")
                }
                "Many" => {
                    own.lists.push(one.clone());
                    format!("Many({one})")
                }
                other => other.into(),
            };
            arms.push(format!("{head} => {}", f(self, &own)));
        }
        let first = self.roll(5) as usize;
        arms.rotate_left(first);
        arms.join(between)
    }

    fn rows(&mut self, v: &Vars) -> String {
        match self.roll(5) {
            4 => {
                let item = format!("k{}", v.fixed.len());
                let mut inner = v.clone();
                inner.fixed.push(item.clone());
                format!("[{} for {item} in {}]", self.structure(&inner), self.list(0, v))
            }
            0 if !v.rows.is_empty() => format!("push({}, {})", self.one(&v.rows), self.structure(v)),
            1 if !v.rows.is_empty() => format!("list.reverse({})", self.one(&v.rows)),
            2 | 3 if !v.rows.is_empty() => self.one(&v.rows),
            _ => format!("[{}]", self.structure(v)),
        }
    }

    fn text(&mut self, v: &Vars) -> String {
        match self.roll(8) {
            6 if !v.structs.is_empty() => format!("\"{{{}.x}}a{{{}}}\"", self.one(&v.structs), self.name(v)),
            0..=2 if !v.texts.is_empty() => self.one(&v.texts),
            3 if !v.texts.is_empty() => {
                let t = self.one(&v.texts);
                format!("text.slice({t}, 0, {})", self.pick(&["1", "0", "2"]))
            }
            4 if !v.texts.is_empty() => format!("text.trim({} + \" \")", self.one(&v.texts)),
            _ => self.pick(&["\"\"", "\"a\"", "\"b\"", "\"ab\"", "\"xyab\""]).into(),
        }
    }

    fn option(&mut self, v: &Vars) -> String {
        let text = self.pick(&["\"\"", "\"a\"", "\"ab\""]);
        match self.roll(9) {
            0 => format!("some({})", self.name(v)),
            2 | 3 => format!("small({})", self.name(v)),
            4 => format!("list.{}({})", self.pick(&["min", "max"]), self.list(0, v)),
            5 => format!("list.index({}, {})", self.list(0, v), self.name(v)),
            1 if !v.texts.is_empty() => format!("text.find({}, {text})", self.one(&v.texts)),
            1 => format!("text.find(\"{{{}}}ab\", {text})", self.name(v)),
            _ => "text.find(\"xyab\", \"ab\")".into(),
        }
    }

    fn list(&mut self, deep: u64, v: &Vars) -> String {
        let less = deep.saturating_sub(1);
        match self.roll(if deep == 0 { 4 } else { 13 }) {
            0..=2 if !v.lists.is_empty() => self.one(&v.lists),
            0..=3 => format!("[{}, {}]", self.name(v), self.roll(4)),
            4 => format!("push({}, {})", self.list(less, v), self.int(less, v)),
            5 | 6 => {
                let l = self.list(less, v);
                let from = self.pick(&["0", "0", "1"]).to_string();
                let from = if self.roll(3) == 0 { self.name(v) } else { from };
                let to = if self.roll(2) == 0 { format!("len({l})") } else { self.name(v) };
                format!("list.slice({l}, {from}, {to})")
            }
            7 => format!("list.reverse({})", self.list(less, v)),
            8 => format!("list.sort({})", self.list(less, v)),
            10 | 11 => self.made(less, v),
            12 => format!("list.unique({})", self.list(less, v)),
            13 => format!("list.join({}, {})", self.list(less, v), self.list(less, v)),
            _ => format!("list.range({}, {})", self.int(0, v), self.int(0, v)),
        }
    }

    fn test(&mut self, deep: u64, v: &Vars) -> String {
        let less = deep.saturating_sub(1);
        if deep > 0 && self.roll(3) == 0 {
            let op = self.pick(&["&&", "||"]);
            return format!("({} {op} {})", self.test(less, v), self.test(less, v));
        }
        if self.roll(5) == 0 {
            return self.each(less, v);
        }
        if self.roll(12) == 0 {
            // Often every call but one is right.
            let given = if self.roll(3) == 0 { self.name(v) } else { (1 + self.roll(5)).to_string() };
            return format!("near({given})");
        }
        if self.roll(20) == 0 {
            // Always true, if it comes to an end.
            let called = self.helper(v);
            return format!("({called} == {called})");
        }
        if !v.structs.is_empty() && self.roll(12) == 0 {
            return format!("({} == {})", self.one(&v.structs), self.structure(v));
        }
        if self.roll(8) == 0 {
            let op = self.pick(&["==", "!="]);
            return match self.roll(6) {
                4 => format!("({} {op} {})", self.variant(0, v), self.variant(0, v)),
                5 => format!("(Tag.parse({}) {op} some(Tag.On))", self.text(v)),
                0 => format!("list.contains([\"a\", \"b\", \"xy\"], {})", self.text(v)),
                1 => format!("list.contains({}, {})", self.list(less, v), self.int(0, v)),
                2 => format!("({} {op} {})", self.option(v), self.option(v)),
                _ => format!("({} {op} {})", self.text(v), self.text(v)),
            };
        }
        let op = self.pick(&["<", "<=", ">", ">=", "==", "!="]);
        let not = self.pick(&["", "", "", "!"]);
        format!("{not}({} {op} {})", self.int(deep.min(1), v), self.int(deep.min(1), v))
    }

    /// A statement about the items of a list. The name of the item is new, because it may not hide another.
    fn each(&mut self, deep: u64, v: &Vars) -> String {
        let item = format!("q{}", v.fixed.len());
        let mut inner = v.clone();
        inner.fixed.push(item.clone());
        let word = self.pick(&["all", "all", "any"]);
        if !v.rows.is_empty() && self.roll(4) == 0 {
            let (over, op) = (self.rows(v), self.pick(&["<", "<=", ">=", "=="]));
            let (x, y) = (self.pick(&["x", "y"]), self.int(0, v));
            return format!("({word} {item} in {over}: {item}.{x} {op} {y})");
        }
        let over = self.list(deep.min(1), v);
        let cond = match self.roll(4) {
            0 => format!("{item} >= {}", self.name(v)),
            1 => format!("{item} >= 0 && {item} < {}", self.name(v)),
            2 if !v.lists.is_empty() => format!("{}[{item}] >= {}", self.one(&v.lists), self.name(v)),
            _ => self.test(deep.min(1), &inner),
        };
        format!("({word} {item} in {over}: {cond})")
    }

    fn structure(&mut self, v: &Vars) -> String {
        if !v.texts.is_empty() && self.roll(6) == 0 {
            format!(
                "(json.read[R]({}) ?? R {{ x: {}, y: {} }})",
                self.text(v),
                self.roll(4),
                4 + self.roll(9)
            )
        } else if v.structs.is_empty() || self.roll(3) > 0 {
            format!("R {{ x: {}, y: {} }}", self.int(1, v), self.int(1, v))
        } else {
            let field = self.pick(&["x", "y"]);
            format!("{} with {{ {field}: {} }}", self.one(&v.structs), self.int(1, v))
        }
    }

    /// A condition that stands twice, the first time behind an `if` that knows more. Often it is about an item of
    /// a list that was made from others, near to its end.
    fn twice(&mut self, level: usize, v: &Vars) -> String {
        if self.roll(3) == 0 {
            let (test, cond) = (self.test(1, v), self.test(1, v));
            return format!("if {test} {{\ncheck {cond}\n}}\ncheck {cond}\n");
        }
        let (z, i, n) = (format!("s{level}"), self.name(v), self.name(v));
        let from = self.pick(&["0", "0", "1"]).to_string();
        let last = self.pick(&["100", "0", "7"]);
        let mut list = format!("push(list.range({from}, {n}), {last})");
        for _ in 0..=self.roll(2) {
            list = match self.roll(8) {
                0 | 1 => format!("[k9 for k9 in {list}]"),
                2 => format!("[k9 + 1 for k9 in {list}]"),
                3 => format!("list.reverse({list})"),
                4 => format!("list.slice({list}, 0, len({list}))"),
                5 | 6 => format!("list.sort({list})"),
                _ => format!("push({list}, {})", self.roll(4)),
            };
        }
        let more = match self.roll(5) {
            4 => format!("{n} <= {from}"),
            0 => format!("{i} < {n}"),
            1 => format!("{i} < {n} - 1"),
            2 => format!("{i} == {n}"),
            _ => self.test(1, v),
        };
        let (op, by) = (self.pick(&["==", "==", ">=", "<"]), self.pick(&["", " + 1", " + 2"]));
        let to = match self.roll(6) {
            0 => &n,
            1 | 2 => last,
            _ => &i,
        };
        let cond = format!("check {z}[{i}] {op} {to}{by}\n");
        format!("let {z} = {list}\nif {i} >= 0 && {i} < len({z}) {{\nif {more} {{\n{cond}}}\n{cond}}}\n")
    }

    /// Something that often holds whenever a round of a loop begins.
    fn invariant(&mut self, count: &str, v: &Vars) -> String {
        let name = self.name(v);
        let small = self.roll(4);
        match self.roll(8) {
            0 => format!("{name} >= 0"),
            1 => format!("{name} <= {count} * {small}"),
            2 => format!("{name} == {count} * {}", self.name(v)),
            3 if !v.lists.is_empty() => {
                let l = self.one(&v.lists);
                format!("len({l}) == {count}")
            }
            4 if !v.lists.is_empty() => {
                let (l, item) = (self.one(&v.lists), format!("w{}", v.fixed.len()));
                format!("all {item} in list.slice({l}, 0, {count}): {item} <= {name}")
            }
            5 if !v.lists.is_empty() => {
                let (l, item) = (self.one(&v.lists), format!("w{}", v.fixed.len()));
                format!("all {item} in {l}: {item} >= {small}")
            }
            6 => self.test(1, v),
            _ => format!("{name} - {count} <= {small}"),
        }
    }

    fn invariants(&mut self, count: &str, v: &Vars) -> String {
        (0..self.roll(3)).map(|_| format!("invariant {}\n", self.invariant(count, v))).collect()
    }

    fn block(&mut self, deep: u64, v: &mut Vars) -> String {
        let mut out = String::new();
        for _ in 0..=self.roll(3) {
            out += &self.stmt(deep, v);
            if self.roll(if v.inside { 4 } else { 8 }) == 0 {
                out += &format!("if {} {{\n{}\n}}\n", self.test(1, v), self.exit(v));
            }
        }
        out
    }

    /// A way out of a block.
    fn exit(&mut self, v: &Vars) -> String {
        match self.roll(if v.inside { 5 } else { 1 }) {
            0 => format!("return {}", self.int(1, v)),
            1 | 2 => "continue".into(),
            _ => "break".into(),
        }
    }

    fn stmt(&mut self, deep: u64, v: &mut Vars) -> String {
        let (changed, less) = (self.one(&v.ints), deep.saturating_sub(1));
        let level = v.fixed.len() + v.texts.len() + v.structs.len() + v.lists.len();
        let looped = Vars { inside: true, ..v.clone() };
        match self.roll(if deep == 0 { 11 } else { 21 }) {
            8 => {
                let (option, exit) = (self.option(v), self.exit(v));
                format!("let {changed} = {option} else {{\n{changed} = {}\n{exit}\n}}\n", self.int(1, v))
            }
            9 => format!("w = {}\n", self.variant(1, v)),
            10 | 19 => self.twice(level, v),
            11 => {
                let value = self.variant(1, v);
                let arms = self.arms(v, "\n", |d, v| format!("{{\n{}}}", d.block(less, &mut v.clone())));
                format!("match ({value}) {{\n{arms}\n}}\n")
            }
            0 | 1 => format!("{changed} = {}\n", self.int(2, v)),
            2 => format!("{changed} = {changed} + {}\n", self.int(1, v)),
            3 => format!("{changed} = {changed} {} {}\n", self.pick(&["+", "-", "*"]), self.roll(4)),
            4 => format!("check {}\n", self.test(1, v)),
            5 | 6 if !v.lists.is_empty() => {
                // Others have their names from a `match`, and nothing may change them.
                let l = self.pick(&["l", "m"]);
                if self.roll(2) == 0 {
                    format!("{l} = push({l}, {})\n", self.int(1, v))
                } else {
                    format!("{l} = {}\n", self.list(2, v))
                }
            }
            7 if !v.rows.is_empty() && self.roll(3) == 0 => format!("p = {}\n", self.rows(v)),
            7 if v.structs.iter().any(|s| s == "r") => format!("r = {}\n", self.structure(v)),
            5 if !v.texts.is_empty() => format!("u = {}\n", self.text(v)),
            5..=7 => format!("{changed} = {}\n", self.int(1, v)),
            12 | 13 => {
                let test = self.test(1, v);
                let (then, other) = (self.block(less, &mut v.clone()), self.block(less, &mut v.clone()));
                format!("if {test} {{\n{then}}} else {{\n{other}}}\n")
            }
            14 => {
                let test = self.test(1, v);
                let count = self.name(v);
                let kept = self.invariants(&count, v);
                let ends =
                    if self.roll(2) == 0 { format!("decreases {}\n", self.int(1, v)) } else { String::new() };
                format!("while {test}\n{kept}{ends}{{\n{}}}\n", self.block(less, &mut looped.clone()))
            }
            15 | 16 => {
                // A loop as people write it, with a counter that nothing else changes.
                let i = format!("i{level}");
                let most = if v.lists.is_empty() || self.roll(3) == 0 {
                    self.name(v)
                } else {
                    format!("len({})", self.one(&v.lists))
                };
                let step = 1 + self.roll(2);
                let (start, op) = (self.roll(2), self.pick(&["<", "<=", "!="]));
                let mut inner = looped;
                inner.fixed.push(i.clone());
                let kept = self.invariants(&i, v);
                let ends =
                    if self.roll(2) == 0 { format!("decreases {most} - {i}\n") } else { String::new() };
                let mut body = self.block(less, &mut inner);
                if self.roll(2) == 0 {
                    body += &format!("if {} {{\n{}\n}}\n", self.test(1, &inner), self.exit(&inner));
                }
                // What is only so if the loop ended by itself, and what is so in any case.
                let after = match self.roll(5) {
                    0 => format!("check {i} >= {most}\n"),
                    1 => format!("check {i} >= {start}\n"),
                    2 if !v.lists.is_empty() => format!("{} = {}[{i}]\n", v.ints[0], self.one(&v.lists)),
                    _ => String::new(),
                };
                format!("let {i} = {start}\nwhile {i} {op} {most}\n{kept}{ends}{{\n{body}{i} = {i} + {step}\n}}\n{after}")
            }
            17 => {
                // Something is counted, but not in every round.
                let (n, x) = (format!("n{level}"), format!("x{level}"));
                let mut inner = looped;
                inner.fixed.push(x.clone());
                let (test, by) = (self.test(1, &inner), self.roll(3));
                let other = match self.roll(4) {
                    0 | 1 => format!(" else {{\n{n} = {n} - {}\n}}", self.roll(3)),
                    2 => format!(" else {{\n{}\n}}", self.pick(&["break", "continue"])),
                    _ => String::new(),
                };
                let over = self.list(1, v);
                let most = self.roll(9);
                format!("let {n} = 0\nfor {x} in {over} {{\nif {test} {{\n{n} = {n} + {by}\n}}{other}\n}}\ncheck {n} <= {most} && {n} >= 0\n")
            }
            _ if !v.rows.is_empty() && self.roll(3) == 0 => {
                let x = format!("x{level}");
                let (over, kept) = (self.rows(v), self.invariants("done", v));
                let inner = Vars { fixed: [v.fixed.clone(), vec![x.clone()]].concat(), ..looped };
                // Only here it is known to be a struct, and nothing may change it.
                let mut item = Vars { structs: vec![x.clone()], ..v.clone() };
                item.fixed.push("c".into());
                let (used, test) = (self.pick(&["x", "y"]), self.test(1, &item));
                let body = self
                    .block(less, &mut Vars { fixed: [v.fixed.clone(), vec!["c".into()]].concat(), ..inner });
                format!("for {x} in {over}\n{kept}{{\nc = c + {x}.{used} % 100\ncheck {test}\n{body}}}\n")
            }
            _ if !v.texts.is_empty() && self.roll(4) == 0 => {
                let x = format!("x{level}");
                let kept = self.invariants("done", v);
                let mut inner = looped;
                inner.texts.push(x.clone());
                let body = self.block(less, &mut inner);
                format!("for {x} in [\"a\", \"b\", \"xy\"]\n{kept}{{\nu = {x}\n{body}}}\n")
            }
            _ => {
                let x = format!("x{level}");
                let over = self.list(1, v);
                let kept = self.invariants("done", v);
                let mut inner = looped;
                inner.fixed.push(x.clone());
                format!("for {x} in {over}\n{kept}{{\n{}}}\n", self.block(less, &mut inner))
            }
        }
    }

    fn function(&mut self, name: &str, calls: bool) -> String {
        let own = |names: &[&str]| names.iter().map(|n| (*n).to_string()).collect::<Vec<_>>();
        let mut v = Vars { ints: own(&["a", "b"]), lists: own(&["l"]), ..Default::default() };
        v.texts = own(&["t"]);
        v.rows = own(&["p"]);
        v.enums = own(&["e"]);
        let mut out = format!("fn {name}(a: Int, b: Int, l: List[Int], t: Str, p: List[R], e: E) -> Int\n");
        for _ in 0..self.roll(3) {
            out += &format!("requires {}\n", self.test(1, &v));
        }
        let mut after = v.clone();
        after.ints.extend(own(&["result", "result", "result"]));
        for _ in 0..self.roll(3) {
            out += &format!("ensures {}\n", self.test(1, &after));
        }
        v.calls = calls;
        out += &format!(
            "{{\nlet c = {}\nlet m = {}\nlet u = {}\nlet w = {}\n",
            self.int(1, &v),
            self.list(1, &v),
            self.text(&v),
            self.variant(1, &v)
        );
        v.enums.push("w".into());
        v.texts.push("u".into());
        v.ints.push("c".into());
        v.lists.push("m".into());
        out += &format!("let r = {}\n", self.structure(&v));
        v.structs.push("r".into());
        out + &format!("{}return {}\n}}\n", self.block(2, &mut v), self.int(2, &v))
    }

    fn program(&mut self) -> String {
        let fields = Vars { ints: vec!["x".into(), "y".into()], ..Default::default() };
        let mut keeps = String::new();
        for _ in 0..self.roll(3) {
            keeps += &format!(
                " keeps {}",
                match self.roll(5) {
                    0 | 1 => self.test(1, &fields),
                    2 => "near(x)".into(),
                    _ => "x <= y".into(),
                }
            );
        }
        let (g, f) = (self.function("g", false), self.function("f", true));
        // Sometimes a visitor sends such values.
        let (head, take) = if self.roll(2) == 0 {
            let held = self.pick(&["near(r.x)", "near(n)", "n >= 0", "big(n) >= 0", "last(r.y) < 10"]);
            (
                "needs http.serve(\"8080\")\nroute POST \"/\" public json => take\n",
                format!(
                    "struct S {{ r: R, n: Int }} keeps {held}\n\
                     fn take(req: Request, s: S) -> Html {{ return html(\"\") }}\n"
                ),
            )
        } else {
            ("", String::new())
        };
        format!(
            "module t\n{head}struct R {{ x: Int, y: Int }}{keeps}\n{HELPERS}{g}{f}{FUNCTIONS}{take}fn main() {{}}\n"
        )
    }

    fn number(&mut self) -> i64 {
        const NUMBERS: [i64; 13] = [i64::MIN, -100, -3, -2, -1, 0, 1, 2, 3, 7, 100, i64::MAX - 1, i64::MAX];
        if self.roll(3) == 0 {
            self.roll(6) as i64
        } else {
            NUMBERS[self.roll(13) as usize]
        }
    }

    /// Values that a caller can have: every struct keeps its promise.
    fn arguments(&mut self, play: &mut Play, of: usize) -> [Value; 6] {
        let mut rows = Vec::new();
        for _ in 0..self.roll(4) {
            let row = Value::Struct(of, vec![Value::Int(self.number()), Value::Int(self.number())].into());
            play.fuel = 1_000;
            if play.broken(&row) == Ok(None) {
                rows.push(row);
            }
        }
        let list = (0..self.roll(5)).map(|_| Value::Int(self.number())).collect::<Vec<_>>();
        let held = [Value::Int(self.number()), Value::Int(self.number())];
        let list = Value::List(list.into());
        let of_e = |tag: usize, held: Vec<Value>| Value::Enum(0, tag, held.into());
        let [one, two] = held;
        let variant = match (self.roll(5), rows.first()) {
            (0, _) => of_e(1, vec![one, two]),
            (1, _) => of_e(2, vec![one]),
            (2, Some(row)) => of_e(3, vec![row.clone()]),
            (3, _) => of_e(4, vec![list.clone()]),
            _ => of_e(0, Vec::new()),
        };
        let text = self.pick(&["", "a", "b", "ab", "xy", "xyab", " a "]);
        [
            Value::Int(self.number()),
            Value::Int(self.number()),
            list,
            Value::Str(text.into()),
            Value::List(rows.into()),
            variant,
        ]
    }
}

/// Reads a program and gives it to `f` with what the checker found out about it. `None` if it has no meaning,
/// because of its types.
fn examined<R>(src: &str, f: impl FnOnce(&Scope, &Facts, Vec<Proof>) -> R) -> Option<R> {
    let modules = [doom_syntax::parse(src).unwrap_or_else(|e| panic!("{}: {}\n{src}", e.line, e.msg))];
    let mut report = Report::default();
    let modules = named::resolved(&modules, &mut report);
    let prelude = scope::prelude();
    let scope = Scope::new(&modules, &prelude, &mut report);
    let purity = contracts::check(&scope, &mut report);
    let serves = Manifest::from([(Cap::HttpServe, vec!["8080".to_string()])]);
    let server = routes::resolve(&scope, &[serves], &mut report);
    let facts = types::check(&scope, &server, &mut report);
    if let Some((_, line, msg, code)) = report.findings.first() {
        assert!(*code == "B044" || *code == "B005", "{line}: {code} {msg}\n{src}");
        return None;
    }
    // Enough for all but the largest, so that more programs are tried.
    let run = |ask| super::run_for(1_000_000, None, &scope, &facts, &server, &purity, ask).0.proofs;
    let proofs = run(true);
    // Whoever only asks for the contracts gets the same answers, although less is looked at.
    let few = if src.len().is_multiple_of(3) { run(false) } else { Vec::new() };
    for p in few.iter().filter(|p| p.kind.contract()) {
        let whole = proofs.iter().find(|q| q.key == p.key).map(|q| q.found);
        let what = format!("{} {} is {:?}, and not {whole:?}", p.kind.name(), p.what, p.found);
        assert!(whole == Some(p.found), "seed ?, line {}: {what}\n{src}", p.line);
    }
    Some(f(&scope, &facts, proofs))
}

/// What went wrong and what went well when the functions ran with many values.
fn played(scope: &Scope, facts: &Facts, dice: &mut Dice) -> (BTreeSet<Key>, BTreeSet<Key>) {
    let mut play = Play::new(scope, facts);
    play.held = Some(BTreeSet::new());
    let mut wrong = BTreeSet::new();
    let of = |name: &str| scope.structs.iter().position(|(_, s)| s.name == name);
    let r = of("R").unwrap();
    let row =
        |dice: &mut Dice| Value::Struct(r, vec![Value::Int(dice.number()), Value::Int(dice.number())].into());
    play.outside = (0..7).map(|_| row(dice)).collect();
    for s in of("S").into_iter().flat_map(|s| [s; 20]) {
        let sent = Value::Struct(s, vec![row(dice), Value::Int(dice.number())].into());
        play.fuel = 1_000;
        if let Err(Stop::Wrong(key)) = play.keeps(&sent) {
            wrong.insert(key);
        }
        wrong.extend(play.broke.drain(..));
    }
    // Of g only what f does with it is known, so f has to call it. Its own body has to be right for all.
    for function in 0..2 {
        let mut runs = 0;
        for _ in 0..60 {
            // Nobody in the program made these values, so what holds for them says nothing about it.
            let held = play.held.take();
            let args = dice.arguments(&mut play, r);
            play.held = held;
            play.fuel = 400;
            // Nobody may call it like this.
            if play.allows(function, &args) != Ok(true) {
                continue;
            }
            runs += 1;
            play.fuel = 1_500;
            let end = play.call(function, &args);
            if let Err(Stop::Wrong(key)) = end {
                wrong.insert(key);
            }
            if matches!(end, Err(Stop::Wrong(_) | Stop::Refused)) {
                wrong.extend(play.broke.drain(..));
            }
            if runs == 40 {
                break;
            }
        }
    }
    (wrong, play.held.unwrap_or_default())
}

#[test]
fn nothing_that_is_proved_goes_wrong() {
    let from_outside = |name: &str| std::env::var(name).ok().and_then(|n| n.parse::<u64>().ok());
    let rounds = from_outside("DOOM_PROVE_ROUNDS").unwrap_or(600);
    let start = from_outside("DOOM_PROVE_SEED").unwrap_or(0);
    let mut count: BTreeMap<(Kind, String), u32> = BTreeMap::new();
    for seed in start..start + rounds {
        let mut dice = Dice(seed);
        let src = dice.program();
        let done = examined(&src, |scope, facts, said| (played(scope, facts, &mut dice), said));
        let Some(((wrong, held), said)) = done else { continue };
        for p in &said {
            *count.entry((p.kind, format!("{:?}", p.found))).or_default() += 1;
            let bad = match p.found {
                Found::Proved => wrong.contains(&p.key),
                Found::Broken => held.contains(&p.key),
                Found::Checked => false,
            };
            assert!(
                !bad,
                "seed {seed}, line {}: {} {} is {:?}, and it is not so\n{src}",
                p.line,
                p.kind.name(),
                p.what,
                p.found
            );
        }
    }
    println!("{count:?}");
    let n = |kind, found: &str| count.get(&(kind, found.to_string())).copied().unwrap_or(0);
    for kind in [
        Kind::Ensures,
        Kind::Invariant,
        Kind::Decreases,
        Kind::Check,
        Kind::Keeps,
        Kind::Overflow,
        Kind::Division,
        Kind::Index,
    ] {
        assert!(n(kind, "Proved") > 30, "{kind:?}: {count:?}");
    }
}
