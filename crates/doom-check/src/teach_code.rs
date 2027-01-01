//! Reads and changes the code of a function for [`super::Adviser`].

use super::NEW;
use crate::contracts;
use crate::prove::{Key, Kind};
use crate::scope::Scope;
use crate::shown::source;
use crate::types::Facts;
use doom_code::Builtin;
use doom_syntax::{BinOp, Claim, Expr, ExprKind, Function, Stmt, StmtKind, UnOp};
use std::collections::{BTreeMap, BTreeSet};

/// The largest numbers that are suggested, by how many of them are multiplied. They stay below the largest
/// number of the machine, with room for a sum, and are easy to read.
const LIMITS: [&str; 3] = ["1000000000000", "1000000000", "1000000"];

pub(super) fn condition(text: &str, from: u32, line: u32) -> Option<Expr> {
    doom_syntax::expression(text, from, line).ok()
}

/// An expression that says the same wherever its variables do: no text, no effect and nothing that is long.
pub(super) fn tame(e: &Expr) -> bool {
    let mut parts = 0;
    let mut fine = true;
    contracts::inside(e, &mut |e| {
        parts += 1;
        fine &= match &e.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Var(_) => true,
            ExprKind::Field(..) | ExprKind::Unary(..) | ExprKind::Binary(..) | ExprKind::Index(..) => true,
            ExprKind::Call(name, _) => name == Builtin::Len.source_name(),
            _ => false,
        }
    });
    fine && parts < 12
}

/// A condition with these values in the place of its variables. `None` if one of them is not [`tame`].
pub(super) fn replaced(e: &Expr, by: &BTreeMap<&str, Expr>) -> Option<Expr> {
    let mut out = e.clone();
    let mut fine = true;
    change(&mut out, &mut |e| {
        let ExprKind::Var(name) = &e.kind else { return };
        if let Some(value) = by.get(name.as_str()) {
            fine &= tame(value);
            *e = value.clone();
        }
    });
    fine.then_some(out)
}

/// Changes every part of an expression, from the inside out.
fn change(e: &mut Expr, f: &mut impl FnMut(&mut Expr)) {
    e.children_mut(&mut |child| change(child, f));
    f(e);
}

/// Whether a condition says the same at the beginning of a function as anywhere in it.
pub(super) fn fixed(f: &Function, cond: &Expr) -> bool {
    let changed = contracts::assigned(&f.body);
    let mut fixed = tame(cond);
    contracts::inside(cond, &mut |e| {
        if let ExprKind::Var(name) = &e.kind {
            fixed &= f.params.iter().any(|p| p.name == *name) && !changed.contains(name.as_str());
        }
    });
    fixed
}

/// The expression of a place in a function. For what a struct promises it is the one that makes the value.
pub(super) fn place<'a>(f: &'a Function, key: &Key) -> Option<&'a Expr> {
    let id = match key.1 {
        Kind::Keeps => u32::try_from(key.2 >> 32).ok()?,
        Kind::Requires | Kind::Ensures => return None,
        _ => u32::try_from(key.2).ok()?,
    };
    let mut found = None;
    let mut see = |e: &'a Expr| {
        if e.id == id {
            found = Some(e);
        }
    };
    contracts::whole(f, &mut see);
    found
}

/// The condition of a contract at this place.
pub(super) fn claim<'a>(f: &'a Function, key: &Key) -> Option<&'a Expr> {
    match key.1 {
        Kind::Ensures => f.contracts.get(usize::try_from(key.2).ok()?).map(|c| &c.cond),
        Kind::Check | Kind::Invariant => place(f, key),
        _ => None,
    }
}

/// The innermost statement with this expression.
pub(super) fn statement(body: &[Stmt], id: u32) -> Option<&Stmt> {
    let mut found = None;
    contracts::statements(body, &mut |s| {
        if holds(s, id) {
            found = Some(s);
        }
    });
    found
}

fn holds(s: &Stmt, id: u32) -> bool {
    let mut found = false;
    let mut see = |e: &Expr| found |= e.id == id;
    contracts::expressions(std::slice::from_ref(s), &mut see);
    if let StmtKind::Check(e) = &s.kind {
        contracts::inside(e, &mut see);
    }
    found
}

/// Puts a statement before the innermost one with this expression.
pub(super) fn insert(body: &mut Vec<Stmt>, id: u32, new: Stmt) -> Option<()> {
    let at = body.iter().position(|s| holds(s, id))?;
    for block in body.get_mut(at)?.blocks_mut() {
        if block.iter().any(|s| holds(s, id)) {
            return insert(block, id, new);
        }
    }
    body.insert(at, new);
    Some(())
}

/// The invariants of the loop that begins in this line.
pub(super) fn invariants(body: &mut [Stmt], line: u32) -> Option<&mut Vec<Claim>> {
    for s in body {
        if s.line == line && matches!(s.kind, StmtKind::While(_) | StmtKind::For(_)) {
            return match &mut s.kind {
                StmtKind::While(l) => Some(&mut l.invariants),
                StmtKind::For(l) => Some(&mut l.invariants),
                _ => None,
            };
        }
        if let Some(found) = s.blocks_mut().into_iter().find_map(|b| invariants(b, line)) {
            return Some(found);
        }
    }
    None
}

/// Conditions that together keep something from going wrong, as far as they can be read off from it.
pub(super) fn needs(kind: Kind, e: &Expr, f: &Function) -> Vec<Expr> {
    let read = |all: Vec<String>| -> Vec<Expr> {
        let read = all.iter().map(|text| condition(text, NEW, e.line)).collect::<Option<Vec<_>>>();
        read.unwrap_or_default()
    };
    let known = |e: &Expr| matches!(e.kind, ExprKind::Int(_));
    match (kind, &e.kind) {
        (Kind::Division, ExprKind::Binary(_, _, b)) if tame(b) && !known(b) => {
            read(vec![format!("{} > 0", source(b))])
        }
        (Kind::Index, ExprKind::Index(l, i)) if tame(l) && tame(i) => {
            let (l, i) = (source(l), source(i));
            match i.parse::<i64>() {
                Ok(n) => read(vec![format!("len({l}) > {n}")]),
                Err(_) => read(vec![format!("{i} >= 0"), format!("{i} < len({l})")]),
            }
        }
        (Kind::Index, ExprKind::Call(_, args)) => {
            let [of, from, to] = args.as_slice() else { return Vec::new() };
            if !args.iter().all(tame) {
                return Vec::new();
            }
            let mut all = Vec::new();
            if !known(from) {
                all.push(format!("{} >= 0", source(from)));
            }
            all.push(format!("{} <= {}", source(from), source(to)));
            all.push(format!("{} <= len({})", source(to), source(of)));
            read(all)
        }
        (Kind::Overflow, _) => {
            let mut atoms = Vec::new();
            let Some(depth) = degree(e, &mut atoms) else { return Vec::new() };
            let limit = LIMITS.get(depth.saturating_sub(1)).or(LIMITS.last()).copied().unwrap_or_default();
            let atoms: BTreeSet<String> = atoms.into_iter().map(source).collect();
            read(atoms.iter().flat_map(|a| [format!("{a} >= 0"), format!("{a} <= {limit}")]).collect())
        }
        (Kind::Check, _) if tame(e) => vec![e.clone()],
        (Kind::Ensures, _) => returned(f, e).filter(tame).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// For a divisor that cannot be above zero.
pub(super) fn not_zero(e: &Expr) -> Vec<Expr> {
    let ExprKind::Binary(_, _, b) = &e.kind else { return Vec::new() };
    condition(&format!("{} != 0", source(b)), NEW, e.line).into_iter().collect()
}

/// A condition about fields of one value only, as a promise of its struct, with the position of the struct.
pub(super) fn promised(scope: &Scope, cond: &Expr) -> Option<(usize, String)> {
    let mut fields = BTreeSet::new();
    let (mut bases, mut reads) = (BTreeSet::new(), 0);
    contracts::inside(cond, &mut |e| match &e.kind {
        ExprKind::Field(base, name) => {
            fields.insert(name.clone());
            bases.insert(source(base));
        }
        ExprKind::Var(_) => reads += 1,
        _ => {}
    });
    let mut count = 0;
    let mut out = cond.clone();
    change(&mut out, &mut |e| {
        if let ExprKind::Field(base, name) = &e.kind {
            count += usize::from(matches!(base.kind, ExprKind::Var(_)));
            e.kind = ExprKind::Var(name.clone());
        }
    });
    let has = |s: &doom_syntax::Struct| fields.iter().all(|name| s.fields.iter().any(|f| f.name == *name));
    let mut all = scope.structs.iter().enumerate().skip(scope.built_in).filter(|(_, (_, s))| has(s));
    match (all.next(), all.next()) {
        (Some((at, _)), None) if bases.len() == 1 && count == reads && tame(cond) => {
            Some((at, format!("keeps {}", source(&out))))
        }
        _ => None,
    }
}

/// Limits for each number that a function is given.
pub(super) fn limits(f: &Function) -> Vec<Expr> {
    let numbers = f.params.iter().filter(|p| p.ty.name == "Int");
    let limit = LIMITS.get(1).copied().unwrap_or_default();
    let texts = numbers.flat_map(|p| [format!("{} >= 0", p.name), format!("{} <= {limit}", p.name)]);
    texts.filter_map(|text| condition(&text, NEW, 0)).collect()
}

/// Limits for each number in a struct that a function reads.
pub(super) fn field_limits(scope: &Scope, f: &Function) -> Vec<Expr> {
    let mut fields = BTreeSet::new();
    contracts::expressions(&f.body, &mut |e| {
        let ExprKind::Field(_, name) = &e.kind else { return };
        let mut all = scope.structs.iter().flat_map(|(_, s)| &s.fields).filter(|f| f.name == *name);
        if tame(e) && all.any(|f| f.ty.name == "Int") {
            fields.insert(source(e));
        }
    });
    let limit = LIMITS.first().copied().unwrap_or_default();
    let texts = fields.iter().flat_map(|f| [format!("{f} >= 0"), format!("{f} <= {limit}")]);
    texts.filter_map(|text| condition(&text, NEW, 0)).collect()
}

/// An `ensures` in the words of a function that has a single `return`, if that is a sum or less.
fn returned(f: &Function, e: &Expr) -> Option<Expr> {
    let mut all = Vec::new();
    contracts::statements(&f.body, &mut |s| {
        if let StmtKind::Return(Some(e)) = &s.kind {
            all.push(e);
        }
    });
    let [only] = all.as_slice() else { return None };
    let mut simple = true;
    contracts::inside(only, &mut |e| {
        simple &= !matches!(e.kind, ExprKind::Binary(BinOp::Mul | BinOp::Div | BinOp::Mod, ..));
    });
    replaced(e, &BTreeMap::from([(contracts::RESULT, (*only).clone())])).filter(|_| simple)
}

/// How many unknown numbers are multiplied with each other at most, and all unknown numbers.
fn degree<'a>(e: &'a Expr, atoms: &mut Vec<&'a Expr>) -> Option<usize> {
    match &e.kind {
        ExprKind::Int(_) => Some(0),
        ExprKind::Unary(UnOp::Neg, a) => degree(a, atoms),
        ExprKind::Binary(BinOp::Mul, a, b) => Some(degree(a, atoms)? + degree(b, atoms)?),
        ExprKind::Binary(BinOp::Add | BinOp::Sub, a, b) => Some(degree(a, atoms)?.max(degree(b, atoms)?)),
        ExprKind::Binary(BinOp::Div | BinOp::Mod, a, _) => degree(a, atoms),
        ExprKind::Call(name, _) if name == Builtin::Len.source_name() => Some(1),
        _ if tame(e) => {
            atoms.push(e);
            Some(1)
        }
        _ => None,
    }
}

// ---- invariants

pub(super) struct Loop<'a> {
    pub line: u32,
    /// The names that have a value before it, and those that it changes.
    before: BTreeSet<&'a str>,
    changed: BTreeSet<&'a str>,
    /// `i < n` as `(i, n)`, or the list that a `for` goes through.
    limit: Option<(&'a Expr, &'a Expr)>,
    over: Option<&'a Expr>,
}

/// The loops of a function that are not behind a place, those around it first.
pub(super) fn loops(f: &Function, id: Option<u32>) -> Vec<Loop<'_>> {
    let mut around = Vec::new();
    let mut others = Vec::new();
    let mut before: BTreeSet<&str> = f.params.iter().map(|p| p.name.as_str()).collect();
    contracts::statements(&f.body, &mut |s| {
        let (body, limit, over) = match &s.kind {
            StmtKind::Let(name, _) | StmtKind::LetElse(name, ..) => {
                before.insert(name);
                return;
            }
            StmtKind::While(l) => (&l.body, limit(&l.cond), None),
            StmtKind::For(l) => (&l.body, None, Some(&l.over)),
            _ => return,
        };
        let changed = contracts::assigned(body).into_iter().filter(|n| before.contains(n)).collect();
        let found = Loop { line: s.line, before: before.clone(), changed, limit, over };
        if id.is_some_and(|id| around_claim(s, id)) {
            around.push(found);
        } else {
            others.push(found);
        }
    });
    around.reverse();
    others.reverse();
    around.into_iter().chain(others).take(2).collect()
}

fn around_claim(s: &Stmt, id: u32) -> bool {
    let mut found = holds(s, id);
    let own = s.claims().any(|c| c.id == id);
    contracts::statements(std::slice::from_ref(s), &mut |s| {
        found |= matches!(&s.kind, StmtKind::Check(e) if e.id == id);
    });
    found || own
}

fn limit(cond: &Expr) -> Option<(&Expr, &Expr)> {
    match &cond.kind {
        ExprKind::Binary(BinOp::And, a, b) => limit(a).or_else(|| limit(b)),
        ExprKind::Binary(BinOp::Lt | BinOp::Le | BinOp::Ne, a, b) => Some((a, b)),
        ExprKind::Binary(BinOp::Gt | BinOp::Ge, a, b) => Some((b, a)),
        _ => None,
    }
}

/// Conditions that may hold whenever a round of the loop begins. `goal` is what has to be shown.
pub(super) fn guesses(
    f: &Function,
    l: &Loop,
    goal: Option<&Expr>,
    facts: &Facts,
    module: usize,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |text: String| {
        if !out.contains(&text) {
            out.push(text);
        }
    };
    let mut returned = BTreeSet::new();
    contracts::statements(&f.body, &mut |s| {
        if let StmtKind::Return(Some(Expr { kind: ExprKind::Var(name), .. })) = &s.kind {
            returned.insert(name.as_str());
        }
    });
    // What holds at the end for everything often holds in between for what is done.
    let ends = f.contracts.iter().filter(|c| c.ensures).map(|c| &c.cond).chain(goal);
    for end in ends.flat_map(parts) {
        for name in &returned {
            let Some(name) = condition(name, NEW, 0) else { continue };
            let Some(end) = replaced(end, &BTreeMap::from([(contracts::RESULT, name)])) else { continue };
            let known = |name: &str| l.before.contains(name);
            if !contracts::mentions(&end, contracts::RESULT) && reads(&end).iter().all(|n| known(n)) {
                add(source(&so_far(&end, l)));
                add(source(&end));
            }
        }
    }
    let ints = numbers(f, facts, module);
    let ints: Vec<&str> = ints.into_iter().filter(|n| l.before.contains(n)).collect();
    let changed = || ints.iter().filter(|n| l.changed.contains(*n));
    changed().for_each(|v| add(format!("{v} >= 0")));
    let lists: Vec<&str> = f
        .params
        .iter()
        .filter(|p| p.ty.name == "List")
        .map(|p| p.name.as_str())
        .filter(|n| !l.changed.contains(n))
        .collect();
    for v in changed() {
        ints.iter().filter(|w| *w != v).for_each(|w| add(format!("{v} <= {w}")));
        lists.iter().for_each(|w| add(format!("{v} <= len({w})")));
        ints.iter().filter(|w| *w != v && !l.changed.contains(*w)).for_each(|w| add(format!("{w} <= {v}")));
    }
    out
}

/// The parts of a condition that hold together.
fn parts(e: &Expr) -> Vec<&Expr> {
    match &e.kind {
        ExprKind::Binary(BinOp::And, a, b) => [parts(a), parts(b)].concat(),
        _ => vec![e],
    }
}

fn reads(e: &Expr) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut bound = BTreeSet::new();
    contracts::inside(e, &mut |e| match &e.kind {
        ExprKind::Var(name) => drop(found.insert(name.clone())),
        ExprKind::AllAny(each) => drop(bound.insert(each.item.clone())),
        ExprKind::Each(each) => bound.extend(each.names().cloned()),
        _ => {}
    });
    found.difference(&bound).cloned().collect()
}

/// The same about the rounds that are over: `i` for the limit `n`, and the first `done` items for a list.
fn so_far(e: &Expr, l: &Loop) -> Expr {
    let mut out = e.clone();
    let same = |a: &Expr, b: &Expr| source(a) == source(b);
    if let Some((now, limit)) = l.limit.filter(|(now, limit)| tame(now) && tame(limit)) {
        change(&mut out, &mut |e| {
            if same(e, limit) {
                *e = now.clone();
            }
        });
    }
    if let Some(list) = l.over.filter(|over| matches!(over.kind, ExprKind::Var(_))) {
        let done = condition(contracts::DONE, NEW, 0);
        let part = condition(&format!("list.slice({}, 0, {})", source(list), contracts::DONE), NEW, 0);
        let (Some(done), Some(part)) = (done, part) else { return out };
        change(&mut out, &mut |e| match &mut e.kind {
            ExprKind::AllAny(each) if same(&each.over, list) => each.over = part.clone(),
            ExprKind::Call(name, args) if name == Builtin::Len.source_name() => {
                if args.first().is_some_and(|a| same(a, list)) {
                    *e = done.clone();
                }
            }
            _ => {}
        });
    }
    out
}

/// The variables of a function that hold numbers, as far as this can be seen from where they get a value.
fn numbers<'a>(f: &'a Function, facts: &Facts, module: usize) -> BTreeSet<&'a str> {
    let of_ints =
        |t: &doom_syntax::TypeExpr| t.name == "List" && t.arg.as_ref().is_some_and(|a| a.name == "Int");
    let lists: BTreeSet<&str> = f.params.iter().filter(|p| of_ints(&p.ty)).map(|p| p.name.as_str()).collect();
    let mut found: BTreeSet<&str> =
        f.params.iter().filter(|p| p.ty.name == "Int").map(|p| p.name.as_str()).collect();
    for _ in 0..2 {
        contracts::statements(&f.body, &mut |s| {
            let StmtKind::Let(name, e) = &s.kind else { return };
            let number = match &e.kind {
                ExprKind::Int(_) | ExprKind::Unary(UnOp::Neg, _) => true,
                ExprKind::Binary(BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod, ..) => true,
                ExprKind::Binary(BinOp::Add, ..) => facts.sums.contains(&(module, e.id)),
                ExprKind::Call(name, _) => {
                    matches!(Builtin::from_source(name), Some(Builtin::Len | Builtin::Int))
                }
                ExprKind::Var(name) => found.contains(name.as_str()),
                ExprKind::Index(a, _) => matches!(&a.kind, ExprKind::Var(l) if lists.contains(l.as_str())),
                _ => false,
            };
            if number {
                found.insert(name);
            }
        });
    }
    found
}
