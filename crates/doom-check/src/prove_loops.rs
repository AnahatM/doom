//! How [`super::Prover`] follows loops.
//!
//! Nobody knows how many rounds there are, so a loop forgets what it changes, and only three things are known
//! again when a round begins and when the loop is over:
//!
//! - the invariants that the author wrote. The machine checks them before the first round and after each one;
//! - how far each number and length has moved, if one round always moves it by an amount within known bounds;
//! - the condition of the loop with a little room, such as `i <= len(l)` for `while i < len(l)`, if a round
//!   keeps it.
//!
//! The last two are found by following one round that starts with any values. That round is tried without
//! looking for faults, and what it teaches holds after any number of rounds, by induction.
//!
//! For somebody who asks what to write, there can also be invariants that are only supposed. Those that hold
//! before the loop and are kept by a round are known like the others, and all others are dropped.

use super::numbers::Bounds;
use super::{Kind, Prover, Quiet, State, Sym, HIGH, LOW, MAX_PATHS, SUPPOSED, T};
use crate::contracts;
use crate::linear::{Cond, Sum};
use doom_code::limits;
use doom_syntax::{BinOp, Claim, Expr, ExprKind, For, Stmt, While};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// Steps of all rounds that are tried in one program, and of those for one loop.
pub(super) const TRIED: u64 = 6_000_000;
const TRIED_FOR_ONE: u64 = 600_000;
/// Loops in loops in which rounds are still tried.
const DEEPEST: u32 = 3;

/// `for` or `while`, without what makes them different.
#[derive(Clone, Copy)]
struct Loop<'a> {
    invariants: &'a [Claim],
    body: &'a [Stmt],
    kind: Rounds<'a>,
    line: u32,
}

#[derive(Clone, Copy)]
enum Rounds<'a> {
    While(&'a While),
    For(&'a For),
}

impl<'a> Loop<'a> {
    /// The names in the head of a `for` mean nothing after its body.
    fn forget_names(&self, st: &mut State<'a>) {
        if let Rounds::For(f) = self.kind {
            for name in f.key.iter().chain([&f.item]) {
                st.env.remove(name.as_str());
            }
        }
    }
}

/// The state in which the body of a loop begins, and what `decreases` is there.
type Round<'a> = (State<'a>, Option<Rc<Sum>>);

/// The paths through the body of a loop that leave it before its end.
#[derive(Default)]
pub(super) struct Ways<'a> {
    /// By a `continue`.
    pub again: Vec<State<'a>>,
    /// By a `break`.
    pub left: Vec<State<'a>>,
}

/// `a <= b + room`, which may hold whenever a round begins.
#[derive(Clone, Copy)]
struct Guess<'a> {
    a: &'a Expr,
    b: &'a Expr,
    room: i128,
}

/// A number that a loop changes: a variable, or the length of one.
struct Moved<'a> {
    name: &'a str,
    /// Its value before the loop.
    start: Rc<Sum>,
    /// How much one round adds. `None` until a round was seen that comes to its end.
    by: Option<Bounds>,
}

/// What holds whenever a round begins.
#[derive(Default)]
struct Learned<'a> {
    moved: Vec<Moved<'a>>,
    guesses: Vec<Guess<'a>>,
    /// Those that hold of the invariants that nobody wrote yet.
    supposed: Vec<&'a Expr>,
}

impl<'a> Prover<'a> {
    pub(super) fn repeat(&mut self, w: &'a While, line: u32, st: State<'a>, out: &mut Vec<State<'a>>) {
        let l = Loop { invariants: &w.invariants, body: &w.body, kind: Rounds::While(w), line };
        self.circle(l, None, st, out);
    }

    pub(super) fn iterate(&mut self, f: &'a For, line: u32, mut st: State<'a>, out: &mut Vec<State<'a>>) {
        let over = self.expr(&f.over, &mut st);
        let l = Loop { invariants: &f.invariants, body: &f.body, kind: Rounds::For(f), line };
        self.circle(l, Some(over), st, out);
    }

    fn circle(&mut self, l: Loop<'a>, over: Option<Sym>, mut st: State<'a>, out: &mut Vec<State<'a>>) {
        if !self.invariants(l, Sum::constant(0), true, &mut st) {
            return;
        }
        let learned = self.learn(l, over.as_ref(), &st);
        for c in l.invariants.iter().filter(|c| c.cond.id >= SUPPOSED) {
            let holds = learned.supposed.iter().any(|e| e.id == c.cond.id);
            self.saw((self.function, Kind::Invariant, c.cond.id.into()), holds, false, Some(BTreeSet::new()));
        }
        let done = Sum::var(self.var(0, if over.is_some() { limits::LIST as i128 } else { i128::MAX }));
        let mut head = self.head(l, &learned, &done, &st);
        let (goes_on, round) = self.begin(l, over.as_ref(), &done, &mut head, true);
        if let Some((round, measure)) = round {
            let (ends, left) = self.once(l, round);
            for mut end in ends {
                let Some(next) = done.plus(&Sum::constant(1)) else { continue };
                if self.invariants(l, next, true, &mut end) {
                    self.shrinks(l, measure.as_ref(), end);
                }
            }
            if out.len() + left.len() >= MAX_PATHS {
                // Too many. Nothing is known about what the loop changed, however it ended.
                self.forget(&mut st, &[l.body], Some(l.line));
                out.push(st);
                return;
            }
            // Whoever leaves by a `break` was in the middle of a round: the loop did not end by itself, and
            // nobody asked for its invariants.
            out.extend(left);
        }
        if over.is_some() || !self.sure(&head, &goes_on) {
            head.assume(goes_on.not());
            out.push(head);
        }
    }

    /// Follows the body of a loop once. Gives the paths after which the loop asks whether to go on, by the end
    /// of the body or by a `continue`, and those on which a `break` left it.
    fn once(&mut self, l: Loop<'a>, round: State<'a>) -> (Vec<State<'a>>, Vec<State<'a>>) {
        self.ways.push(Ways::default());
        let mut ends = self.block(l.body, vec![round]);
        let Ways { again, mut left } = self.ways.pop().unwrap_or_default();
        ends.extend(again);
        ends.iter_mut().chain(&mut left).for_each(|st| l.forget_names(st));
        (ends, left)
    }

    /// Checks each invariant, or only takes it as given. `false` if one of them never holds here.
    fn invariants(&mut self, l: Loop<'a>, done: Sum, prove: bool, st: &mut State<'a>) -> bool {
        let written = l.invariants.iter().filter(|c| c.cond.id < SUPPOSED);
        counting(l, done, st, |st| {
            written.into_iter().all(|c| {
                if prove {
                    return self.claim(Kind::Invariant, &c.cond, st);
                }
                let (cond, _) = self.quietly(|p| p.truth(&c.cond, st));
                st.assume(cond);
                true
            })
        })
    }

    /// Whether an invariant that nobody wrote yet would hold here.
    fn would_hold(&mut self, l: Loop<'a>, cond: &'a Expr, done: &Sum, st: &mut State<'a>) -> bool {
        let known = st.size();
        let (holds, quiet) = counting(l, done.clone(), st, |st| self.quietly(|p| p.truth(cond, st)));
        let sure = quiet.is_some() && self.sure(st, &holds);
        st.shrink(known);
        sure
    }

    /// Reads something that stands in no place of the program where it could go wrong. Also says whether
    /// that can stop the program.
    pub(super) fn quietly<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> (R, Quiet) {
        let inner = self.inner.replace(Some(BTreeSet::new()));
        let r = f(self);
        let quiet = std::mem::replace(&mut self.inner, inner).flatten();
        (r, quiet)
    }

    /// The state when any round begins, after `done` others, before the loop asks whether to go on.
    fn head(&mut self, l: Loop<'a>, learned: &Learned<'a>, done: &Sum, before: &State<'a>) -> State<'a> {
        let mut st = before.clone();
        self.forget(&mut st, &[l.body], Some(l.line));
        for m in &learned.moved {
            let Some(v) = st.env.get(m.name).cloned() else { continue };
            let now = match &v {
                Sym::Int(n) => n.clone(),
                v => self.len(v),
            };
            let far = |by: i128| done.times(by).and_then(|n| m.start.plus(&n));
            // A variable stays as it is if no round comes to its end.
            let (low, high) = m.by.unwrap_or((Some(0), Some(0)));
            st.know(low.and_then(far).and_then(|least| Cond::at_most(&least, &now)));
            st.know(high.and_then(far).and_then(|most| Cond::at_most(&now, &most)));
            let exact = low.filter(|low| Some(*low) == high).and_then(far);
            if let (Sym::Int(_), Some(exact)) = (&v, exact) {
                // It is a number of the machine all the same.
                st.know(Cond::at_most(&Sum::constant(LOW), &exact));
                st.know(Cond::at_most(&exact, &Sum::constant(HIGH)));
                st.env.insert(m.name, Sym::Int(Rc::new(exact)));
            }
        }
        for g in &learned.guesses {
            let holds = self.guessed(*g, &mut st);
            st.know(holds);
        }
        self.invariants(l, done.clone(), false, &mut st);
        for cond in &learned.supposed {
            let (holds, _) = counting(l, done.clone(), &mut st, |st| self.quietly(|p| p.truth(cond, st)));
            st.assume(holds);
        }
        st
    }

    /// Whether there is another round, the state in which its body begins, and what `decreases` is there. There
    /// is no state if there is no round.
    fn begin(
        &mut self,
        l: Loop<'a>,
        over: Option<&Sym>,
        done: &Sum,
        head: &mut State<'a>,
        prove: bool,
    ) -> (Cond, Option<Round<'a>>) {
        let goes_on = match (l.kind, over) {
            (Rounds::While(w), _) => self.truth(&w.cond, head),
            (Rounds::For(_), Some(list)) => {
                let len = self.len(list);
                head.know(Cond::at_most(done, &len));
                Cond::below(done, &len).unwrap_or_else(|| self.maybe())
            }
            (Rounds::For(_), None) => self.maybe(),
        };
        if prove && self.sure(head, &goes_on.not()) {
            return (goes_on, None);
        }
        let mut round = head.clone();
        round.assume(goes_on.clone());
        if let (Rounds::For(f), Some(over)) = (l.kind, over) {
            self.visit(over, f.key.as_deref(), &f.item, &Rc::new(done.clone()), &mut round);
        }
        let Rounds::While(While { decreases: Some(c), .. }) = l.kind else {
            return (goes_on, Some((round, None)));
        };
        let (now, quiet) = self.quietly(|p| p.number(&c.cond, &mut round));
        if prove {
            let positive = Cond::at_most(&Sum::constant(0), &now);
            let alive =
                self.judge((self.function, Kind::Decreases, c.cond.id.into()), positive, quiet, &mut round);
            if !alive {
                return (goes_on, None);
            }
        }
        (goes_on, Some((round, Some(now))))
    }

    /// At the end of a round, `decreases` has to be smaller if there is another one.
    fn shrinks(&mut self, l: Loop<'a>, before: Option<&Rc<Sum>>, mut st: State<'a>) {
        let (Rounds::While(While { cond, decreases: Some(c), .. }), Some(before)) = (l.kind, before) else {
            return;
        };
        let ((), _) = self.quietly(|p| {
            let again = p.truth(cond, &mut st);
            st.assume(again);
        });
        let (now, quiet) = self.quietly(|p| p.number(&c.cond, &mut st));
        self.judge(
            (self.function, Kind::Decreases, c.cond.id.into()),
            Cond::below(&now, before),
            quiet,
            &mut st,
        );
    }

    // ---- what a round teaches

    fn learn(&mut self, l: Loop<'a>, over: Option<&Sym>, st: &State<'a>) -> Learned<'a> {
        let nothing = Learned::default();
        if self.tried >= DEEPEST || self.spare == 0 || self.lost {
            return nothing;
        }
        let mut moved: Vec<Moved> = Vec::new();
        for name in contracts::assigned(l.body) {
            let Some((name, v)) = st.env.get_key_value(name) else { continue };
            let start = match v {
                Sym::Int(n) => n.clone(),
                v if matches!(self.kind(v), T::Str | T::List(_) | T::Map(_)) => self.len(v),
                _ => continue,
            };
            moved.push(Moved { name, start, by: None });
        }
        let mut supposed: Vec<&Expr> =
            l.invariants.iter().map(|c| &c.cond).filter(|c| c.id >= SUPPOSED).collect();
        if moved.is_empty() && supposed.is_empty() {
            return nothing;
        }
        moved.sort_by_key(|m| m.name);
        let share = self.spare.min(TRIED_FOR_ONE);
        let left = std::mem::replace(&mut self.left, share);
        self.tried += 1;
        let mut guesses = Vec::new();
        if let Rounds::While(w) = l.kind {
            guess(&w.cond, &mut guesses);
            guesses.retain(|g| {
                let mut st = st.clone();
                self.guessed(*g, &mut st).is_some_and(|c| self.sure(&st, &c))
            });
        }
        supposed.retain(|c| self.would_hold(l, c, &Sum::constant(0), &mut st.clone()));
        let mut found = Learned { moved, guesses, supposed };
        loop {
            let all = found.guesses.len() + found.supposed.len();
            self.round(l, over, st, &mut found);
            // What a round teaches holds only if it keeps everything that it was allowed to start with.
            if found.guesses.len() + found.supposed.len() == all || self.lost {
                break;
            }
            found.moved.iter_mut().for_each(|m| m.by = None);
        }
        self.tried -= 1;
        self.spare = self.spare.saturating_sub(share - self.left);
        self.left = left;
        // Too large to be tried is not too large to be followed.
        if std::mem::take(&mut self.lost) {
            return nothing;
        }
        found
    }

    /// Follows one round from any values. Leaves the guesses that it keeps, and how far it moves each number.
    fn round(&mut self, l: Loop<'a>, over: Option<&Sym>, before: &State<'a>, found: &mut Learned<'a>) {
        let (guesses, supposed) = (found.guesses.clone(), found.supposed.clone());
        let any = Learned { moved: Vec::new(), guesses, supposed };
        let done = Sum::var(self.var(0, if over.is_some() { limits::LIST as i128 } else { i128::MAX }));
        let mut head = self.head(l, &any, &done, before);
        let start: BTreeMap<&str, Rc<Sum>> = found
            .moved
            .iter()
            .filter_map(|m| {
                let v = head.env.get(m.name)?;
                Some((m.name, if let Sym::Int(n) = v { n.clone() } else { self.len(v) }))
            })
            .collect();
        let (_, Some((round, _))) = self.begin(l, over, &done, &mut head, false) else { return };
        // A path that leaves the loop leads to no other round, so it teaches nothing about them.
        for mut end in self.once(l, round).0 {
            found.guesses.retain(|g| self.guessed(*g, &mut end).is_some_and(|c| self.sure(&end, &c)));
            let next = done.plus(&Sum::constant(1)).unwrap_or_default();
            found.supposed.retain(|c| self.would_hold(l, c, &next, &mut end));
            for m in &mut found.moved {
                let now = match end.env.get(m.name) {
                    Some(Sym::Int(n)) => Some(n.clone()),
                    Some(v @ Sym::Object(_)) => Some(self.len(v)),
                    _ => None,
                };
                let by = now.zip(start.get(m.name)).and_then(|(now, start)| now.minus(start));
                let by = by.map_or(Some((None, None)), |by| self.bounds(&end, &by));
                // Nothing leads here if there are no bounds at all.
                let Some((low, high)) = by else { continue };
                let before = m.by.unwrap_or((low, high));
                m.by = Some((
                    before.0.zip(low).map(|(a, b)| a.min(b)),
                    before.1.zip(high).map(|(a, b)| a.max(b)),
                ));
            }
        }
    }

    /// What a guess says here. The machine does not calculate it at this place, so nothing may be concluded
    /// from the fact that it could.
    fn guessed(&mut self, g: Guess<'a>, st: &mut State<'a>) -> Option<Cond> {
        let known = st.size();
        let ((a, b), _) = self.quietly(|p| (p.number(g.a, st), p.number(g.b, st)));
        st.shrink(known);
        Cond::at_most(&a, &b.plus(&Sum::constant(g.room))?)
    }
}

/// Runs `f` where the invariants of a `for` can speak of the number of rounds that are over.
fn counting<'a, R>(l: Loop<'a>, done: Sum, st: &mut State<'a>, f: impl FnOnce(&mut State<'a>) -> R) -> R {
    let counts = matches!(l.kind, Rounds::For(_)) && contracts::counts(l.invariants);
    if counts {
        st.env.insert(contracts::DONE, Sym::Int(Rc::new(done)));
    }
    let r = f(st);
    if counts {
        st.env.remove(contracts::DONE);
    }
    r
}

/// What may hold whenever a round of `while cond` begins, because the round before began with `cond`.
fn guess<'a>(cond: &'a Expr, out: &mut Vec<Guess<'a>>) {
    let ExprKind::Binary(op, a, b) = &cond.kind else { return };
    let mut add = |a: &'a Expr, b: &'a Expr, rooms: &[i128]| {
        if plain(a) && plain(b) {
            out.extend(rooms.iter().map(|room| Guess { a, b, room: *room }));
        }
    };
    match op {
        BinOp::And => {
            guess(a, out);
            guess(b, out);
        }
        BinOp::Lt => add(a, b, &[0, 1]),
        BinOp::Le => add(a, b, &[1, 2]),
        BinOp::Gt => add(b, a, &[0, 1]),
        BinOp::Ge => add(b, a, &[1, 2]),
        BinOp::Ne => {
            add(a, b, &[0]);
            add(b, a, &[0]);
        }
        _ => {}
    }
}

/// A number that can be read again without a second thought.
fn plain(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Var(_) => true,
        ExprKind::Field(a, _) | ExprKind::Unary(_, a) => plain(a),
        ExprKind::Binary(BinOp::Add | BinOp::Sub, a, b) => plain(a) && plain(b),
        ExprKind::Call(f, args) => f == "len" && args.iter().all(plain),
        _ => false,
    }
}
