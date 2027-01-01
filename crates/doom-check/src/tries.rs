//! Values with which something in a program goes wrong. Each of them was tried, so none is a guess.
//!
//! Only functions that do nothing but look at values are tried ([`Play`]), with the numbers and texts that
//! programs often get wrong, and with those that stand in the function. Then simpler values are looked for.

use crate::contracts::{self, Purity};
use crate::play::{Play, Stop, Value};
use crate::prove::{Key, Kind};
use crate::scope::Scope;
use crate::types::{shape, Facts, Shape};
use doom_code::Builtin;
use doom_syntax::{ExprKind, Function};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// How often each function is tried, how long, and how many simpler values are tried after a find.
const RUNS: u32 = 500;
const FUEL: u64 = 2_000;
const SIMPLER: u32 = 200;
/// Steps for a whole program.
const STEPS: u64 = 4_000_000;
/// How deep lists, options and structs may stand in each other.
const DEEPEST: u32 = 4;
/// How often a struct is made again if it does not keep its promise.
const AGAIN: u32 = 12;

const NUMBERS: [i64; 16] = [
    0,
    1,
    -1,
    2,
    3,
    10,
    100,
    -100,
    1_000_000,
    3_037_000_500,
    1 << 62,
    -(1 << 62),
    i64::MAX,
    i64::MIN,
    i64::MAX - 1,
    7,
];
const TEXTS: [&str; 6] = ["", "a", "0", "-1", "A b", "a.b,c"];

/// A function, and values for its parameters with which something goes wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Example {
    pub function: String,
    /// The name of each parameter, and its value as JSON.
    pub with: Vec<(String, String)>,
}

/// Looks for an example for each of these places.
pub(crate) fn examples(
    scope: &Scope,
    facts: &Facts,
    purity: &Purity,
    wanted: &BTreeSet<Key>,
) -> BTreeMap<Key, Example> {
    let mut found = BTreeMap::new();
    let mut left = STEPS;
    let demanding: BTreeSet<usize> = wanted.iter().filter(|k| k.1 == Kind::Requires).map(|k| k.0).collect();
    for (at, (module, f)) in scope.functions.iter().enumerate() {
        let own = wanted.iter().any(|k| k.0 == at && k.1 != Kind::Requires);
        if purity.pure.get(at) != Some(&true) || !(own || calls(scope, *module, f, &demanding)) {
            continue;
        }
        let shapes = f.params.iter().map(|p| shape(scope, *module, &p.ty)).collect();
        let mut trial =
            Trial { play: Play::new(scope, facts), at, shapes, pool: Pool::new(scope, f), left: &mut left };
        trial.run(f, wanted, &mut found);
    }
    found
}

fn calls(scope: &Scope, module: usize, f: &Function, to: &BTreeSet<usize>) -> bool {
    let mut found = false;
    contracts::expressions(&f.body, &mut |e| {
        if let ExprKind::Call(name, _) = &e.kind {
            let user = Builtin::from_source(name).is_none();
            found |= user && scope.function(module, name).is_ok_and(|i| to.contains(&i));
        }
    });
    found
}

/// The numbers and texts that stand in a function and in the promises of structs.
struct Pool {
    numbers: Vec<i64>,
    texts: Vec<Rc<str>>,
    dice: u64,
}

impl Pool {
    fn new(scope: &Scope, f: &Function) -> Pool {
        let mut pool = Pool { numbers: NUMBERS.into(), texts: TEXTS.map(Rc::from).into(), dice: 0 };
        let mut see = |e: &doom_syntax::Expr| match &e.kind {
            ExprKind::Int(n) => pool.numbers.extend([*n, n.saturating_add(1), n.saturating_sub(1), -n]),
            ExprKind::Str(t) => pool.texts.extend(t.plain().map(Rc::from)),
            _ => {}
        };
        contracts::whole(f, &mut see);
        for c in scope.structs.iter().flat_map(|(_, s)| &s.keeps) {
            contracts::inside(&c.cond, &mut see);
        }
        pool.numbers.sort_unstable();
        pool.numbers.dedup();
        pool
    }

    /// The same values for the same program, everywhere.
    fn below(&mut self, n: usize) -> usize {
        self.dice = self.dice.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.dice ^ (self.dice >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n.max(1) as u64) as usize
    }

    fn number(&mut self) -> i64 {
        let at = self.below(self.numbers.len());
        match self.below(3) {
            0 => self.below(12) as i64,
            _ => self.numbers.get(at).copied().unwrap_or(0),
        }
    }
}

struct Trial<'a, 'l> {
    play: Play<'a>,
    at: usize,
    shapes: Vec<Shape>,
    pool: Pool,
    left: &'l mut u64,
}

impl Trial<'_, '_> {
    fn run(&mut self, f: &Function, wanted: &BTreeSet<Key>, found: &mut BTreeMap<Key, Example>) {
        for _ in 0..if self.shapes.is_empty() { 1 } else { RUNS } {
            let shapes = self.shapes.clone();
            let Some(args) = shapes.iter().map(|s| self.value(s, 0)).collect::<Option<Vec<_>>>() else {
                return;
            };
            for key in self.wrong(&args) {
                if !wanted.contains(&key) || found.contains_key(&key) {
                    continue;
                }
                let args = self.simplest(args.clone(), key);
                let shown = args.iter().map(|v| json(self.play.scope, v));
                let with = f.params.iter().map(|p| p.name.clone()).zip(shown).collect();
                found.insert(key, Example { function: f.name.clone(), with });
            }
        }
    }

    /// Where the function goes wrong with these values, which it has to allow.
    /// With them a contract does not hold either in which that happened.
    fn wrong(&mut self, args: &[Value]) -> Vec<Key> {
        let fuel = FUEL.min(*self.left);
        self.play.fuel = fuel;
        let end = match self.play.allows(self.at, args) {
            Ok(true) => self.play.call(self.at, args),
            _ => Err(Stop::Unknown),
        };
        *self.left -= fuel - self.play.fuel.min(fuel);
        let around = if matches!(end, Err(Stop::Wrong(_) | Stop::Refused)) {
            std::mem::take(&mut self.play.broke)
        } else {
            Vec::new()
        };
        let own = if let Err(Stop::Wrong(key)) = end { Some(key) } else { None };
        own.into_iter().chain(around).collect()
    }

    fn value(&mut self, of: &Shape, depth: u32) -> Option<Value> {
        if depth > DEEPEST || *self.left == 0 {
            return None;
        }
        Some(match of {
            Shape::Int => Value::Int(self.pool.number()),
            Shape::Bool => Value::Bool(self.pool.below(2) == 1),
            Shape::Str => {
                let at = self.pool.below(self.pool.texts.len());
                Value::Str(self.pool.texts.get(at).cloned()?)
            }
            Shape::List(of) => {
                let len = self.pool.below(5);
                Value::List((0..len).map(|_| self.value(of, depth + 1)).collect::<Option<Vec<_>>>()?.into())
            }
            Shape::Option(_) if self.pool.below(3) == 0 => Value::Option(None),
            Shape::Option(of) => Value::Option(Some(self.value(of, depth + 1)?.into())),
            Shape::Map(of) => {
                let one = |t: &mut Self| {
                    let at = t.pool.below(t.pool.texts.len());
                    Some((t.pool.texts.get(at).cloned()?, t.value(of, depth + 1)?))
                };
                let len = self.pool.below(3);
                Value::Map((0..len).map(|_| one(self)).collect::<Option<BTreeMap<_, _>>>()?.into())
            }
            Shape::Struct(at) => self.structure(*at, depth)?,
            Shape::Enum(of) => {
                let scope = self.play.scope;
                let (module, e) = scope.enums.get(*of)?;
                let tag = self.pool.below(e.variants.len());
                let held = e.variants.get(tag)?.values.iter();
                let held = held.map(|ty| self.value(&shape(scope, *module, ty), depth + 1));
                Value::Enum(*of, tag, held.collect::<Option<Vec<_>>>()?.into())
            }
            Shape::Other => return None,
        })
    }

    fn structure(&mut self, at: usize, depth: u32) -> Option<Value> {
        let scope = self.play.scope;
        let (module, s) = scope.structs.get(at)?;
        for _ in 0..AGAIN {
            let fields = s.fields.iter().map(|f| self.value(&shape(scope, *module, &f.ty), depth + 1));
            let made = Value::Struct(at, fields.collect::<Option<Vec<_>>>()?.into());
            self.play.fuel = FUEL;
            if self.play.broken(&made) == Ok(None) {
                return Some(made);
            }
        }
        None
    }

    /// Simpler values with which the same place goes wrong.
    fn simplest(&mut self, mut args: Vec<Value>, key: Key) -> Vec<Value> {
        let mut left = SIMPLER;
        'again: loop {
            for i in 0..args.len() {
                for less in args.get(i).map(simpler).unwrap_or_default() {
                    if left == 0 {
                        return args;
                    }
                    left -= 1;
                    let mut other = args.clone();
                    other.splice(i..=i, [less]);
                    if self.whole(&other) && self.wrong(&other).contains(&key) {
                        args = other;
                        continue 'again;
                    }
                }
            }
            return args;
        }
    }

    /// Whether every struct in the values keeps its promise.
    fn whole(&mut self, all: &[Value]) -> bool {
        all.iter().all(|v| {
            self.play.fuel = FUEL;
            let inner = match v {
                Value::List(all) | Value::Struct(_, all) | Value::Enum(_, _, all) => self.whole(all),
                Value::Map(all) => all.values().all(|v| self.whole(std::slice::from_ref(v))),
                Value::Option(Some(v)) => self.whole(std::slice::from_ref(v)),
                _ => true,
            };
            inner && self.play.broken(v) == Ok(None)
        })
    }
}

/// A little simpler than this value, the simplest first.
fn simpler(v: &Value) -> Vec<Value> {
    let parts = |all: &Vec<Value>, shorter: bool| {
        let mut out: Vec<Vec<Value>> = Vec::new();
        for (i, part) in all.iter().enumerate() {
            if shorter {
                out.push(all.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, v)| v.clone()).collect());
            }
            for less in simpler(part) {
                let mut other = all.clone();
                other.splice(i..=i, [less]);
                out.push(other);
            }
        }
        out
    };
    match v {
        Value::Bool(true) => vec![Value::Bool(false)],
        Value::Int(0) => Vec::new(),
        Value::Int(n) => {
            let mut out = vec![0];
            out.extend((*n < 0).then(|| n.checked_neg()).flatten());
            out.extend([n / 1_000_000, n / 1_000, n / 10, n - n.signum()]);
            // Round numbers are read more easily.
            out.extend([10, 1_000, 1_000_000].map(|r| n / r * r));
            out.retain(|m| m != n && (m.unsigned_abs() < n.unsigned_abs() || (*n < 0 && *m > 0)));
            out.dedup();
            out.into_iter().map(Value::Int).collect()
        }
        Value::Str(s) if s.is_empty() => Vec::new(),
        Value::Str(s) => {
            let shorter: String = s.chars().skip(1).collect();
            ["", "a", &shorter]
                .into_iter()
                .filter(|t| t.len() < s.len())
                .map(|t| Value::Str(t.into()))
                .collect()
        }
        Value::List(all) => {
            let empty = (!all.is_empty()).then(Vec::new);
            empty.into_iter().chain(parts(all, true)).map(|all| Value::List(all.into())).collect()
        }
        Value::Struct(at, all) => {
            parts(all, false).into_iter().map(|all| Value::Struct(*at, all.into())).collect()
        }
        Value::Enum(of, tag, all) => {
            parts(all, false).into_iter().map(|all| Value::Enum(*of, *tag, all.into())).collect()
        }
        Value::Option(Some(v)) => {
            let less = simpler(v).into_iter().map(|v| Value::Option(Some(v.into())));
            [Value::Option(None)].into_iter().chain(less).collect()
        }
        Value::Map(all) if !all.is_empty() => vec![Value::Map(BTreeMap::new().into())],
        _ => Vec::new(),
    }
}

/// A value as the program would read it with `json.parse`. No JSON says which variant of an enum it means, so
/// that is a text with the variant as the source has it.
fn json(scope: &Scope, v: &Value) -> String {
    let all = |all: &[Value]| all.iter().map(|v| json(scope, v)).collect::<Vec<_>>();
    let text = |s: &str| {
        let mut out = String::from("\"");
        for c in s.chars() {
            match c {
                '"' | '\\' => out.extend(['\\', c]),
                c if c.is_control() || !c.is_ascii() => {
                    let mut units = [0; 2];
                    c.encode_utf16(&mut units).iter().for_each(|u| out += &format!("\\u{u:04x}"));
                }
                c => out.push(c),
            }
        }
        out + "\""
    };
    let object = |members: Vec<String>| {
        if members.is_empty() {
            "{}".into()
        } else {
            format!("{{ {} }}", members.join(", "))
        }
    };
    match v {
        Value::Int(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Str(s) => text(s),
        Value::Unit | Value::Option(None) => "null".into(),
        Value::Option(Some(v)) => json(scope, v),
        Value::List(items) => format!("[{}]", all(items).join(", ")),
        Value::Map(m) => object(m.iter().map(|(k, v)| format!("{}: {}", text(k), json(scope, v))).collect()),
        Value::Struct(at, fields) => {
            let names = scope.structs.get(*at).map(|(_, s)| s.fields.as_slice()).unwrap_or_default();
            object(names.iter().zip(all(fields)).map(|(f, v)| format!("{}: {v}", text(&f.name))).collect())
        }
        Value::Enum(of, tag, held) => {
            let e = scope.enums.get(*of).map(|(_, e)| e);
            let name = e.and_then(|e| Some(format!("{}.{}", e.name, e.variants.get(*tag)?.name)));
            let held = if held.is_empty() { String::new() } else { format!("({})", all(held).join(", ")) };
            text(&(name.unwrap_or_default() + &held))
        }
    }
}
