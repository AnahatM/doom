//! What a function of the server can answer, as far as its code says it: the statuses, and the types of the
//! JSON. It follows what is returned through variables and calls.

use crate::contracts::statements;
use crate::scope::Scope;
use crate::types::At;
use doom_code::Builtin;
use doom_syntax::{Expr, ExprKind, StmtKind};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Form {
    Html,
    /// The expression that made it, where that is known.
    Json(Option<At>),
    Redirect,
    File,
}

/// A status, and what comes with it.
pub(crate) type Reply = (u16, Form);

struct Walk<'a> {
    scope: &'a Scope<'a>,
    seen: BTreeSet<usize>,
    found: BTreeSet<Reply>,
}

pub(crate) fn of(scope: &Scope, function: usize) -> BTreeSet<Reply> {
    let mut walk = Walk { scope, seen: BTreeSet::new(), found: BTreeSet::new() };
    let mut next = vec![function];
    while let Some(at) = next.pop() {
        if walk.seen.insert(at) {
            walk.function(at, &mut next);
        }
    }
    walk.found
}

impl<'a> Walk<'a> {
    fn function(&mut self, at: usize, next: &mut Vec<usize>) {
        let Some((module, f)) = self.scope.functions.get(at) else { return };
        // The values that each variable gets.
        let mut given: Vec<(&'a str, &'a Expr)> = Vec::new();
        let mut todo: Vec<&'a Expr> = Vec::new();
        statements(&f.body, &mut |s| match &s.kind {
            StmtKind::Let(name, e) | StmtKind::Assign(name, e) => given.push((name, e)),
            StmtKind::Return(Some(e)) => todo.push(e),
            _ => {}
        });
        let mut read = BTreeSet::new();
        while let Some(e) = todo.pop() {
            match &e.kind {
                ExprKind::Var(name) if read.insert(name.as_str()) => {
                    todo.extend(given.iter().filter(|(n, _)| n == name).map(|(_, e)| *e));
                }
                ExprKind::If(_, a, b) | ExprKind::Match(_, _, a, b) => todo.extend([&**a, &**b]),
                ExprKind::Choose(_, arms) => todo.extend(arms.iter().map(|arm| &arm.body)),
                ExprKind::Call(name, args) => match Builtin::from_source(name) {
                    Some(b) => self.builtin(b, args, (*module, e.id)),
                    None => next.extend(self.scope.known_function(*module, name)),
                },
                _ => {}
            }
        }
    }

    fn builtin(&mut self, b: Builtin, args: &[Expr], at: At) {
        let status = || match args.first().map(|e| &e.kind) {
            Some(ExprKind::Int(n)) => doom_code::status::given(*n),
            _ => None,
        };
        let found: &[Reply] = match b {
            Builtin::Html | Builtin::Page => &[(200, Form::Html)],
            Builtin::NotFound => &[(404, Form::Html)],
            Builtin::Redirect => &[(303, Form::Redirect)],
            Builtin::File => &[(200, Form::File)],
            Builtin::JsonBuild => &[(200, Form::Json(Some(at)))],
            Builtin::JsonAnswer => &[(status().unwrap_or(200), Form::Json(Some(at)))],
            _ => &[],
        };
        self.found.extend(found);
    }
}
