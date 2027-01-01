//! How [`super::Prover`] reads the short forms: enums and lists that are made.
//!
//! Which variant a value is stays unknown, so every arm of a `match` on an enum may run.

use super::why::Label;
use super::{restore, Prover, State, Sym, T};
use crate::linear::{Cond, Sum};
use doom_code::limits;
use doom_syntax::{Arm, Each, Expr, Stmt};
use std::rc::Rc;

impl<'a> Prover<'a> {
    /// Any values for the names in an arm, with their types.
    fn named<A>(&mut self, value: &Expr, arm: &'a Arm<A>) -> Vec<(&'a str, Sym)> {
        let scope = self.scope;
        let of = self.facts.chosen.get(&(self.module, value.id)).and_then(|of| scope.enums.get(*of));
        let held = of.and_then(|(at, e)| Some((*at, e.variants.iter().find(|v| v.name == arm.variant)?)));
        let mut one = |(i, name): (usize, &'a String)| {
            let ty = held.and_then(|(at, v)| Some(self.ty(at, v.values.get(i)?)));
            self.names.now(|| Label::plain(name));
            (name.as_str(), self.fresh(&ty.unwrap_or(T::Other)))
        };
        arm.bound().map(&mut one).collect()
    }

    pub(super) fn choose_stmt(
        &mut self,
        value: &'a Expr,
        arms: &'a [Arm<Vec<Stmt>>],
        mut st: State<'a>,
        out: &mut Vec<State<'a>>,
    ) {
        self.expr(value, &mut st);
        let mut ends = Vec::new();
        for arm in arms {
            self.pay(1 + st.facts.len() + st.env.len() + st.placed.len());
            let mut own = st.clone();
            let named = self.named(value, arm);
            let old: Vec<_> = named.into_iter().map(|(name, v)| (name, own.env.insert(name, v))).collect();
            for mut end in self.block(&arm.body, vec![own]) {
                old.iter().for_each(|(name, old)| restore(&mut end.env, name, old.clone()));
                ends.push(end);
            }
        }
        let bodies: Vec<&[Stmt]> = arms.iter().map(|arm| arm.body.as_slice()).collect();
        self.go_on(st, ends, &bodies, out);
    }

    pub(super) fn choose(&mut self, value: &'a Expr, arms: &'a [Arm<Expr>], st: &mut State<'a>) -> Sym {
        self.expr(value, st);
        let mut kinds = Vec::new();
        for arm in arms {
            let named = self.named(value, arm);
            let this = self.maybe();
            let v = self.under(&this, st, |p, st| {
                let old: Vec<_> = named.into_iter().map(|(name, v)| (name, st.env.insert(name, v))).collect();
                let v = p.expr(&arm.body, st);
                old.into_iter().for_each(|(name, old)| restore(&mut st.env, name, old));
                v
            });
            kinds.push(self.kind(&v));
        }
        let first = kinds.first().filter(|k| kinds.iter().all(|other| other == *k));
        let first = first.cloned().unwrap_or(T::Other);
        self.fresh(&first)
    }

    /// `[value for item in list if condition]`. It changes no variable, so what holds for any item holds for
    /// each of them.
    pub(super) fn each(&mut self, each: &'a Each, st: &mut State<'a>) -> Sym {
        let over = self.expr(&each.over, st);
        let len = self.len(&over);
        // What is found out in here is only true if there is an item.
        let mut own = st.clone();
        let at = Rc::new(Sum::var(self.var(0, limits::LIST as i128)));
        own.know(Cond::below(&at, &len));
        let value = self.one_of(each, &over, &at, &mut own);
        let ty = T::List(Rc::new(self.kind(&value)));
        self.names.now(|| Label::plain("the list"));
        let made = self.sized(ty, each.cond.is_none().then(|| len.clone()));
        st.know(Cond::at_most(&self.len(&made), &len));
        self.collected(made, each, over, st)
    }

    /// The value that `[value for ...]` makes of the item at a position of `over`, if it makes one.
    pub(super) fn one_of(&mut self, each: &'a Each, over: &Sym, at: &Rc<Sum>, st: &mut State<'a>) -> Sym {
        self.visit(over, each.key.as_deref(), &each.item, at, st);
        if let Some(cond) = &each.cond {
            let holds = self.truth(cond, st);
            st.assume(holds);
        }
        self.expr(&each.value, st)
    }

    /// Gives the names of a `for` the item of `over` at a position, or any of a map.
    pub(super) fn visit(
        &mut self,
        over: &Sym,
        key: Option<&'a str>,
        item: &'a str,
        at: &Rc<Sum>,
        st: &mut State<'a>,
    ) {
        self.names.now(|| Label::plain(item));
        let value = match (key, self.kind(over)) {
            (None, _) => self.item(over, at, st),
            (Some(_), T::Map(t)) => self.fresh(&t),
            (Some(_), _) => Sym::Any,
        };
        if let Some(key) = key {
            self.names.now(|| Label::plain(key));
            let text = self.fresh(&T::Str);
            st.env.insert(key, text);
        }
        st.env.insert(item, value);
    }

    /// One of two values, the first if `holds`.
    pub(super) fn either(&mut self, holds: &Cond, a: Sym, b: Sym, st: &mut State<'a>) -> Sym {
        if let Cond::Is(first) = holds {
            return if *first { a } else { b };
        }
        match (a, b) {
            (Sym::Int(a), Sym::Int(b)) if a == b => Sym::Int(a),
            (Sym::Int(a), Sym::Int(b)) => {
                let v = self.whole();
                st.know(Cond::equal(&v, &a).map(|c| Cond::any([holds.not(), c])));
                st.know(Cond::equal(&v, &b).map(|c| Cond::any([holds.clone(), c])));
                Sym::Int(v)
            }
            (Sym::Bool(a), Sym::Bool(b)) => {
                Sym::Bool(Cond::all([Cond::any([holds.not(), a]), Cond::any([holds.clone(), b])]))
            }
            (Sym::Object(a), Sym::Object(b)) if a == b => Sym::Object(a),
            (a, b) => {
                let (s, t) = (self.kind(&a), self.kind(&b));
                self.fresh(if s == t { &s } else { &T::Other })
            }
        }
    }
}
