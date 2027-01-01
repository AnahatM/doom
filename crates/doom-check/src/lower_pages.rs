//! Which lists of Html [`super::Lower`] makes as one part of a page: those that a `let` makes and that only ever
//! stand in templates.
//!
//! One name can stand for several variables, as in `let cells = [html("<td>{x}</td>") for x in cells]`. So each
//! `let` begins a variable of its own, and where two ways meet, the variables of both are one.

use super::forms;
use crate::types::Facts;
use doom_syntax::{Expr, ExprKind, Function, Stmt, StmtKind};
use std::collections::{HashMap, HashSet};

/// The expressions that make such lists, and the holes in which they stand, by their numbers.
pub(super) fn pages(module: usize, f: &Function, facts: &Facts) -> HashSet<u32> {
    let mut lists = HashSet::new();
    lists_of(&f.body, &mut lists);
    if lists.is_empty() {
        return HashSet::new();
    }
    let mut p = Pages { module, facts, lists, now: HashMap::new(), old: Vec::new(), all: Vec::new() };
    f.params.iter().for_each(|param| p.begins(&param.name, None));
    p.block(&f.body);
    let good = (0..p.all.len()).filter(|at| {
        let whole = p.whole(*at);
        p.all.get(whole).is_some_and(|v| v.fits && v.shown)
    });
    good.flat_map(|at| p.all.get(at).into_iter().flat_map(|v| v.ids.iter().copied())).collect()
}

/// The names to which a `let` gives a list that is made.
fn lists_of<'a>(stmts: &'a [Stmt], found: &mut HashSet<&'a str>) {
    for s in stmts {
        if let StmtKind::Let(name, Expr { kind: ExprKind::Each(_), .. }) = &s.kind {
            found.insert(name);
        }
        s.blocks().for_each(|b| lists_of(b, found));
    }
}

struct Variable {
    /// Another one that is the same, or itself.
    same: usize,
    /// Whether it gets its value only from lists that are made, and stands only in templates.
    fits: bool,
    shown: bool,
    /// The lists and holes that belong to it.
    ids: Vec<u32>,
}

struct Pages<'a, 'f> {
    module: usize,
    facts: &'f Facts<'f>,
    /// The names that matter.
    lists: HashSet<&'a str>,
    /// What each name stands for here, and what it stood for before.
    now: HashMap<&'a str, usize>,
    old: Vec<(&'a str, Option<usize>)>,
    all: Vec<Variable>,
}

impl<'a> Pages<'a, '_> {
    /// The one that stands for all that are the same.
    fn whole(&self, mut at: usize) -> usize {
        while let Some(v) = self.all.get(at).filter(|v| v.same != at) {
            at = v.same;
        }
        at
    }

    /// A variable with this name begins. `list` is the list that is its value.
    fn begins(&mut self, name: &'a str, list: Option<u32>) {
        if self.lists.contains(name) {
            let at = self.all.len();
            let ids = list.into_iter().collect();
            self.all.push(Variable { same: at, fits: list.is_some(), shown: false, ids });
            self.old.push((name, self.now.insert(name, at)));
        }
    }

    fn current(&mut self, name: &str) -> Option<&mut Variable> {
        let at = self.whole(*self.now.get(name)?);
        self.all.get_mut(at)
    }

    fn other(&mut self, name: &str) {
        self.current(name).into_iter().for_each(|v| v.fits = false);
    }

    /// The names stand for what they did when `self.old` had this length. `meets` says whether the program can
    /// go on from here with the values that they have now.
    fn back(&mut self, length: usize, meets: bool) {
        while let Some((name, before)) = (self.old.len() > length).then(|| self.old.pop()).flatten() {
            let after = match before {
                Some(at) => self.now.insert(name, at),
                None => self.now.remove(name),
            };
            let (Some(after), true) = (after, meets) else { continue };
            // Without one before, the next way that gives it a value has to be of the same kind.
            let Some(before) = before else {
                self.now.insert(name, after);
                continue;
            };
            let (a, b) = (self.whole(before), self.whole(after));
            let Some(v) = self.all.get_mut(b).filter(|_| a != b) else { continue };
            v.same = a;
            let (fits, shown) = (v.fits, v.shown);
            if let Some(v) = self.all.get_mut(a) {
                (v.fits, v.shown) = (v.fits && fits, v.shown || shown);
            }
        }
    }

    fn inner(&mut self, names: impl Iterator<Item = &'a String>, stmts: &'a [Stmt]) {
        let length = self.old.len();
        names.for_each(|name| self.begins(name, None));
        self.block(stmts);
        let returns = matches!(stmts.last(), Some(Stmt { kind: StmtKind::Return(_), .. }));
        self.back(length, !returns || stmts.iter().any(forms::leaves));
    }

    fn block(&mut self, stmts: &'a [Stmt]) {
        for s in stmts {
            // A contract about a list needs the list.
            s.expr().into_iter().chain(s.claims()).for_each(|e| self.expr(e));
            let none = || std::iter::empty();
            match &s.kind {
                StmtKind::Let(name, e) => {
                    self.begins(name, matches!(e.kind, ExprKind::Each(_)).then_some(e.id));
                }
                StmtKind::Assign(name, _) => self.other(name),
                StmtKind::LetElse(name, _, other) => {
                    self.inner(none(), other);
                    self.begins(name, None);
                }
                StmtKind::Match(_, (name, some), other) => {
                    self.inner([name].into_iter(), some);
                    self.inner(none(), other);
                }
                StmtKind::Choose(_, arms) => {
                    arms.iter().for_each(|arm| self.inner(arm.bound().map(|(_, name)| name), &arm.body));
                }
                StmtKind::For(l) => self.inner(l.key.iter().chain([&l.item]), &l.body),
                _ => s.blocks().for_each(|b| self.inner(none(), b)),
            }
        }
    }

    /// An expression in which these names stand for something else.
    fn under(&mut self, names: impl Iterator<Item = &'a String>, parts: impl Iterator<Item = &'a Expr>) {
        let length = self.old.len();
        names.for_each(|name| self.begins(name, None));
        parts.for_each(|e| self.expr(e));
        self.back(length, false);
    }

    fn expr(&mut self, e: &'a Expr) {
        match &e.kind {
            ExprKind::Var(name) => {
                let shown = self.facts.pieces.contains(&(self.module, e.id));
                if let Some(v) = self.current(name) {
                    if shown {
                        (v.shown, _) = (true, v.ids.push(e.id));
                    } else {
                        v.fits = false;
                    }
                }
            }
            ExprKind::Match(value, name, some, none) => {
                self.expr(value);
                self.under([name].into_iter(), [&**some].into_iter());
                self.expr(none);
            }
            ExprKind::Choose(value, arms) => {
                self.expr(value);
                for arm in arms {
                    self.under(arm.bound().map(|(_, name)| name), [&arm.body].into_iter());
                }
            }
            ExprKind::Each(each) => {
                self.expr(&each.over);
                self.under(each.names(), each.cond.iter().chain([&each.value]));
            }
            ExprKind::AllAny(each) => {
                self.expr(&each.over);
                self.under([&each.item].into_iter(), [&each.cond].into_iter());
            }
            _ => e.children(&mut |child| self.expr(child)),
        }
    }
}
