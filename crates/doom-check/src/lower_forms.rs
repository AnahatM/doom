//! How [`super::Lower`] takes the short forms apart that choose what runs next: loops that end early, and
//! enums. The machine knows only `if` and `while`.

use super::{ensures, int, item, len, repeated, unresolved, Leave, Lower, Res};
use doom_code::ir::{Expr as Ir, Stmt as IrStmt};
use doom_code::{Arith, Cmp, Const};
use doom_syntax::{Arm, Claim, Expr, Stmt, StmtKind, While};
use std::collections::HashMap;

/// Whether a `break` or `continue` in this statement leaves the loop around it.
pub(super) fn leaves(s: &Stmt) -> bool {
    match &s.kind {
        StmtKind::Break | StmtKind::Continue => true,
        StmtKind::While(..) | StmtKind::For(_) => false,
        _ => s.blocks().any(|b| b.iter().any(leaves)),
    }
}

/// Whether nothing after these statements is reached from them.
fn ends(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Break | StmtKind::Continue | StmtKind::Return(_) => true,
        StmtKind::If(..) | StmtKind::Match(..) | StmtKind::Choose(..) => s.blocks().all(ends),
        _ => false,
    })
}

/// How many statements a loop leaves early in at most, if what follows them is to stand in their branches. Each
/// one makes the code one level deeper.
const NESTED: usize = 30;

/// Whether every statement that leaves the loop has at most one way on. Then what follows it can stand at the
/// end of this way. `more` says whether anything follows these statements, and `left` counts.
fn one_way(stmts: &[Stmt], more: bool, left: &mut usize) -> bool {
    for (i, s) in stmts.iter().enumerate().filter(|(_, s)| leaves(s)) {
        let more = more || i + 1 < stmts.len();
        // The variable that a `let ... else` makes is the way on.
        let on =
            s.blocks().filter(|b| !ends(b)).count() + usize::from(matches!(s.kind, StmtKind::LetElse(..)));
        let leaf = matches!(s.kind, StmtKind::Break | StmtKind::Continue);
        *left = left.saturating_sub(1);
        if *left == 0 || (more && on != 1 && !leaf) {
            return false;
        }
        if !s.blocks().all(|b| one_way(b, more && !ends(b), left)) {
            return false;
        }
    }
    true
}

/// Statements that follow at the end of a branch, and what comes after them.
pub(super) struct Rest<'t, 'a> {
    stmts: &'a [Stmt],
    then: Option<&'t Rest<'t, 'a>>,
}

/// Picks one of `cases` by a number that counts from `from`, with a test for each half.
fn among<T>(mut cases: Vec<T>, from: usize, test: &impl Fn(usize, T, T) -> T) -> Option<T> {
    if cases.len() < 2 {
        return cases.pop();
    }
    let half = cases.len() / 2;
    let upper = cases.split_off(half);
    let (low, high) = (among(cases, from, test)?, among(upper, from + half, test)?);
    Some(test(from + half, low, high))
}

fn below(slot: usize, n: usize) -> Ir {
    Ir::Cmp(Cmp::Lt, Box::new(Ir::Load(slot)), Box::new(int(n)))
}

impl<'a> Lower<'a, '_> {
    /// Statements one after the other, and then `rest`.
    pub(super) fn sequence(
        &mut self,
        stmts: &'a [Stmt],
        rest: Option<&Rest<'_, 'a>>,
        out: &mut Vec<IrStmt>,
    ) -> Res<()> {
        let on = match self.loops.last() {
            Some(Some(Leave { on: Some(on), .. })) => *on,
            Some(Some(_)) => {
                for (i, s) in stmts.iter().enumerate() {
                    if leaves(s) {
                        let after = stmts.get(i + 1..).unwrap_or_default();
                        return self.stmt(s, Some(&Rest { stmts: after, then: rest }), out);
                    }
                    self.stmt(s, None, out)?;
                }
                return rest.map_or(Ok(()), |r| self.sequence(r.stmts, r.then, out));
            }
            _ => return stmts.iter().try_for_each(|s| self.stmt(s, None, out)),
        };
        // What follows a possible `break` or `continue` asks first.
        let (mut after, mut apart) = (Vec::new(), false);
        for s in stmts {
            self.stmt(s, None, if apart { &mut after } else { out })?;
            if leaves(s) {
                if apart {
                    out.push(IrStmt::If(Ir::Load(on), std::mem::take(&mut after), Vec::new()));
                }
                apart = true;
            }
        }
        if !after.is_empty() {
            out.push(IrStmt::If(Ir::Load(on), after, Vec::new()));
        }
        Ok(())
    }

    /// A block of a statement. `rest` follows if the block goes on.
    pub(super) fn branch(
        &mut self,
        stmts: &'a [Stmt],
        rest: Option<&Rest<'_, 'a>>,
        mut out: Vec<IrStmt>,
    ) -> Res<Vec<IrStmt>> {
        self.sequence(stmts, rest.filter(|_| !ends(stmts)), &mut out)?;
        Ok(out)
    }

    /// The body of a loop, after `out`. A `break` in it runs `stop`.
    pub(super) fn repeated(&mut self, body: &'a [Stmt], stop: IrStmt, out: &mut Vec<IrStmt>) -> Res<()> {
        let mut own = None;
        if body.iter().any(leaves) {
            let mut on = None;
            if !one_way(body, false, &mut NESTED.clone()) {
                let slot = self.temporary();
                out.push(IrStmt::Store(slot, Ir::Const(Const::Bool(true))));
                on = Some(slot);
            }
            own = Some(Leave { on, stop });
        }
        self.loops.push(own);
        let done = self.sequence(body, None, out);
        self.free.extend(self.loops.pop().flatten().and_then(|l| l.on));
        done
    }

    pub(super) fn repeat(&mut self, l: &'a While, out: &mut Vec<IrStmt>) -> Res<IrStmt> {
        // What the loop has to remember comes first: the condition is asked again in every round, and would
        // write its own values into the same places.
        let goes = if l.body.iter().any(leaves) { Some(self.temporary()) } else { None };
        let counted = l.decreases.as_ref().map(|c| (c, [self.temporary(), self.temporary()]));
        let more = self.expr(&l.cond)?;
        let checks = self.invariants(&l.invariants)?;
        let mut body = Vec::new();
        if let Some((c, slots)) = counted {
            self.shrinks(c, slots, &mut body, out)?;
        }
        // Without a `break` or `continue` nothing runs this.
        let stop =
            goes.map_or(IrStmt::Return(None), |goes| IrStmt::Store(goes, Ir::Const(Const::Bool(false))));
        self.repeated(&l.body, stop, &mut body)?;
        self.free.extend(goes);
        self.free.extend(counted.into_iter().flat_map(|(_, slots)| slots));
        Ok(repeated(checks, more, body, goes, out))
    }

    /// At the beginning of a round the number has to be from 0 to `most`, which is one less than it was in the
    /// round before.
    fn shrinks(
        &mut self,
        c: &'a Claim,
        [now, most]: [usize; 2],
        body: &mut Vec<IrStmt>,
        out: &mut Vec<IrStmt>,
    ) -> Res<()> {
        out.push(IrStmt::Store(most, Ir::Const(Const::Int(i64::MAX))));
        let at_least = Ir::Cmp(Cmp::Ge, Box::new(Ir::Load(now)), Box::new(int(0)));
        let at_most = Ir::Cmp(Cmp::Le, Box::new(Ir::Load(now)), Box::new(Ir::Load(most)));
        body.extend([
            IrStmt::Line(c.line),
            IrStmt::Store(now, self.expr(&c.cond)?),
            ensures(Ir::And(Box::new(at_least), Box::new(at_most))),
            IrStmt::Store(most, Ir::Arith(Arith::Sub, Box::new(Ir::Load(now)), Box::new(int(1)))),
        ]);
        Ok(())
    }

    /// `break`, or `continue` if the loop does not end.
    pub(super) fn leave(&mut self, last: bool, line: u32, out: &mut Vec<IrStmt>) -> Res<()> {
        let around = self.loops.last().and_then(|l| l.as_ref()).ok_or_else(|| unresolved(line))?;
        if last {
            out.push(around.stop.clone());
        }
        out.extend(around.on.map(|on| IrStmt::Store(on, Ir::Const(Const::Bool(false)))));
        Ok(())
    }

    /// `let name = option else { ... }`.
    pub(super) fn let_else(
        &mut self,
        name: &'a str,
        value: &'a Expr,
        other: &'a [Stmt],
        rest: Option<&Rest<'_, 'a>>,
        out: &mut Vec<IrStmt>,
    ) -> Res<IrStmt> {
        let value = self.expr(value)?;
        let option = self.temporary();
        out.push(IrStmt::Store(option, value));
        let other_way = self.branch(other, None, Vec::new())?;
        self.free.push(option);
        let named = IrStmt::Store(self.name(name), item(option, 0));
        if other.iter().any(leaves) {
            // After a `break` the program is still in the body of the loop.
            let then = self.branch(&[], rest, vec![named])?;
            return Ok(IrStmt::If(super::holds(option), then, other_way));
        }
        let missing = Ir::Cmp(Cmp::Ne, len(option), Box::new(int(1)));
        out.push(IrStmt::If(missing, other_way, Vec::new()));
        Ok(named)
    }

    /// The arms of a match on an enum, in the order of the tags.
    fn by_tag<T>(&self, value: &Expr, arms: &'a [Arm<T>]) -> Res<Vec<&'a Arm<T>>> {
        let of = self.facts.chosen.get(&(self.module, value.id)).ok_or_else(|| unresolved(value.line))?;
        let arms: HashMap<&str, &Arm<T>> = arms.iter().map(|a| (a.variant.as_str(), a)).collect();
        let variants = self.scope.enums.get(*of).map_or(&[][..], |(_, e)| e.variants.as_slice());
        let found = variants.iter().map(|v| arms.get(v.name.as_str()).copied());
        found.collect::<Option<_>>().ok_or_else(|| unresolved(value.line))
    }

    pub(super) fn choose_stmt(
        &mut self,
        value: &'a Expr,
        arms: &'a [Arm<Vec<Stmt>>],
        rest: Option<&Rest<'_, 'a>>,
        out: &mut Vec<IrStmt>,
    ) -> Res<()> {
        let arms = self.by_tag(value, arms)?;
        let from = self.expr(value)?;
        let (whole, tag) = (self.temporary(), self.temporary());
        out.push(IrStmt::Store(whole, from));
        out.push(IrStmt::Store(tag, item(whole, 0)));
        let mut cases = Vec::new();
        for arm in arms {
            let names = arm.bound().map(|(i, name)| IrStmt::Store(self.name(name), item(whole, i + 1)));
            let names = names.collect();
            let case = self.branch(&arm.body, rest, names)?;
            cases.push(case);
        }
        self.free.extend([whole, tag]);
        out.extend(
            among(cases, 0, &|n, low, high| vec![IrStmt::If(below(tag, n), low, high)]).into_iter().flatten(),
        );
        Ok(())
    }

    pub(super) fn choose(&mut self, value: &'a Expr, arms: &'a [Arm<Expr>]) -> Res<Ir> {
        let sorted = self.by_tag(value, arms)?;
        let from = self.expr(value)?;
        let (whole, tag) = (self.temporary(), self.temporary());
        let mut cases = Vec::new();
        for arm in sorted {
            let names: Vec<_> = arm.bound().map(|(i, name)| (self.name(name), item(whole, i + 1))).collect();
            let body = self.expr(&arm.body)?;
            cases.push(if names.is_empty() { body } else { Ir::Let(names, Box::new(body)) });
        }
        self.free.extend([whole, tag]);
        let test = |n, low, high| Ir::If(Box::new(below(tag, n)), Box::new(low), Box::new(high));
        let found = among(cases, 0, &test).ok_or_else(|| unresolved(value.line))?;
        Ok(Ir::Let(vec![(whole, from), (tag, item(whole, 0))], Box::new(found)))
    }
}
