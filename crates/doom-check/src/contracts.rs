//! What a contract may say (SPEC.md section 6.9): it looks at values and does nothing, and it does not
//! need the function that it is about.

use crate::scope::Scope;
use crate::Report;
use doom_code::Builtin;
use doom_syntax::{Claim, Expr, ExprKind, Function, Stmt, StmtKind, Struct, TypeExpr};
use std::collections::{BTreeSet, HashSet};

/// What an `ensures` calls the value that the function returns.
pub(crate) const RESULT: &str = "result";
/// What an `invariant` of a `for` calls the number of rounds that are over.
pub(crate) const DONE: &str = "done";

/// Whether the answer of a built-in depends on its arguments only, and nothing else comes of the call.
pub(crate) fn pure(b: Builtin) -> bool {
    b.takes_apart()
        || matches!(
            b,
            Builtin::Len
                | Builtin::Str
                | Builtin::Int
                | Builtin::Push
                | Builtin::Map
                | Builtin::Put
                | Builtin::Keys
                | Builtin::Hash
                | Builtin::Hmac
                | Builtin::IdParse
                | Builtin::JsonBuild
                | Builtin::JsonParse
                | Builtin::JsonRead
                | Builtin::JsonSchema
                | Builtin::UploadName
                | Builtin::UploadSize
                | Builtin::UploadKind
                | Builtin::UploadText
        )
}

/// Every expression in `e`, from the outside in. The parser bounds the height of an expression.
pub(crate) fn inside<'a>(e: &'a Expr, f: &mut impl FnMut(&'a Expr)) {
    f(e);
    e.children(&mut |child| inside(child, f));
}

/// Whether an expression reads the variable `name`.
pub(crate) fn mentions(e: &Expr, name: &str) -> bool {
    let mut found = false;
    inside(e, &mut |e| {
        found |= matches!(&e.kind, ExprKind::Var(v) if v == name);
    });
    found
}

/// The conditions of `invariants` that speak of [`DONE`].
pub(crate) fn counts(invariants: &[Claim]) -> bool {
    invariants.iter().any(|c| mentions(&c.cond, DONE))
}

/// Every statement, also in the blocks of others.
pub(crate) fn statements<'a>(body: &'a [Stmt], f: &mut impl FnMut(&'a Stmt)) {
    for s in body {
        f(s);
        s.blocks().for_each(|b| statements(b, f));
    }
}

/// The expressions that stand in a statement itself, without those of contracts.
pub(crate) fn expressions<'a>(body: &'a [Stmt], f: &mut impl FnMut(&'a Expr)) {
    statements(body, &mut |s| s.expr().into_iter().for_each(|e| inside(e, f)));
}

/// Every condition that a function promises: at its head, at its loops and with `check`, and what a loop
/// decreases.
pub(crate) fn claims(f: &Function) -> Vec<&Expr> {
    let mut all: Vec<&Expr> = f.contracts.iter().map(|c| &c.cond).collect();
    statements(&f.body, &mut |s| all.extend(s.claims()));
    all
}

/// Every expression of a function, also those of what it promises. Says whether it promises anything.
pub(crate) fn whole<'a>(f: &'a Function, see: &mut impl FnMut(&'a Expr)) -> bool {
    let mut promises = !f.contracts.is_empty();
    f.contracts.iter().for_each(|c| inside(&c.cond, see));
    statements(&f.body, &mut |s| {
        s.expr().into_iter().for_each(|e| inside(e, see));
        for c in s.claims() {
            promises = true;
            inside(c, see);
        }
    });
    promises
}

/// How many nodes an expression has.
pub(crate) fn parts(e: &Expr) -> usize {
    let mut n = 0;
    inside(e, &mut |_| n += 1);
    n
}

pub(crate) fn returns(body: &[Stmt]) -> usize {
    let mut n = 0;
    statements(body, &mut |s| n += usize::from(matches!(s.kind, StmtKind::Return(_))));
    n
}

/// The variables that get a value in these statements.
pub(crate) fn assigned(body: &[Stmt]) -> HashSet<&str> {
    let mut names = HashSet::new();
    statements(body, &mut |s| {
        if let StmtKind::Let(name, _) | StmtKind::LetElse(name, ..) | StmtKind::Assign(name, _) = &s.kind {
            names.insert(name.as_str());
        }
    });
    names
}

/// Which functions a contract may call.
pub(crate) struct Purity {
    pub pure: Vec<bool>,
    /// Whether somebody promises anything in the program.
    pub promised: bool,
    /// The functions that contracts call, also by way of others.
    pub asked: Vec<bool>,
    /// The functions in which something about a contract can be found out: those that have one or are called by
    /// one, and those that call a function with a `requires` or make a value of a struct that keeps something.
    pub bears: Vec<bool>,
}

/// A function with a contract that only looks at values, so that it can be tried without the rest of its
/// program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alone {
    /// Position of the module it is in.
    pub module: usize,
    pub function: String,
    /// The function itself and those that it calls, also by way of others, each with its module.
    pub needs: BTreeSet<(usize, String)>,
    /// The numbers and texts that stand in all of these. What a contract allows is often near to them.
    pub numbers: BTreeSet<i64>,
    pub texts: BTreeSet<String>,
}

pub(crate) fn alone(scope: &Scope) -> Vec<Alone> {
    let (Purity { pure, .. }, calls) = effects(scope);
    let n = scope.functions.len();
    let with =
        |(at, (_, f)): &(usize, &(usize, &Function))| !claims(f).is_empty() && pure.get(*at) == Some(&true);
    // The structs stay in the program, and what they promise calls these.
    let promised: Vec<usize> = calls.iter().skip(n).flatten().copied().filter(|to| *to < n).collect();
    let one = |(at, (module, f)): (usize, &(usize, &Function))| {
        let mut found = Alone {
            module: *module,
            function: f.name.clone(),
            needs: BTreeSet::new(),
            numbers: BTreeSet::new(),
            texts: BTreeSet::new(),
        };
        let mut next = vec![at];
        next.extend(&promised);
        while let Some((at, (module, f))) = next.pop().and_then(|i| Some((i, scope.functions.get(i)?))) {
            if !found.needs.insert((*module, f.name.clone())) {
                continue;
            }
            let mut see = |e: &Expr| match &e.kind {
                ExprKind::Int(n) => drop(found.numbers.insert(*n)),
                ExprKind::Str(s) => drop(s.plain().map(|s| found.texts.insert(s.into()))),
                _ => {}
            };
            whole(f, &mut see);
            next.extend(calls.get(at).into_iter().flatten().filter(|to| **to < n));
        }
        for c in scope.structs.iter().flat_map(|(_, s)| &s.keeps) {
            inside(&c.cond, &mut |e| {
                if let ExprKind::Int(n) = &e.kind {
                    found.numbers.insert(*n);
                }
            });
        }
        found
    };
    scope.functions.iter().enumerate().filter(with).map(one).collect()
}

/// Which functions only look at values, and which functions each of them calls. What a struct promises counts
/// as a function too, after all others, and whoever makes a value of the struct calls it.
fn effects(scope: &Scope) -> (Purity, Vec<Vec<usize>>) {
    let n = scope.functions.len() + scope.structs.len();
    let mut pure = vec![true; n];
    let mut promised = false;
    let mut calls: Vec<Vec<usize>> = Vec::with_capacity(n);
    let promises = Promises::new(scope);
    for at in 0..n {
        let mut found = Vec::new();
        let mut clean = true;
        let mut see = |module: usize, e: &Expr| {
            match called(scope, module, e) {
                Some(Called::Builtin(b)) => clean &= self::pure(b),
                Some(Called::Function(to)) => found.push(to),
                None => {}
            }
            if !promises.held.is_empty() {
                found.extend(promises.of(module, e));
            }
        };
        if let Some((module, f)) = scope.functions.get(at) {
            promised |= whole(f, &mut |e| see(*module, e));
        } else if let Some((module, s)) = scope.structs.get(at - scope.functions.len()) {
            promised |= !s.keeps.is_empty();
            s.keeps.iter().for_each(|c| inside(&c.cond, &mut |e| see(*module, e)));
        }
        if let Some(p) = pure.get_mut(at) {
            *p = clean;
        }
        calls.push(found);
    }
    let back = turned(&calls);
    let mut next: Vec<usize> = (0..n).filter(|i| pure.get(*i) == Some(&false)).collect();
    while let Some(i) = next.pop() {
        for caller in back.get(i).into_iter().flatten() {
            if let Some(p) = pure.get_mut(*caller).filter(|p| **p) {
                *p = false;
                next.push(*caller);
            }
        }
    }
    (Purity { pure, promised, asked: Vec::new(), bears: Vec::new() }, calls)
}

/// Which functions the contracts call, also by way of others.
fn asked(scope: &Scope, calls: &[Vec<usize>]) -> Vec<bool> {
    let mut next = Vec::new();
    let mut see = |module: usize, cond: &Expr| {
        inside(cond, &mut |e| {
            if let Some(Called::Function(to)) = called(scope, module, e) {
                next.push(to);
            }
        });
    };
    for (module, f) in &scope.functions {
        claims(f).into_iter().for_each(|c| see(*module, c));
    }
    for (module, s) in &scope.structs {
        s.keeps.iter().for_each(|c| see(*module, &c.cond));
    }
    let mut asked = vec![false; calls.len()];
    while let Some(at) = next.pop() {
        if let Some(seen) = asked.get_mut(at).filter(|seen| !**seen) {
            *seen = true;
            next.extend(calls.get(at).into_iter().flatten());
        }
    }
    asked
}

fn bears(scope: &Scope, calls: &[Vec<usize>], asked: &[bool]) -> Vec<bool> {
    let demands = |to: &usize| {
        // After the functions come the structs.
        scope.functions.get(*to).is_none_or(|(_, f)| f.contracts.iter().any(|c| !c.ensures))
    };
    let one = |(at, (_, f)): (usize, &(usize, &Function))| {
        asked.get(at) == Some(&true)
            || calls.get(at).is_some_and(|calls| calls.iter().any(demands))
            || !claims(f).is_empty()
    };
    scope.functions.iter().enumerate().map(one).collect()
}

/// Refuses contracts that do something or that need themselves.
pub(crate) fn check(scope: &Scope, report: &mut Report) -> Purity {
    let (mut purity, calls) = effects(scope);
    if purity.promised {
        purity.asked = asked(scope, &calls);
        purity.bears = bears(scope, &calls, &purity.asked);
        let pure = &purity.pure;
        let group = groups(&calls, &turned(&calls));
        let promises = Promises::new(scope);
        for (at, (module, f)) in scope.functions.iter().enumerate() {
            report.module = *module;
            if f.contracts.iter().any(|c| c.ensures) && f.params.iter().any(|p| p.name == RESULT) {
                let msg = "in an 'ensures', 'result' is what the function returns; pick another name for the parameter";
                report.error(f.line, "B005", msg);
            }
            for c in claims(f) {
                one(scope, &promises, (at, *module), c, pure, &group, report);
            }
        }
        for (at, (module, s)) in scope.structs.iter().enumerate() {
            report.module = *module;
            for c in &s.keeps {
                let at = scope.functions.len() + at;
                one(scope, &promises, (at, *module), &c.cond, pure, &group, report);
            }
        }
        report.module = 0;
    }
    purity
}

fn one(
    scope: &Scope,
    promises: &Promises,
    (at, module): (usize, usize),
    cond: &Expr,
    pure: &[bool],
    group: &[usize],
    report: &mut Report,
) {
    inside(cond, &mut |e| {
        if promises.of(module, e).iter().any(|to| group.get(*to) == group.get(at)) {
            let why = "this contract makes a value that needs this contract itself";
            report.error(e.line, "B044", why);
        }
        let why = match called(scope, module, e) {
            Some(Called::Builtin(b)) if !self::pure(b) => {
                format!("a contract only looks at values, and {}() does more than that", b.source_name())
            }
            Some(Called::Function(to)) => {
                let name = scope.functions.get(to).map_or("?", |(_, f)| f.name.as_str());
                if pure.get(to) != Some(&true) {
                    format!("a contract only looks at values, and '{name}' has an effect")
                } else if group.get(to) == group.get(at) {
                    format!("this contract needs '{name}', which needs the function with this contract")
                } else {
                    return;
                }
            }
            _ => return,
        };
        report.error(e.line, "B044", why);
    });
}

/// The structs of a program that promise something.
pub(crate) struct Promises<'a> {
    scope: &'a Scope<'a>,
    /// For each struct, all structs with a promise that a value of it can hold, and itself. Empty if there is
    /// no promise in the whole program.
    held: Vec<BTreeSet<usize>>,
}

impl<'a> Promises<'a> {
    pub fn new(scope: &'a Scope<'a>) -> Self {
        let all = scope.structs.len();
        let some = scope.structs.iter().any(|(_, s)| !s.keeps.is_empty());
        let mut promises = Promises { scope, held: Vec::new() };
        for start in 0..if some { all } else { 0 } {
            let (mut seen, mut next) = (BTreeSet::from([start]), vec![start]);
            while let Some((module, s)) = next.pop().and_then(|at| scope.structs.get(at)) {
                let fields = s.fields.iter().filter_map(|f| promises.named(*module, &f.ty));
                next.extend(fields.filter(|to| seen.insert(*to)));
            }
            seen.retain(|at| scope.structs.get(*at).is_some_and(|(_, s)| !s.keeps.is_empty()));
            promises.held.push(seen);
        }
        promises
    }

    /// The struct in a type, such as `Order` in `List[Option[Order]]`.
    fn named(&self, module: usize, mut ty: &TypeExpr) -> Option<usize> {
        while let Some(inner) = &ty.arg {
            ty = inner;
        }
        self.scope.known_structure(module, &ty.name)
    }

    /// The structs with a promise that values of this struct can hold.
    pub fn held(&self, at: usize) -> impl Iterator<Item = usize> + '_ {
        self.held.get(at).into_iter().flatten().copied()
    }

    /// The structs with a promise that a value of a written type can hold.
    pub fn within(&self, module: usize, ty: &TypeExpr) -> Vec<usize> {
        if self.held.is_empty() {
            return Vec::new();
        }
        self.named(module, ty).into_iter().flat_map(|at| self.held(at)).collect()
    }

    /// What has to hold when this expression makes a value, as positions among all functions and structs. The
    /// type before a `with` is not known here, so every struct that has these fields counts.
    fn of(&self, module: usize, e: &Expr) -> Vec<usize> {
        if self.held.is_empty() {
            return Vec::new();
        }
        let promises = |at: &usize| self.scope.structs.get(*at).is_some_and(|(_, s)| !s.keeps.is_empty());
        let found: Vec<usize> = match &e.kind {
            ExprKind::Struct(name, _) => {
                self.scope.known_structure(module, name).into_iter().filter(promises).collect()
            }
            ExprKind::With(_, given) => {
                let has = |s: &Struct| given.iter().all(|(name, _)| s.fields.iter().any(|f| f.name == *name));
                let all = self.scope.structs.iter().enumerate();
                all.filter(|(_, (_, s))| has(s)).map(|(at, _)| at).filter(promises).collect()
            }
            ExprKind::Query(ty, _) | ExprKind::Parse(ty, _) | ExprKind::Read(ty, _) => {
                self.within(module, ty)
            }
            _ => return Vec::new(),
        };
        found.into_iter().map(|at| self.scope.functions.len() + at).collect()
    }
}

enum Called {
    Builtin(Builtin),
    Function(usize),
}

fn called(scope: &Scope, module: usize, e: &Expr) -> Option<Called> {
    match &e.kind {
        ExprKind::Call(name, _) => match Builtin::from_source(name) {
            Some(b) => Some(Called::Builtin(b)),
            None => scope.known_function(module, name).map(Called::Function),
        },
        ExprKind::Query(..) => Some(Called::Builtin(Builtin::DbQuery)),
        ExprKind::Parse(..) => Some(Called::Builtin(Builtin::JsonParse)),
        ExprKind::Read(..) => Some(Called::Builtin(Builtin::JsonRead)),
        ExprKind::Schema(..) => Some(Called::Builtin(Builtin::JsonSchema)),
        _ => None,
    }
}

fn turned(calls: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut back = vec![Vec::new(); calls.len()];
    for (from, to) in calls.iter().enumerate() {
        for to in to {
            if let Some(callers) = back.get_mut(*to) {
                callers.push(from);
            }
        }
    }
    back
}

/// Gives each function a number that it shares with those that it calls and that call it, also by way of
/// others. A function that calls nobody who leads back has a number of its own.
fn groups(calls: &[Vec<usize>], back: &[Vec<usize>]) -> Vec<usize> {
    let mut seen = vec![false; calls.len()];
    let mut order = Vec::with_capacity(calls.len());
    for start in 0..calls.len() {
        // A function and how many of its calls were followed.
        let mut path = vec![(start, 0)];
        while let Some((at, next)) = path.last_mut() {
            let at = *at;
            if *next == 0 {
                match seen.get_mut(at) {
                    Some(s) if !*s => *s = true,
                    _ => {
                        path.pop();
                        continue;
                    }
                }
            }
            let to = calls.get(at).and_then(|c| c.get(*next)).copied();
            *next += 1;
            match to {
                Some(to) if seen.get(to) == Some(&false) => path.push((to, 0)),
                Some(_) => {}
                None => {
                    order.push(at);
                    path.pop();
                }
            }
        }
    }
    let mut group = vec![usize::MAX; calls.len()];
    for start in order.into_iter().rev() {
        let mut next = vec![start];
        while let Some(at) = next.pop() {
            if let Some(g) = group.get_mut(at).filter(|g| **g == usize::MAX) {
                *g = start;
                next.extend(back.get(at).into_iter().flatten());
            }
        }
    }
    group
}
