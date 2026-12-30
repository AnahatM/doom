//! Finds out which contracts always hold, and which calculations never stop the program (SPEC.md 6.9).
//!
//! Each function is followed along its paths with values that nobody knows: a number is a sum of unknowns,
//! a condition is what [`crate::linear`] can decide. A loop forgets what it changes, and a call gives back
//! what the contract of the other function promises. Nothing here makes the program do less: the machine
//! checks every contract and every calculation, proved or not. That is also why this may build on them.
//! Whatever is behind a check can assume that the check passed.
//!
//! What cannot be followed is `checked`. So is everything in a function that is too large for the steps.

#[path = "prove_calls.rs"]
mod calls;
#[path = "prove_exprs.rs"]
mod exprs;
#[cfg(test)]
#[path = "prove_tests.rs"]
mod tests;
#[path = "prove_values.rs"]
mod values;

use crate::contracts::{self, Purity};
use crate::linear::{Cond, Solver, Sum, Var};
use crate::routes::Server;
use crate::scope::Scope;
use crate::shown::shown;
use crate::types::Facts;
use doom_code::route::Access;
use doom_code::Builtin;
use doom_syntax::{BinOp, Expr, ExprKind, For, Function, Stmt, StmtKind, UnOp};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

const LOW: i128 = i64::MIN as i128;
const HIGH: i128 = i64::MAX as i128;
/// Numbers up to this size can be multiplied without a second look.
const ROOT: i128 = 3_037_000_499;
/// Steps for a whole program.
const STEPS: u64 = 20_000_000;
/// Paths of one function that are followed at the same time.
const MAX_PATHS: usize = 24;
/// Nested blocks, expressions and calls that are followed.
const MAX_DEPTH: u32 = 110;
/// Conditions that one question looks at.
const MAX_FACTS: usize = 150;

/// What was found out about one contract or calculation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proof {
    pub module: usize,
    pub function: String,
    pub line: u32,
    pub kind: Kind,
    /// As it stands in the source, without the text of strings.
    pub what: String,
    pub found: Found,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Requires,
    Ensures,
    Overflow,
    Division,
    Index,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Requires => "requires",
            Kind::Ensures => "ensures",
            Kind::Overflow => "overflow",
            Kind::Division => "division",
            Kind::Index => "index",
        }
    }

    pub fn contract(self) -> bool {
        matches!(self, Kind::Requires | Kind::Ensures)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// It holds whenever the program gets there.
    Proved,
    /// The machine will find out.
    Checked,
    /// It never holds when the program gets there.
    Broken,
}

/// A call that breaks a contract every time.
pub(crate) struct Broken {
    pub module: usize,
    pub line: u32,
    pub msg: String,
}

pub(crate) struct Answer {
    pub proofs: Vec<Proof>,
    pub broken: Vec<Broken>,
}

/// The type of a value, as far as it matters here.
#[derive(Debug, Clone, PartialEq, Eq)]
enum T {
    Int,
    Bool,
    Str,
    List(Rc<T>),
    Map(Rc<T>),
    Option(Rc<T>),
    Struct(usize),
    Other,
}

#[derive(Debug, Clone)]
enum Sym {
    Int(Rc<Sum>),
    Bool(Cond),
    /// Position in [`Prover::objects`].
    Object(usize),
    Any,
}

/// A value with parts. What was once found out about a part stays the same, because values never change.
#[derive(Debug)]
struct Object {
    ty: T,
    len: Option<Rc<Sum>>,
    /// The text of a literal.
    text: Option<String>,
    /// Whether an Option holds a value, and which.
    some: Option<Cond>,
    inner: Option<Sym>,
    fields: BTreeMap<String, Sym>,
    /// Where the other fields of `x with { ... }` are.
    base: Option<usize>,
    items: Vec<(Rc<Sum>, Sym)>,
    /// The smallest item of a range, and the first number after it.
    within: Option<(Rc<Sum>, Rc<Sum>)>,
}

#[derive(Debug, Clone)]
struct Fact {
    cond: Cond,
    vars: Rc<[Var]>,
}

/// One path through a function: its variables, and what is known to hold.
#[derive(Debug, Clone)]
struct State<'a> {
    env: BTreeMap<&'a str, Sym>,
    facts: Vec<Fact>,
}

impl State<'_> {
    fn assume(&mut self, cond: Cond) {
        if cond != Cond::Is(true) {
            let mut vars = Vec::new();
            cond.vars(&mut vars);
            vars.sort_unstable();
            vars.dedup();
            self.facts.push(Fact { cond, vars: vars.into() });
        }
    }

    fn know(&mut self, cond: Option<Cond>) {
        cond.into_iter().for_each(|c| self.assume(c));
    }
}

/// A place in the program where something has to hold.
struct Site {
    line: u32,
    what: String,
    seen: bool,
    /// Whether it held on every path that led here, and on none.
    always: bool,
    never: bool,
}

/// A call and one `requires` of the function that it calls.
struct Demand {
    line: u32,
    never: bool,
    msg: String,
}

/// An argument that is the same whenever it looks the same.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Same {
    Int(Sum),
    Bool(bool),
    Object(usize),
}

struct Prover<'a> {
    scope: &'a Scope<'a>,
    facts: &'a Facts<'a>,
    purity: &'a Purity,
    ranges: Vec<(i128, i128)>,
    objects: Vec<Object>,
    left: u64,
    /// The module whose code is read, and the function that is followed.
    module: usize,
    function: usize,
    /// Inside a contract or another function: whether every calculation there is sure to succeed.
    inner: Option<bool>,
    depth: u32,
    /// The function has a part that was not followed.
    lost: bool,
    sites: BTreeMap<(usize, Kind, u32), Site>,
    /// By function, expression and position of the contract.
    demands: BTreeMap<(usize, u32, u32), Demand>,
    /// What a function without effects answered.
    results: BTreeMap<(usize, Vec<Same>), Sym>,
    quotients: BTreeMap<(Rc<Sum>, i128), Var>,
    entry: BTreeMap<&'a str, Sym>,
}

pub(crate) fn run(scope: &Scope, facts: &Facts, server: &Server, purity: &Purity) -> Answer {
    let mut p = Prover {
        scope,
        facts,
        purity,
        ranges: Vec::new(),
        objects: Vec::new(),
        left: STEPS,
        module: 0,
        function: 0,
        inner: None,
        depth: 0,
        lost: false,
        sites: BTreeMap::new(),
        demands: BTreeMap::new(),
        results: BTreeMap::new(),
        quotients: BTreeMap::new(),
        entry: BTreeMap::new(),
    };
    for (i, (module, f)) in scope.functions.iter().enumerate() {
        p.module = *module;
        p.expect(i, f);
    }
    let mut lost = false;
    for (i, (module, f)) in scope.functions.iter().enumerate() {
        p.module = *module;
        p.follow(i, f);
        lost |= p.lost;
    }
    // The server and the runtime call these, and nobody knows with what.
    let served = server.routes.iter().flat_map(|r| match r.route.access {
        Access::Guard(guard) => vec![r.route.handler, guard],
        _ => vec![r.route.handler],
    });
    let login = server.login.iter().flat_map(|(l, _)| [l.account, l.page]);
    let main = scope.functions.iter().position(|(module, f)| *module == 0 && f.name == "main");
    let entries: BTreeSet<usize> = served.chain(login).chain(main).collect();
    for ((f, kind, _), site) in &mut p.sites {
        if *kind == Kind::Requires && (lost || entries.contains(f)) {
            (site.always, site.never) = (false, false);
        }
    }
    p.answer()
}

impl<'a> Prover<'a> {
    // ---- what there is to prove

    fn expect(&mut self, index: usize, f: &'a Function) {
        for (k, c) in f.contracts.iter().enumerate() {
            let kind = if c.ensures { Kind::Ensures } else { Kind::Requires };
            self.site(index, kind, k as u32, c.line, shown(&c.cond));
        }
        let (facts, module) = (self.facts, self.module);
        let mut found = Vec::new();
        contracts::expressions(&f.body, &mut |e| {
            let kind = match &e.kind {
                ExprKind::Binary(BinOp::Sub | BinOp::Mul, ..) => Kind::Overflow,
                ExprKind::Binary(BinOp::Add, ..) if facts.sums.contains(&(module, e.id)) => Kind::Overflow,
                ExprKind::Unary(UnOp::Neg, a) if !matches!(a.kind, ExprKind::Int(_)) => Kind::Overflow,
                ExprKind::Binary(BinOp::Div | BinOp::Mod, ..) => Kind::Division,
                ExprKind::Index(..) if facts.lists.contains(&(module, e.id)) => Kind::Index,
                ExprKind::Call(name, _) if slices(name) => Kind::Index,
                _ => return,
            };
            found.push((kind, e.id, e.line, shown(e)));
        });
        for (kind, id, line, what) in found {
            self.site(index, kind, id, line, what);
        }
    }

    fn site(&mut self, f: usize, kind: Kind, id: u32, line: u32, what: String) {
        self.sites.insert((f, kind, id), Site { line, what, seen: false, always: true, never: true });
    }

    fn answer(self) -> Answer {
        let owner = |f: usize| self.scope.functions.get(f).map(|(module, f)| (*module, f.name.clone()));
        let mut broken = Vec::new();
        for ((f, ..), d) in self.demands.into_iter().filter(|(_, d)| d.never) {
            let module = owner(f).map_or(0, |o| o.0);
            broken.push(Broken { module, line: d.line, msg: d.msg });
        }
        let mut proofs = Vec::new();
        for ((f, kind, _), site) in self.sites {
            let Some((module, function)) = owner(f) else { continue };
            let found = match site.seen {
                // Nothing leads here. A function that nobody calls may still be called later.
                false if kind == Kind::Requires || !site.always => Found::Checked,
                false => Found::Proved,
                true if site.always => Found::Proved,
                true if site.never => Found::Broken,
                true => Found::Checked,
            };
            if kind == Kind::Ensures && found == Found::Broken {
                let msg = format!("'{function}' never keeps its contract 'ensures {}'", site.what);
                broken.push(Broken { module, line: site.line, msg });
            }
            proofs.push(Proof { module, function, line: site.line, kind, what: site.what, found });
        }
        proofs.sort_by_key(|a| (a.module, a.line));
        Answer { proofs, broken }
    }

    fn follow(&mut self, index: usize, f: &'a Function) {
        self.function = index;
        self.lost = false;
        self.ranges.clear();
        self.objects.clear();
        self.results.clear();
        self.quotients.clear();
        let mut st = State { env: BTreeMap::new(), facts: Vec::new() };
        for p in &f.params {
            let ty = self.ty(self.module, &p.ty);
            st.env.insert(&p.name, self.fresh(&ty));
        }
        self.entry = st.env.clone();
        for c in f.contracts.iter().filter(|c| !c.ensures) {
            let (cond, _) = self.contract(self.module, &c.cond, self.entry.clone(), &mut st);
            st.assume(cond);
        }
        for mut st in self.block(&f.body, vec![st]) {
            self.leave(f, None, &mut st);
        }
        if self.lost {
            for (_, site) in self.sites.range_mut((index, Kind::Requires, 0)..=(index, Kind::Index, u32::MAX))
            {
                (site.always, site.never) = (false, false);
            }
            for (_, d) in self.demands.range_mut((index, 0, 0)..=(index, u32::MAX, u32::MAX)) {
                d.never = false;
            }
        }
    }

    // ---- questions

    fn pay(&mut self, n: usize) {
        self.left = self.left.saturating_sub(n as u64);
        self.lost |= self.left == 0;
    }

    /// Whether `goal` holds whenever this path is taken.
    fn sure(&mut self, st: &State, goal: &Cond) -> bool {
        if *goal == Cond::Is(true) {
            return true;
        }
        self.pay(20 + 4 * st.facts.len());
        if self.left == 0 {
            return false;
        }
        let mut wanted = Vec::new();
        goal.vars(&mut wanted);
        let mut known: BTreeSet<Var> = wanted.into_iter().collect();
        // Only what is connected with the question can answer it. Without a question, anything can.
        let any = known.is_empty();
        let mut used = vec![any; st.facts.len()];
        let mut grows = !any;
        while grows {
            grows = false;
            self.pay(4 * st.facts.len());
            for (used, fact) in used.iter_mut().zip(&st.facts) {
                if !*used && fact.vars.iter().any(|v| known.contains(v)) {
                    known.extend(fact.vars.iter().copied());
                    (*used, grows) = (true, true);
                }
            }
        }
        let mut conds: Vec<Cond> =
            st.facts.iter().zip(used).filter(|(_, used)| *used).map(|(f, _)| f.cond.clone()).collect();
        conds.drain(..conds.len().saturating_sub(MAX_FACTS));
        conds.push(goal.not());
        let found = Solver { ranges: &self.ranges, left: &mut self.left }.never(conds);
        self.lost |= self.left == 0;
        found
    }

    /// Something that stops the program unless it holds. After it, it holds.
    fn must(&mut self, kind: Kind, e: &Expr, goal: Option<Cond>, st: &mut State<'a>) {
        let always = goal.as_ref().is_some_and(|g| self.sure(st, g));
        if let Some(clean) = &mut self.inner {
            *clean &= always;
        } else {
            let never = !always && goal.as_ref().is_some_and(|g| self.sure(st, &g.not()));
            self.saw((self.function, kind, e.id), always, never);
        }
        if !always {
            st.know(goal);
        }
    }

    fn saw(&mut self, key: (usize, Kind, u32), always: bool, never: bool) {
        if let Some(site) = self.sites.get_mut(&key) {
            site.seen = true;
            site.always &= always;
            site.never &= never;
        }
    }

    // ---- statements

    /// Follows every path through the statements, and gives those that reach the end.
    fn block(&mut self, stmts: &'a [Stmt], mut paths: Vec<State<'a>>) -> Vec<State<'a>> {
        if self.depth >= MAX_DEPTH {
            self.lost = true;
            return Vec::new();
        }
        self.depth += 1;
        for s in stmts {
            if paths.is_empty() || self.lost {
                break;
            }
            let mut out = Vec::new();
            for st in paths {
                self.pay(1 + 4 * (st.facts.len() + st.env.len()));
                self.stmt(s, st, &mut out);
            }
            paths = out;
        }
        self.depth -= 1;
        paths
    }

    fn stmt(&mut self, s: &'a Stmt, mut st: State<'a>, out: &mut Vec<State<'a>>) {
        match &s.kind {
            StmtKind::Let(name, e) | StmtKind::Assign(name, e) => {
                let v = self.expr(e, &mut st);
                let v = match v {
                    // A condition that would grow with every use gets a name instead.
                    Sym::Bool(c) if !c.handy() => Sym::Bool(self.maybe()),
                    v => v,
                };
                st.env.insert(name, v);
                out.push(st);
            }
            StmtKind::Expr(e) => {
                self.expr(e, &mut st);
                out.push(st);
            }
            StmtKind::Return(e) => {
                let v = e.as_ref().map(|e| self.expr(e, &mut st));
                let scope = self.scope;
                if let Some((_, f)) = scope.functions.get(self.function) {
                    self.leave(f, v, &mut st);
                }
            }
            StmtKind::If(cond, then, other) => {
                let holds = self.truth(cond, &mut st);
                self.fork(st, &holds, (then, None), other, out);
            }
            StmtKind::Match(value, (name, some), none) => {
                let value = self.expr(value, &mut st);
                let (holds, inner) = self.option(&value);
                self.fork(st, &holds, (some, Some((name, inner))), none, out);
            }
            StmtKind::While(cond, body) => {
                self.forget(&mut st, &[body]);
                let holds = self.truth(cond, &mut st);
                if !self.sure(&st, &holds.not()) {
                    let mut again = st.clone();
                    again.assume(holds.clone());
                    self.block(body, vec![again]);
                }
                if !self.sure(&st, &holds) {
                    st.assume(holds.not());
                    out.push(st);
                }
            }
            StmtKind::For(l) => self.iterate(l, st, out),
        }
    }

    fn iterate(&mut self, l: &'a For, mut st: State<'a>, out: &mut Vec<State<'a>>) {
        let over = self.expr(&l.over, &mut st);
        self.forget(&mut st, &[&l.body]);
        let mut again = st.clone();
        let len = self.len(&over);
        again.know(Cond::at_most(&Sum::constant(1), &len));
        let item = match (&l.key, self.kind(&over)) {
            (Some(_), T::Map(t)) => self.fresh(&t),
            (Some(_), _) => Sym::Any,
            (None, _) => self.item(&over, None, &mut again),
        };
        if let Some(key) = &l.key {
            let text = self.fresh(&T::Str);
            again.env.insert(key, text);
        }
        again.env.insert(&l.item, item);
        self.block(&l.body, vec![again]);
        out.push(st);
    }

    /// Both ways that a condition can go on. `bound` is the name that `some(name)` gives a value.
    fn fork(
        &mut self,
        mut st: State<'a>,
        holds: &Cond,
        (then, bound): (&'a [Stmt], Option<(&'a str, Sym)>),
        other: &'a [Stmt],
        out: &mut Vec<State<'a>>,
    ) {
        let mut ends = Vec::new();
        if !self.sure(&st, &holds.not()) {
            let mut yes = st.clone();
            yes.assume(holds.clone());
            let name = bound.as_ref().map(|(name, _)| *name);
            let old = bound.and_then(|(name, v)| yes.env.insert(name, v));
            for mut end in self.block(then, vec![yes]) {
                if let Some(name) = name {
                    restore(&mut end.env, name, old.clone());
                }
                ends.push(end);
            }
        }
        if !self.sure(&st, holds) {
            let mut no = st.clone();
            no.assume(holds.not());
            ends.extend(self.block(other, vec![no]));
        }
        if ends.len() > 1 && out.len() + ends.len() > MAX_PATHS {
            // Too many. Go on from before, and forget what the two ways changed.
            self.forget(&mut st, &[then, other]);
            ends = vec![st];
        }
        out.append(&mut ends);
    }

    /// Variables that these statements change can have any value afterwards.
    fn forget(&mut self, st: &mut State<'a>, bodies: &[&'a [Stmt]]) {
        let changed: BTreeSet<&str> = bodies.iter().flat_map(|b| contracts::assigned(b)).collect();
        for (_, v) in st.env.iter_mut().filter(|(name, _)| changed.contains(**name)) {
            let ty = self.kind(v);
            *v = self.fresh(&ty);
        }
    }

    /// The function returns: now its promises count.
    fn leave(&mut self, f: &'a Function, result: Option<Sym>, st: &mut State<'a>) {
        for (k, c) in f.contracts.iter().enumerate().filter(|(_, c)| c.ensures) {
            let mut env = self.entry.clone();
            env.extend(result.iter().map(|v| (contracts::RESULT, v.clone())));
            let (cond, clean) = self.contract(self.module, &c.cond, env, st);
            let holds = self.sure(st, &cond);
            let never = !holds && self.sure(st, &cond.not());
            self.saw((self.function, Kind::Ensures, k as u32), holds && clean, never);
            if !holds {
                st.assume(cond);
            }
        }
    }
}

fn restore<'a>(env: &mut BTreeMap<&'a str, Sym>, name: &'a str, old: Option<Sym>) {
    match old {
        Some(v) => drop(env.insert(name, v)),
        None => drop(env.remove(name)),
    }
}

fn slices(name: &str) -> bool {
    matches!(Builtin::from_source(name), Some(Builtin::TextSlice | Builtin::ListSlice))
}
