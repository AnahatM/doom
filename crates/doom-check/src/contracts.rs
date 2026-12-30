//! What a contract may say (SPEC.md section 6.9): it looks at values and does nothing, and it does not
//! need the function that it is about.

use crate::scope::Scope;
use crate::Report;
use doom_code::Builtin;
use doom_syntax::{Contract, Expr, ExprKind, Function, Stmt, StmtKind};
use std::collections::{BTreeSet, HashSet};

/// What an `ensures` calls the value that the function returns.
pub(crate) const RESULT: &str = "result";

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
        )
}

/// Every expression in `e`, from the outside in. The parser bounds the height of an expression.
pub(crate) fn inside<'a>(e: &'a Expr, f: &mut impl FnMut(&'a Expr)) {
    f(e);
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Var(_) | ExprKind::None => {}
        ExprKind::List(items)
        | ExprKind::Call(_, items)
        | ExprKind::Query(_, items)
        | ExprKind::Parse(_, items)
        | ExprKind::Read(_, items) => items.iter().for_each(|i| inside(i, f)),
        ExprKind::Unary(_, a) | ExprKind::Some(a) | ExprKind::Field(a, _) => inside(a, f),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
            inside(a, f);
            inside(b, f);
        }
        ExprKind::Struct(_, fields) => fields.iter().for_each(|(_, v)| inside(v, f)),
        ExprKind::With(a, fields) => {
            inside(a, f);
            fields.iter().for_each(|(_, v)| inside(v, f));
        }
        ExprKind::Match(value, _, some, none) => {
            inside(value, f);
            inside(some, f);
            inside(none, f);
        }
    }
}

/// Every statement, also in the blocks of others.
pub(crate) fn statements<'a>(body: &'a [Stmt], f: &mut impl FnMut(&'a Stmt)) {
    for s in body {
        f(s);
        match &s.kind {
            StmtKind::If(_, a, b) | StmtKind::Match(_, (_, a), b) => {
                statements(a, f);
                statements(b, f);
            }
            StmtKind::While(_, body) => statements(body, f),
            StmtKind::For(l) => statements(&l.body, f),
            StmtKind::Let(..) | StmtKind::Assign(..) | StmtKind::Return(_) | StmtKind::Expr(_) => {}
        }
    }
}

/// The expressions that stand in a statement itself.
pub(crate) fn expressions<'a>(body: &'a [Stmt], f: &mut impl FnMut(&'a Expr)) {
    statements(body, &mut |s| match &s.kind {
        StmtKind::Let(_, e)
        | StmtKind::Assign(_, e)
        | StmtKind::Return(Some(e))
        | StmtKind::If(e, ..)
        | StmtKind::Match(e, ..)
        | StmtKind::While(e, _)
        | StmtKind::Expr(e) => inside(e, f),
        StmtKind::For(l) => inside(&l.over, f),
        StmtKind::Return(None) => {}
    });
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
        if let StmtKind::Let(name, _) | StmtKind::Assign(name, _) = &s.kind {
            names.insert(name.as_str());
        }
    });
    names
}

/// Which functions a contract may call.
pub(crate) struct Purity {
    pub pure: Vec<bool>,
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
    let (pure, calls) = effects(scope);
    let with =
        |(at, (_, f)): &(usize, &(usize, &Function))| !f.contracts.is_empty() && pure.get(*at) == Some(&true);
    let one = |(at, (module, f)): (usize, &(usize, &Function))| {
        let mut found = Alone {
            module: *module,
            function: f.name.clone(),
            needs: BTreeSet::new(),
            numbers: BTreeSet::new(),
            texts: BTreeSet::new(),
        };
        let mut next = vec![at];
        while let Some((at, (module, f))) = next.pop().and_then(|i| Some((i, scope.functions.get(i)?))) {
            if !found.needs.insert((*module, f.name.clone())) {
                continue;
            }
            let mut see = |e: &Expr| match &e.kind {
                ExprKind::Int(n) => drop(found.numbers.insert(*n)),
                ExprKind::Str(s) => drop(s.plain().map(|s| found.texts.insert(s.into()))),
                _ => {}
            };
            expressions(&f.body, &mut see);
            f.contracts.iter().for_each(|c| inside(&c.cond, &mut see));
            next.extend(calls.get(at).into_iter().flatten());
        }
        found
    };
    scope.functions.iter().enumerate().filter(with).map(one).collect()
}

/// Which functions only look at values, and which functions each of them calls.
fn effects(scope: &Scope) -> (Vec<bool>, Vec<Vec<usize>>) {
    let n = scope.functions.len();
    let mut pure = vec![true; n];
    let mut calls: Vec<Vec<usize>> = Vec::with_capacity(n);
    for (at, (module, f)) in scope.functions.iter().enumerate() {
        let mut found = Vec::new();
        let mut clean = true;
        let mut see = |e: &Expr| match called(scope, *module, e) {
            Some(Called::Builtin(b)) => clean &= self::pure(b),
            Some(Called::Function(to)) => found.push(to),
            None => {}
        };
        expressions(&f.body, &mut see);
        f.contracts.iter().for_each(|c| inside(&c.cond, &mut see));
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
    (pure, calls)
}

/// Refuses contracts that do something or that need themselves.
pub(crate) fn check(scope: &Scope, report: &mut Report) -> Purity {
    let (pure, calls) = effects(scope);
    if scope.functions.iter().any(|(_, f)| !f.contracts.is_empty()) {
        let group = groups(&calls, &turned(&calls));
        for (at, (module, f)) in scope.functions.iter().enumerate() {
            report.module = *module;
            if f.contracts.iter().any(|c| c.ensures) && f.params.iter().any(|p| p.name == RESULT) {
                let msg = "in an 'ensures', 'result' is what the function returns; pick another name for the parameter";
                report.error(f.line, "B005", msg);
            }
            for c in &f.contracts {
                one(scope, (at, *module), c, &pure, &group, report);
            }
        }
        report.module = 0;
    }
    Purity { pure }
}

fn one(
    scope: &Scope,
    (at, module): (usize, usize),
    c: &Contract,
    pure: &[bool],
    group: &[usize],
    report: &mut Report,
) {
    inside(&c.cond, &mut |e| {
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

enum Called {
    Builtin(Builtin),
    Function(usize),
}

fn called(scope: &Scope, module: usize, e: &Expr) -> Option<Called> {
    match &e.kind {
        ExprKind::Call(name, _) => match Builtin::from_source(name) {
            Some(b) => Some(Called::Builtin(b)),
            None => scope.function(module, name).ok().map(Called::Function),
        },
        ExprKind::Query(..) => Some(Called::Builtin(Builtin::DbQuery)),
        ExprKind::Parse(..) => Some(Called::Builtin(Builtin::JsonParse)),
        ExprKind::Read(..) => Some(Called::Builtin(Builtin::JsonRead)),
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
