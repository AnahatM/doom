//! What an answer of [`super::Prover`] hangs on, for somebody who asks why it is only `checked`. The names
//! cost time, so nothing is kept unless somebody asks.

use super::{Key, Prover, Sym};
use crate::linear::{Cond, Var};
use crate::shown::shown;
use doom_syntax::Expr;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Names that are told at most.
const NAMES: usize = 3;

/// What an unknown is called in the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Label {
    pub text: Rc<str>,
    /// The line of the loop that changes it.
    pub changed: Option<u32>,
}

impl Label {
    pub fn plain(name: &str) -> Label {
        Label { text: name.into(), changed: None }
    }

    pub fn of(e: &Expr) -> Label {
        Label::plain(&shown(e))
    }

    pub fn len(&self) -> Label {
        Label { text: format!("len({})", self.text).into(), ..self.clone() }
    }

    pub fn field(&self, name: &str) -> Label {
        Label { text: format!("{}.{name}", self.text).into(), ..self.clone() }
    }
}

/// Why something was not shown at one place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Open {
    /// The function is too large to be followed to its end.
    Lost,
    /// The unknowns in the condition, as phrases, and for a `requires` the line of the call and the function
    /// that it is in.
    Unknown { names: Vec<String>, call: Option<(usize, u32)> },
    /// It calls this function, which can stop the program itself.
    Stops(usize),
}

/// The names of all unknowns of a function.
pub(super) struct Names {
    ask: bool,
    current: Option<Label>,
    given: BTreeMap<Var, Label>,
}

impl Names {
    pub fn new(ask: bool) -> Names {
        Names { ask, current: None, given: BTreeMap::new() }
    }

    pub fn asked(&self) -> bool {
        self.ask
    }

    pub fn clear(&mut self) {
        self.current = None;
        self.given.clear();
    }

    /// The name of what is made next.
    pub fn now(&mut self, label: impl FnOnce() -> Label) {
        if self.ask {
            self.current = Some(label());
        }
    }

    pub fn now_if(&mut self, label: Option<Label>) {
        if label.is_some() {
            self.current = label;
        }
    }

    pub fn current(&self) -> Option<Label> {
        self.current.clone()
    }

    pub fn give(&mut self, v: Var) {
        if let Some(label) = &self.current {
            self.given.insert(v, label.clone());
        }
    }
}

impl Prover<'_> {
    /// An unknown is called like the variable that holds it first.
    pub(super) fn called(&mut self, v: &Sym, name: &str) {
        if !self.names.ask {
            return;
        }
        // Not one that a loop changes, or a part of something that has a name.
        let new = |l: &Label| l.changed.is_none() && l.text.ends_with(')');
        match v {
            Sym::Int(n) if n.rest() == 0 => {
                let mut terms = n.terms();
                if let (Some((v, 1)), None) = (terms.next(), terms.next()) {
                    self.names
                        .given
                        .get_mut(&v)
                        .into_iter()
                        .filter(|l| new(l))
                        .for_each(|l| *l = Label::plain(name));
                }
            }
            Sym::Object(at) => {
                let label = self.objects.get_mut(*at).and_then(|o| o.label.as_mut());
                label.into_iter().filter(|l| new(l)).for_each(|l| *l = Label::plain(name));
            }
            _ => {}
        }
    }

    /// Notes what a condition hangs on that does not hold for sure, the first time.
    pub(super) fn ask(&mut self, key: Key, holds: bool, goal: Option<&Cond>, call: Option<u32>) {
        if holds || !self.names.ask || self.tried > 0 {
            return;
        }
        let mut vars = Vec::new();
        goal.into_iter().for_each(|g| g.vars(&mut vars));
        let mut names: Vec<String> = Vec::new();
        for label in vars.iter().filter_map(|v| self.names.given.get(v)) {
            let changed = |line| format!("'{}' (the loop in line {line} changes it)", label.text);
            let name = label.changed.map_or_else(|| format!("'{}'", label.text), changed);
            if !names.contains(&name) && names.len() < NAMES {
                names.push(name);
            }
        }
        let call = call.map(|line| (self.function, line));
        if let Some(site) = self.sites.get_mut(&key).filter(|s| s.open.is_none()) {
            site.open = Some(Open::Unknown { names, call });
        }
    }
}
