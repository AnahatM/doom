//! What [`super::Prover`] knows about the calls of functions and built-ins, and about their contracts.

use super::{Demand, Kind, Prover, Same, State, Sym, MAX_DEPTH, T};
use crate::contracts;
use crate::linear::{Cond, Sum};
use crate::scope::RESPONSE;
use crate::shown::shown;
use doom_code::{limits, Builtin};
use doom_syntax::{Expr, Function, Stmt, StmtKind};
use std::collections::BTreeMap;
use std::rc::Rc;

impl<'a> Prover<'a> {
    pub(super) fn call(&mut self, e: &'a Expr, name: &str, args: &'a [Expr], st: &mut State<'a>) -> Sym {
        let values = self.all(args, st);
        match Builtin::from_source(name) {
            Some(b) => self.builtin(e, b, &values, st),
            None => match self.scope.function(self.module, name) {
                Ok(i) => self.invoke(e, i, values, st),
                Err(_) => Sym::Any,
            },
        }
    }

    /// The condition of a contract with these variables, and whether nothing in it can stop the program.
    pub(super) fn contract(
        &mut self,
        module: usize,
        cond: &'a Expr,
        env: BTreeMap<&'a str, Sym>,
        st: &mut State<'a>,
    ) -> (Cond, bool) {
        self.pay(20 + st.env.len());
        let env = std::mem::replace(&mut st.env, env);
        let module = std::mem::replace(&mut self.module, module);
        let inner = self.inner.replace(true);
        let cond = self.truth(cond, st);
        let clean = std::mem::replace(&mut self.inner, inner) == Some(true);
        (st.env, self.module) = (env, module);
        (cond, clean)
    }

    pub(super) fn invoke(&mut self, e: &Expr, i: usize, values: Vec<Sym>, st: &mut State<'a>) -> Sym {
        let scope = self.scope;
        let Some((module, f)) = scope.functions.get(i).copied() else { return Sym::Any };
        let mut env: BTreeMap<&'a str, Sym> =
            f.params.iter().map(|p| p.name.as_str()).zip(values.iter().cloned()).collect();
        for (k, c) in f.contracts.iter().enumerate().filter(|(_, c)| !c.ensures) {
            let (cond, clean) = self.contract(module, &c.cond, env.clone(), st);
            let holds = self.sure(st, &cond);
            let never = !holds && self.sure(st, &cond.not());
            self.saw((i, Kind::Requires, k as u32), holds && clean, never);
            if self.inner.is_none() {
                let known: Vec<String> = f
                    .params
                    .iter()
                    .zip(&values)
                    .filter_map(|(p, v)| match v {
                        Sym::Int(n) => n.known().map(|n| format!("{} is {n}", p.name)),
                        Sym::Bool(Cond::Is(b)) => Some(format!("{} is {b}", p.name)),
                        _ => None,
                    })
                    .collect();
                let values = if known.is_empty() { String::new() } else { format!("; {}", known.join(", ")) };
                let msg = || {
                    let what = shown(&c.cond);
                    format!("this call always breaks the contract 'requires {what}' of '{}'{values}", f.name)
                };
                let key = (self.function, e.id, k as u32);
                let d = self.demands.entry(key).or_insert_with(|| Demand {
                    line: e.line,
                    never: true,
                    msg: msg(),
                });
                d.never &= never;
            }
            if !holds {
                st.assume(cond);
            }
        }
        let result = self.result(i, module, f, &env, &values, st);
        if !matches!(f.result.as_ref().map(|r| r.name.as_str()), None | Some("Unit")) {
            env.insert(contracts::RESULT, result.clone());
        }
        // The machine checked these before the function returned.
        for c in f.contracts.iter().filter(|c| c.ensures) {
            let (cond, _) = self.contract(module, &c.cond, env.clone(), st);
            st.assume(cond);
        }
        result
    }

    pub(super) fn result(
        &mut self,
        i: usize,
        module: usize,
        f: &'a Function,
        env: &BTreeMap<&'a str, Sym>,
        values: &[Sym],
        st: &mut State<'a>,
    ) -> Sym {
        let ty = f.result.as_ref().map_or(T::Other, |r| self.ty(module, r));
        if self.purity.pure.get(i) != Some(&true) {
            return self.fresh(&ty);
        }
        if let [Stmt { kind: StmtKind::Return(Some(e)), .. }] = f.body.as_slice() {
            // A function that only gives a condition or a sum a name.
            if self.depth < MAX_DEPTH / 2 && contracts::parts(e) < 60 {
                let env = std::mem::replace(&mut st.env, env.clone());
                let outer = std::mem::replace(&mut self.module, module);
                let inner = self.inner;
                self.inner = inner.or(Some(true));
                let v = self.expr(e, st);
                (st.env, self.module) = (env, outer);
                if inner.is_none() {
                    self.inner = None;
                }
                return v;
            }
        }
        // The same arguments give the same result.
        let same = values.iter().map(|v| match v {
            Sym::Int(n) => Some(Same::Int((**n).clone())),
            Sym::Bool(Cond::Is(b)) => Some(Same::Bool(*b)),
            Sym::Object(at) => Some(Same::Object(*at)),
            _ => None,
        });
        let Some(same) = same.collect::<Option<Vec<_>>>() else { return self.fresh(&ty) };
        if let Some(v) = self.results.get(&(i, same)) {
            return v.clone();
        }
        let v = self.fresh(&ty);
        let same = values.iter().filter_map(|v| match v {
            Sym::Int(n) => Some(Same::Int((**n).clone())),
            Sym::Bool(Cond::Is(b)) => Some(Same::Bool(*b)),
            Sym::Object(at) => Some(Same::Object(*at)),
            _ => None,
        });
        self.results.insert((i, same.collect()), v.clone());
        v
    }

    pub(super) fn builtin(&mut self, e: &Expr, b: Builtin, values: &[Sym], st: &mut State<'a>) -> Sym {
        let any = Sym::Any;
        let x = values.first().unwrap_or(&any);
        let zero = Sum::constant(0);
        match b {
            Builtin::Len => Sym::Int(self.len(x)),
            Builtin::Int if matches!(x, Sym::Int(_)) => x.clone(),
            Builtin::Int | Builtin::DbExec | Builtin::TimeNow | Builtin::TimeMonotonic => {
                Sym::Int(self.whole())
            }
            Builtin::PasswordVerify
            | Builtin::SecretEquals
            | Builtin::TextContains
            | Builtin::TextStartsWith
            | Builtin::TextEndsWith
            | Builtin::ListContains => Sym::Bool(self.maybe()),
            Builtin::Expect => x.clone(),
            Builtin::TextLower | Builtin::TextUpper => {
                let len = self.len(x);
                self.sized(T::Str, Some(len))
            }
            Builtin::TextTrim => {
                let (made, len) = (self.sized(T::Str, None), self.len(x));
                st.know(Cond::at_most(&self.len(&made), &len));
                made
            }
            Builtin::Str
            | Builtin::Input
            | Builtin::Secret
            | Builtin::Hash
            | Builtin::Hmac
            | Builtin::RandomBytes
            | Builtin::PasswordHash
            | Builtin::FsRead
            | Builtin::Exec
            | Builtin::NetSend
            | Builtin::TextJoin
            | Builtin::TextReplace => self.sized(T::Str, None),
            Builtin::TextFind => {
                let (at, len) = (self.whole(), self.len(x));
                st.know(Cond::at_most(&zero, &at));
                st.know(Cond::at_most(&at, &len));
                let found = self.maybe();
                self.optional(found, Sym::Int(at))
            }
            Builtin::TextSplit => {
                let made = self.sized(T::List(Rc::new(T::Str)), None);
                st.know(Cond::at_most(&Sum::constant(1), &self.len(&made)));
                made
            }
            Builtin::TextSlice | Builtin::ListSlice => self.slice(e, x, values, st),
            Builtin::ListReverse | Builtin::ListSort => {
                let len = self.len(x);
                self.sized(self.kind(x), Some(len))
            }
            Builtin::ListRange => self.range(values, st),
            Builtin::Push => {
                let len = self.len(x).plus(&Sum::constant(1)).map(Rc::new);
                if let Some(len) = &len {
                    st.know(Cond::at_most(len, &Sum::constant(limits::LIST as i128)));
                }
                let ty = match self.kind(x) {
                    T::List(t) if *t != T::Other => T::List(t),
                    _ => T::List(Rc::new(values.get(1).map_or(T::Other, |v| self.kind(v)))),
                };
                self.sized(ty, len)
            }
            Builtin::Map => self.sized(T::Map(Rc::new(T::Other)), Some(Rc::new(zero))),
            Builtin::Put => {
                let ty = match self.kind(x) {
                    T::Map(t) if *t != T::Other => T::Map(t),
                    _ => T::Map(Rc::new(values.get(2).map_or(T::Other, |v| self.kind(v)))),
                };
                let (made, len) = (self.sized(ty, None), self.len(x));
                let new = self.len(&made);
                st.know(Cond::at_most(&len, &new));
                st.know(len.plus(&Sum::constant(1)).and_then(|most| Cond::at_most(&new, &most)));
                st.know(Cond::at_most(&Sum::constant(1), &new));
                made
            }
            Builtin::Keys => {
                let len = self.len(x);
                self.sized(T::List(Rc::new(T::Str)), Some(len))
            }
            Builtin::DbQuery => self.fresh(&T::List(Rc::new(T::Other))),
            Builtin::IdParse => self.fresh(&T::Option(Rc::new(T::Other))),
            Builtin::HttpGet | Builtin::HttpPost => self.fresh(&T::Struct(RESPONSE)),
            Builtin::HttpTryGet | Builtin::HttpTryPost => {
                self.fresh(&T::Option(Rc::new(T::Struct(RESPONSE))))
            }
            Builtin::TextDecimal => self.fresh(&T::Option(Rc::new(T::Int))),
            _ => Sym::Any,
        }
    }

    pub(super) fn slice(&mut self, e: &Expr, x: &Sym, values: &[Sym], st: &mut State<'a>) -> Sym {
        let ty = self.kind(x);
        let (Some(Sym::Int(from)), Some(Sym::Int(to))) = (values.get(1), values.get(2)) else {
            self.must(Kind::Index, e, None, st);
            return self.sized(ty, None);
        };
        let len = self.len(x);
        let zero = Sum::constant(0);
        let parts = [Cond::at_most(&zero, from), Cond::at_most(from, to), Cond::at_most(to, &len)];
        let goal = parts.into_iter().collect::<Option<Vec<_>>>().map(Cond::all);
        self.must(Kind::Index, e, goal, st);
        self.sized(ty, to.minus(from).map(Rc::new))
    }

    pub(super) fn range(&mut self, values: &[Sym], st: &mut State<'a>) -> Sym {
        let made = self.object(T::List(Rc::new(T::Int)));
        let list = Sym::Object(made);
        let [Sym::Int(from), Sym::Int(to)] = values else { return list };
        let len = self.len(&list);
        let count = to.minus(from).and_then(|n| Cond::equal(&len, &n));
        let nothing = Cond::equal(&len, &Sum::constant(0));
        if let (Some(up), Some(count), Some(nothing)) = (Cond::at_most(from, to), count, nothing) {
            st.assume(Cond::any([up.not(), count]));
            st.assume(Cond::any([up, nothing]));
        }
        if let Some(o) = self.objects.get_mut(made) {
            o.within = Some((from.clone(), to.clone()));
        }
        list
    }
}
