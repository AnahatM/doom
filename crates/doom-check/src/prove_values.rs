//! What [`super::Prover`] knows about values and their parts.

use super::{Object, Prover, State, Sym, HIGH, LOW, T};
use crate::linear::{Cond, Sum, Var};
use doom_code::limits;
use doom_syntax::TypeExpr;
use std::collections::BTreeMap;
use std::rc::Rc;

impl<'a> Prover<'a> {
    pub(super) fn var(&mut self, low: i128, high: i128) -> Var {
        self.ranges.push((low, high));
        self.ranges.len() - 1
    }

    pub(super) fn whole(&mut self) -> Rc<Sum> {
        Rc::new(Sum::var(self.var(LOW, HIGH)))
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
            within: None,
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
        let inner = || Rc::new(t.arg.as_ref().map_or(T::Other, |a| self.ty(module, a)));
        match t.name.as_str() {
            "Int" => T::Int,
            "Bool" => T::Bool,
            "Str" => T::Str,
            "List" => T::List(inner()),
            "Map" => T::Map(inner()),
            "Option" => T::Option(inner()),
            name => self.scope.structure(module, name).map_or(T::Other, T::Struct),
        }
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
            let len = Rc::new(Sum::var(self.var(0, most as i128)));
            if let Sym::Object(at) = v {
                self.objects.get_mut(*at).into_iter().for_each(|o| o.len = Some(len.clone()));
            }
            len
        })
    }

    pub(super) fn item(&mut self, v: &Sym, at: Option<&Rc<Sum>>, st: &mut State<'a>) -> Sym {
        let Sym::Object(list) = v else { return Sym::Any };
        let Some(o) = self.objects.get(*list) else { return Sym::Any };
        let found = at.and_then(|at| o.items.iter().find(|(i, _)| i == at)).map(|(_, v)| v.clone());
        let (ty, within) = (o.ty.clone(), o.within.clone());
        let item = found.unwrap_or_else(|| {
            let item = if let T::List(t) = &ty { self.fresh(t) } else { Sym::Any };
            if let (Some(at), Some(o)) = (at, self.objects.get_mut(*list)) {
                o.items.push((at.clone(), item.clone()));
            }
            item
        });
        if let (Some((low, high)), Sym::Int(n)) = (within, &item) {
            st.know(Cond::at_most(&low, n));
            st.know(Cond::below(n, &high));
        }
        item
    }

    pub(super) fn field(&mut self, v: &Sym, name: &str) -> Sym {
        let Sym::Object(mut at) = v else { return Sym::Any };
        loop {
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
        let value = self.fresh(&ty);
        if let Some(o) = self.objects.get_mut(at) {
            o.fields.insert(name.into(), value.clone());
        }
        value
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

    pub(super) fn equal(&mut self, a: &Sym, b: &Sym, st: &mut State<'a>) -> Cond {
        match (a, b) {
            (Sym::Int(a), Sym::Int(b)) => Cond::equal(a, b).unwrap_or_else(|| self.maybe()),
            (Sym::Bool(a), Sym::Bool(b)) => {
                Cond::all([Cond::any([a.not(), b.clone()]), Cond::any([a.clone(), b.not()])])
            }
            (Sym::Object(x), Sym::Object(y)) if x == y => Cond::Is(true),
            (Sym::Object(x), Sym::Object(y)) => {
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
                let both = self.maybe();
                st.assume(Cond::any([both.not(), same]));
                both
            }
            _ => self.maybe(),
        }
    }
}
