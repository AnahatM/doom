//! Products, divisions and bounds for [`super::Prover`]. The rest of its arithmetic is about sums only.

use super::{Kind, Prover, State, Sym, HIGH, LOW, NEAR, ROOT};
use crate::linear::{Cond, Solver, Sum, Var};
use doom_syntax::Expr;
use std::rc::Rc;

/// Sums with more terms than this are not multiplied term by term.
const TERMS: usize = 4;
/// Products with a common factor that are compared with a new one.
const SIBLINGS: usize = 4;

/// The smallest and the largest value, where they are known.
pub(super) type Bounds = (Option<i128>, Option<i128>);

impl<'a> Prover<'a> {
    /// Between which numbers a sum is on this path. `None` if nothing can lead here.
    pub(super) fn bounds(&mut self, st: &State, n: &Sum) -> Option<Bounds> {
        if let Some(n) = n.known() {
            return Some((Some(n), Some(n)));
        }
        let vars: Vec<Var> = n.vars().collect();
        let conds = self.connected(st, &vars, NEAR);
        let found = Solver { ranges: &self.ranges, left: &mut self.left }.bounds(conds, n);
        self.lost |= self.left == 0;
        found
    }

    /// The unknown that stands for the product of two unknowns.
    fn square(&mut self, a: Var, b: Var) -> Var {
        let key = (a.min(b), a.max(b));
        if let Some(v) = self.products.get(&key) {
            return *v;
        }
        // The factors can be products themselves, so nothing is known about its size.
        let v = self.var(i128::MIN, i128::MAX);
        self.products.insert(key, v);
        v
    }

    /// `x * v` is `y * v` if `x` is `y`. Says so for the products in a sum and the last ones before them.
    fn siblings(&mut self, sum: &Sum, st: &mut State<'a>) {
        self.pay(self.products.len());
        let all: Vec<((Var, Var), Var)> = self.products.iter().map(|(k, v)| (*k, *v)).collect();
        for one in sum.vars() {
            let Some(((a, b), _)) = all.iter().find(|(_, v)| *v == one) else { continue };
            let same = |(c, d): (Var, Var)| match () {
                () if *a == c => Some((*b, d)),
                () if *a == d => Some((*b, c)),
                () if *b == c => Some((*a, d)),
                () if *b == d => Some((*a, c)),
                () => None,
            };
            let near = all.iter().filter(|(_, v)| *v != one).rev();
            for ((x, y), other) in near.filter_map(|(k, v)| Some((same(*k)?, *v))).take(SIBLINGS) {
                let factors = Cond::equal(&Sum::var(x), &Sum::var(y));
                let products = Cond::equal(&Sum::var(one), &Sum::var(other));
                st.know(factors.zip(products).map(|(f, p)| Cond::any([f.not(), p])));
            }
        }
    }

    /// `a * b`, multiplied out, so that `(i + 1) * price` is `i * price + price`.
    fn times(&mut self, a: &Sum, b: &Sum) -> Option<Sum> {
        if let Some(n) = a.known() {
            return b.times(n);
        }
        if let Some(n) = b.known() {
            return a.times(n);
        }
        if a.vars().count() > TERMS || b.vars().count() > TERMS {
            return None;
        }
        let rest = a.rest();
        let mut out = b.times(rest)?;
        for (v, n) in a.terms() {
            out = out.plus(&Sum::var(v).times(n.checked_mul(b.rest())?)?)?;
            for (w, m) in b.terms() {
                out = out.plus(&Sum::var(self.square(v, w)).times(n.checked_mul(m)?)?)?;
            }
        }
        Some(out)
    }

    /// What the bounds of two factors say about their product `p`: `(a - low) * (b - low) >= 0`, and the three
    /// others like it.
    fn between(&mut self, (a, b, p): (&Sum, &Sum, &Sum), st: &mut State<'a>) {
        let (Some(of_a), Some(of_b)) = (self.bounds(st, a), self.bounds(st, b)) else { return };
        let ends = |(low, high): Bounds| [(low, 1), (high, -1)];
        let zero = Sum::constant(0);
        for (x, s) in ends(of_a) {
            for (y, t) in ends(of_b) {
                let (Some(x), Some(y)) = (x, y) else { continue };
                // The ends of all numbers of the machine say nothing new.
                if [x, y].iter().any(|n| *n <= LOW || *n >= HIGH) {
                    continue;
                }
                let part = || {
                    let less = a.times(y)?.plus(&b.times(x)?)?.minus(&Sum::constant(x.checked_mul(y)?))?;
                    p.minus(&less)?.times(s * t)
                };
                st.know(part().and_then(|n| Cond::at_most(&zero, &n)));
            }
        }
        let corners = |x: Bounds, y: Bounds| {
            let (x, y) = ([x.0?, x.1?], [y.0?, y.1?]);
            let all = x.iter().flat_map(|x| y.iter().map(|y| x.checked_mul(*y)));
            let all = all.collect::<Option<Vec<_>>>()?;
            Some((*all.iter().min()?, *all.iter().max()?))
        };
        if let Some((low, high)) = corners(of_a, of_b) {
            st.know(Cond::at_most(&Sum::constant(low), p));
            st.know(Cond::at_most(p, &Sum::constant(high)));
        }
    }

    pub(super) fn product(&mut self, e: &Expr, a: &Rc<Sum>, b: &Rc<Sum>, st: &mut State<'a>) -> Sym {
        let Some(result) = self.times(a, b) else {
            self.must(Kind::Overflow, e, None, st);
            return Sym::Int(self.whole());
        };
        if a.known().is_none() && b.known().is_none() {
            let zero = Sum::constant(0);
            let mut positive = |n: &Sum| Cond::at_most(&zero, n).is_some_and(|c| self.sure(st, &c));
            if a == b || (positive(a) && positive(b)) {
                st.know(Cond::at_most(&zero, &result));
            }
            self.between((a, b, &result), st);
            self.siblings(&result, st);
            let small = |n: &Sum| {
                let low = Cond::at_most(&Sum::constant(-ROOT), n)?;
                Some(Cond::all([low, Cond::at_most(n, &Sum::constant(ROOT))?]))
            };
            if [small(a), small(b)].into_iter().all(|c| c.is_some_and(|c| self.sure(st, &c))) {
                st.know(Cond::at_most(&Sum::constant(-ROOT * ROOT), &result));
                st.know(Cond::at_most(&result, &Sum::constant(ROOT * ROOT)));
            }
        }
        self.fits(e, Some(result), st)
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
        match b.known() {
            Some(0) => Sym::Int(self.whole()),
            Some(c) if c.abs() == 1 => {
                let n = if div { a.times(c) } else { Some(zero) };
                Sym::Int(n.map_or_else(|| self.whole(), Rc::new))
            }
            Some(c) => self.divide_by(div, a, c, st),
            None => self.divide_unknown(div, a, b, st),
        }
    }

    fn quotient(&mut self, a: &Rc<Sum>, b: &Rc<Sum>) -> Sum {
        let key = (a.clone(), b.clone());
        let known = self.quotients.get(&key).copied();
        let q = known.unwrap_or_else(|| {
            let q = self.var(LOW, HIGH);
            self.quotients.insert(key, q);
            q
        });
        Sum::var(q)
    }

    fn divide_by(&mut self, div: bool, a: &Rc<Sum>, c: i128, st: &mut State<'a>) -> Sym {
        let quotient = self.quotient(a, &Rc::new(Sum::constant(c)));
        let Some(left) = quotient.times(-c).and_then(|q| a.plus(&q)) else { return Sym::Int(self.whole()) };
        let (low, high) = if c > 0 { (0, c - 1) } else { (c + 1, 0) };
        st.know(Cond::at_most(&Sum::constant(low), &left));
        st.know(Cond::at_most(&left, &Sum::constant(high)));
        Sym::Int(Rc::new(if div { quotient } else { left }))
    }

    /// Only a divisor above zero is looked into.
    fn divide_unknown(&mut self, div: bool, a: &Rc<Sum>, b: &Rc<Sum>, st: &mut State<'a>) -> Sym {
        let (zero, one) = (Sum::constant(0), Sum::constant(1));
        if !Cond::at_most(&one, b).is_some_and(|c| self.sure(st, &c)) {
            return Sym::Int(self.whole());
        }
        let quotient = self.quotient(a, b);
        let left = self.times(&quotient, b).and_then(|p| Some((a.minus(&p)?, p)));
        if Cond::at_most(&zero, a).is_some_and(|c| self.sure(st, &c)) {
            st.know(Cond::at_most(&zero, &quotient));
            st.know(Cond::at_most(&quotient, a));
        }
        let Some((left, p)) = left else {
            if div {
                return Sym::Int(Rc::new(quotient));
            }
            let left = self.whole();
            st.know(Cond::at_most(&zero, &left));
            st.know(Cond::below(&left, b));
            return Sym::Int(left);
        };
        st.know(Cond::at_most(&zero, &left));
        st.know(Cond::below(&left, b));
        self.between((&quotient, b, &p), st);
        Sym::Int(Rc::new(if div { quotient } else { left }))
    }
}
