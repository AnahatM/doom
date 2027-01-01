//! What [`super::Prover`] knows about the calls of functions and built-ins, and about their contracts.

use super::lists::Made;
use super::why::Label;
use super::{Demand, Kind, Prover, Quiet, Same, State, Sym, HIGH, MAX_DEPTH, T};
use crate::contracts;
use crate::linear::{Cond, Sum};
use crate::scope::RESPONSE;
use crate::shown::shown;
use doom_code::{limits, Builtin};
use doom_syntax::{Expr, Function, Stmt, StmtKind};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

impl<'a> Prover<'a> {
    pub(super) fn call(&mut self, e: &'a Expr, name: &str, args: &'a [Expr], st: &mut State<'a>) -> Sym {
        let values = self.all(args, st);
        self.names.now(|| Label::of(e));
        match Builtin::from_source(name) {
            Some(b) => self.builtin(e, b, &values, st),
            None => match self.scope.function(self.module, name) {
                Ok(i) => self.invoke(e, i, values, st),
                Err(_) => Sym::Any,
            },
        }
    }

    /// The condition of a contract with these variables, and whether it can stop the program.
    pub(super) fn contract(
        &mut self,
        module: usize,
        cond: &'a Expr,
        env: BTreeMap<&'a str, Sym>,
        st: &mut State<'a>,
    ) -> (Cond, Quiet) {
        self.pay(20 + st.env.len());
        let env = std::mem::replace(&mut st.env, env);
        let module = std::mem::replace(&mut self.module, module);
        let (cond, quiet) = self.quietly(|p| p.truth(cond, st));
        (st.env, self.module) = (env, module);
        (cond, quiet)
    }

    /// Reads a contract that was looked at where the machine checks it.
    pub(super) fn again<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let around = std::mem::replace(&mut self.again, true);
        let r = f(self);
        self.again = around;
        r
    }

    pub(super) fn invoke(&mut self, e: &Expr, i: usize, values: Vec<Sym>, st: &mut State<'a>) -> Sym {
        let scope = self.scope;
        let Some((module, f)) = scope.functions.get(i).copied() else { return Sym::Any };
        let mut env: BTreeMap<&'a str, Sym> =
            f.params.iter().map(|p| p.name.as_str()).zip(values.iter().cloned()).collect();
        for (k, c) in f.contracts.iter().enumerate().filter(|(_, c)| !c.ensures) {
            let (cond, quiet) = self.contract(module, &c.cond, env.clone(), st);
            if self.tried > 0 {
                st.assume(cond);
                continue;
            }
            let holds = self.sure(st, &cond);
            let never = !holds && self.sure(st, &cond.not());
            let key = (i, Kind::Requires, k as u64);
            // Whoever calls it is stopped too.
            self.can_stop(quiet.clone().filter(|_| holds));
            if !self.again {
                self.ask(key, holds && quiet.is_some(), Some(&cond), Some(e.line));
                self.saw(key, holds, never, quiet);
            }
            if self.inner.is_none() && self.tried == 0 {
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
        self.names.now(|| Label::of(e));
        let (result, followed) = self.result(i, module, f, &env, &values, st);
        if !followed {
            self.can_stop(Some(BTreeSet::from([i])));
        }
        if !matches!(f.result.as_ref().map(|r| r.name.as_str()), None | Some("Unit")) {
            env.insert(contracts::RESULT, result.clone());
        }
        // The machine checked these before the function returned.
        for c in f.contracts.iter().filter(|c| c.ensures) {
            let (cond, quiet) = self.again(|p| p.contract(module, &c.cond, env.clone(), st));
            if followed && self.tried == 0 {
                let shown = quiet.filter(|_| self.sure(st, &cond));
                self.can_stop(shown.or(Some(BTreeSet::from([i]))));
            }
            st.assume(cond);
        }
        result
    }

    /// What the function gives, and whether everything in it was followed with these values, so that nobody has
    /// to ask whether it stops with others.
    fn result(
        &mut self,
        i: usize,
        module: usize,
        f: &'a Function,
        env: &BTreeMap<&'a str, Sym>,
        values: &[Sym],
        st: &mut State<'a>,
    ) -> (Sym, bool) {
        let ty = f.result.as_ref().map_or(T::Other, |r| self.ty(module, r));
        if self.purity.pure.get(i) != Some(&true) {
            return (self.fresh(&ty), false);
        }
        if let [Stmt { kind: StmtKind::Return(Some(e)), .. }] = f.body.as_slice() {
            // A function that only gives a condition or a sum a name.
            if self.depth < MAX_DEPTH / 2 && contracts::parts(e) < 60 {
                let env = std::mem::replace(&mut st.env, env.clone());
                let outer = std::mem::replace(&mut self.module, module);
                let (v, quiet) = self.quietly(|p| p.expr(e, st));
                (st.env, self.module) = (env, outer);
                self.can_stop(quiet);
                return (v, true);
            }
        }
        // The same arguments give the same result.
        let same = values.iter().map(|v| match v {
            Sym::Int(n) => Some(Same::Int((**n).clone())),
            Sym::Bool(Cond::Is(b)) => Some(Same::Bool(*b)),
            Sym::Object(at) => Some(Same::Object(*at)),
            _ => None,
        });
        let Some(same) = same.collect::<Option<Vec<_>>>() else {
            return (self.fresh(&ty), false);
        };
        let key = (i, same);
        if let Some(v) = self.results.get(&key) {
            return (v.clone(), false);
        }
        let v = self.fresh(&ty);
        self.results.insert(key, v.clone());
        (v, false)
    }

    pub(super) fn builtin(&mut self, e: &Expr, b: Builtin, values: &[Sym], st: &mut State<'a>) -> Sym {
        let any = Sym::Any;
        let x = values.first().unwrap_or(&any);
        let zero = Sum::constant(0);
        self.refuses(b, values, st);
        match b {
            Builtin::Len => Sym::Int(self.len(x)),
            Builtin::Int if matches!(x, Sym::Int(_)) => x.clone(),
            Builtin::Int | Builtin::DbExec => Sym::Int(self.whole()),
            // Since 1970, and since the program began.
            Builtin::TimeNow | Builtin::TimeMonotonic => Sym::Int(Rc::new(Sum::var(self.var(0, HIGH)))),
            Builtin::PasswordVerify
            | Builtin::SecretEquals
            | Builtin::TextContains
            | Builtin::TextStartsWith
            | Builtin::TextEndsWith => Sym::Bool(self.maybe()),
            Builtin::ListContains => Sym::Bool(self.contains(x, values.get(1).unwrap_or(&any), st)),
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
            Builtin::Str => {
                let len = self.shown_len(x);
                self.sized(T::Str, Some(len))
            }
            Builtin::Input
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
                // What was found stands in the text as a whole.
                let part = values.get(1).cloned().unwrap_or(Sym::Any);
                let end = at.plus(&self.len(&part)).and_then(|end| Cond::at_most(&end, &len));
                st.know(end.map(|c| Cond::any([found.not(), c])));
                self.optional(found, Sym::Int(at))
            }
            Builtin::TextSplit => {
                let made = self.sized(T::List(Rc::new(T::Str)), None);
                let (parts, len) = (self.len(&made), self.len(x));
                st.know(Cond::at_most(&Sum::constant(1), &parts));
                // There is something between two parts.
                st.know(len.plus(&Sum::constant(1)).and_then(|most| Cond::at_most(&parts, &most)));
                made
            }
            Builtin::TextSlice | Builtin::ListSlice => self.slice(e, x, values, st),
            Builtin::ListReverse | Builtin::ListSort => {
                let len = self.len(x);
                let list = self.sized(self.kind(x), Some(len));
                match x {
                    Sym::Object(of) if b == Builtin::ListSort => self.from(list, Made::Sorted(*of)),
                    Sym::Object(of) => self.from(list, Made::Reverse(*of)),
                    _ => list,
                }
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
                let list = self.sized(ty, len);
                match (x, values.get(1)) {
                    (Sym::Object(of), Some(last)) => self.from(list, Made::Push(*of, last.clone())),
                    _ => list,
                }
            }
            Builtin::Map => self.sized(T::Map(Rc::new(self.inside(e))), Some(Rc::new(zero))),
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
            _ => self.library(e, b, values, st),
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
        let part = self.sized(ty, to.minus(from).map(Rc::new));
        match (x, self.kind(x)) {
            (Sym::Object(of), T::List(_)) => self.from(part, Made::Slice(*of, from.clone())),
            _ => part,
        }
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
            o.made = Made::Range(from.clone());
        }
        list
    }
}
