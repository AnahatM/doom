//! What [`super::Prover`] knows about the items of lists, and about `all` and `any`.
//!
//! `all x in list: P` is an unknown `q` that is true or false, and two facts:
//!
//! - `q` holds: then P holds for every item. The items are not known beforehand, so this is said again for
//!   each item that the program or another fact reads.
//! - `q` does not hold: then there is an item without P. It is given a position and a value here, and whoever
//!   wants to show `q` has to show that this item cannot exist.
//!
//! `any` is the opposite of `all` with the opposite condition.

use super::{Prover, State, Sym, T};
use crate::contracts;
use crate::linear::{Cond, Sum};
use doom_code::limits;
use doom_syntax::{AllAny, Each, Expr, ExprKind};
use std::collections::BTreeMap;
use std::rc::Rc;

/// Lists of at most this many written items are looked at item by item.
const SHORT: usize = 8;
/// Items of one list for which a statement about all items is repeated.
const PLACES: usize = 10;
/// Statements about all items that are known at the same time.
const STATEMENTS: usize = 24;
/// How deep `all` may stand inside `all` where it is repeated for an item.
const DEEPEST: u32 = 2;

/// How a list came to be.
#[derive(Debug, Clone, Default)]
pub(super) enum Made {
    #[default]
    Unknown,
    /// This many items, each of which is written in the source.
    Written(usize),
    Push(usize, Sym),
    /// The part of another list that begins here.
    Slice(usize, Rc<Sum>),
    Reverse(usize),
    /// The same items in another order.
    Sorted(usize),
    /// The numbers from this one on.
    Range(Rc<Sum>),
    /// By a `[value for ...]`, as a position in [`Prover::collections`].
    Collected(usize),
}

/// A `[value for item in list]`, with the values that its variables had there.
pub(super) struct Collection<'a> {
    each: &'a Each,
    over: Sym,
    module: usize,
    env: BTreeMap<&'a str, Sym>,
}

/// The condition of an `all` or `any`, with the values that its variables had there.
struct Body<'a> {
    each: &'a AllAny,
    module: usize,
    env: BTreeMap<&'a str, Sym>,
}

/// A statement about the items of `list` from position `low` to before `high`.
pub(super) struct Every<'a> {
    holds: Cond,
    list: usize,
    low: Rc<Sum>,
    high: Rc<Sum>,
    body: Rc<Body<'a>>,
}

/// The variables that an expression reads.
fn names(e: &Expr) -> Vec<&str> {
    let mut found = Vec::new();
    contracts::inside(e, &mut |e| {
        if let ExprKind::Var(name) = &e.kind {
            found.push(name.as_str());
        }
    });
    found
}

impl<'a> Prover<'a> {
    pub(super) fn made(&self, list: usize) -> Made {
        self.objects.get(list).map(|o| o.made.clone()).unwrap_or_default()
    }

    /// Notes how the list `of` came to be.
    pub(super) fn from(&mut self, of: Sym, made: Made) -> Sym {
        if let Sym::Object(at) = of {
            self.objects.get_mut(at).into_iter().for_each(|o| o.made = made.clone());
        }
        of
    }

    /// The list whose items these really are, and where they begin there. The numbers of all ranges are the
    /// items of one endless list.
    fn root(&self, list: usize) -> Option<(usize, Rc<Sum>)> {
        let mut list = list;
        let mut low = Sum::constant(0);
        loop {
            match self.made(list) {
                Made::Slice(of, from) => {
                    low = low.plus(&from)?;
                    list = of;
                }
                Made::Range(from) => return Some((super::NUMBERS, Rc::new(low.plus(&from)?))),
                _ => return Some((list, Rc::new(low))),
            }
        }
    }

    /// The item at a position that the list has.
    pub(super) fn item(&mut self, v: &Sym, at: &Rc<Sum>, st: &mut State<'a>) -> Sym {
        let Sym::Object(list) = v else { return Sym::Any };
        let Some((root, low)) = self.root(*list) else {
            return self.unknown_item(*list);
        };
        let Some(at) = low.plus(at).map(Rc::new) else { return self.unknown_item(*list) };
        self.item_of(root, &at, st)
    }

    fn unknown_item(&mut self, list: usize) -> Sym {
        let ty = self.kind(&Sym::Object(list));
        if let T::List(t) = &ty {
            self.fresh(t)
        } else {
            Sym::Any
        }
    }

    fn item_of(&mut self, list: usize, at: &Rc<Sum>, st: &mut State<'a>) -> Sym {
        if list == super::NUMBERS {
            let item = Sym::Int(at.clone());
            self.keep(list, at, &item);
            self.reached(list, at, &item, st);
            return item;
        }
        self.pay(self.objects.get(list).map_or(0, |o| o.items.len()) + st.met.len());
        let shared = self.objects.get(list).and_then(|o| o.items.iter().find(|(i, _)| i == at));
        let here = || st.met.iter().find(|(l, i, _)| *l == list && i == at).map(|(.., v)| v);
        if let Some(found) = shared.map(|(_, v)| v).or_else(here).cloned() {
            self.reached(list, at, &found, st);
            return found;
        }
        match self.made(list) {
            Made::Push(of, last) => {
                let len = self.len(&Sym::Object(of));
                if Cond::below(at, &len).is_some_and(|c| self.sure(st, &c)) {
                    return self.item(&Sym::Object(of), at, st);
                }
                if Cond::equal(at, &len).is_some_and(|c| self.sure(st, &c)) {
                    return last;
                }
            }
            Made::Reverse(of) => {
                let len = self.len(&Sym::Object(of));
                if let Some(from) = len.minus(at).and_then(|n| n.minus(&Sum::constant(1))) {
                    return self.item(&Sym::Object(of), &Rc::new(from), st);
                }
            }
            Made::Sorted(of) => {
                let (from, len) =
                    (Rc::new(Sum::var(self.var(0, limits::LIST as i128))), self.len(&Sym::Object(of)));
                st.know(Cond::below(&from, &len));
                let item = self.item(&Sym::Object(of), &from, st);
                st.met.push((list, at.clone(), item.clone()));
                return item;
            }
            Made::Collected(by) => {
                if let Some(item) = self.collected_item(by, at, st) {
                    st.met.push((list, at.clone(), item.clone()));
                    self.reached(list, at, &item, st);
                    return item;
                }
            }
            _ => {}
        }
        let item = self.unknown_item(list);
        if let Made::Written(len) = self.made(list) {
            let written =
                self.objects.get(list).and_then(|o| o.items.get(..len.min(SHORT))).unwrap_or_default();
            let written = written.to_vec();
            for (other, value) in &written {
                self.tie((at, &item), (other, value), st);
            }
        }
        self.keep(list, at, &item);
        self.reached(list, at, &item, st);
        item
    }

    /// Notes of a list that a `[value for ...]` made it.
    pub(super) fn collected(&mut self, made: Sym, each: &'a Each, over: Sym, st: &State<'a>) -> Sym {
        let env = each.cond.iter().chain([&each.value]).flat_map(names);
        let env = env.filter_map(|n| st.env.get_key_value(n)).map(|(n, v)| (*n, v.clone())).collect();
        self.collections.push(Collection { each, over, module: self.module, env });
        self.from(made, Made::Collected(self.collections.len() - 1))
    }

    /// The item at a position of such a list: the value for some item of the other list, the one at the same
    /// position if none was left out. The machine calculated it before, so it is no place where something
    /// could go wrong.
    fn collected_item(&mut self, by: usize, at: &Rc<Sum>, st: &mut State<'a>) -> Option<Sym> {
        if self.placing >= DEEPEST {
            return None;
        }
        let c = self.collections.get(by)?;
        let (each, over, module, env) = (c.each, c.over.clone(), c.module, c.env.clone());
        let from = if each.cond.is_none() {
            at.clone()
        } else {
            let from = Rc::new(Sum::var(self.var(0, limits::LIST as i128)));
            st.know(Cond::below(&from, &self.len(&over)));
            from
        };
        let env = std::mem::replace(&mut st.env, env);
        let module = std::mem::replace(&mut self.module, module);
        self.placing += 1;
        let (item, _) = self.quietly(|p| p.one_of(each, &over, &from, st));
        self.placing -= 1;
        (st.env, self.module) = (env, module);
        Some(item)
    }

    /// An item that is the same on every path, because nothing that is known here went into it.
    fn keep(&mut self, list: usize, at: &Rc<Sum>, item: &Sym) {
        if let Some(o) = self.objects.get_mut(list).filter(|o| !o.items.iter().any(|(i, _)| i == at)) {
            o.items.push((at.clone(), item.clone()));
        }
    }

    /// The items that were met last.
    fn items(&self, list: usize, st: &State<'a>) -> Vec<(Rc<Sum>, Sym)> {
        let items = self.objects.get(list).map(|o| o.items.as_slice()).unwrap_or_default();
        let here = st.met.iter().rev().filter(|(l, ..)| *l == list).map(|(_, at, v)| (at.clone(), v.clone()));
        here.chain(items.iter().rev().cloned()).take(PLACES).collect()
    }

    /// Two items of one list are the same if their positions are.
    fn tie(&mut self, a: (&Rc<Sum>, &Sym), b: (&Rc<Sum>, &Sym), st: &mut State<'a>) {
        match Cond::equal(a.0, b.0) {
            None | Some(Cond::Is(false)) => {}
            Some(same) => self.same(&same.not(), a.1, b.1, 0, st),
        }
    }

    /// Both values are one, or `unless` holds.
    fn same(&mut self, unless: &Cond, a: &Sym, b: &Sym, depth: u32, st: &mut State<'a>) {
        match (a, b) {
            (Sym::Int(_), Sym::Int(_)) | (Sym::Bool(_), Sym::Bool(_)) => {
                let equal = self.equal(a, b, st);
                st.assume(Cond::any([unless.clone(), equal]));
            }
            (Sym::Object(_), Sym::Object(_)) if self.kind(a) == T::Str && self.kind(b) == T::Str => {
                let equal = self.equal(a, b, st);
                st.assume(Cond::any([unless.clone(), equal]));
            }
            (Sym::Object(x), Sym::Object(y)) if x != y && depth < 3 => {
                let (Some(p), Some(q)) = (self.objects.get(*x), self.objects.get(*y)) else { return };
                let lens = p.len.clone().zip(q.len.clone());
                let shared =
                    p.fields.iter().filter_map(|(name, v)| Some((v.clone(), q.fields.get(name)?.clone())));
                for (v, w) in shared.collect::<Vec<_>>() {
                    self.same(unless, &v, &w, depth + 1, st);
                }
                if let Some(equal) = lens.and_then(|(m, n)| Cond::equal(&m, &n)) {
                    st.assume(Cond::any([unless.clone(), equal]));
                }
            }
            _ => {}
        }
    }

    /// Whether `list.contains` finds a value in a list whose items are all known.
    pub(super) fn contains(&mut self, list: &Sym, wanted: &Sym, st: &mut State<'a>) -> Cond {
        let Sym::Object(at) = list else { return self.maybe() };
        let Made::Written(len) = self.made(*at) else { return self.maybe() };
        if len > SHORT {
            return self.maybe();
        }
        let items = self.objects.get(*at).and_then(|o| o.items.get(..len)).unwrap_or_default().to_vec();
        let any = Cond::any(items.iter().map(|(_, v)| self.equal(v, wanted, st)).collect::<Vec<_>>());
        if any.handy() {
            any
        } else {
            self.maybe()
        }
    }

    // ---- all and any

    pub(super) fn all_any(&mut self, each: &'a AllAny, st: &mut State<'a>) -> Cond {
        let over = self.expr(&each.over, st);
        let list = match over {
            Sym::Object(at) => at,
            _ => self.object(T::List(Rc::new(T::Other))),
        };
        let env = names(&each.cond).into_iter().filter_map(|n| st.env.get_key_value(n));
        let env = env.map(|(n, v)| (*n, v.clone())).collect();
        let body = Rc::new(Body { each, module: self.module, env });
        let every = self.every(list, &body, st);
        if each.all {
            every
        } else {
            every.not()
        }
    }

    /// Whether the condition holds for one item, or for `any` whether it does not.
    fn body(&mut self, body: &Rc<Body<'a>>, item: Sym, st: &mut State<'a>) -> Cond {
        let mut env = body.env.clone();
        env.insert(&body.each.item, item);
        let env = std::mem::replace(&mut st.env, env);
        let module = std::mem::replace(&mut self.module, body.module);
        let holds = self.truth(&body.each.cond, st);
        (st.env, self.module) = (env, module);
        if body.each.all {
            holds
        } else {
            holds.not()
        }
    }

    fn every(&mut self, list: usize, body: &Rc<Body<'a>>, st: &mut State<'a>) -> Cond {
        self.pay(20 + st.facts.len());
        match self.made(list) {
            Made::Written(len) if len <= SHORT => {
                let mut every = Cond::Is(true);
                for i in 0..len {
                    let at = Rc::new(Sum::constant(i as i128));
                    every = self.also(every, body, st, |p, st| p.item_of(list, &at, st));
                }
                return every;
            }
            Made::Push(of, last) => {
                let before = self.every(of, body, st);
                return self.also(before, body, st, |_, _| last);
            }
            // The machine goes through these in another order, and it may never come to an item that stands
            // first in the source. Only where no item stands for itself is the order no matter.
            Made::Reverse(of) | Made::Sorted(of)
                if matches!(
                    self.made(of),
                    Made::Unknown | Made::Slice(..) | Made::Range(_) | Made::Collected(_)
                ) =>
            {
                return self.every(of, body, st);
            }
            _ => {}
        }
        let len = self.len(&Sym::Object(list));
        let found = self.root(list).and_then(|(root, low)| Some((root, Rc::new(low.plus(&len)?), low)));
        let (root, high, low) = found.unwrap_or_else(|| {
            // The positions cannot be said, so nothing connects these items with others.
            let alone = self.object(self.kind(&Sym::Object(list)));
            (alone, len.clone(), Rc::new(Sum::constant(0)))
        });
        let holds = self.maybe();
        // The first item without the condition if there is one, and any item otherwise. In both cases the
        // machine looked at it, and was not stopped by it.
        let at = Sum::var(self.var(0, limits::LIST as i128));
        let within = Cond::below(&at, &len).unwrap_or_else(|| self.maybe());
        st.assume(Cond::any([holds.clone(), within.clone()]));
        let at = low.plus(&at).map(Rc::new).unwrap_or_else(|| self.whole());
        let item = self.under(&within, st, |p, st| {
            let item = p.item_of(root, &at, st);
            let c = p.body(body, item.clone(), st);
            st.assume(Cond::any([holds.not(), c.clone()]));
            st.assume(Cond::any([holds.clone(), c.not()]));
            item
        });
        let others: Vec<_> = self.items(root, st).into_iter().filter(|(i, _)| *i != at).collect();
        let every = Every { holds: holds.clone(), list: root, low, high, body: body.clone() };
        self.everys.push(every);
        let every = self.everys.len() - 1;
        if st.everys.len() < STATEMENTS {
            st.everys.push((Cond::Is(true), every));
        }
        for (i, other) in &others {
            self.place(every, &Cond::Is(true), i, other, st);
            if root != super::NUMBERS {
                self.tie((&at, &item), (i, other), st);
            }
        }
        holds
    }

    /// `before`, and the condition holds for one more item. The machine looks at it only after `before`.
    fn also(
        &mut self,
        before: Cond,
        body: &Rc<Body<'a>>,
        st: &mut State<'a>,
        item: impl FnOnce(&mut Self, &mut State<'a>) -> Sym,
    ) -> Cond {
        let one = self.under(&before, st, |p, st| {
            let item = item(p, st);
            p.body(body, item, st)
        });
        let both = Cond::all([before, one]);
        if both.handy() {
            return both;
        }
        let name = self.maybe();
        st.assume(Cond::any([name.not(), both.clone()]));
        st.assume(Cond::any([name.clone(), both.not()]));
        name
    }

    /// Says what is known about all items of a list about one of them that was met.
    pub(super) fn reached(&mut self, list: usize, at: &Rc<Sum>, item: &Sym, st: &mut State<'a>) {
        if self.placing >= DEEPEST {
            return;
        }
        let about = |(_, e): &&(Cond, usize)| self.everys.get(*e).is_some_and(|e| e.list == list);
        let all: Vec<_> = st.everys.iter().filter(about).cloned().collect();
        for (when, every) in all {
            self.place(every, &when, at, item, st);
        }
    }

    /// If the statement holds, and the item is among those it is about, the item has the condition. `when`
    /// says whether the machine came to the statement at all.
    fn place(&mut self, every: usize, when: &Cond, at: &Rc<Sum>, item: &Sym, st: &mut State<'a>) {
        if st.placed.iter().any(|(e, i)| *e == every && i == at) || self.placing >= DEEPEST {
            return;
        }
        self.pay(20 + st.facts.len() + st.placed.len());
        st.placed.push((every, at.clone()));
        let Some(e) = self.everys.get(every) else { return };
        let (Some(low), Some(high)) = (Cond::at_most(&e.low, at), Cond::below(at, &e.high)) else { return };
        let (holds, body) = (e.holds.clone(), e.body.clone());
        let known = Cond::all([when.clone(), holds, low, high]);
        // This is no place in the program, so nothing here is something to prove.
        self.placing += 1;
        self.quietly(|p| {
            p.under(&known, st, |p, st| {
                let c = p.again(|p| p.body(&body, item.clone(), st));
                st.assume(c);
            });
        });
        self.placing -= 1;
    }
}
