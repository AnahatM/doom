//! How [`super::Prover`] reads expressions.

use super::{restore, Kind, Prover, State, Sym, HIGH, LOW, MAX_DEPTH, ROOT, T};
use crate::linear::{Cond, Sum};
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
        let before = st.facts.len();
        st.assume(cond.clone());
        let taught = st.facts.len();
        let r = f(self, st);
        let new = st.facts.split_off(taught);
        st.facts.truncate(before);
        for fact in new {
            st.assume(Cond::any([cond.not(), fact.cond]));
        }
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
            ExprKind::Str(t) => self.text(t),
            ExprKind::Var(name) => st.env.get(name.as_str()).cloned().unwrap_or(Sym::Any),
            ExprKind::List(items) => self.list(items, st),
            ExprKind::Unary(UnOp::Not, a) => Sym::Bool(self.truth(a, st).not()),
            ExprKind::Unary(UnOp::Neg, a) => self.negative(e, a, st),
            ExprKind::Binary(op, a, b) => self.binary(e, *op, a, b, st),
            ExprKind::Index(a, b) => self.index(e, a, b, st),
            ExprKind::Call(name, args) => self.call(e, name, args, st),
            ExprKind::Query(ty, args) => {
                self.all(args, st);
                let ty = T::List(Rc::new(self.ty(self.module, ty)));
                self.fresh(&ty)
            }
            ExprKind::Parse(ty, args) => {
                self.all(args, st);
                let ty = self.ty(self.module, ty);
                self.fresh(&ty)
            }
            ExprKind::Read(ty, args) => {
                self.all(args, st);
                let ty = T::Option(Rc::new(self.ty(self.module, ty)));
                self.fresh(&ty)
            }
            ExprKind::None => self.optional(Cond::Is(false), Sym::Any),
            ExprKind::Some(a) => {
                let inner = self.expr(a, st);
                self.optional(Cond::Is(true), inner)
            }
            ExprKind::Field(base, name) => {
                let base = self.expr(base, st);
                self.field(&base, name)
            }
            ExprKind::Struct(_, fields) => self.structure(e, None, fields, st),
            ExprKind::With(base, fields) => self.structure(e, Some(base), fields, st),
            ExprKind::Match(value, name, some, none) => self.either(value, name, some, none, st),
        };
        self.depth -= 1;
        v
    }

    pub(super) fn text(&mut self, t: &StrLit) -> Sym {
        let at = self.object(T::Str);
        if let (Some(s), Some(o)) = (t.plain(), self.objects.get_mut(at)) {
            o.len = Some(Rc::new(Sum::constant(s.chars().count() as i128)));
            o.text = Some(s.into());
        }
        Sym::Object(at)
    }

    pub(super) fn list(&mut self, items: &'a [Expr], st: &mut State<'a>) -> Sym {
        let values = self.all(items, st);
        let mut kinds = values.iter().map(|v| self.kind(v));
        let first = kinds.next().unwrap_or(T::Other);
        let ty = if kinds.all(|k| k == first) { first } else { T::Other };
        let count = |n: usize| Rc::new(Sum::constant(n as i128));
        let at = self.object(T::List(Rc::new(ty)));
        if let Some(o) = self.objects.get_mut(at) {
            o.len = Some(count(values.len()));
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
        // Without its base nothing is known about the other fields, not even that they stay the same.
        if matches!(base, Some(Sym::Any)) {
            return Sym::Any;
        }
        Sym::Object(at)
    }

    pub(super) fn either(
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
        match (a, b) {
            (Sym::Int(a), Sym::Int(b)) if a == b => Sym::Int(a),
            (Sym::Int(a), Sym::Int(b)) => {
                let v = self.whole();
                st.know(Cond::equal(&v, &a).map(|c| Cond::any([holds.not(), c])));
                st.know(Cond::equal(&v, &b).map(|c| Cond::any([holds, c])));
                Sym::Int(v)
            }
            (Sym::Bool(a), Sym::Bool(b)) => {
                Sym::Bool(Cond::all([Cond::any([holds.not(), a]), Cond::any([holds, b])]))
            }
            (Sym::Object(a), Sym::Object(b)) if a == b => Sym::Object(a),
            (a, b) => {
                let (s, t) = (self.kind(&a), self.kind(&b));
                self.fresh(if s == t { &s } else { &T::Other })
            }
        }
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

    /// Two unknown numbers. Only their size and sign say something about the result.
    pub(super) fn product(&mut self, e: &Expr, a: &Rc<Sum>, b: &Rc<Sum>, st: &mut State<'a>) -> Sym {
        let small = |n: &Sum| {
            let low = Cond::at_most(&Sum::constant(-ROOT), n)?;
            Some(Cond::all([low, Cond::at_most(n, &Sum::constant(ROOT))?]))
        };
        let fits = [small(a), small(b)].into_iter().all(|c| c.is_some_and(|c| self.sure(st, &c)));
        self.must(Kind::Overflow, e, fits.then_some(Cond::Is(true)), st);
        let result = self.whole();
        let zero = Sum::constant(0);
        let mut positive = |n: &Sum| Cond::at_most(&zero, n).is_some_and(|c| self.sure(st, &c));
        if a == b || (positive(a) && positive(b)) {
            st.know(Cond::at_most(&zero, &result));
        }
        Sym::Int(result)
    }

    /// `/` rounds down, and `%` is what is left, with the sign of the divisor.
    pub(super) fn divide(
        &mut self,
        e: &Expr,
        div: bool,
        a: &Rc<Sum>,
        b: &Rc<Sum>,
        st: &mut State<'a>,
    ) -> Sym {
        let zero = Sum::constant(0);
        let mut goal = Cond::equal(b, &zero).map(|c| c.not());
        if div {
            // The smallest number has no positive counterpart.
            let least = Cond::equal(a, &Sum::constant(LOW)).zip(Cond::equal(b, &Sum::constant(-1)));
            goal = goal.zip(least).map(|(g, (x, y))| Cond::all([g, Cond::all([x, y]).not()]));
        }
        self.must(Kind::Division, e, goal, st);
        let Some(c) = b.known().filter(|c| *c != 0) else {
            let result = self.whole();
            let sure = |p: &mut Self, st: &State, low: &Sum, n: &Sum| {
                Cond::at_most(low, n).is_some_and(|c| p.sure(st, &c))
            };
            if sure(self, st, &Sum::constant(1), b) {
                if !div {
                    st.know(Cond::at_most(&zero, &result));
                    st.know(Cond::below(&result, b));
                } else if sure(self, st, &zero, a) {
                    st.know(Cond::at_most(&zero, &result));
                    st.know(Cond::at_most(&result, a));
                }
            }
            return Sym::Int(result);
        };
        if c.abs() == 1 {
            let n = if div { a.times(c) } else { Some(zero) };
            return Sym::Int(n.map_or_else(|| self.whole(), Rc::new));
        }
        let quotient = match self.quotients.get(&(a.clone(), c)) {
            Some(q) => *q,
            None => {
                let q = self.var(LOW, HIGH);
                self.quotients.insert((a.clone(), c), q);
                q
            }
        };
        let quotient = Sum::var(quotient);
        let Some(left) = quotient.times(-c).and_then(|q| a.plus(&q)) else { return Sym::Int(self.whole()) };
        let (low, high) = if c > 0 { (0, c - 1) } else { (c + 1, 0) };
        st.know(Cond::at_most(&Sum::constant(low), &left));
        st.know(Cond::at_most(&left, &Sum::constant(high)));
        Sym::Int(Rc::new(if div { quotient } else { left }))
    }

    pub(super) fn index(&mut self, e: &Expr, a: &'a Expr, b: &'a Expr, st: &mut State<'a>) -> Sym {
        let of = self.expr(a, st);
        if !self.facts.lists.contains(&(self.module, e.id)) {
            self.expr(b, st);
            let ty = if let T::Map(t) = self.kind(&of) { T::Option(t) } else { T::Other };
            return self.fresh(&ty);
        }
        let at = self.number(b, st);
        let len = self.len(&of);
        let low = Cond::at_most(&Sum::constant(0), &at);
        let goal = low.zip(Cond::below(&at, &len)).map(|(a, b)| Cond::all([a, b]));
        self.must(Kind::Index, e, goal, st);
        self.item(&of, Some(&at), st)
    }
}
