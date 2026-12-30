//! `doom prove` (SPEC.md section 2.8): what is known about a program before it runs.

use crate::doomfile::Doomfile;
use crate::finding::Finding;
use crate::package::{self, Package, Sources};
use doom_check::{Found, Proof};
use serde_json::{json, Value};
use std::fmt;
use std::path::{Path, PathBuf};

/// A contract or calculation in a file, and whether it can stop the program.
pub(crate) struct Line {
    file: PathBuf,
    proof: Proof,
}

pub(crate) fn run(entry: &Path, rules: Option<&Doomfile>) -> Result<Vec<Line>, Vec<Finding>> {
    let package = package::load(entry, rules, Sources::Disk)?;
    let file = |module: usize| {
        let file = package.files.get(module).or(package.files.first());
        file.map(|f| f.path.clone()).unwrap_or_default()
    };
    match doom_check::prove(&package.modules) {
        Ok(proofs) => Ok(proofs.into_iter().map(|proof| Line { file: file(proof.module), proof }).collect()),
        Err(found) => {
            Err(found.iter().map(|f| Finding::new(&file(f.module), f.line, f.code, &f.msg)).collect())
        }
    }
}

fn count(lines: &[Line], found: Found) -> usize {
    lines.iter().filter(|l| l.proof.found == found).count()
}

/// Whether something in the program goes wrong whenever it is reached.
pub(crate) fn fails(lines: &[Line]) -> bool {
    count(lines, Found::Broken) > 0
}

pub(crate) fn summary(lines: &[Line]) -> String {
    let (proved, checked) = (count(lines, Found::Proved), count(lines, Found::Checked));
    let fails = match count(lines, Found::Broken) {
        0 => String::new(),
        n => format!(", {n} always fail"),
    };
    format!("{proved} proved, {checked} checked at run time{fails}")
}

pub(crate) fn document(lines: &[Line]) -> Value {
    json!({
        "ok": !fails(lines),
        "proofs": lines.iter().map(Line::json).collect::<Vec<_>>(),
        "proved": count(lines, Found::Proved),
        "checked": count(lines, Found::Checked),
        "fails": count(lines, Found::Broken),
        "findings": [],
    })
}

fn word(found: Found) -> &'static str {
    match found {
        Found::Proved => "proved",
        Found::Checked => "checked",
        Found::Broken => "fails",
    }
}

impl Line {
    fn json(&self) -> Value {
        json!({
            "file": self.file.to_string_lossy(),
            "line": self.proof.line,
            "function": self.proof.function,
            "kind": self.proof.kind.name(),
            "what": self.proof.what,
            "found": word(self.proof.found),
        })
    }
}

impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Proof { line, kind, what, found, .. } = &self.proof;
        write!(f, "{}:{line}: {:<7}  {:<8}  {what}", self.file.display(), word(*found), kind.name())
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
        Found::Checked => format!("not proved: the machine checks this '{kind}' for every call"),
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
