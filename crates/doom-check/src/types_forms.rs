//! The types of enums, of lists that are made, and of values that one of several ways gives.

use super::{restore, Env, Id, Ty, Types, ERROR, STR, TAKE_OUT};
use crate::scope::{ACCOUNT_PAGE, PAGES};
use doom_syntax::{Arm, Each, Expr};
use std::collections::BTreeMap;

impl<'a> Types<'a, '_> {
    /// An enum's name as the module being checked writes it.
    pub(super) fn enum_name(&self, i: usize) -> String {
        match self.scope.enums.get(i) {
            Some(_) if i == PAGES => ACCOUNT_PAGE.into(),
            Some((module, e)) if *module == self.module => e.name.clone(),
            Some((module, e)) => format!("{}.{}", self.scope.spelled(self.module, *module), e.name),
            None => "?".into(),
        }
    }

    /// How to go on with a value that cannot be shown or stored as it is.
    pub(super) fn advice(&self, t: Id) -> String {
        match self.kind(t) {
            Ty::Enum(i) if self.enums.get(i).is_some_and(|e| e.iter().all(Vec::is_empty)) => {
                format!("; {}.name(...) gives its name", self.enum_name(i))
            }
            Ty::Enum(_) => "; take it apart with 'match'".into(),
            Ty::Option(_) => TAKE_OUT.into(),
            Ty::Struct(_) => "; take a field of it, as in x.name".into(),
            Ty::Map(_) => "; go through it with for key, value in x { }".into(),
            Ty::Unit => "; the function has no result, which '-> Type' and 'return' would give it".into(),
            _ => String::new(),
        }
    }

    /// Checks the value of a `match` on an enum and that its arms name every variant once.
    pub(super) fn chosen<T>(
        &mut self,
        value: &'a Expr,
        arms: &'a [Arm<T>],
        env: &mut Env<'a>,
    ) -> Option<usize> {
        let t = self.expr(value, env);
        let of = match self.kind(t) {
            Ty::Enum(of) => of,
            Ty::Error => return None,
            Ty::Option(_) => {
                let msg = "this is an Option, and its arms are 'some(name) => ...' and 'none => ...'";
                self.error(value.line, msg);
                return None;
            }
            _ => {
                let msg = format!("'match' opens an Option or an enum, found {}", self.show(t));
                self.error(value.line, msg);
                return None;
            }
        };
        self.facts.chosen.insert((self.module, value.id), of);
        let scope = self.scope;
        let name = self.enum_name(of);
        let variants = scope.enums.get(of).map_or(&[][..], |(_, e)| e.variants.as_slice());
        let mut left: BTreeMap<&str, usize> =
            variants.iter().enumerate().map(|(i, v)| (v.name.as_str(), i)).collect();
        for arm in arms {
            let Some(at) = left.remove(arm.variant.as_str()) else {
                let known = variants.iter().any(|v| v.name == arm.variant);
                let what = if known { "has two arms in this match" } else { "is no variant of it" };
                self.error(arm.line, format!("'{name}': '{}' {what}", arm.variant));
                continue;
            };
            let held = variants.get(at).map_or(0, |v| v.values.len());
            if held != arm.names.len() {
                let msg = format!(
                    "'{name}.{}' holds {held} value(s), and this arm names {}; '_' leaves one out",
                    arm.variant,
                    arm.names.len()
                );
                self.error(arm.line, msg);
            }
        }
        if !left.is_empty() {
            let mut left: Vec<(usize, &str)> = left.into_iter().map(|(name, at)| (at, name)).collect();
            left.sort_unstable();
            let names: Vec<&str> = left.iter().map(|(_, name)| *name).collect();
            self.error(value.line, format!("this match on '{name}' has no arm for {}", names.join(", ")));
        }
        Some(of)
    }

    /// Runs `f` with the names that an arm gives to what its variant holds.
    pub(super) fn arm<T, R>(
        &mut self,
        of: Option<usize>,
        arm: &'a Arm<T>,
        env: &mut Env<'a>,
        f: impl FnOnce(&mut Self, &mut Env<'a>) -> R,
    ) -> R {
        let scope = self.scope;
        let at = of.and_then(|of| scope.enums.get(of)?.1.variants.iter().position(|v| v.name == arm.variant));
        let held = of.zip(at).and_then(|(of, at)| self.enums.get(of)?.get(at)).cloned().unwrap_or_default();
        let bound = arm.bound().map(|(i, name)| (name, held.get(i).copied().unwrap_or(ERROR)));
        let old: Vec<_> = bound.map(|(name, t)| (name, env.insert(name, Some(t)))).collect();
        let result = f(self, env);
        for (name, old) in old.into_iter().rev() {
            restore(env, name, old);
        }
        result
    }

    pub(super) fn choose(
        &mut self,
        value: &'a Expr,
        arms: &'a [Arm<Expr>],
        line: u32,
        env: &mut Env<'a>,
    ) -> Id {
        let of = self.chosen(value, arms, env);
        let values: Vec<Id> =
            arms.iter().map(|arm| self.arm(of, arm, env, |t, env| t.expr(&arm.body, env))).collect();
        self.same(&values, "the arms of this match", line)
    }

    /// `State.Paid(5)`. How many values there are was checked with the name.
    pub(super) fn variant(&mut self, of: usize, at: usize, values: &'a [Expr], env: &mut Env<'a>) -> Id {
        let Some(held) = self.enums.get(of).and_then(|e| e.get(at)).cloned() else {
            self.all(values, env);
            return ERROR;
        };
        for (value, wanted) in values.iter().zip(held) {
            let t = self.expr(value, env);
            let variant = self.scope.enums.get(of).and_then(|(_, e)| e.variants.get(at));
            let what = format!("'{}.{}'", self.enum_name(of), variant.map_or("?", |v| &v.name));
            self.want(t, wanted, &what, value.line);
        }
        self.new_type(Ty::Enum(of))
    }

    /// `[value for item in list if condition]`.
    pub(super) fn each(&mut self, each: &'a Each, line: u32, env: &mut Env<'a>) -> Id {
        let item = self.visited(&each.over, each.key.is_some(), line, env);
        let old_key = each.key.as_ref().map(|k| (k, env.insert(k, Some(STR))));
        let old_item = env.insert(&each.item, Some(item));
        if let Some(cond) = &each.cond {
            self.condition(cond, env);
        }
        let value = self.expr(&each.value, env);
        restore(env, &each.item, old_item);
        if let Some((key, old)) = old_key {
            restore(env, key, old);
        }
        self.container(Ty::List, value, line)
    }

    /// The type that all these values have. `what` they are is for the message.
    pub(super) fn same(&mut self, values: &[Id], what: &str, line: u32) -> Id {
        let Some((first, others)) = values.split_first() else { return ERROR };
        for other in others {
            if !self.unify(*first, *other) {
                let msg = format!("{what} are {} and {}", self.show(*first), self.show(*other));
                return self.error(line, msg);
            }
        }
        *first
    }
}
