//! How [`super::Prover`] reads expressions.

use super::lists::Made;
use super::why::Label;
use super::{restore, Kind, Prover, State, Sym, HIGH, LOW, MAX_DEPTH, NUMBERS, T};
use crate::linear::{Cond, Sum};
use doom_code::limits;
use doom_syntax::{BinOp, Expr, ExprKind, StrLit, UnOp};
use std::rc::Rc;

impl<'a> Prover<'a> {
    pub(super) fn number(&mut self, e: &'a Expr, st: &mut State<'a>) -> Rc<Sum> {
        match self.expr(e, st) {
            Sym::Int(n) => n,
            _ => self.whole(),
        }
    }

    pub(super) fn truth(&mut self, e: &'a Expr, st: &mut State<'a>) -> Cond {
        match self.expr(e, st) {
            Sym::Bool(c) if c.handy() => c,
            _ => self.maybe(),
        }
    }

    pub(super) fn all(&mut self, items: &'a [Expr], st: &mut State<'a>) -> Vec<Sym> {
        items.iter().map(|e| self.expr(e, st)).collect()
    }

    /// Reads something that is only reached if `cond` holds. What it teaches is only true then.
    pub(super) fn under<R>(
        &mut self,
        cond: &Cond,
        st: &mut State<'a>,
        f: impl FnOnce(&mut Self, &mut State<'a>) -> R,
    ) -> R {
        let known = st.size();
        st.assume(cond.clone());
        let taught = st.facts.len();
        let r = f(self, st);
        let new = st.facts.split_off(taught);
        st.facts.truncate(known.facts);
        for fact in new {
            st.assume(Cond::any([cond.not(), fact.cond]));
        }
        for (when, _) in st.everys.iter_mut().skip(known.everys) {
            *when = Cond::all([cond.clone(), when.clone()]);
        }
        // Said again where it is needed without the condition.
        st.placed.truncate(known.placed);
        st.promised.truncate(known.promised);
        st.met.truncate(known.met);
        r
    }

    // Small functions for the larger forms keep the stack used by nested expressions small.
    pub(super) fn expr(&mut self, e: &'a Expr, st: &mut State<'a>) -> Sym {
        self.pay(1);
        if self.depth >= MAX_DEPTH || self.lost {
            self.lost = true;
            return Sym::Any;
        }
        self.depth += 1;
        let v = match &e.kind {
            ExprKind::Int(n) => Sym::Int(Rc::new(Sum::constant((*n).into()))),
            ExprKind::Bool(b) => Sym::Bool(Cond::Is(*b)),
            ExprKind::Str(t) => self.text(t, st),
            ExprKind::Var(name) => st.env.get(name.as_str()).cloned().unwrap_or(Sym::Any),
            ExprKind::List(items) => self.list(e, items, st),
            ExprKind::Unary(UnOp::Not, a) => Sym::Bool(self.truth(a, st).not()),
            ExprKind::Unary(UnOp::Neg, a) => self.negative(e, a, st),
            ExprKind::Binary(op, a, b) => self.binary(e, *op, a, b, st),
            ExprKind::Index(a, b) => self.index(e, a, b, st),
            ExprKind::Call(name, args) => self.call(e, name, args, st),
            ExprKind::Query(ty, args) => {
                self.all(args, st);
                self.received(ty, st);
                self.names.now(|| Label::of(e));
                let ty = T::List(Rc::new(self.ty(self.module, ty)));
                self.fresh(&ty)
            }
            ExprKind::Parse(ty, args) => {
                self.all(args, st);
                self.can_stop(None);
                self.received(ty, st);
                self.names.now(|| Label::of(e));
                let ty = self.ty(self.module, ty);
                self.fresh(&ty)
            }
            ExprKind::Read(ty, args) => {
                self.all(args, st);
                self.received(ty, st);
                self.names.now(|| Label::of(e));
                let ty = T::Option(Rc::new(self.ty(self.module, ty)));
                self.fresh(&ty)
            }
            ExprKind::Schema(_, args) => {
                self.all(args, st);
                Sym::Any
            }
            ExprKind::None => {
                let inner = self.fresh(&self.inside(e));
                self.optional(Cond::Is(false), inner)
            }
            ExprKind::Some(a) => {
                let inner = self.expr(a, st);
                self.optional(Cond::Is(true), inner)
            }
            ExprKind::Field(base, name) => {
                let base = self.expr(base, st);
                self.field(&base, name, st)
            }
            ExprKind::Struct(_, fields) => self.structure(e, None, fields, st),
            ExprKind::With(base, fields) => self.structure(e, Some(base), fields, st),
            ExprKind::Match(value, name, some, none) => self.opened(value, name, some, none, st),
            ExprKind::If(cond, a, b) => self.chosen(cond, a, b, st),
            ExprKind::Choose(value, arms) => self.choose(value, arms, st),
            ExprKind::Each(each) => self.each(each, st),
            ExprKind::AllAny(each) => Sym::Bool(self.all_any(each, st)),
            ExprKind::Variant(of, _, values) => {
                self.all(values, st);
                self.fresh(&T::Enum(*of))
            }
            ExprKind::VariantName(_, value) => {
                self.expr(value, st);
                self.names.now(|| Label::of(e));
                self.fresh(&T::Str)
            }
            ExprKind::VariantParse(of, text) => {
                self.expr(text, st);
                self.names.now(|| Label::of(e));
                self.fresh(&T::Option(Rc::new(T::Enum(*of))))
            }
        };
        self.depth -= 1;
        v
    }

    pub(super) fn text(&mut self, t: &'a StrLit, st: &mut State<'a>) -> Sym {
        let values = self.all(&t.holes, st);
        if let Some(at) = t.plain().and_then(|s| self.texts.get(s)) {
            return Sym::Object(*at);
        }
        let at = self.object(T::Str);
        self.texts.extend(t.plain().map(|s| (s.to_string(), at)));
        let written: usize = t.lits.iter().map(|s| s.chars().count()).sum();
        let mut len = Some(Sum::constant(written as i128));
        for value in &values {
            let one = self.shown_len(value);
            len = len.and_then(|len| len.plus(&one));
        }
        if let Some(o) = self.objects.get_mut(at) {
            o.len = len.map(Rc::new);
            o.text = t.plain().map(String::from);
        }
        let len = self.len(&Sym::Object(at));
        if !t.holes.is_empty() {
            st.know(Cond::at_most(&len, &Sum::constant(limits::TEXT as i128)));
        }
        Sym::Object(at)
    }

    /// How long the text form of a value is.
    pub(super) fn shown_len(&mut self, v: &Sym) -> Rc<Sum> {
        match self.kind(v) {
            T::Str => self.len(v),
            // From `0` to the smallest number, and `true` or `false`.
            T::Int => Rc::new(Sum::var(self.var(1, 20))),
            T::Bool => Rc::new(Sum::var(self.var(4, 5))),
            _ => Rc::new(Sum::var(self.var(0, limits::TEXT as i128))),
        }
    }

    /// The type inside an empty list, an empty map or `none`.
    pub(super) fn inside(&self, e: &Expr) -> T {
        self.facts.inside.get(&(self.module, e.id)).cloned().unwrap_or(T::Other)
    }

    pub(super) fn list(&mut self, e: &Expr, items: &'a [Expr], st: &mut State<'a>) -> Sym {
        let values = self.all(items, st);
        let mut kinds = values.iter().map(|v| self.kind(v));
        let first = kinds.next().unwrap_or_else(|| self.inside(e));
        let ty = if kinds.all(|k| k == first) { first } else { T::Other };
        let count = |n: usize| Rc::new(Sum::constant(n as i128));
        let at = self.object(T::List(Rc::new(ty)));
        if let Some(o) = self.objects.get_mut(at) {
            o.len = Some(count(values.len()));
            o.made = Made::Written(values.len());
            o.items = values.into_iter().enumerate().take(64).map(|(i, v)| (count(i), v)).collect();
        }
        Sym::Object(at)
    }

    pub(super) fn structure(
        &mut self,
        e: &Expr,
        base: Option<&'a Expr>,
        fields: &'a [(String, Expr)],
        st: &mut State<'a>,
    ) -> Sym {
        let base = base.map(|b| self.expr(b, st));
        let values: Vec<_> = fields.iter().map(|(name, v)| (name.clone(), self.expr(v, st))).collect();
        let ty = self.facts.built.get(&(self.module, e.id)).map_or(T::Other, |s| T::Struct(*s));
        let at = self.object(ty);
        if let Some(o) = self.objects.get_mut(at) {
            o.fields = values.into_iter().collect();
            o.base = if let Some(Sym::Object(b)) = base { Some(b) } else { None };
        }
        self.keeps(e, at, st);
        // Without its base nothing is known about the other fields, not even that they stay the same.
        if matches!(base, Some(Sym::Any)) {
            return Sym::Any;
        }
        Sym::Object(at)
    }

    pub(super) fn opened(
        &mut self,
        value: &'a Expr,
        name: &'a str,
        some: &'a Expr,
        none: &'a Expr,
        st: &mut State<'a>,
    ) -> Sym {
        let value = self.expr(value, st);
        let (holds, inner) = self.option(&value);
        let a = self.under(&holds, st, |p, st| {
            let old = st.env.insert(name, inner);
            let v = p.expr(some, st);
            restore(&mut st.env, name, old);
            v
        });
        let b = self.under(&holds.not(), st, |p, st| p.expr(none, st));
        self.either(&holds, a, b, st)
    }

    pub(super) fn chosen(&mut self, cond: &'a Expr, a: &'a Expr, b: &'a Expr, st: &mut State<'a>) -> Sym {
        let holds = self.truth(cond, st);
        let a = self.under(&holds, st, |p, st| p.expr(a, st));
        let b = self.under(&holds.not(), st, |p, st| p.expr(b, st));
        self.either(&holds, a, b, st)
    }

    /// A result that the machine has to be able to hold.
    pub(super) fn fits(&mut self, e: &Expr, n: Option<Sum>, st: &mut State<'a>) -> Sym {
        let goal = n.as_ref().and_then(|n| {
            let low = Cond::at_most(&Sum::constant(LOW), n)?;
            Some(Cond::all([low, Cond::at_most(n, &Sum::constant(HIGH))?]))
        });
        self.must(Kind::Overflow, e, goal, st);
        Sym::Int(n.map_or_else(|| self.whole(), Rc::new))
    }

    pub(super) fn negative(&mut self, e: &Expr, a: &'a Expr, st: &mut State<'a>) -> Sym {
        let n = self.number(a, st).times(-1);
        if matches!(a.kind, ExprKind::Int(_)) {
            return n.map_or_else(|| Sym::Int(self.whole()), |n| Sym::Int(Rc::new(n)));
        }
        self.fits(e, n, st)
    }

    pub(super) fn binary(
        &mut self,
        e: &Expr,
        op: BinOp,
        a: &'a Expr,
        b: &'a Expr,
        st: &mut State<'a>,
    ) -> Sym {
        match op {
            BinOp::And | BinOp::Or => {
                let first = self.truth(a, st);
                let reached = if op == BinOp::And { first.clone() } else { first.not() };
                let second = self.under(&reached, st, |p, st| p.truth(b, st));
                let both = [first, second];
                Sym::Bool(if op == BinOp::And { Cond::all(both) } else { Cond::any(both) })
            }
            BinOp::Eq | BinOp::Ne => {
                let (a, b) = (self.expr(a, st), self.expr(b, st));
                let same = self.equal(&a, &b, st);
                Sym::Bool(if op == BinOp::Eq { same } else { same.not() })
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let (a, b) = (self.number(a, st), self.number(b, st));
                let c = match op {
                    BinOp::Lt => Cond::below(&a, &b),
                    BinOp::Le => Cond::at_most(&a, &b),
                    BinOp::Gt => Cond::below(&b, &a),
                    _ => Cond::at_most(&b, &a),
                };
                Sym::Bool(c.unwrap_or_else(|| self.maybe()))
            }
            BinOp::Add if !self.facts.sums.contains(&(self.module, e.id)) => {
                let (a, b) = (self.expr(a, st), self.expr(b, st));
                let len = self.len(&a).plus(&self.len(&b)).map(Rc::new);
                st.know(
                    len.as_ref().and_then(|len| Cond::at_most(len, &Sum::constant(limits::TEXT as i128))),
                );
                self.sized(T::Str, len)
            }
            BinOp::Add | BinOp::Sub => {
                let (a, b) = (self.number(a, st), self.number(b, st));
                let n = if op == BinOp::Add { a.plus(&b) } else { a.minus(&b) };
                self.fits(e, n, st)
            }
            BinOp::Mul => {
                let (a, b) = (self.number(a, st), self.number(b, st));
                match (a.known(), b.known()) {
                    (Some(n), _) => self.fits(e, b.times(n), st),
                    (_, Some(n)) => self.fits(e, a.times(n), st),
                    _ => self.product(e, &a, &b, st),
                }
            }
            BinOp::Div | BinOp::Mod => {
                let (a, b) = (self.number(a, st), self.number(b, st));
                self.divide(e, op == BinOp::Div, &a, &b, st)
            }
        }
    }

    pub(super) fn index(&mut self, e: &Expr, a: &'a Expr, b: &'a Expr, st: &mut State<'a>) -> Sym {
        let of = self.expr(a, st);
        if !self.facts.lists.contains(&(self.module, e.id)) {
            self.expr(b, st);
            let ty = if let T::Map(t) = self.kind(&of) { T::Option(t) } else { T::Other };
            self.names.now(|| Label::of(e));
            return self.fresh(&ty);
        }
        let at = self.number(b, st);
        let len = self.len(&of);
        let low = Cond::at_most(&Sum::constant(0), &at);
        let goal = low.zip(Cond::below(&at, &len)).map(|(a, b)| Cond::all([a, b]));
        self.must(Kind::Index, e, goal, st);
        self.names.now(|| Label::of(e));
        // Something may be known for all numbers up to a limit, such as the order of the items.
        if self.placing == 0 {
            self.reached(NUMBERS, &at, &Sym::Int(at.clone()), st);
        }
        self.item(&of, &at, st)
    }
}
