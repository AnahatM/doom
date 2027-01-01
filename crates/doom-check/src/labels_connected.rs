//! The labels of tools and of texts for a model (SPEC.md sections 14.17 and 14.18).

use super::{credential, Analysis, Key, Label, Served, LACKS, PERSON, PERSONAL, PRIVATE, REQUEST, U, WHO};
use crate::routes::Server;
use crate::scope::Scope;
use crate::tools::FoundTool;
use doom_code::label;
use doom_code::route::Access;
use doom_code::Builtin;
use std::collections::{BTreeMap, BTreeSet};

/// A function with the labels of its arguments, and a line in it.
type Place = (Key, u32);

/// Where a text about somebody who is signed in reaches a question to a model, and how it got there.
#[derive(Default)]
pub(super) struct Questions {
    asked: BTreeSet<Place>,
    /// The calls that pass on such a text, by the function that they call.
    calls: BTreeMap<Key, BTreeSet<Place>>,
}

impl Questions {
    /// A call of a function with these labels. Only those that pass on something of a person count.
    pub fn called(&mut self, from: &Key, line: u32, to: &Key) {
        if to.1.iter().any(|l| l & PRIVATE != 0) {
            self.calls.entry(to.clone()).or_default().insert((from.clone(), line));
        }
    }

    pub fn asked(&mut self, at: &Key, line: u32) {
        self.asked.insert((at.clone(), line));
    }

    /// The places to report. If a module of its own asks the model, those are the calls that lead into it,
    /// because there the author decides what goes out.
    fn places(&self, module: impl Fn(usize) -> usize) -> BTreeSet<(usize, u32)> {
        let mut found = BTreeSet::new();
        let mut seen = BTreeSet::new();
        for start in &self.asked {
            let home = module(start.0 .0);
            let mut next = vec![start];
            while let Some(place @ (key, line)) = next.pop() {
                if module(key.0) != home {
                    found.insert((module(key.0), *line));
                } else if seen.insert(place) {
                    match self.calls.get(key) {
                        Some(callers) => next.extend(callers),
                        None => drop(found.insert((home, *line))),
                    }
                }
            }
        }
        found
    }
}

/// What the runtime hands to the functions of the log-in: the name that somebody typed, and its forms. That is about a
/// person, also before they are signed in.
pub(super) const BEFORE: Label = U | PRIVATE | LACKS;

/// The label of the request that a guard looks at. It is about whoever is let in, like all that they send. Who that
/// is becomes known only now, so it is not `PERSONAL`: a query of a guard cannot name them.
pub(super) const ASKED: Label = U | REQUEST | PERSON | LACKS;

/// The functions that a tool runs, with the labels of what the server passes them.
pub(super) fn served(scope: &Scope, tool: &FoundTool) -> Vec<Served> {
    let sent = match (tool.access, tool.shared) {
        (Access::Public, _) => U | REQUEST | LACKS,
        (_, true) => U | REQUEST | LACKS | PRIVATE,
        (_, false) => U | REQUEST | LACKS | PERSON | PERSONAL,
    };
    let who = tool.guard().map(|_| U | WHO | sent & PERSON);
    let params = scope.functions.get(tool.handler).map_or(&[][..], |(_, f)| f.params.as_slice());
    let own = params.iter().skip(who.iter().len()).map(|p| credential(sent, Some(&p.name)));
    let handler = (tool.handler, who.into_iter().chain(own).collect());
    let guard = tool.guard().map(|g| (g, vec![ASKED]));
    let what = format!("of {}", tool.shown());
    guard.into_iter().chain([handler]).map(|key| (what.clone(), tool.line, key)).collect()
}

impl Analysis<'_, '_> {
    /// Whether what somebody sends keeps the promises of its type decides whether the handler runs.
    pub(super) fn sent(&mut self, server: &Server, served: &[Served]) {
        let scope = self.scope;
        // The JSON is not one of the parameters that a route has by itself.
        let routes =
            server.routes.iter().filter(|r| r.json).map(|r| (r.line, r.route.handler, r.route.params()));
        let tools = server.tools.all.iter().map(|t| (t.line, t.handler, usize::from(t.guard().is_some())));
        self.report.module = 0;
        for (line, handler, skip) in routes.chain(tools) {
            let Some((module, f)) = scope.functions.get(handler) else { continue };
            let found = served.iter().find(|(_, at, key)| *at == line && key.0 == handler);
            let labels = found.map_or(&[][..], |(_, _, (_, labels))| labels.as_slice());
            for (p, l) in f.params.iter().zip(labels).skip(skip) {
                for at in self.kept.within(*module, &p.ty) {
                    self.promises(at, *l, &[], line);
                }
            }
        }
    }

    /// What every tool has to keep to, once the labels are known.
    pub(super) fn check_tools(&mut self, tools: &[FoundTool], served: &[Served]) {
        for t in tools {
            let shown = t.shown();
            let handler = served.iter().filter(|(_, line, key)| *line == t.line && key.0 == t.handler);
            if handler.into_iter().any(|(_, _, key)| self.label_of(key) & super::NUMBER != 0) {
                self.report.error(
                    t.line,
                    "B042",
                    format!("the answer of {shown} contains {}", super::GUESSED),
                );
            }
            if t.reads {
                let why =
                    "it says 'reads', so an agent calls it without asking anybody; leave out 'reads' if it \
                           changes something";
                self.refuse_changes(&shown, why, [t.handler]);
            }
            if t.aside {
                self.refuse(&shown, super::ASIDE, [t.handler], Builtin::changes_here);
            }
            let why = "a guard is asked for every list of the tools too, so it only looks";
            self.refuse_changes(&format!("the guard of {shown}"), why, t.guard());
        }
    }

    pub(super) fn check_questions(&mut self) {
        let scope = self.scope;
        let module = |f: usize| scope.functions.get(f).map_or(0, |(module, _)| *module);
        for (module, line) in self.questions.places(module) {
            self.report.module = module;
            let msg = "this is about somebody who is signed in, and it goes to an AI model that others run; if they \
                       may read it, say so with personal.share(text), or ask without it";
            self.report.error(line, "B045", msg);
        }
        self.report.module = 0;
    }

    /// `personal.share(text)`: the author says that this may leave.
    pub(super) fn share(&mut self, l: Label, line: u32) -> Label {
        if l & PRIVATE != 0 {
            self.report.note(
                line,
                "personal.share(): this text about somebody who is signed in may go to somebody else, or to an AI model",
            );
        }
        label::shared(l) | LACKS
    }
}
