//! Every contract as its author wrote it, for whoever compares two versions of a program.

use crate::prove::Kind;
use crate::scope::{self, Scope};
use crate::shown::{shown, source};
use crate::{contracts, named, Report};
use doom_syntax::{BinOp, Expr, ExprKind, Module, StmtKind, UnOp};
use std::collections::BTreeSet;

/// One condition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claimed {
    /// Position of the module.
    pub module: usize,
    /// The function, or the struct that keeps it.
    pub owner: String,
    pub kind: Kind,
    pub line: u32,
    /// For messages: texts are left out.
    pub what: String,
    /// All of it, with the values of the constants that it names. Two of the same text say the same if the
    /// functions that they call do the same.
    pub text: String,
    /// What `&&` joins in it, one by one.
    pub parts: Vec<Part>,
    /// The functions of the program that it calls, each with the position of its module.
    pub calls: BTreeSet<(usize, String)>,
}

/// A condition without an `&&` around its parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// As [`Claimed::text`].
    pub text: String,
    /// If it says how large something is: what, and the smallest and the largest number that it can be.
    pub range: Option<(String, i64, i64)>,
}

/// Whether these conditions together say all that `one` does. If they do, but it cannot be seen in this simple way,
/// the answer is no.
pub fn implied<'p>(one: &Part, by: impl Iterator<Item = &'p Part> + Clone) -> bool {
    if by.clone().any(|p| p.text == one.text) {
        return true;
    }
    let Some((of, low, high)) = &one.range else { return false };
    let known = by.filter_map(|p| p.range.as_ref()).filter(|(what, ..)| what == of);
    let (least, most) =
        known.fold((i64::MIN, i64::MAX), |(a, b), (_, low, high)| (a.max(*low), b.min(*high)));
    least >= *low && most <= *high
}

/// The contracts of a package without errors.
pub fn claimed(modules: &[Module]) -> Vec<Claimed> {
    let (prelude, mut report) = (scope::prelude(), Report::default());
    let modules = named::resolved(modules, &mut report);
    let scope = Scope::new(&modules, &prelude, &mut report);
    let mut out = Vec::new();
    for (module, f) in &scope.functions {
        let mut add = |kind, line, cond| out.push(one(&scope, (*module, &f.name), kind, line, cond));
        for c in &f.contracts {
            add(if c.ensures { Kind::Ensures } else { Kind::Requires }, c.line, &c.cond);
        }
        contracts::statements(&f.body, &mut |s| {
            let counted = if let StmtKind::While(l) = &s.kind { l.decreases.as_ref() } else { None };
            for cond in s.claims() {
                let kind = match &s.kind {
                    StmtKind::Check(_) => Kind::Check,
                    _ if counted.is_some_and(|c| c.cond.id == cond.id) => Kind::Decreases,
                    _ => Kind::Invariant,
                };
                add(kind, cond.line, cond);
            }
        });
    }
    for (module, s) in scope.structs.iter().skip(scope.built_in) {
        out.extend(s.keeps.iter().map(|c| one(&scope, (*module, &s.name), Kind::Keeps, c.line, &c.cond)));
    }
    out
}

fn one(scope: &Scope, (module, owner): (usize, &str), kind: Kind, line: u32, cond: &Expr) -> Claimed {
    let mut calls = BTreeSet::new();
    contracts::inside(cond, &mut |e| {
        if let ExprKind::Call(name, _) = &e.kind {
            let to = scope.known_function(module, name).and_then(|at| scope.functions.get(at));
            calls.extend(to.map(|(module, f)| (*module, f.name.clone())));
        }
    });
    let mut found = Vec::new();
    parts(cond, &mut found);
    Claimed {
        module,
        owner: owner.into(),
        kind,
        line,
        what: shown(cond),
        text: text(cond),
        parts: found,
        calls,
    }
}

fn parts(cond: &Expr, out: &mut Vec<Part>) {
    if let ExprKind::Binary(BinOp::And, a, b) = &cond.kind {
        parts(a, out);
        parts(b, out);
    } else {
        out.push(Part { text: text(cond), range: range(cond) });
    }
}

fn number(e: &Expr) -> Option<i64> {
    match &e.kind {
        ExprKind::Int(n) => Some(*n),
        ExprKind::Unary(UnOp::Neg, e) => number(e)?.checked_neg(),
        _ => None,
    }
}

/// What a comparison with a number says.
fn range(cond: &Expr) -> Option<(String, i64, i64)> {
    let ExprKind::Binary(op, a, b) = &cond.kind else { return None };
    let (of, n, op) = match (number(a), number(b)) {
        (None, Some(n)) => (a, n, *op),
        (Some(n), None) => {
            let turned = match op {
                BinOp::Lt => BinOp::Gt,
                BinOp::Le => BinOp::Ge,
                BinOp::Gt => BinOp::Lt,
                BinOp::Ge => BinOp::Le,
                BinOp::Eq => BinOp::Eq,
                _ => return None,
            };
            (b, n, turned)
        }
        _ => return None,
    };
    let (low, high) = match op {
        BinOp::Lt => (i64::MIN, n.checked_sub(1)?),
        BinOp::Le => (i64::MIN, n),
        BinOp::Gt => (n.checked_add(1)?, i64::MAX),
        BinOp::Ge => (n, i64::MAX),
        BinOp::Eq => (n, n),
        _ => return None,
    };
    Some((text(of), low, high))
}

/// All that an expression says, with the values of the constants in it.
fn text(cond: &Expr) -> String {
    let mut values = BTreeSet::new();
    contracts::inside(cond, &mut |e| match (&e.kind, &e.written) {
        // The variants of an enum have no value to show.
        (ExprKind::List(items), Some(_)) if items.iter().any(|i| matches!(i.kind, ExprKind::Variant(..))) => {
        }
        (ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::List(_), Some(name)) => {
            let mut value = e.clone();
            value.written = None;
            values.insert(format!("{name} = {}", source(&value)));
        }
        _ => {}
    });
    let mut text = source(cond);
    if !values.is_empty() {
        text += &format!(", where {}", values.into_iter().collect::<Vec<_>>().join(", "));
    }
    text
}
