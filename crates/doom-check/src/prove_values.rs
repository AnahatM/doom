//! What [`super::Prover`] knows about values and their parts.

use super::lists::Made;
use super::why::Label;
use super::{promise, Kind, Object, Prover, State, Sym, HIGH, LOW, MAX_DEPTH, T};
use crate::contracts;
use crate::linear::{Cond, Sum, Var};
use crate::types::shape;
use doom_code::limits;
use doom_syntax::{Claim, Expr, Struct, TypeExpr};
use std::collections::BTreeMap;
use std::rc::Rc;

impl<'a> Prover<'a> {
    pub(super) fn var(&mut self, low: i128, high: i128) -> Var {
        self.ranges.push((low, high));
        self.ranges.len() - 1
    }

    pub(super) fn whole(&mut self) -> Rc<Sum> {
        let v = self.var(LOW, HIGH);
        self.names.give(v);
        Rc::new(Sum::var(v))
    }

    pub(super) fn maybe(&mut self) -> Cond {
        Cond::Var(self.var(0, 1))
    }

    pub(super) fn object(&mut self, ty: T) -> usize {
        self.objects.push(Object {
            ty,
            len: None,
            text: None,
            some: None,
            inner: None,
            fields: BTreeMap::new(),
            base: None,
            items: Vec::new(),
            made: Made::Unknown,
            label: self.names.current(),
        });
        self.objects.len() - 1
    }

    pub(super) fn sized(&mut self, ty: T, len: Option<Rc<Sum>>) -> Sym {
        let at = self.object(ty);
        if let Some(o) = self.objects.get_mut(at) {
            o.len = len;
        }
        Sym::Object(at)
    }

    /// Any value of this type.
    pub(super) fn fresh(&mut self, ty: &T) -> Sym {
        match ty {
            T::Int => Sym::Int(self.whole()),
            T::Bool => Sym::Bool(self.maybe()),
            T::Other => Sym::Any,
            ty => Sym::Object(self.object(ty.clone())),
        }
    }

    pub(super) fn kind(&self, v: &Sym) -> T {
        match v {
            Sym::Int(_) => T::Int,
            Sym::Bool(_) => T::Bool,
            Sym::Object(at) => self.objects.get(*at).map_or(T::Other, |o| o.ty.clone()),
            Sym::Any => T::Other,
        }
    }

    /// The type that is written in a module.
    pub(super) fn ty(&self, module: usize, t: &TypeExpr) -> T {
        shape(self.scope, module, t)
    }

    pub(super) fn len(&mut self, v: &Sym) -> Rc<Sum> {
        let most = match self.kind(v) {
            T::List(_) | T::Map(_) => limits::LIST,
            _ => limits::TEXT,
        };
        let known = match v {
            Sym::Object(at) => self.objects.get(*at).and_then(|o| o.len.clone()),
            _ => None,
        };
        known.unwrap_or_else(|| {
            let of = if let Sym::Object(at) = v { self.objects.get(*at) } else { None };
            self.names.now_if(of.and_then(|o| o.label.as_ref()).map(Label::len));
            let unknown = self.var(0, most as i128);
            self.names.give(unknown);
            let len = Rc::new(Sum::var(unknown));
            if let Sym::Object(at) = v {
                self.objects.get_mut(*at).into_iter().for_each(|o| o.len = Some(len.clone()));
            }
            len
        })
    }

    pub(super) fn field(&mut self, v: &Sym, name: &str, st: &mut State<'a>) -> Sym {
        let Sym::Object(mut at) = v else { return Sym::Any };
        loop {
            self.promises(at, st);
            let Some(o) = self.objects.get(at) else { return Sym::Any };
            match (o.fields.get(name), o.base) {
                (Some(v), _) => return v.clone(),
                (None, Some(base)) => at = base,
                (None, None) => break,
            }
        }
        let T::Struct(s) = self.kind(&Sym::Object(at)) else { return Sym::Any };
        let scope = self.scope;
        let Some((module, s)) = scope.structs.get(s) else { return Sym::Any };
        let Some(field) = s.fields.iter().find(|f| f.name == name) else { return Sym::Any };
        let ty = self.ty(*module, &field.ty);
        self.names.now_if(self.objects.get(at).and_then(|o| o.label.as_ref()).map(|l| l.field(name)));
        let value = self.fresh(&ty);
        if let Some(o) = self.objects.get_mut(at) {
            o.fields.insert(name.into(), value.clone());
        }
        value
    }

    /// The fields that a promise of a struct speaks of.
    fn spoken(
        &mut self,
        at: usize,
        c: &'a Claim,
        s: &'a Struct,
        st: &mut State<'a>,
    ) -> BTreeMap<&'a str, Sym> {
        let fields =
            s.fields.iter().map(|f| f.name.as_str()).filter(|name| contracts::mentions(&c.cond, name));
        fields.map(|name| (name, self.field(&Sym::Object(at), name, st))).collect()
    }

    /// The machine checks what a value from outside promises, which can call functions with contracts.
    pub(super) fn received(&mut self, ty: &TypeExpr, st: &State<'a>) {
        let scope = self.scope;
        for of in self.kept.within(self.module, ty) {
            let Some((module, s)) = scope.structs.get(of) else { continue };
            let at = self.object(T::Struct(of));
            let mut st = st.clone();
            st.promised.push(at);
            for c in &s.keeps {
                let env = self.spoken(at, c, s, &mut st);
                let (cond, quiet) = self.contract(*module, &c.cond, env, &mut st);
                self.can_stop(quiet);
                st.assume(cond);
            }
        }
    }

    /// A value of a struct keeps what the struct promises, because the machine checked it when it was made.
    fn promises(&mut self, at: usize, st: &mut State<'a>) {
        let Some(T::Struct(of)) = self.objects.get(at).map(|o| o.ty.clone()) else { return };
        let scope = self.scope;
        let Some((module, s)) = scope.structs.get(of).filter(|(_, s)| !s.keeps.is_empty()) else { return };
        if st.promised.contains(&at) || self.depth >= MAX_DEPTH / 2 {
            return;
        }
        st.promised.push(at);
        for c in &s.keeps {
            let env = self.spoken(at, c, s, st);
            let (cond, _) = self.again(|p| p.contract(*module, &c.cond, env, st));
            st.assume(cond);
        }
    }

    /// The value `at` was just made by `e`. Now it has to keep what its struct promises.
    pub(super) fn keeps(&mut self, e: &Expr, at: usize, st: &mut State<'a>) {
        let Some(T::Struct(of)) = self.objects.get(at).map(|o| o.ty.clone()) else { return };
        let scope = self.scope;
        let Some((module, s)) = scope.structs.get(of) else { return };
        // While this is not known, nothing may rely on it.
        st.promised.push(at);
        for (k, c) in s.keeps.iter().enumerate() {
            let env = self.spoken(at, c, s, st);
            let (cond, quiet) = self.contract(*module, &c.cond, env, st);
            self.judge((self.function, Kind::Keeps, promise(e, k)), Some(cond), quiet, st);
        }
    }

    /// Whether an Option holds a value, and the value.
    pub(super) fn option(&mut self, v: &Sym) -> (Cond, Sym) {
        let T::Option(ty) = self.kind(v) else { return (self.maybe(), Sym::Any) };
        let Sym::Object(at) = v else { return (self.maybe(), Sym::Any) };
        let known = self.objects.get(*at).map(|o| (o.some.clone(), o.inner.clone())).unwrap_or_default();
        let some = known.0.unwrap_or_else(|| self.maybe());
        let inner = known.1.unwrap_or_else(|| self.fresh(&ty));
        if let Some(o) = self.objects.get_mut(*at) {
            (o.some, o.inner) = (Some(some.clone()), Some(inner.clone()));
        }
        (some, inner)
    }

    pub(super) fn optional(&mut self, some: Cond, inner: Sym) -> Sym {
        let ty = T::Option(Rc::new(self.kind(&inner)));
        let at = self.object(ty);
        if let Some(o) = self.objects.get_mut(at) {
            (o.some, o.inner) = (Some(some), Some(inner));
        }
        Sym::Object(at)
    }

    /// Two values of a struct are equal if all their fields are.
    fn same_fields(&mut self, a: &Sym, b: &Sym, of: usize, st: &mut State<'a>) -> Cond {
        let scope = self.scope;
        let fields = scope.structs.get(of).map(|(_, s)| s.fields.as_slice()).unwrap_or_default();
        if self.depth >= MAX_DEPTH / 2 || fields.len() > 12 {
            return self.maybe();
        }
        self.depth += 1;
        let same = fields.iter().map(|f| {
            let (x, y) = (self.field(a, &f.name, st), self.field(b, &f.name, st));
            self.equal(&x, &y, st)
        });
        let same = Cond::all(same.collect::<Vec<_>>());
        self.depth -= 1;
        same
    }

    /// Whether two texts or lists are the same. The answer has the same name every time, and no text is two
    /// others of the source at once.
    fn alike(&mut self, x: usize, y: usize, st: &mut State<'a>) -> Cond {
        let text = |p: &Self, at: usize| p.objects.get(at).is_some_and(|o| o.text.is_some());
        // The one from the source stands second.
        let key = if text(self, x) || (!text(self, y) && x > y) { (y, x) } else { (x, y) };
        let others = self.alike.range((key.0, 0)..=(key.0, usize::MAX));
        let others: Vec<(usize, Var)> =
            others.map(|((_, y), v)| (*y, *v)).filter(|(y, _)| *y != key.1).collect();
        let v = self.alike.get(&key).copied().unwrap_or_else(|| {
            let v = self.var(0, 1);
            self.alike.insert(key, v);
            v
        });
        if text(self, key.1) {
            for (_, other) in others.into_iter().filter(|(y, _)| text(self, *y)) {
                st.assume(Cond::all([Cond::Var(v), Cond::Var(other)]).not());
            }
        }
        Cond::Var(v)
    }

    pub(super) fn equal(&mut self, a: &Sym, b: &Sym, st: &mut State<'a>) -> Cond {
        match (a, b) {
            (Sym::Int(a), Sym::Int(b)) => Cond::equal(a, b).unwrap_or_else(|| self.maybe()),
            (Sym::Bool(a), Sym::Bool(b)) => {
                Cond::all([Cond::any([a.not(), b.clone()]), Cond::any([a.clone(), b.not()])])
            }
            (Sym::Object(x), Sym::Object(y)) if x == y => Cond::Is(true),
            (Sym::Object(x), Sym::Object(y)) => {
                match (self.kind(a), self.kind(b)) {
                    (T::Struct(s), T::Struct(t)) if s == t => return self.same_fields(a, b, s, st),
                    (T::Option(_), T::Option(_)) => {
                        let ((p, v), (q, w)) = (self.option(a), self.option(b));
                        let both = Cond::all([p.clone(), q.clone()]);
                        let equal = self.under(&both, st, |prover, st| prover.equal(&v, &w, st));
                        return Cond::any([Cond::all([p.not(), q.not()]), Cond::all([both, equal])]);
                    }
                    _ => {}
                }
                let text = |at: &usize| self.objects.get(*at).and_then(|o| o.text.clone());
                let (s, t) = (text(x), text(y));
                if let (Some(s), Some(t)) = (&s, &t) {
                    return Cond::Is(s == t);
                }
                let counted = matches!(self.kind(a), T::Str | T::List(_))
                    && matches!(self.kind(b), T::Str | T::List(_));
                if !counted {
                    return self.maybe();
                }
                let (m, n) = (self.len(a), self.len(b));
                let same = Cond::equal(&m, &n).unwrap_or_else(|| self.maybe());
                if s.or(t).is_some_and(|t| t.is_empty()) {
                    // Only the empty text has no characters.
                    return same;
                }
                let both = self.alike(*x, *y, st);
                st.assume(Cond::any([both.not(), same]));
                both
            }
            _ => self.maybe(),
        }
    }
}
