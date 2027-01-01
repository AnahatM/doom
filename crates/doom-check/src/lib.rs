//! Static analysis (SPEC.md sections 6, 11 and 12): names, types, label flow, capabilities and
//! templates.
//!
//! [`check`] either returns every finding, or the package in the resolved form the code
//! generator takes, together with the hardening notes.
#![forbid(unsafe_code)]

mod advice;
mod answers;
mod api;
mod claimed;
mod contracts;
mod crowded;
mod flaws;
mod labels;
mod linear;
mod lower;
mod migrations;
mod named;
mod play;
mod prove;
pub mod repair;
mod routes;
mod scope;
mod shown;
mod sql;
mod statement;
mod teach;
mod tools;
mod tries;
mod types;
mod words;

pub use advice::nearest;
pub use api::{api, Api, Body, Caller, Entry, Said};
pub use claimed::{claimed, implied, Claimed, Part};
pub use contracts::Alone;
pub use prove::{Found, Kind, Proof};
pub use scope::passed_on;
pub use statement::Statement;
pub use teach::{Advice, Place, Suggestion};
pub use tries::Example;
pub use words::{called, Called};

use doom_code::flaws::{runner, Runner};
use doom_code::origin::{NetHeader, NetKey, Origin};
use doom_code::{ir, unusable, Cap, Manifest};
use doom_syntax::Module;
use scope::Scope;
use std::collections::{BTreeMap, BTreeSet};
use teach::Adviser;

/// A reason to refuse the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Position of the module it is in.
    pub module: usize,
    pub line: u32,
    pub code: &'static str,
    pub msg: String,
}

/// A control the compiler added on the author's behalf.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Note {
    pub module: usize,
    pub line: u32,
    pub msg: String,
}

#[derive(Debug)]
pub struct Checked {
    pub package: ir::Package,
    pub notes: Vec<Note>,
    /// Each `expect`, with its pattern: where the author vouches for text from outside.
    pub accepted: Vec<Note>,
    /// Each contract, and whether it is proved. The machine checks all of them.
    pub contracts: Vec<Proof>,
    /// What the program says to the database, in the order of its migrations and then of its functions.
    pub statements: Vec<Statement>,
}

/// Checks a package: the module whose `main` runs, followed by every module it needs.
pub fn check(modules: &[Module]) -> Result<Checked, Vec<Finding>> {
    let (checked, _) = examine(modules, false)?;
    checked
}

/// Everything in a package that could stop it, and whether it is sure that it does not: each contract, and
/// each calculation, division and index. A contract that is always broken is in the list, and no error.
pub fn prove(modules: &[Module]) -> Result<Vec<Proof>, Vec<Finding>> {
    examine(modules, true).map(|(_, proofs)| proofs)
}

/// The functions of a package without errors that have contracts and only look at values.
pub fn alone(modules: &[Module]) -> Vec<Alone> {
    let (prelude, mut report) = (scope::prelude(), Report::default());
    let modules = named::resolved(modules, &mut report);
    contracts::alone(&Scope::new(&modules, &prelude, &mut report))
}

type Examined = (Result<Checked, Vec<Finding>>, Vec<Proof>);

/// The first error is about a program that nothing can be proved about.
fn examine(modules: &[Module], all: bool) -> Result<Examined, Vec<Finding>> {
    let mut report = Report::default();
    let mut manifests = Vec::new();
    for (i, m) in modules.iter().enumerate() {
        report.module = i;
        manifests.push(declared(m, &mut report));
    }
    let prelude = scope::prelude();
    let modules = named::resolved(modules, &mut report);
    crowded::refuse(&modules, &mut report);
    if report.findings.iter().any(|f| f.3 == "B001") {
        return Err(refused(report));
    }
    let scope = Scope::new(&modules, &prelude, &mut report);
    // Both always run, so that one refusal reports everything that is wrong.
    let purity = contracts::check(&scope, &mut report);
    let server = routes::resolve(&scope, &manifests, &mut report);
    let (migrations, mut statements) = migrations::resolve(&scope, &manifests, &mut report);
    let facts = types::check(&scope, &server, &mut report);
    flaws::check(&scope, &mut report);
    refuse_pages(&scope, &server, &mut report);
    labels::analyse(&scope, &facts, &manifests, &server, &mut report);
    if !report.findings.is_empty() {
        return Err(refused(report));
    }
    let mut proofs = Vec::new();
    if all || purity.promised {
        let found = prove::run(&scope, &facts, &server, &purity, all);
        proofs = found.proofs;
        if all {
            Adviser::new(&modules, &scope, &facts, &server, &purity, found.stops).advise(&mut proofs);
        }
        for b in found.broken {
            report.module = b.module;
            report.error(b.line, "B043", b.msg);
        }
    }
    if !report.findings.is_empty() {
        return Ok((Err(refused(report)), proofs));
    }
    let (package, own) = lower::package(&scope, &facts, manifests, server).map_err(|f| vec![f])?;
    let package = ir::Package { migrations, ..package };
    statements.extend(own);
    let sorted = |notes: BTreeSet<Note>| notes.into_iter().collect();
    let contracts = proofs.iter().filter(|p| p.kind.contract()).cloned().collect();
    let (notes, accepted) = (sorted(report.notes), sorted(report.accepted));
    Ok((Ok(Checked { package, notes, accepted, contracts, statements }), proofs))
}

fn refused(report: Report) -> Vec<Finding> {
    let finding = |(module, line, msg, code)| Finding { module, line, code, msg };
    report.findings.into_iter().map(finding).collect()
}

/// An agent reads text and JSON. A page or a way to another page is for people.
fn refuse_pages(scope: &Scope, server: &routes::Server, report: &mut Report) {
    for t in &server.tools.all {
        if answers::of(scope, t.handler).iter().any(|(_, form)| !matches!(form, answers::Form::Json(_))) {
            let msg = format!(
                "{} can answer with a page, a file or a redirect, which an agent cannot use; answer with \
                 json.answer(status, x), json(x) or a Str",
                t.shown()
            );
            report.error(t.line, "B040", msg);
        }
    }
}

/// Keeps the variables that both maps have, with what `both` makes of their values. The maps are sorted, so nothing is
/// looked up: a function with a thousand variables can have as many branches.
fn meet<'a, T: Copy>(
    env: &mut BTreeMap<&'a str, T>,
    second: &BTreeMap<&'a str, T>,
    mut both: impl FnMut(T, T) -> T,
) {
    let mut others = second.iter().peekable();
    env.retain(|name, value| {
        while others.next_if(|(other, _)| *other < name).is_some() {}
        match others.peek() {
            Some((other, of)) if *other == name => {
                *value = both(*value, **of);
                true
            }
            _ => false,
        }
    });
}

/// Findings and notes, sorted by module and line and without duplicates.
#[derive(Default, Clone)]
struct Report {
    /// The module being checked.
    module: usize,
    findings: BTreeSet<(usize, u32, String, &'static str)>,
    notes: BTreeSet<Note>,
    accepted: BTreeSet<Note>,
}

impl Report {
    fn error(&mut self, line: u32, code: &'static str, msg: impl Into<String>) {
        self.findings.insert((self.module, line, msg.into(), code));
    }

    /// A column that numbers the records.
    fn numbered(&mut self, line: u32, column: &str) {
        let msg = format!(
            "the column '{column}' numbers the records, so anyone can guess the others; make it \
             'TEXT PRIMARY KEY' or 'TEXT', and fill it with id.new()"
        );
        self.error(line, "B042", msg);
    }

    fn note(&mut self, line: u32, msg: impl Into<String>) {
        self.notes.insert(Note { module: self.module, line, msg: msg.into() });
    }

    fn accept(&mut self, line: u32, pattern: &str) {
        self.accepted.insert(Note { module: self.module, line, msg: pattern.into() });
    }
}

fn declared(module: &Module, report: &mut Report) -> Manifest {
    let mut manifest = Manifest::new();
    for need in &module.needs {
        let Some(cap) = Cap::from_name(&need.cap) else {
            report.error(need.line, "B001", format!("unknown capability '{}'", need.cap));
            continue;
        };
        if matches!(cap, Cap::FsRead | Cap::FsWrite) {
            for root in need.params.iter().filter(|r| !doom_code::valid_root(r)) {
                let msg = format!(
                    "{} root {root:?} must be a relative path that stays inside the --root directory",
                    cap.name()
                );
                report.error(need.line, "B011", msg);
            }
        }
        if cap == Cap::Exec {
            for p in need.params.iter().filter(|p| runner(p) == Some(Runner::Shell)) {
                let msg = format!("{p:?} is a command shell: whatever reaches it can run as a command; list the program you need instead");
                report.error(need.line, "B022", msg);
            }
        }
        for (param, why) in need.params.iter().filter_map(|p| Some((p, unusable(cap, p)?))) {
            report.error(need.line, "B011", format!("{}({param:?}): {why}", cap.name()));
        }
        if matches!(cap, Cap::Db | Cap::Log) && !need.params.is_empty() {
            report.error(need.line, "B001", format!("'{}' takes nothing in brackets", cap.name()));
        }
        let ports = manifest.entry(cap).or_default();
        ports.extend(need.params.iter().cloned());
        if cap == Cap::Mail && ports.len() != 1 {
            let msg = "'mail' takes the one server that sends the mail of this module, such as \
                       mail(\"smtp.example.com\")";
            report.error(need.line, "B001", msg);
        }
        if cap == Cap::HttpServe && ports.len() != 1 {
            report.error(need.line, "B001", "'http.serve' takes one port, such as http.serve(\"8080\")");
        }
    }
    keys(module, &manifest, report);
    for params in manifest.values_mut() {
        params.sort();
        params.dedup();
    }
    manifest
}

/// A key or a fixed header belongs to an origin the module may reach, and each header is set once.
fn keys(module: &Module, manifest: &Manifest, report: &mut Report) {
    let reached: Vec<Origin> =
        manifest.get(&Cap::Net).into_iter().flatten().filter_map(|p| Origin::parse(p)).collect();
    let mut seen = BTreeSet::new();
    for need in module.needs.iter().filter(|n| Cap::from_name(&n.cap) == Some(Cap::NetHeader)) {
        for fixed in need.params.iter().filter_map(|p| NetHeader::parse(p).ok()) {
            if !reached.contains(&fixed.origin) {
                let msg = format!(
                    "the header {} goes to {}, which 'needs net(...)' does not list",
                    fixed.header, fixed.origin.host
                );
                report.error(need.line, "B011", msg);
            }
            let header = fixed.header.to_ascii_lowercase();
            if !seen.insert((fixed.origin, header)) {
                let msg = format!("the header {} is set twice for one server", fixed.header);
                report.error(need.line, "B011", msg);
            }
        }
    }
    for need in module.needs.iter().filter(|n| Cap::from_name(&n.cap) == Some(Cap::NetKey)) {
        for key in need.params.iter().filter_map(|p| NetKey::parse(p).ok()) {
            if !reached.contains(&key.origin) {
                let msg = format!(
                    "the key {} goes to {}, which 'needs net(...)' does not list",
                    key.secret, key.origin.host
                );
                report.error(need.line, "B011", msg);
            }
            let header = key.header.to_ascii_lowercase();
            if !seen.insert((key.origin, header)) {
                report.error(
                    need.line,
                    "B011",
                    format!("the header {} is set twice for one server", key.header),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests;
