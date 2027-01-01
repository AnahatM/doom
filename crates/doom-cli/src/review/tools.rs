//! What AI agents may do with a program, and what it tells an AI model: its tools, and the places where the
//! author says that something about a person may leave.

use super::changes::{full, same_guard, same_people, Found};
use super::code::Reach;
use super::facts::{Facts, Place, Who};
use doom_code::{Builtin, Instr, Program};
use std::collections::{BTreeMap, BTreeSet};

/// A function that agents may call.
pub(crate) struct Tool {
    pub name: String,
    pub access: Who,
    pub shared: bool,
    pub reads: bool,
    pub aside: bool,
    /// All that agents are told about it, by what it is about. The tool itself has no name there.
    pub about: Vec<(String, String)>,
    /// The names of its arguments with their types.
    pub takes: String,
    pub handler: String,
    /// What it can set off.
    pub reach: Reach,
    pub place: Place,
}

/// A use of `personal.share`.
pub(crate) struct Share {
    pub module: String,
    pub function: String,
    pub place: Place,
}

/// The functions of an artifact that share something. Its lines are not known.
pub(super) fn shares(program: &Program) -> Vec<Share> {
    let module = |at: usize| program.modules.get(at).map(|m| m.name.clone()).unwrap_or_default();
    let each = program.functions.iter().flat_map(|f| {
        let calls = f.code.iter().filter(|i| **i == Instr::CallB(Builtin::PersonalShare));
        calls.map(|_| Share { module: module(f.module), function: f.name.clone(), place: None })
    });
    each.collect()
}

/// What a tool may do at most, the least first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Does {
    Read,
    Ask,
    Change,
}

impl Tool {
    fn does(&self) -> Does {
        match (self.reads, self.aside) {
            (true, _) => Does::Read,
            (_, true) => Does::Ask,
            _ => Does::Change,
        }
    }

    /// What agents are told, one line for each part.
    pub fn told(&self) -> impl Iterator<Item = String> + '_ {
        self.about.iter().map(|(of, text)| if of.is_empty() { text.clone() } else { format!("{of}: {text}") })
    }

    /// Who may call it, and what it says about itself.
    pub fn access(&self) -> String {
        let access = match &self.access {
            Who::Public => "everyone".into(),
            Who::Login => "who is signed in".into(),
            Who::Guard(by, _) => format!("whom {by}() lets in"),
        };
        let shared = if self.shared { ", and all of them share the data" } else { "" };
        let does = match self.does() {
            Does::Read => "it only reads",
            Does::Ask => "it can ask other servers, and change nothing here",
            Does::Change => "it can change something",
        };
        format!("{access}{shared}; {does}")
    }
}

pub(super) fn between(old: &Facts, new: &Facts, found: &mut Found) {
    tools(old, new, found);
    shared(old, new, found);
}

fn tools(old: &Facts, new: &Facts, found: &mut Found) {
    const KIND: &str = "tool";
    let mut guards = BTreeSet::new();
    for t in &new.tools {
        let name = format!("the tool {}", t.name);
        let Some(before) = old.tools.iter().find(|b| b.name == t.name) else {
            // An agent can do something that it could not do before, whoever it works for.
            let told = t.told().collect::<Vec<_>>().join("; ");
            let what = format!("{name}({}) is new, for {}. It tells agents: {told}", t.takes, t.access());
            found.wider(KIND, &t.place, what);
            continue;
        };
        match (&before.access, &t.access) {
            (a, b) if same_people(a, b) => {}
            (Who::Public, _) => {
                found.other(KIND, &t.place, format!("{name} is no longer open to everyone"));
            }
            (a, Who::Guard(by, _)) if same_guard(old, a, new, &t.access) => {
                if guards.insert(by.clone()) {
                    let what = format!("{by}(), which decides who may call tools, does something else now");
                    found.wider(KIND, &t.place, what);
                }
            }
            _ => found.wider(KIND, &t.place, format!("{name} is now for {}", t.access())),
        }
        if t.shared && !before.shared {
            let what = format!("{name} is now shared: its queries need not say whose data it is");
            found.wider(KIND, &t.place, what);
        }
        let was = if before.does() == Does::Read { "only read" } else { "changed nothing here" };
        match (before.does(), t.does()) {
            (a, b) if a == b => {}
            (_, Does::Change) => {
                found.wider(KIND, &t.place, format!("{name} {was} before, and can change something now"));
            }
            (Does::Read, _) => {
                found.wider(KIND, &t.place, format!("{name} {was} before, and can ask other servers now"));
            }
            (_, Does::Read) => found.other(KIND, &t.place, format!("{name} only reads now")),
            _ => found.other(KIND, &t.place, format!("{name} changes nothing here any more")),
        }
        // Whoever writes this tells agents what to do, whatever the tool itself does.
        for (of, text) in &t.about {
            let old = before.about.iter().find(|(other, _)| other == of).map(|(_, old)| old);
            if old != Some(text) {
                let part = if of.is_empty() { String::new() } else { format!(" about {of}") };
                let instead = old.map_or("nothing before".into(), |old| format!("before: {old}"));
                found.look(KIND, &t.place, format!("{name} tells agents{part}: {text}  ({instead})"));
            }
        }
        for (of, old) in before.about.iter().filter(|(of, _)| !t.about.iter().any(|(new, _)| new == of)) {
            found.look(KIND, &t.place, format!("{name} no longer tells agents about {of}: {old}"));
        }
        if t.takes != before.takes {
            found.other(KIND, &t.place, format!("{name} takes ({}), before ({})", t.takes, before.takes));
        }
        if full(new, &t.handler) != full(old, &before.handler) {
            let what = format!("{name} is answered by {}(), before by {}()", t.handler, before.handler);
            found.look(KIND, &t.place, what);
        }
    }
    for t in old.tools.iter().filter(|t| !new.tools.iter().any(|n| n.name == t.name)) {
        found.other(KIND, &None, format!("the tool {} is gone", t.name));
    }
}

fn shared(old: &Facts, new: &Facts, found: &mut Found) {
    const KIND: &str = "personal";
    let count = |all: &[Share]| {
        let mut out: BTreeMap<(String, String), usize> = BTreeMap::new();
        all.iter().for_each(|s| *out.entry((s.module.clone(), s.function.clone())).or_default() += 1);
        out
    };
    let (before, now) = (count(&old.shares), count(&new.shares));
    for (key @ (module, function), n) in &now {
        if before.get(key).copied().unwrap_or(0) < *n {
            let here = |s: &&Share| s.module == *module && s.function == *function;
            let place = new.shares.iter().rfind(here).map_or(&None, |s| &s.place);
            let what =
                format!("{module}.{function}() may give data of one person to another, or to an AI model");
            found.wider(KIND, place, what);
        }
    }
    for (module, function) in before.keys().filter(|key| !now.contains_key(*key)) {
        found.other(KIND, &None, format!("{module}.{function}() no longer shares anything about a person"));
    }
}
