//! Runs functions that only look at values, and says at which place they were stopped.
//!
//! This is not the machine: it knows no labels, no capabilities and no effects, and gives up on what it does
//! not know. It is there to find values with which something in a program goes wrong (`tries.rs`), and to
//! look over the shoulder of the prover, whose tests run it beside random programs.

use crate::contracts;
use crate::prove::{promise, Key, Kind};
use crate::scope::{Scope, TIME};
use crate::types::{shape, Facts, Shape};
use doom_code::{calendar, limits, Builtin};
use doom_syntax::{
    AllAny, Arm, BinOp, Claim, Each, Expr, ExprKind, Function, Stmt, StmtKind, StrLit, TypeExpr, UnOp,
};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// Calls, blocks and expressions that lie inside each other.
const DEEPEST: u32 = 400;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Unit,
    Int(i64),
    Bool(bool),
    Str(Rc<str>),
    List(Rc<Vec<Value>>),
    Map(Rc<BTreeMap<Rc<str>, Value>>),
    Option(Option<Rc<Value>>),
    /// The position of the struct, and its fields in their order.
    Struct(usize, Rc<Vec<Value>>),
    /// The positions of the enum and of the variant, and what the variant holds.
    Enum(usize, usize, Rc<Vec<Value>>),
}

/// How statements end before the last of them.
enum Exit {
    Return(Value),
    Break,
    Continue,
}

/// Why a run ended before its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stop {
    /// Something did not hold at this place, or could not be calculated.
    Wrong(Key),
    /// A built-in that refuses a value.
    Refused,
    /// Too many steps, a text or list that is too large, or something that only the machine knows.
    Unknown,
}

type Res<T> = Result<T, Stop>;
type Env<'a> = BTreeMap<&'a str, Value>;

pub(crate) struct Play<'a> {
    pub scope: &'a Scope<'a>,
    pub facts: &'a Facts<'a>,
    /// Steps that are left.
    pub fuel: u64,
    depth: u32,
    module: usize,
    /// Position of the function that runs.
    function: usize,
    /// The places where something held, for the tests.
    pub held: Option<BTreeSet<Key>>,
    /// The contracts that did not come to an end, because something in them went wrong.
    pub broke: Vec<Key>,
    /// What `json.read` finds, for the tests.
    pub outside: Vec<Value>,
    /// The promise that was looked at last.
    promise: usize,
}

impl<'a> Play<'a> {
    pub fn new(scope: &'a Scope<'a>, facts: &'a Facts<'a>) -> Self {
        Play {
            scope,
            facts,
            fuel: 0,
            depth: 0,
            module: 0,
            function: 0,
            held: None,
            broke: Vec::new(),
            outside: Vec::new(),
            promise: 0,
        }
    }

    /// Whether these values may be given to the function: each `requires` holds, and nothing in it stops.
    pub fn allows(&mut self, at: usize, args: &[Value]) -> Res<bool> {
        let Some((module, f)) = self.scope.functions.get(at).copied() else { return Err(Stop::Unknown) };
        (self.module, self.function, self.depth) = (module, at, 0);
        let mut env = parameters(f, args);
        for c in f.contracts.iter().filter(|c| !c.ensures) {
            if !self.truth(&c.cond, &mut env)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Calls a function. `requires` counts as a fault of the caller, if there is one.
    pub fn call(&mut self, at: usize, args: &[Value]) -> Res<Value> {
        (self.function, self.depth) = (at, 0);
        self.broke.clear();
        self.run(at, args, None)
    }

    fn run(&mut self, at: usize, args: &[Value], caller: Option<usize>) -> Res<Value> {
        let Some((module, f)) = self.scope.functions.get(at).copied() else { return Err(Stop::Unknown) };
        self.deeper()?;
        let home = (self.module, self.function);
        self.module = module;
        let mut entry = parameters(f, args);
        for (k, c) in f.contracts.iter().enumerate().filter(|(_, c)| !c.ensures) {
            let key = (at, Kind::Requires, k as u64);
            let holds = self.truth(&c.cond, &mut entry);
            let holds = if caller.is_some() { self.ends(key, holds)? } else { holds? };
            if caller.is_some() || !holds {
                self.judge(key, holds)?;
            }
        }
        self.function = at;
        let mut env = entry.clone();
        let result = match self.block(&f.body, &mut env)? {
            Some(Exit::Return(v)) => v,
            _ => Value::Unit,
        };
        if result != Value::Unit {
            entry.insert(contracts::RESULT, result.clone());
        }
        for (k, c) in f.contracts.iter().enumerate().filter(|(_, c)| c.ensures) {
            let key = (at, Kind::Ensures, k as u64);
            let holds = self.truth(&c.cond, &mut entry);
            let holds = self.ends(key, holds)?;
            self.judge(key, holds)?;
        }
        (self.module, self.function) = home;
        self.depth -= 1;
        Ok(result)
    }

    fn deeper(&mut self) -> Res<()> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return Err(Stop::Unknown);
        }
        Ok(())
    }

    fn pay(&mut self, steps: usize) -> Res<()> {
        self.fuel = self.fuel.checked_sub(steps as u64).ok_or(Stop::Unknown)?;
        Ok(())
    }

    fn judge(&mut self, key: Key, holds: bool) -> Res<()> {
        if !holds {
            return Err(Stop::Wrong(key));
        }
        self.held.iter_mut().for_each(|held| {
            held.insert(key);
        });
        Ok(())
    }

    /// Whether a contract of the function that runs holds.
    fn claim(&mut self, kind: Kind, c: &'a Expr, env: &mut Env<'a>) -> Res<()> {
        let key = (self.function, kind, c.id.into());
        let holds = self.truth(c, env);
        let holds = self.ends(key, holds)?;
        self.judge(key, holds)
    }

    /// Notes that something in a contract stopped the program.
    fn ends<T>(&mut self, key: Key, found: Res<T>) -> Res<T> {
        if matches!(found, Err(Stop::Wrong(_) | Stop::Refused)) {
            self.broke.push(key);
        }
        found
    }

    fn truth(&mut self, e: &'a Expr, env: &mut Env<'a>) -> Res<bool> {
        if let Value::Bool(b) = self.expr(e, env)? {
            Ok(b)
        } else {
            Err(Stop::Unknown)
        }
    }

    fn int(&mut self, e: &'a Expr, env: &mut Env<'a>) -> Res<i64> {
        if let Value::Int(n) = self.expr(e, env)? {
            Ok(n)
        } else {
            Err(Stop::Unknown)
        }
    }

    // ---- statements

    /// `None` if the statements run to their end.
    fn block(&mut self, stmts: &'a [Stmt], env: &mut Env<'a>) -> Res<Option<Exit>> {
        self.deeper()?;
        for s in stmts {
            if let Some(v) = self.stmt(s, env)? {
                self.depth -= 1;
                return Ok(Some(v));
            }
        }
        self.depth -= 1;
        Ok(None)
    }

    fn stmt(&mut self, s: &'a Stmt, env: &mut Env<'a>) -> Res<Option<Exit>> {
        self.pay(1)?;
        match &s.kind {
            StmtKind::Let(name, e) | StmtKind::Assign(name, e) => {
                let v = self.expr(e, env)?;
                env.insert(name, v);
            }
            StmtKind::Expr(e) => drop(self.expr(e, env)?),
            StmtKind::Return(None) => return Ok(Some(Exit::Return(Value::Unit))),
            StmtKind::Return(Some(e)) => return Ok(Some(Exit::Return(self.expr(e, env)?))),
            StmtKind::Break => return Ok(Some(Exit::Break)),
            StmtKind::Continue => return Ok(Some(Exit::Continue)),
            StmtKind::Check(c) => self.claim(Kind::Check, c, env)?,
            StmtKind::If(c, then, other) => {
                let way = if self.truth(c, env)? { then } else { other };
                return self.block(way, env);
            }
            StmtKind::Match(value, (name, some), none) => {
                let Value::Option(value) = self.expr(value, env)? else { return Err(Stop::Unknown) };
                let Some(value) = value else { return self.block(none, env) };
                env.insert(name, (*value).clone());
                let done = self.block(some, env);
                env.remove(name.as_str());
                return done;
            }
            StmtKind::LetElse(name, value, other) => {
                let Value::Option(value) = self.expr(value, env)? else { return Err(Stop::Unknown) };
                let Some(value) = value else { return self.block(other, env) };
                env.insert(name, (*value).clone());
            }
            StmtKind::Choose(value, arms) => {
                let (arm, named) = self.arm(value, arms, env)?;
                env.extend(named);
                let done = self.block(&arm.body, env);
                arm.bound().for_each(|(_, name)| drop(env.remove(name.as_str())));
                return done;
            }
            StmtKind::While(l) => {
                let mut most = i64::MAX;
                loop {
                    self.claims(&l.invariants, env)?;
                    if !self.truth(&l.cond, env)? {
                        break;
                    }
                    if let Some(c) = &l.decreases {
                        let key = (self.function, Kind::Decreases, c.cond.id.into());
                        let now = self.int(&c.cond, env);
                        let now = self.ends(key, now)?;
                        self.judge(key, (0..=most).contains(&now))?;
                        most = now - 1;
                    }
                    match self.block(&l.body, env)? {
                        Some(Exit::Break) => break,
                        Some(Exit::Return(v)) => return Ok(Some(Exit::Return(v))),
                        Some(Exit::Continue) | None => {}
                    }
                }
            }
            StmtKind::For(l) => {
                let counts = contracts::counts(&l.invariants);
                let items = self.items(&l.over, env)?;
                for done in 0..=items.len() {
                    if counts {
                        env.insert(contracts::DONE, Value::Int(done as i64));
                    }
                    self.claims(&l.invariants, env)?;
                    if counts {
                        env.remove(contracts::DONE);
                    }
                    let Some((key, item)) = items.get(done) else { break };
                    self.pay(1)?;
                    if let (Some(name), Some(key)) = (&l.key, key) {
                        env.insert(name, Value::Str(key.clone()));
                    }
                    env.insert(&l.item, item.clone());
                    let done = self.block(&l.body, env)?;
                    l.key.iter().chain([&l.item]).for_each(|name| drop(env.remove(name.as_str())));
                    match done {
                        Some(Exit::Break) => break,
                        Some(Exit::Return(v)) => return Ok(Some(Exit::Return(v))),
                        Some(Exit::Continue) | None => {}
                    }
                }
            }
        }
        Ok(None)
    }

    fn claims(&mut self, claims: &'a [Claim], env: &mut Env<'a>) -> Res<()> {
        claims.iter().try_for_each(|c| self.claim(Kind::Invariant, &c.cond, env))
    }

    /// What a `for` goes through, with the keys of a map.
    fn items(&mut self, over: &'a Expr, env: &mut Env<'a>) -> Res<Vec<(Option<Rc<str>>, Value)>> {
        Ok(match self.expr(over, env)? {
            Value::List(all) => all.iter().map(|v| (None, v.clone())).collect(),
            Value::Map(all) => all.iter().map(|(k, v)| (Some(k.clone()), v.clone())).collect(),
            _ => return Err(Stop::Unknown),
        })
    }

    /// The arm for a value of an enum, and the names that it gives.
    fn arm<T>(
        &mut self,
        value: &'a Expr,
        arms: &'a [Arm<T>],
        env: &mut Env<'a>,
    ) -> Res<(&'a Arm<T>, Env<'a>)> {
        let Value::Enum(of, tag, held) = self.expr(value, env)? else { return Err(Stop::Unknown) };
        let name = self.variant(of, tag)?;
        let arm = arms.iter().find(|arm| arm.variant == name).ok_or(Stop::Unknown)?;
        let named = arm.bound().map(|(i, name)| Some((name.as_str(), held.get(i)?.clone())));
        Ok((arm, named.collect::<Option<_>>().ok_or(Stop::Unknown)?))
    }

    fn variant(&self, of: usize, tag: usize) -> Res<&'a str> {
        let (_, e) = self.scope.enums.get(of).ok_or(Stop::Unknown)?;
        e.variants.get(tag).map(|v| v.name.as_str()).ok_or(Stop::Unknown)
    }

    // ---- expressions

    fn all(&mut self, items: &'a [Expr], env: &mut Env<'a>) -> Res<Vec<Value>> {
        items.iter().map(|e| self.expr(e, env)).collect()
    }

    fn expr(&mut self, e: &'a Expr, env: &mut Env<'a>) -> Res<Value> {
        self.pay(1)?;
        self.deeper()?;
        let v = match &e.kind {
            ExprKind::Int(n) => Value::Int(*n),
            ExprKind::Bool(b) => Value::Bool(*b),
            ExprKind::Str(t) => self.text(t, env)?,
            ExprKind::Var(name) => env.get(name.as_str()).cloned().ok_or(Stop::Unknown)?,
            ExprKind::List(items) => Value::List(self.all(items, env)?.into()),
            ExprKind::Unary(UnOp::Not, a) => Value::Bool(!self.truth(a, env)?),
            ExprKind::Unary(UnOp::Neg, a) => {
                let n = self.int(a, env)?;
                self.number(e, Kind::Overflow, -i128::from(n))?
            }
            ExprKind::Binary(op, a, b) => self.binary(e, *op, a, b, env)?,
            ExprKind::Index(a, b) => self.index(e, a, b, env)?,
            ExprKind::Call(name, args) => self.named(e, name, args, env)?,
            ExprKind::None => Value::Option(None),
            ExprKind::Some(a) => Value::Option(Some(self.expr(a, env)?.into())),
            ExprKind::Field(base, _) => {
                let Value::Struct(_, fields) = self.expr(base, env)? else { return Err(Stop::Unknown) };
                let at = self.facts.read.get(&(self.module, e.id)).ok_or(Stop::Unknown)?;
                fields.get(at.1).cloned().ok_or(Stop::Unknown)?
            }
            ExprKind::Struct(_, fields) => self.structure(e, None, fields, env)?,
            ExprKind::With(base, fields) => {
                let base = self.expr(base, env)?;
                self.structure(e, Some(base), fields, env)?
            }
            ExprKind::Match(value, name, some, none) => {
                let Value::Option(value) = self.expr(value, env)? else { return Err(Stop::Unknown) };
                if let Some(value) = value {
                    let old = env.insert(name, (*value).clone());
                    let v = self.expr(some, env)?;
                    env.remove(name.as_str());
                    env.extend(old.map(|old| (name.as_str(), old)));
                    v
                } else {
                    self.expr(none, env)?
                }
            }
            ExprKind::If(cond, a, b) => {
                let way = if self.truth(cond, env)? { a } else { b };
                self.expr(way, env)?
            }
            ExprKind::Choose(value, arms) => {
                let (arm, named) = self.arm(value, arms, env)?;
                env.extend(named);
                let v = self.expr(&arm.body, env)?;
                arm.bound().for_each(|(_, name)| drop(env.remove(name.as_str())));
                v
            }
            ExprKind::Each(each) => self.each(each, env)?,
            ExprKind::Variant(of, tag, values) => Value::Enum(*of, *tag, self.all(values, env)?.into()),
            ExprKind::VariantName(_, value) => {
                let Value::Enum(of, tag, _) = self.expr(value, env)? else { return Err(Stop::Unknown) };
                Value::Str(self.variant(of, tag)?.into())
            }
            ExprKind::VariantParse(of, text) => {
                let Value::Str(text) = self.expr(text, env)? else { return Err(Stop::Unknown) };
                let (_, e) = self.scope.enums.get(*of).ok_or(Stop::Unknown)?;
                let tag = e.variants.iter().position(|v| *v.name == *text);
                Value::Option(tag.map(|tag| Rc::new(Value::Enum(*of, tag, Rc::default()))))
            }
            ExprKind::AllAny(each) => self.all_any(each, env)?,
            // What these read comes from outside.
            ExprKind::Read(ty, args) if !self.outside.is_empty() => {
                let args = self.all(args, env)?;
                self.read(ty, &args)?
            }
            ExprKind::Query(..) | ExprKind::Parse(..) | ExprKind::Read(..) | ExprKind::Schema(..) => {
                return Err(Stop::Unknown)
            }
        };
        self.depth -= 1;
        Ok(v)
    }

    /// The result of a calculation, if the machine can hold it.
    fn number(&mut self, e: &Expr, kind: Kind, n: i128) -> Res<Value> {
        let made = i64::try_from(n);
        self.judge((self.function, kind, e.id.into()), made.is_ok())?;
        made.map(Value::Int).map_err(|_| Stop::Refused)
    }

    fn string(&mut self, s: String) -> Res<Value> {
        self.pay(s.len() / 16)?;
        if s.chars().count() > limits::TEXT {
            return Err(Stop::Unknown);
        }
        Ok(Value::Str(s.into()))
    }

    fn text(&mut self, t: &'a StrLit, env: &mut Env<'a>) -> Res<Value> {
        let values = self.all(&t.holes, env)?;
        let mut out = String::new();
        for (i, lit) in t.lits.iter().enumerate() {
            out.push_str(lit);
            if let Some(value) = values.get(i) {
                out.push_str(&shown(value)?);
            }
        }
        self.string(out)
    }

    fn each(&mut self, each: &'a Each, env: &mut Env<'a>) -> Res<Value> {
        let mut made = Vec::new();
        for (key, item) in self.items(&each.over, env)? {
            if let (Some(name), Some(key)) = (&each.key, key) {
                env.insert(name, Value::Str(key));
            }
            env.insert(&each.item, item);
            let wanted = each.cond.as_ref().map(|c| self.truth(c, env)).transpose()?;
            if wanted != Some(false) {
                made.push(self.expr(&each.value, env)?);
            }
        }
        each.names().for_each(|name| drop(env.remove(name.as_str())));
        self.list(made)
    }

    fn all_any(&mut self, each: &'a AllAny, env: &mut Env<'a>) -> Res<Value> {
        let Value::List(all) = self.expr(&each.over, env)? else { return Err(Stop::Unknown) };
        let old = env.remove(each.item.as_str());
        let mut holds = each.all;
        for item in all.iter() {
            env.insert(&each.item, item.clone());
            holds = self.truth(&each.cond, env)?;
            if holds != each.all {
                break;
            }
        }
        env.remove(each.item.as_str());
        env.extend(old.map(|old| (each.item.as_str(), old)));
        Ok(Value::Bool(holds))
    }

    fn structure(
        &mut self,
        e: &Expr,
        base: Option<Value>,
        fields: &'a [(String, Expr)],
        env: &mut Env<'a>,
    ) -> Res<Value> {
        let of = *self.facts.built.get(&(self.module, e.id)).ok_or(Stop::Unknown)?;
        let places = self.facts.fields.get(of).ok_or(Stop::Unknown)?;
        let mut made = match base {
            Some(Value::Struct(_, base)) => (*base).clone(),
            _ => vec![Value::Unit; places.len()],
        };
        for (name, value) in fields {
            let value = self.expr(value, env)?;
            let at = places.get(name.as_str()).ok_or(Stop::Unknown)?;
            *made.get_mut(*at).ok_or(Stop::Unknown)? = value;
        }
        let made = Value::Struct(of, made.into());
        let broken = self.broken(&made);
        if let Some(k) = self.ends((self.function, Kind::Keeps, promise(e, self.promise)), broken)? {
            return Err(Stop::Wrong((self.function, Kind::Keeps, promise(e, k))));
        }
        let kept = self.scope.structs.get(of).map_or(0, |(_, s)| s.keeps.len());
        (0..kept).try_for_each(|k| self.judge((self.function, Kind::Keeps, promise(e, k)), true))?;
        Ok(made)
    }

    /// `json.read` with one of the values from outside, if it has this type. The same text is always the same.
    fn read(&mut self, ty: &TypeExpr, args: &[Value]) -> Res<Value> {
        let [Value::Str(text)] = args else { return Err(Stop::Unknown) };
        let at = text.bytes().fold(text.len(), |at, b| at.wrapping_mul(7).wrapping_add(b.into()))
            % self.outside.len().max(1);
        let next = self.outside.get(at).cloned().ok_or(Stop::Unknown)?;
        match (&next, shape(self.scope, self.module, ty)) {
            (Value::Struct(of, _), Shape::Struct(wanted)) if *of == wanted => {
                Ok(Value::Option(self.keeps(&next)?.then(|| next.into())))
            }
            _ => Ok(Value::Option(None)),
        }
    }

    /// Whether a value from outside keeps every promise in it. What stands inside is looked at first.
    pub fn keeps(&mut self, v: &Value) -> Res<bool> {
        if let Value::Struct(_, inner) = v {
            for v in inner.iter() {
                if !self.keeps(v)? {
                    return Ok(false);
                }
            }
        }
        Ok(self.broken(v)?.is_none())
    }

    /// The first promise of its struct that a value does not keep.
    pub fn broken(&mut self, v: &Value) -> Res<Option<usize>> {
        let Value::Struct(of, fields) = v else { return Ok(None) };
        let Some((module, s)) = self.scope.structs.get(*of).copied() else { return Err(Stop::Unknown) };
        let home = std::mem::replace(&mut self.module, module);
        let mut env: Env = s.fields.iter().map(|f| f.name.as_str()).zip(fields.iter().cloned()).collect();
        for (k, c) in s.keeps.iter().enumerate() {
            self.promise = k;
            if !self.truth(&c.cond, &mut env)? {
                self.module = home;
                return Ok(Some(k));
            }
        }
        self.module = home;
        Ok(None)
    }

    fn binary(&mut self, e: &Expr, op: BinOp, a: &'a Expr, b: &'a Expr, env: &mut Env<'a>) -> Res<Value> {
        if matches!(op, BinOp::And | BinOp::Or) {
            let first = self.truth(a, env)?;
            return if first == (op == BinOp::Or) { Ok(Value::Bool(first)) } else { self.expr(b, env) };
        }
        let (a, b) = (self.expr(a, env)?, self.expr(b, env)?);
        if matches!(op, BinOp::Eq | BinOp::Ne) {
            return Ok(Value::Bool((a == b) == (op == BinOp::Eq)));
        }
        let (x, y) = match (a, b) {
            (Value::Int(x), Value::Int(y)) => (i128::from(x), i128::from(y)),
            (Value::Str(x), Value::Str(y)) => return self.string([&*x, &*y].concat()),
            _ => return Err(Stop::Unknown),
        };
        let floor = |x: i128, y: i128| x.div_euclid(y) - i128::from(y < 0 && x.rem_euclid(y) != 0);
        match op {
            BinOp::Lt => Ok(Value::Bool(x < y)),
            BinOp::Le => Ok(Value::Bool(x <= y)),
            BinOp::Gt => Ok(Value::Bool(x > y)),
            BinOp::Ge => Ok(Value::Bool(x >= y)),
            BinOp::Add => self.number(e, Kind::Overflow, x + y),
            BinOp::Sub => self.number(e, Kind::Overflow, x - y),
            BinOp::Mul => self.number(e, Kind::Overflow, x * y),
            _ if y == 0 => Err(Stop::Wrong((self.function, Kind::Division, e.id.into()))),
            BinOp::Div => self.number(e, Kind::Division, floor(x, y)),
            _ => self.number(e, Kind::Division, x - y * floor(x, y)),
        }
    }

    fn index(&mut self, e: &Expr, a: &'a Expr, b: &'a Expr, env: &mut Env<'a>) -> Res<Value> {
        match (self.expr(a, env)?, self.expr(b, env)?) {
            (Value::List(all), Value::Int(at)) => {
                let found = usize::try_from(at).ok().and_then(|at| all.get(at));
                self.judge((self.function, Kind::Index, e.id.into()), found.is_some())?;
                found.cloned().ok_or(Stop::Refused)
            }
            (Value::Map(all), Value::Str(key)) => Ok(Value::Option(all.get(&key).cloned().map(Rc::new))),
            _ => Err(Stop::Unknown),
        }
    }

    fn named(&mut self, e: &'a Expr, name: &str, args: &'a [Expr], env: &mut Env<'a>) -> Res<Value> {
        let args = self.all(args, env)?;
        match Builtin::from_source(name) {
            Some(b) => self.builtin(e, b, args),
            None => {
                let at = self.scope.known_function(self.module, name).ok_or(Stop::Unknown)?;
                self.run(at, &args, Some(self.function))
            }
        }
    }

    /// The part of something with `len` parts that a slice asks for.
    fn span(&mut self, e: &Expr, from: i64, to: i64, len: usize) -> Res<(usize, usize)> {
        let fits = 0 <= from && from <= to && usize::try_from(to).is_ok_and(|to| to <= len);
        self.judge((self.function, Kind::Index, e.id.into()), fits)?;
        usize::try_from(from).ok().zip(usize::try_from(to).ok()).ok_or(Stop::Refused)
    }

    fn list(&mut self, all: Vec<Value>) -> Res<Value> {
        self.pay(all.len() / 4)?;
        if all.len() > limits::LIST {
            return Err(Stop::Unknown);
        }
        Ok(Value::List(all.into()))
    }

    fn builtin(&mut self, e: &Expr, b: Builtin, args: Vec<Value>) -> Res<Value> {
        let count = |n: usize| Ok(Value::Int(n as i64));
        let texts = |t: &str, by: &str, f: fn(&str, &str) -> bool| Ok(Value::Bool(f(t, by)));
        match (b, args.as_slice()) {
            (Builtin::Len, [Value::Str(s)]) => {
                self.pay(s.len() / 16)?;
                count(s.chars().count())
            }
            (Builtin::Len, [Value::List(all)]) => count(all.len()),
            (Builtin::Len, [Value::Map(all)]) => count(all.len()),
            (Builtin::Str, [v]) => {
                let s = shown(v)?;
                self.string(s)
            }
            (Builtin::Int, [Value::Int(n)]) => Ok(Value::Int(*n)),
            (Builtin::Int, [Value::Str(s)]) => {
                let digits = s.strip_prefix('-').unwrap_or(s);
                let whole = (1..=19).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
                s.parse().ok().filter(|_| whole).map(Value::Int).ok_or(Stop::Refused)
            }
            (Builtin::Push, [Value::List(all), v]) => {
                let mut all = (**all).clone();
                all.push(v.clone());
                self.list(all)
            }
            (Builtin::Map, _) => Ok(Value::Map(BTreeMap::new().into())),
            (Builtin::Put, [Value::Map(all), Value::Str(key), v]) => {
                let mut all = (**all).clone();
                all.insert(key.clone(), v.clone());
                self.pay(all.len() / 4)?;
                Ok(Value::Map(all.into()))
            }
            (Builtin::Keys, [Value::Map(all)]) => self.list(all.keys().cloned().map(Value::Str).collect()),
            (Builtin::TextTrim, [Value::Str(s)]) => {
                self.string(s.trim_matches([' ', '\t', '\n', '\r', '\x0c']).into())
            }
            (Builtin::TextLower, [Value::Str(s)]) => self.string(s.to_ascii_lowercase()),
            (Builtin::TextUpper, [Value::Str(s)]) => self.string(s.to_ascii_uppercase()),
            (Builtin::TextContains, [Value::Str(s), Value::Str(p)]) => texts(s, p, |s, p| s.contains(p)),
            (Builtin::TextStartsWith, [Value::Str(s), Value::Str(p)]) => texts(s, p, |s, p| s.starts_with(p)),
            (Builtin::TextEndsWith, [Value::Str(s), Value::Str(p)]) => texts(s, p, |s, p| s.ends_with(p)),
            (Builtin::TextFind, [Value::Str(s), Value::Str(p)]) => {
                let at = s.find(&**p).and_then(|at| s.get(..at)).map(|before| before.chars().count());
                Ok(Value::Option(at.map(|at| Rc::new(Value::Int(at as i64)))))
            }
            (Builtin::TextSplit, [Value::Str(s), Value::Str(by)]) if !by.is_empty() => {
                self.list(s.split(&**by).map(|p| Value::Str(p.into())).collect())
            }
            (Builtin::TextJoin, [Value::List(all), Value::Str(by)]) => {
                let texts =
                    all.iter().map(|v| if let Value::Str(s) = v { Ok(&**s) } else { Err(Stop::Unknown) });
                let made = texts.collect::<Res<Vec<_>>>()?.join(by);
                self.string(made)
            }
            (Builtin::TextReplace, [Value::Str(s), Value::Str(old), Value::Str(new)]) if !old.is_empty() => {
                self.pay(s.len().saturating_mul(new.len() + 1) / 16)?;
                self.string(s.replace(&**old, new))
            }
            (Builtin::TextSlice, [Value::Str(s), Value::Int(from), Value::Int(to)]) => {
                let (from, to) = self.span(e, *from, *to, s.chars().count())?;
                self.string(s.chars().skip(from).take(to - from).collect())
            }
            (Builtin::ListSlice, [Value::List(all), Value::Int(from), Value::Int(to)]) => {
                let (from, to) = self.span(e, *from, *to, all.len())?;
                self.list(all.get(from..to).unwrap_or_default().to_vec())
            }
            (Builtin::ListReverse, [Value::List(all)]) => self.list(all.iter().rev().cloned().collect()),
            (Builtin::ListSort, [Value::List(all)]) => {
                let mut all = (**all).clone();
                all.sort_by(|a, b| match (a, b) {
                    (Value::Int(a), Value::Int(b)) => a.cmp(b),
                    (Value::Str(a), Value::Str(b)) => a.cmp(b),
                    _ => std::cmp::Ordering::Equal,
                });
                self.list(all)
            }
            (Builtin::ListContains, [Value::List(all), v]) => Ok(Value::Bool(all.contains(v))),
            (Builtin::ListRange, [Value::Int(from), Value::Int(to)]) => {
                let many = i128::from(*to) - i128::from(*from);
                if many > limits::LIST as i128 {
                    return Err(Stop::Unknown);
                }
                self.list((*from..*to).map(Value::Int).collect())
            }
            _ => self.library(e, b, &args),
        }
    }

    /// The later functions on texts, lists and dates.
    fn library(&mut self, e: &Expr, b: Builtin, args: &[Value]) -> Res<Value> {
        let int = |n: Option<i64>| n.map(Value::Int).ok_or(Stop::Refused);
        let maybe = |n: Option<i64>| Ok(Value::Option(n.map(|n| Rc::new(Value::Int(n)))));
        match (b, args) {
            (Builtin::TextRepeat, [Value::Str(s), Value::Int(n)]) => {
                let n = usize::try_from(*n).map_err(|_| Stop::Refused)?;
                if s.len().saturating_mul(n) > limits::TEXT {
                    return Err(Stop::Unknown);
                }
                self.string(s.repeat(if s.is_empty() { 0 } else { n }))
            }
            (
                Builtin::TextPad | Builtin::TextPadEnd,
                [Value::Str(s), Value::Int(width), Value::Str(with)],
            ) => {
                let width = usize::try_from(*width).ok().filter(|_| with.chars().count() == 1);
                let width = width.ok_or(Stop::Refused)?;
                if width > limits::TEXT {
                    return Err(Stop::Unknown);
                }
                let more = with.repeat(width.saturating_sub(s.chars().count()));
                self.string(if b == Builtin::TextPad { more + s } else { format!("{s}{more}") })
            }
            (Builtin::TextCount, [Value::Str(s), Value::Str(part)]) if !part.is_empty() => {
                Ok(Value::Int(s.matches(&**part).count() as i64))
            }
            (Builtin::TextLine, [Value::Str(s)]) => self.string(doom_code::on_one_line(s)),
            (Builtin::TextLines, [Value::Str(s)]) => {
                self.list(s.lines().map(|line| Value::Str(line.into())).collect())
            }
            (Builtin::ListSum, [Value::List(all)]) => {
                let sum = numbers(all)?.into_iter().map(i128::from).sum();
                self.number(e, Kind::Overflow, sum)
            }
            (Builtin::ListMin, [Value::List(all)]) => maybe(numbers(all)?.into_iter().min()),
            (Builtin::ListMax, [Value::List(all)]) => maybe(numbers(all)?.into_iter().max()),
            (Builtin::ListUnique, [Value::List(all)]) => {
                self.pay(all.len().saturating_mul(all.len()) / 8)?;
                let mut kept: Vec<Value> = Vec::new();
                for v in all.iter() {
                    if !kept.contains(v) {
                        kept.push(v.clone());
                    }
                }
                self.list(kept)
            }
            (Builtin::ListJoin, [Value::List(all), Value::List(more)]) => {
                self.list(all.iter().chain(more.iter()).cloned().collect())
            }
            (Builtin::ListIndex, [Value::List(all), v]) => {
                maybe(all.iter().position(|w| w == v).map(|at| at as i64))
            }
            (Builtin::TimeText, [Value::Int(t)]) => self.string(calendar::text(*t).ok_or(Stop::Refused)?),
            (Builtin::TimeDay, [Value::Int(t)]) => self.string(calendar::day(*t).ok_or(Stop::Refused)?),
            (Builtin::TimeParse, [Value::Str(s)]) => maybe(calendar::parse(s)),
            (Builtin::TimeOf, [Value::Int(y), Value::Int(m), Value::Int(d)]) => {
                maybe(calendar::of(*y, *m, *d))
            }
            (Builtin::TimeAddMonths, [Value::Int(t), Value::Int(n)]) => int(calendar::add_months(*t, *n)),
            (Builtin::TimeFormat, [Value::Int(t), Value::Str(form)]) => {
                let form = calendar::Form::new(form).map_err(|_| Stop::Refused)?;
                self.string(form.write(*t).ok_or(Stop::Refused)?)
            }
            (Builtin::TimeParts, [Value::Int(t)]) => {
                let p = calendar::parts(*t).ok_or(Stop::Refused)?;
                let parts = [p.year, p.month, p.day, p.hour, p.minute, p.second, p.weekday];
                Ok(Value::Struct(TIME, Rc::new(parts.map(Value::Int).into())))
            }
            // An empty text to split by, for example.
            (Builtin::TextSplit | Builtin::TextReplace | Builtin::TextCount, _) => Err(Stop::Refused),
            _ => Err(Stop::Unknown),
        }
    }
}

fn parameters<'a>(f: &'a Function, args: &[Value]) -> Env<'a> {
    f.params.iter().map(|p| p.name.as_str()).zip(args.iter().cloned()).collect()
}

fn numbers(all: &[Value]) -> Res<Vec<i64>> {
    all.iter().map(|v| if let Value::Int(n) = v { Ok(*n) } else { Err(Stop::Unknown) }).collect()
}

/// The text form.
fn shown(v: &Value) -> Res<String> {
    Ok(match v {
        Value::Int(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Str(s) => s.to_string(),
        Value::List(all) => {
            let all = all.iter().map(shown).collect::<Res<Vec<_>>>()?;
            format!("[{}]", all.join(", "))
        }
        _ => return Err(Stop::Unknown),
    })
}
