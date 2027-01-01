//! Functions with more variables than anybody could follow. Every branch looks at all of them, so they are refused before
//! anything is analysed.

use crate::Report;
use doom_syntax::{Module, Stmt, StmtKind};
use std::collections::BTreeSet;

/// Most names of variables in one function, with its parameters.
const NAMES: usize = 1_000;

pub(crate) fn refuse(modules: &[Module], report: &mut Report) {
    for (i, m) in modules.iter().enumerate() {
        report.module = i;
        for f in &m.functions {
            let mut names = f.params.iter().map(|p| p.name.as_str()).collect();
            found(&f.body, &mut names);
            if names.len() > NAMES {
                let msg = format!("'{}' has too many variables; one function may have {NAMES}", f.name);
                report.error(f.line, "B001", msg);
            }
        }
    }
    report.module = 0;
}

fn found<'a>(stmts: &'a [Stmt], names: &mut BTreeSet<&'a str>) {
    for s in stmts {
        match &s.kind {
            StmtKind::Let(name, _) | StmtKind::LetElse(name, ..) | StmtKind::Match(_, (name, _), _) => {
                names.insert(name);
            }
            StmtKind::For(f) => names.extend(f.key.iter().chain([&f.item]).map(String::as_str)),
            StmtKind::Choose(_, arms) => {
                names.extend(arms.iter().flat_map(|arm| arm.bound()).map(|(_, name)| name.as_str()));
            }
            _ => {}
        }
        s.blocks().for_each(|b| found(b, names));
    }
}
