//! `doom prove` (SPEC.md section 2.8): what is known about a program before it runs.

use crate::doomfile::Doomfile;
use crate::finding::Finding;
use crate::package::{self, Package, Sources};
use crate::shown::Shown;
use doom_check::{Advice, Found, Kind, Place, Proof};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

/// A contract or calculation in a file, and whether it can stop the program.
pub(crate) struct Line {
    file: PathBuf,
    proof: Proof,
    /// The dependency that the module belongs to.
    dependency: Option<String>,
    /// The file that a suggestion is about.
    there: Option<PathBuf>,
}

pub(crate) fn run(entry: &Path, rules: Option<&Doomfile>, from: Sources) -> Result<Vec<Line>, Vec<Finding>> {
    let package = package::load(entry, rules, from)?;
    let file = |module: usize| {
        let file = package.files.get(module).or(package.files.first());
        file.map(|f| f.path.clone()).unwrap_or_default()
    };
    let holder = |module: usize| {
        let name = &package.modules.get(module)?.name;
        Some(rules?.dependencies.holder(name)?.name.clone())
    };
    match doom_check::prove(&package.modules) {
        Ok(proofs) => {
            let line = |proof: Proof| {
                let suggest = proof.advice.as_ref().and_then(|a| a.suggest.as_ref());
                Line {
                    file: file(proof.module),
                    dependency: holder(proof.module),
                    there: suggest.map(|s| file(s.module)),
                    proof,
                }
            };
            Ok(proofs.into_iter().map(line).collect())
        }
        Err(found) => {
            Err(found.iter().map(|f| Finding::new(&file(f.module), f.line, f.code, &f.msg)).collect())
        }
    }
}

fn count(lines: &[Line], found: Found) -> usize {
    lines.iter().filter(|l| l.proof.found == found).count()
}

/// Whether the machine has to look at something because nobody could show it.
pub(crate) fn unproved(lines: &[Line]) -> bool {
    count(lines, Found::Checked) > 0
}

/// Whether something in the program goes wrong whenever it is reached.
pub(crate) fn fails(lines: &[Line]) -> bool {
    count(lines, Found::Broken) > 0
}

/// What is known about a dependency. Nobody changes its code here, so the numbers are enough.
#[derive(Default)]
pub(crate) struct Elsewhere {
    proved: usize,
    checked: usize,
}

impl Elsewhere {
    pub fn line(&self, name: &str) -> String {
        format!("dependency {name}: {} proved, {} checked at run time", self.proved, self.checked)
    }
}

/// The dependencies with what is not listed about them. What always fails is listed.
pub(crate) fn elsewhere(lines: &[Line]) -> BTreeMap<&str, Elsewhere> {
    let mut all: BTreeMap<&str, Elsewhere> = BTreeMap::new();
    for l in lines.iter().filter(|l| !l.listed()) {
        let one = all.entry(l.dependency.as_deref().unwrap_or_default()).or_default();
        match l.proof.found {
            Found::Proved => one.proved += 1,
            _ => one.checked += 1,
        }
    }
    all
}

pub(crate) fn summary(lines: &[Line]) -> String {
    let (proved, checked) = (count(lines, Found::Proved), count(lines, Found::Checked));
    let fails = match count(lines, Found::Broken) {
        0 => String::new(),
        n => format!(", {n} always fail"),
    };
    format!("{proved} proved, {checked} checked at run time{fails}")
}

pub(crate) fn document(lines: &[Line], ok: bool) -> Value {
    let mut out = json!({
        "ok": ok,
        "proofs": lines.iter().filter(|l| l.listed()).map(Line::json).collect::<Vec<_>>(),
        "proved": count(lines, Found::Proved),
        "checked": count(lines, Found::Checked),
        "fails": count(lines, Found::Broken),
        "findings": [],
    });
    let elsewhere = elsewhere(lines);
    if !elsewhere.is_empty() {
        let one = |(name, e): (&str, Elsewhere)| {
            (name.to_string(), json!({ "proved": e.proved, "checked": e.checked }))
        };
        out["dependencies"] = elsewhere.into_iter().map(one).collect();
    }
    out
}

fn word(found: Found) -> &'static str {
    match found {
        Found::Proved => "proved",
        Found::Checked => "checked",
        Found::Broken => "fails",
    }
}

impl Line {
    pub fn listed(&self) -> bool {
        self.dependency.is_none() || self.proof.found == Found::Broken
    }

    fn json(&self) -> Value {
        let mut out = json!({
            "file": self.file.shown(),
            "line": self.proof.line,
            "function": self.proof.function,
            "kind": self.proof.kind.name(),
            "what": self.proof.what,
            "found": word(self.proof.found),
        });
        if let Some(Advice { why, example, suggest }) = &self.proof.advice {
            out["why"] = json!(why);
            if let Some(e) = example {
                let value = |(name, v): &(String, String)| {
                    (name.clone(), serde_json::from_str(v).unwrap_or(Value::Null))
                };
                out["example"] = json!({ "function": e.function });
                out["example"]["with"] = e.with.iter().map(value).collect();
            }
            if let Some(s) = suggest {
                out["suggest"] = json!({
                    "file": self.there.as_ref().unwrap_or(&self.file).shown(),
                    "line": s.line,
                    "place": place(s.place),
                    "write": s.write,
                });
            }
        }
        out
    }
}

impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Proof { line, kind, what, found, .. } = &self.proof;
        write!(f, "{}:{line}: {:<7}  {:<8}  {what}", self.file.shown(), word(*found), kind.name())?;
        let Some(Advice { why, suggest, .. }) = &self.proof.advice else { return Ok(()) };
        write!(f, "\n    {why}")?;
        let Some(s) = suggest else { return Ok(()) };
        let there = self.there.as_ref().unwrap_or(&self.file);
        let file = if *there == self.file { String::new() } else { format!(" of {}", there.shown()) };
        write!(f, "\n    write {} line {}{file}:", place(s.place), s.line)?;
        s.write.lines().try_for_each(|line| write!(f, "\n        {line}"))
    }
}

fn place(p: Place) -> &'static str {
    match p {
        Place::Below => "below",
        Place::Around => "around",
    }
}

/// How many contracts of a program are proved, and how many only the machine can judge.
pub(crate) fn tally(contracts: &[Proof]) -> Option<(usize, usize)> {
    let proved = contracts.iter().filter(|p| p.found == Found::Proved).count();
    (!contracts.is_empty()).then_some((proved, contracts.len() - proved))
}

/// What an editor shows beside a contract.
pub(crate) fn hint(p: &Proof) -> String {
    let kind = p.kind.name();
    match p.found {
        Found::Proved => format!("proved: this '{kind}' always holds"),
        Found::Checked => {
            let when = if matches!(p.kind, Kind::Requires | Kind::Ensures) {
                "for every call"
            } else {
                "every time"
            };
            format!("not proved: the machine checks this '{kind}' {when}")
        }
        Found::Broken => format!("this '{kind}' never holds"),
    }
}

/// The contracts for the verdict: what a reviewer can rely on without reading the program.
pub(crate) fn verdict(package: &Package, contracts: &[Proof]) -> Option<Value> {
    let several = package.modules.len() > 1;
    let entry = |p: &Proof| {
        let mut entry = json!({
            "line": p.line,
            "function": p.function,
            "kind": p.kind.name(),
            "proved": p.found == Found::Proved,
        });
        if several {
            entry["module"] = json!(package.modules.get(p.module).map(|m| m.name.as_str()));
        }
        entry
    };
    (!contracts.is_empty()).then(|| contracts.iter().map(entry).collect())
}
