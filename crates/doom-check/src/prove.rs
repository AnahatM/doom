//! Finds out which contracts always hold, and which calculations never stop the program (SPEC.md 6.9).
//!
//! Each function is followed along its paths with values that nobody knows: a number is a sum of unknowns,
//! a condition is what [`crate::linear`] can decide. A loop forgets what it changes, except for what is found
//! out about one round (`prove_loops.rs`), and a call gives back what the contract of the other function
//! promises. Nothing here makes the program do less: the machine
//! checks every contract and every calculation, proved or not. That is also why this may build on them.
//! Whatever is behind a check can assume that the check passed.
//!
//! What cannot be followed is `checked`. So is everything in a function that is too large for the steps.

#[path = "prove_calls.rs"]
mod calls;
#[path = "prove_exprs.rs"]
mod exprs;
#[path = "prove_forms.rs"]
mod forms;
#[path = "prove_library.rs"]
mod library;
#[path = "prove_lists.rs"]
mod lists;
#[path = "prove_loops.rs"]
mod loops;
#[path = "prove_numbers.rs"]
mod numbers;
#[cfg(test)]
#[path = "prove_random.rs"]
mod random;
#[cfg(test)]
#[path = "prove_tests.rs"]
mod tests;
#[path = "prove_values.rs"]
mod values;
#[path = "prove_why.rs"]
mod why;

use crate::contracts::{self, Promises, Purity};
use crate::linear::{Cond, Solver, Sum, Var};
use crate::routes::Server;
use crate::scope::Scope;
use crate::shown::shown;
use crate::teach::Advice;
use crate::types::{Facts, Shape as T};
use doom_code::accounts::Keeper;
use doom_code::route::Access;
use doom_code::Builtin;
use doom_syntax::{BinOp, Expr, ExprKind, Function, Stmt, StmtKind, UnOp};
use lists::{Collection, Every, Made};
use loops::Ways;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
pub(crate) use why::Open;
use why::{Label, Names};

const LOW: i128 = i64::MIN as i128;
const HIGH: i128 = i64::MAX as i128;
/// Numbers up to this size can be multiplied without a second look.
const ROOT: i128 = 3_037_000_499;
/// Steps for a whole program.
const STEPS: u64 = 20_000_000;
/// A single function gets this part of them at most.
const SHARE: u64 = 4;
/// Paths of one function that are followed at the same time.
const MAX_PATHS: usize = 24;
/// Nested blocks, expressions and calls that are followed.
const MAX_DEPTH: u32 = 110;
/// Conditions that one question looks at.
const MAX_FACTS: usize = 150;
/// With so many facts a question is asked first. They are the nearest ones, and mostly enough.
const NEAR: usize = 50;
/// An invariant with this number or a larger one stands in no source. It is only supposed, and tried.
pub(crate) const SUPPOSED: u32 = 1 << 30;
/// Position in [`Prover::objects`] of the list of all whole numbers.
const NUMBERS: usize = 0;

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
    pub(crate) key: Key,
    /// What the answer hangs on, if it was asked for.
    pub(crate) open: Option<Open>,
    /// For what is only checked, if it was asked for.
    pub advice: Option<Advice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Requires,
    Ensures,
    Invariant,
    Decreases,
    Check,
    /// What a struct promises, where a value of it is made.
    Keeps,
    Overflow,
    Division,
    Index,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Requires => "requires",
            Kind::Ensures => "ensures",
            Kind::Invariant => "invariant",
            Kind::Decreases => "decreases",
            Kind::Check => "check",
            Kind::Keeps => "keeps",
            Kind::Overflow => "overflow",
            Kind::Division => "division",
            Kind::Index => "index",
        }
    }

    /// Whether somebody wrote it down, and it is no calculation that could go wrong by itself.
    pub fn contract(self) -> bool {
        !matches!(self, Kind::Overflow | Kind::Division | Kind::Index)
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
    /// Functions that can stop the program, as far as it is known.
    pub stops: BTreeSet<usize>,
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
    /// Items of a list by their position: those that are written, and unknown ones that got a name. One that
    /// was found in another way is known on one path only, and stands in [`State::met`].
    items: Vec<(Rc<Sum>, Sym)>,
    made: Made,
    /// What it is called where it came up, if somebody asks.
    label: Option<Label>,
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
    /// Statements about all items of a list, as positions in [`Prover::everys`], and when the machine came to
    /// them.
    everys: Vec<(Cond, usize)>,
    /// For which positions each of them was repeated.
    placed: Vec<(usize, Rc<Sum>)>,
    /// Structs whose promises are among the facts, or are about to be.
    promised: Vec<usize>,
    /// Items that were found with what is known here: the list, the position and the item.
    met: Vec<(usize, Rc<Sum>, Sym)>,
}

impl State<'_> {
    fn new() -> Self {
        let (facts, everys, placed) = (Vec::new(), Vec::new(), Vec::new());
        State { env: BTreeMap::new(), facts, everys, placed, promised: Vec::new(), met: Vec::new() }
    }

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

    fn size(&self) -> Size {
        Size {
            facts: self.facts.len(),
            everys: self.everys.len(),
            placed: self.placed.len(),
            promised: self.promised.len(),
            met: self.met.len(),
        }
    }

    /// Forgets what was found out since the state had this size.
    fn shrink(&mut self, to: Size) {
        self.facts.truncate(to.facts);
        self.everys.truncate(to.everys);
        self.placed.truncate(to.placed);
        self.promised.truncate(to.promised);
        self.met.truncate(to.met);
    }
}

/// How much a [`State`] knew at some time.
#[derive(Clone, Copy)]
struct Size {
    facts: usize,
    everys: usize,
    placed: usize,
    promised: usize,
    met: usize,
}

/// Whether something that was calculated can have stopped the program: `None` if it can, and otherwise the
/// functions that must not stop either.
type Quiet = Option<BTreeSet<usize>>;

/// A place in the program where something has to hold.
struct Site {
    line: u32,
    what: String,
    seen: bool,
    /// Whether it held on every path that led here, and on none.
    always: bool,
    never: bool,
    /// Functions that must not stop, because its condition calls them.
    leans: BTreeSet<usize>,
    /// The first time that it was not shown.
    open: Option<Open>,
}

/// By function, kind and place in the function.
pub(crate) type Key = (usize, Kind, u64);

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
    kept: Promises<'a>,
    names: Names,
    ranges: Vec<(i128, i128)>,
    objects: Vec<Object>,
    left: u64,
    /// The module whose code is read, and the function that is followed.
    module: usize,
    function: usize,
    /// Inside a contract or another function: whether anything there can stop the program.
    inner: Option<Quiet>,
    /// Functions that can stop the program in a way that is no site, or for a reason that is one of another
    /// function.
    stops: BTreeSet<usize>,
    /// The functions that each function calls.
    leans: BTreeMap<usize, BTreeSet<usize>>,
    /// Functions whose arguments come from outside.
    entries: BTreeSet<usize>,
    depth: u32,
    /// The function has a part that was not followed.
    lost: bool,
    /// How many loops lie around this one of which a round is only tried. Nothing is noted there.
    tried: u32,
    /// Steps that are left for rounds that are only tried.
    spare: u64,
    everys: Vec<Every<'a>>,
    collections: Vec<Collection<'a>>,
    /// How many statements about all items are being repeated for one of them.
    placing: u32,
    /// Something is only said again that the machine calculated elsewhere, where it was looked at.
    again: bool,
    sites: BTreeMap<Key, Site>,
    /// By function, expression and position of the contract.
    demands: BTreeMap<(usize, u32, u32), Demand>,
    /// What a function without effects answered.
    results: BTreeMap<(usize, Vec<Same>), Sym>,
    quotients: BTreeMap<(Rc<Sum>, Rc<Sum>), Var>,
    products: BTreeMap<(Var, Var), Var>,
    /// The value of each text in the source.
    texts: BTreeMap<String, usize>,
    /// Whether two texts that are not known are the same.
    alike: BTreeMap<(usize, usize), Var>,
    entry: BTreeMap<&'a str, Sym>,
    /// For each loop around this place, the paths of this round that did not come to the end of its body.
    ways: Vec<Ways<'a>>,
}

/// Looks at a whole program. `ask` is for somebody who wants to know everything, and why something is not proved.
/// Without it only contracts are looked at, with the same answers.
pub(crate) fn run(scope: &Scope, facts: &Facts, server: &Server, purity: &Purity, ask: bool) -> Answer {
    run_for(STEPS, None, scope, facts, server, purity, ask).0
}

/// Looks at one function only, with some of these steps. Its own `requires` are not looked at. `stops` are the
/// others that can stop the program.
pub(crate) fn run_one(
    (function, stops): (usize, &BTreeSet<usize>),
    scope: &Scope,
    facts: &Facts,
    server: &Server,
    purity: &Purity,
    steps: &mut u64,
) -> Vec<Proof> {
    let share = (STEPS / 20).min(*steps);
    let (answer, used) = run_for(share, Some((function, stops)), scope, facts, server, purity, false);
    *steps = steps.saturating_sub(used);
    let mut proofs = answer.proofs;
    proofs.retain(|p| p.key.0 == function && p.kind != Kind::Requires);
    proofs
}

/// The answer, and how many steps it took.
fn run_for(
    steps: u64,
    only: Option<(usize, &BTreeSet<usize>)>,
    scope: &Scope,
    facts: &Facts,
    server: &Server,
    purity: &Purity,
    ask: bool,
) -> (Answer, u64) {
    let mut p = Prover {
        scope,
        facts,
        purity,
        kept: Promises::new(scope),
        names: Names::new(ask),
        ranges: Vec::new(),
        objects: Vec::new(),
        left: steps,
        module: 0,
        function: 0,
        inner: None,
        stops: only.map(|(_, stops)| stops.clone()).unwrap_or_default(),
        leans: BTreeMap::new(),
        entries: entries(scope, server),
        depth: 0,
        lost: false,
        tried: 0,
        spare: loops::TRIED.min(steps),
        everys: Vec::new(),
        collections: Vec::new(),
        placing: 0,
        again: false,
        sites: BTreeMap::new(),
        demands: BTreeMap::new(),
        results: BTreeMap::new(),
        quotients: BTreeMap::new(),
        products: BTreeMap::new(),
        texts: BTreeMap::new(),
        alike: BTreeMap::new(),
        entry: BTreeMap::new(),
        ways: Vec::new(),
    };
    // Those that matter for contracts come first, so that all others change nothing about these.
    let bears = |at: &usize| purity.bears.get(*at) == Some(&true) || p.takes(*at);
    let order: Vec<usize> = if let Some((only, _)) = only {
        vec![only]
    } else {
        let (mut first, others): (Vec<usize>, _) = (0..scope.functions.len()).partition(bears);
        first.extend(others.into_iter().filter(|_| ask));
        first
    };
    let first = order.iter().take_while(|at| bears(at)).count();
    let functions = || order.iter().filter_map(|i| Some((*i, scope.functions.get(*i)?)));
    for (i, (module, f)) in functions() {
        p.module = *module;
        p.expect(i, f);
    }
    let mut lost = false;
    for (nth, (i, (module, f))) in functions().enumerate() {
        p.module = *module;
        // One that is too large leaves something for the others.
        let share = if only.is_some() { steps } else { p.left.min(steps / SHARE) };
        let left = std::mem::replace(&mut p.left, share);
        p.follow(i, f);
        p.left += left - share;
        if p.lost {
            lost |= nth < first;
            p.stops.insert(i);
        }
    }
    for ((f, kind, _), site) in &mut p.sites {
        if *kind == Kind::Requires && (lost || p.entries.contains(f)) {
            (site.always, site.never) = (false, false);
        }
    }
    p.lean();
    let used = (steps - p.left) + (loops::TRIED.min(steps) - p.spare);
    (p.answer(), used)
}

/// The functions that the server and the runtime call, and nobody knows with what.
pub(crate) fn entries(scope: &Scope, server: &Server) -> BTreeSet<usize> {
    let served = server.routes.iter().flat_map(|r| match r.route.access {
        Access::Guard(guard) => vec![r.route.handler, guard],
        _ => vec![r.route.handler],
    });
    let login = server.login.iter().flat_map(|(l, _)| match l.keeper {
        Keeper::Program(account) => vec![account, l.page],
        Keeper::Runtime(_) => vec![l.page],
    });
    let tools = server.tools.all.iter().flat_map(|t| [t.handler].into_iter().chain(t.guard()));
    let main = scope.functions.iter().position(|(module, f)| *module == 0 && f.name == "main");
    let jobs = server.jobs.iter().map(|(j, _)| j.handler);
    served.chain(login).chain(tools).chain(jobs).chain(main).collect()
}

impl<'a> Prover<'a> {
    // ---- what there is to prove

    /// Whether the function is given values from outside that have to keep something.
    fn takes(&self, at: usize) -> bool {
        let f = self.scope.functions.get(at).filter(|_| self.entries.contains(&at));
        f.is_some_and(|(module, f)| f.params.iter().any(|p| !self.kept.within(*module, &p.ty).is_empty()))
    }

    fn expect(&mut self, index: usize, f: &'a Function) {
        for (k, c) in f.contracts.iter().enumerate() {
            let kind = if c.ensures { Kind::Ensures } else { Kind::Requires };
            self.site((index, kind, k as u64), c.line, shown(&c.cond));
        }
        let (facts, module, scope) = (self.facts, self.module, self.scope);
        contracts::statements(&f.body, &mut |s| {
            let (claims, decreases) = match &s.kind {
                StmtKind::While(l) => (l.invariants.as_slice(), l.decreases.as_ref()),
                StmtKind::For(l) => (l.invariants.as_slice(), None),
                StmtKind::Check(e) => {
                    return self.site((index, Kind::Check, e.id.into()), s.line, shown(e));
                }
                _ => return,
            };
            for c in claims {
                self.site((index, Kind::Invariant, c.cond.id.into()), c.line, shown(&c.cond));
            }
            if let Some(c) = decreases {
                self.site((index, Kind::Decreases, c.cond.id.into()), c.line, shown(&c.cond));
            }
        });
        let mut found = Vec::new();
        contracts::expressions(&f.body, &mut |e| {
            let of = facts.built.get(&(module, e.id)).and_then(|of| scope.structs.get(*of));
            for (k, c) in of.iter().flat_map(|(_, s)| s.keeps.iter().enumerate()) {
                found.push((Kind::Keeps, promise(e, k), e.line, shown(&c.cond)));
            }
            let kind = match &e.kind {
                ExprKind::Binary(BinOp::Sub | BinOp::Mul, ..) => Kind::Overflow,
                ExprKind::Binary(BinOp::Add, ..) if facts.sums.contains(&(module, e.id)) => Kind::Overflow,
                ExprKind::Unary(UnOp::Neg, a) if !matches!(a.kind, ExprKind::Int(_)) => Kind::Overflow,
                ExprKind::Binary(BinOp::Div | BinOp::Mod, ..) => Kind::Division,
                ExprKind::Index(..) if facts.lists.contains(&(module, e.id)) => Kind::Index,
                ExprKind::Call(name, _) if slices(name) => Kind::Index,
                ExprKind::Call(name, _) if name == Builtin::ListSum.name() => Kind::Overflow,
                _ => return,
            };
            found.push((kind, e.id.into(), e.line, shown(e)));
        });
        for (kind, id, line, what) in found {
            self.site((index, kind, id), line, what);
        }
    }

    fn site(&mut self, key: Key, line: u32, what: String) {
        let leans = BTreeSet::new();
        self.sites
            .insert(key, Site { line, what, seen: false, always: true, never: true, leans, open: None });
    }

    /// A contract is only proved if the functions that it calls never stop the program either, and those that
    /// they call.
    fn lean(&mut self) {
        let own = |(key, site): (&Key, &Site)| (key.1 != Kind::Requires && !site.always).then_some(key.0);
        self.stops.extend(self.sites.iter().filter_map(own));
        let mut callers: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (f, on) in &self.leans {
            on.iter().for_each(|to| callers.entry(*to).or_default().push(*f));
        }
        let mut claims: BTreeMap<usize, Vec<Key>> = BTreeMap::new();
        for (key, site) in &self.sites {
            site.leans.iter().for_each(|to| claims.entry(*to).or_default().push(*key));
        }
        let mut next: Vec<usize> = self.stops.iter().copied().collect();
        while let Some(f) = next.pop() {
            for key in claims.get(&f).into_iter().flatten() {
                let Some(site) = self.sites.get_mut(key) else { continue };
                if site.always && self.names.asked() {
                    site.open = Some(Open::Stops(f));
                }
                site.always = false;
                if key.1 != Kind::Requires && self.stops.insert(key.0) {
                    next.push(key.0);
                }
            }
            for caller in callers.get(&f).into_iter().flatten() {
                if self.stops.insert(*caller) {
                    next.push(*caller);
                }
            }
        }
    }

    fn answer(self) -> Answer {
        let owner = |f: usize| self.scope.functions.get(f).map(|(module, f)| (*module, f.name.clone()));
        let mut broken = Vec::new();
        for ((f, ..), d) in self.demands.into_iter().filter(|(_, d)| d.never) {
            let module = owner(f).map_or(0, |o| o.0);
            broken.push(Broken { module, line: d.line, msg: d.msg });
        }
        let mut proofs = Vec::new();
        for (key @ (f, kind, _), site) in self.sites {
            let Some((module, function)) = owner(f) else { continue };
            let found = match site.seen {
                // Nothing leads here. A function that nobody calls may still be called later.
                false if kind == Kind::Requires || !site.always => Found::Checked,
                false => Found::Proved,
                true if site.always => Found::Proved,
                true if site.never => Found::Broken,
                true => Found::Checked,
            };
            if kind.contract() && kind != Kind::Requires && found == Found::Broken {
                let msg = match kind {
                    Kind::Keeps => {
                        format!("this value never keeps the promise of its struct, '{}'", site.what)
                    }
                    Kind::Check => format!("'check {}' never holds", site.what),
                    kind => format!("'{function}' never keeps its contract '{} {}'", kind.name(), site.what),
                };
                broken.push(Broken { module, line: site.line, msg });
            }
            let (line, what, open) = (site.line, site.what, site.open);
            proofs.push(Proof { module, function, line, kind, what, found, key, open, advice: None });
        }
        proofs.sort_by_key(|a| (a.module, a.line));
        Answer { proofs, broken, stops: self.stops }
    }

    fn follow(&mut self, index: usize, f: &'a Function) {
        self.function = index;
        self.lost = false;
        self.ranges.clear();
        self.objects.clear();
        self.results.clear();
        self.quotients.clear();
        self.products.clear();
        self.texts.clear();
        self.alike.clear();
        self.everys.clear();
        self.collections.clear();
        self.names.clear();
        self.object(T::List(Rc::new(T::Int)));
        let mut st = State::new();
        for p in &f.params {
            let ty = self.ty(self.module, &p.ty);
            self.names.now(|| Label::plain(&p.name));
            st.env.insert(&p.name, self.fresh(&ty));
        }
        if self.entries.contains(&index) {
            f.params.iter().for_each(|p| self.received(&p.ty, &st));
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
            for (_, site) in self.sites.range_mut((index, Kind::Requires, 0)..=(index, Kind::Index, u64::MAX))
            {
                (site.always, site.never) = (false, false);
                site.open = Some(Open::Lost).filter(|_| self.names.asked());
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
        self.pay(20 + st.facts.len());
        if self.left == 0 {
            return false;
        }
        let mut wanted = Vec::new();
        goal.vars(&mut wanted);
        let mut before = 0;
        for near in [NEAR, MAX_FACTS] {
            let mut conds = self.connected(st, &wanted, near);
            // Nothing more is known about it.
            if conds.len() == before {
                break;
            }
            before = conds.len();
            conds.push(goal.not());
            let found = Solver { ranges: &self.ranges, left: &mut self.left }.never(conds);
            self.lost |= self.left == 0;
            if found {
                return true;
            }
        }
        // Without any fact there is still the question itself.
        before == 0 && Solver { ranges: &self.ranges, left: &mut self.left }.never(vec![goal.not()])
    }

    /// What is known on this path about these variables, also by way of others. In a long function nearly
    /// everything hangs together somehow, so there are not many more than `near` of them, the nearest ones.
    fn connected(&mut self, st: &State, wanted: &[Var], near: usize) -> Vec<Cond> {
        let mut known: BTreeSet<Var> = wanted.iter().copied().collect();
        // Only what is connected with the question can answer it. Without a question, anything can.
        let any = known.is_empty();
        let mut used = vec![any; st.facts.len()];
        let mut count = 0;
        let mut grows = !any;
        while grows && count < near {
            grows = false;
            self.pay(st.facts.len());
            let mut next = Vec::new();
            for (used, fact) in used.iter_mut().zip(&st.facts) {
                if !*used && fact.vars.iter().any(|v| known.contains(v)) {
                    next.extend(fact.vars.iter().copied());
                    (*used, grows) = (true, true);
                    count += 1;
                }
            }
            known.extend(next);
        }
        let mut conds: Vec<Cond> =
            st.facts.iter().zip(used).filter(|(_, used)| *used).map(|(f, _)| f.cond.clone()).collect();
        conds.drain(..conds.len().saturating_sub(MAX_FACTS));
        conds
    }

    /// Something that stops the program unless it holds. After it, it holds.
    fn must(&mut self, kind: Kind, e: &Expr, goal: Option<Cond>, st: &mut State<'a>) {
        if self.tried > 0 {
            return st.know(goal);
        }
        let always = goal.as_ref().is_some_and(|g| self.sure(st, g));
        if let Some(quiet) = &mut self.inner {
            if !always {
                *quiet = None;
            }
        } else {
            let never = !always && goal.as_ref().is_some_and(|g| self.sure(st, &g.not()));
            let key = (self.function, kind, e.id.into());
            self.ask(key, always, goal.as_ref(), None);
            self.saw(key, always, never, Some(BTreeSet::new()));
        }
        if !always {
            st.know(goal);
        }
    }

    /// What was calculated here can stop the program as `quiet` says.
    fn can_stop(&mut self, quiet: Quiet) {
        if let Some(own) = &mut self.inner {
            *own = own.take().zip(quiet).map(|(mut own, more)| {
                own.extend(more);
                own
            });
        } else if self.tried == 0 {
            match quiet {
                None => drop(self.stops.insert(self.function)),
                Some(on) if on.is_empty() => {}
                Some(on) => self.leans.entry(self.function).or_default().extend(on),
            }
        }
    }

    /// A condition of a contract that stands here. `false` if it never holds, and the program goes no further.
    fn claim(&mut self, kind: Kind, cond: &'a Expr, st: &mut State<'a>) -> bool {
        let (holds, quiet) = self.quietly(|p| p.truth(cond, st));
        self.judge((self.function, kind, cond.id.into()), Some(holds), quiet, st)
    }

    /// Notes whether a contract holds here, and goes on where it does. `quiet` is about its condition.
    fn judge(&mut self, key: Key, goal: Option<Cond>, quiet: Quiet, st: &mut State<'a>) -> bool {
        if self.inner.is_some() {
            self.can_stop(quiet.clone());
        }
        if self.tried > 0 {
            st.know(goal);
            return true;
        }
        let holds = goal.as_ref().is_some_and(|g| self.sure(st, g));
        let never = !holds && goal.as_ref().is_some_and(|g| self.sure(st, &g.not()));
        if self.inner.is_none() {
            self.ask(key, holds && quiet.is_some(), goal.as_ref(), None);
            self.saw(key, holds, never && !self.denies(key), quiet);
        } else if !holds {
            self.can_stop(None);
        }
        if !holds {
            st.know(goal);
        }
        !never
    }

    /// `check false` says that nothing leads here, so it is no mistake that it never holds.
    fn denies(&self, key: Key) -> bool {
        key.1 == Kind::Check && self.sites.get(&key).is_some_and(|s| s.what == "false")
    }

    /// `quiet` is about what was calculated to find that out.
    fn saw(&mut self, key: Key, always: bool, never: bool, quiet: Quiet) {
        if self.tried > 0 {
            return;
        }
        if let Some(site) = self.sites.get_mut(&key) {
            site.seen = true;
            site.always &= always && quiet.is_some();
            site.never &= never;
            site.leans.extend(quiet.into_iter().flatten());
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
                self.pay(1 + st.facts.len() + st.env.len() + st.placed.len());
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
                self.called(&v, name);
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
            StmtKind::LetElse(name, value, other) => {
                let value = self.expr(value, &mut st);
                let (holds, inner) = self.option(&value);
                if self.tried > 0 || !self.sure(&st, &holds) {
                    let mut no = st.clone();
                    no.assume(holds.not());
                    // The block leaves, so nothing comes back from it.
                    self.block(other, vec![no]);
                }
                if self.tried > 0 || !self.sure(&st, &holds.not()) {
                    st.assume(holds);
                    self.called(&inner, name);
                    st.env.insert(name, inner);
                    out.push(st);
                }
            }
            StmtKind::Choose(value, arms) => self.choose_stmt(value, arms, st, out),
            StmtKind::Break => self.ways.last_mut().into_iter().for_each(|w| w.left.push(st.clone())),
            StmtKind::Continue => self.ways.last_mut().into_iter().for_each(|w| w.again.push(st.clone())),
            StmtKind::Check(cond) => {
                if self.claim(Kind::Check, cond, &mut st) {
                    out.push(st);
                }
            }
            StmtKind::While(l) => self.repeat(l, s.line, st, out),
            StmtKind::For(l) => self.iterate(l, s.line, st, out),
        }
    }

    /// Both ways that a condition can go on. `bound` is the name that `some(name)` gives a value.
    fn fork(
        &mut self,
        st: State<'a>,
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
        self.go_on(st, ends, &[then, other], out);
    }

    /// Goes on with the `ends` of several ways that began with `st`.
    fn go_on(
        &mut self,
        mut st: State<'a>,
        mut ends: Vec<State<'a>>,
        ways: &[&'a [Stmt]],
        out: &mut Vec<State<'a>>,
    ) {
        if ends.len() > 1 && out.len() + ends.len() > MAX_PATHS {
            // Too many. Go on from before, and forget what the ways changed.
            self.forget(&mut st, ways, None);
            ends = vec![st];
        }
        out.append(&mut ends);
    }

    /// Variables that these statements change can have any value afterwards.
    /// `line` is where the loop begins that they stand in.
    fn forget(&mut self, st: &mut State<'a>, bodies: &[&'a [Stmt]], line: Option<u32>) {
        let changed: BTreeSet<&str> = bodies.iter().flat_map(|b| contracts::assigned(b)).collect();
        for (name, v) in st.env.iter_mut().filter(|(name, _)| changed.contains(**name)) {
            let ty = self.kind(v);
            self.names.now(|| Label { text: (*name).into(), changed: line });
            *v = self.fresh(&ty);
        }
    }

    /// The function returns: now its promises count.
    fn leave(&mut self, f: &'a Function, result: Option<Sym>, st: &mut State<'a>) {
        if self.tried > 0 {
            return;
        }
        for (k, c) in f.contracts.iter().enumerate().filter(|(_, c)| c.ensures) {
            let mut env = self.entry.clone();
            env.extend(result.iter().map(|v| (contracts::RESULT, v.clone())));
            let (cond, quiet) = self.contract(self.module, &c.cond, env, st);
            let holds = self.sure(st, &cond);
            let never = !holds && self.sure(st, &cond.not());
            let key = (self.function, Kind::Ensures, k as u64);
            self.ask(key, holds && quiet.is_some(), Some(&cond), None);
            self.saw(key, holds, never, quiet);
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

/// The place where this expression makes a value that has to keep the promise with this number.
pub(crate) fn promise(e: &Expr, number: usize) -> u64 {
    u64::from(e.id) << 32 | number as u64
}

fn slices(name: &str) -> bool {
    matches!(Builtin::from_source(name), Some(Builtin::TextSlice | Builtin::ListSlice))
}
