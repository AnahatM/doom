//! What is wrong with a file that is being written, with the package it belongs to.

use super::place::key;
use crate::finding::Finding;
use crate::package::{self, Sources};
use crate::repairs::{Draft, Edit};
use crate::tables::UNCHECKED;
use crate::{compile, doomfile, prove, ruled, testing, Extent, Sealed};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Something to show at a line.
pub(super) struct Mark {
    /// Counted from 1.
    pub line: u32,
    pub code: Option<String>,
    pub msg: String,
    pub fix: Option<&'static str>,
    /// Nothing is wrong: the compiler added a control here, or says what it knows about a contract.
    pub hint: bool,
    /// The repair, if there is one right answer.
    pub edits: Vec<Edit>,
}

impl Mark {
    fn hint(line: u32, msg: String) -> Mark {
        Mark { line, code: None, msg, fix: None, hint: true, edits: Vec::new() }
    }
}

#[derive(Default)]
pub(super) struct Found {
    pub marks: Vec<(PathBuf, Mark)>,
    /// The Doomfile, if this is about its whole package.
    pub package: Option<PathBuf>,
    /// The files that were checked.
    pub members: Vec<PathBuf>,
}

fn mark(f: &Finding) -> Mark {
    Mark {
        line: f.place().map_or(1, |(_, line)| line),
        code: f.code().map(String::from),
        msg: f.msg().into(),
        fix: f.rule().map(|r| r.fix),
        hint: false,
        edits: f.edits.clone(),
    }
}

/// The folder whose rules count for a file: the nearest one with a Doomfile, or its own.
pub(super) fn home(file: &Path) -> PathBuf {
    let own = file.parent().unwrap_or(file);
    let package = own.ancestors().find(|d| d.join(doomfile::NAME).is_file());
    package.unwrap_or(own).to_path_buf()
}

/// Only what a text by itself can show.
pub(super) fn alone(text: &str) -> Vec<Mark> {
    match doom_syntax::parse(text) {
        Ok(_) => Vec::new(),
        Err(e) => vec![mark(&Finding::new(Path::new(""), e.line, "B001", &e.msg))],
    }
}

/// `open` has the texts of the files that are open in the editor.
pub(super) fn file(file: &Path, open: &HashMap<String, &str>) -> Found {
    let home = home(file);
    // The rules of a package are those of the current directory. Only this thread looks at it.
    let relative = file.strip_prefix(&home).ok().filter(|_| std::env::set_current_dir(&home).is_ok());
    let Some(relative) = relative else {
        // The folder is not there yet.
        let marks = open.get(&key(file)).map(|text| alone(text)).unwrap_or_default();
        let marks = marks.into_iter().map(|m| (file.to_path_buf(), m)).collect();
        return Found { marks, package: None, members: vec![file.to_path_buf()] };
    };
    let text = |path: &Path| open.get(&key(&home.join(path))).map(|text| (*text).to_string());
    let from = Sources::Open(&text);
    let own = |found: Vec<Finding>, repaired: Vec<(PathBuf, Mark)>| {
        let mine = |path: &Path| key(path) == key(relative);
        let wrong = found.iter().filter(|f| f.place().is_none_or(|(p, _)| mine(p)));
        let marks = wrong.map(mark).chain(repaired.into_iter().filter(|(p, _)| mine(p)).map(|(_, m)| m));
        let marks = marks.map(|m| (file.to_path_buf(), m)).collect();
        Found { marks, package: None, members: vec![file.to_path_buf()] }
    };
    let whole = |found: &[Finding], repaired: Vec<(PathBuf, Mark)>, members: Vec<PathBuf>| {
        let at = |f: &Finding| home.join(f.place().map_or(Path::new(doomfile::NAME), |(path, _)| path));
        let marks = found.iter().map(|f| (at(f), mark(f)));
        let marks = marks.chain(repaired.into_iter().map(|(path, m)| (home.join(path), m))).collect();
        Found { marks, package: Some(home.join(doomfile::NAME)), members }
    };

    let rules = match ruled(&[], None) {
        Ok(rules) => rules,
        Err(found) => return whole(&found, Vec::new(), Vec::new()),
    };
    if testing::is_test(relative) {
        let mut found = testing::check(relative, rules.as_ref(), from).err().unwrap_or_default();
        Draft::new(relative, rules.as_ref(), false, from).offer(&mut found);
        return own(found, Vec::new());
    }
    let check = |entry: &Path, all: bool| {
        let package = package::load(entry, rules.as_ref(), from).map_err(|found| (found, Vec::new()))?;
        let members: Vec<PathBuf> = package.files.iter().map(|f| home.join(&f.path)).collect();
        let extent = if all { Extent::Whole(None) } else { Extent::Alone };
        let sealed = match compile(&package, rules.as_ref(), extent, None, &[]).and_then(Sealed::fit) {
            Ok(sealed) => sealed,
            Err(mut found) => {
                Draft::new(entry, rules.as_ref(), all, from).offer(&mut found);
                return Err((found, members));
            }
        };
        let notes =
            sealed.notes.iter().chain(sealed.remarks.iter().filter(|r| !r.msg.starts_with(UNCHECKED)));
        let repaired = notes.map(|n| (n.module, Mark::hint(n.line, n.msg.clone())));
        let promised = sealed.contracts.iter().map(|p| (p.module, Mark::hint(p.line, prove::hint(p))));
        let hints = repaired.chain(promised);
        let hints = hints.filter_map(|(module, m)| Some((package.files.get(module)?.path.clone(), m)));
        Ok((hints.collect::<Vec<_>>(), members))
    };
    if let Some(rules) = &rules {
        let doomfile = file.file_name().is_some_and(|n| n == doomfile::NAME);
        let part = |members: &[PathBuf]| doomfile || members.iter().any(|m| key(m) == key(file));
        match check(&rules.entry, true) {
            Ok((repaired, members)) if part(&members) => return whole(&[], repaired, members),
            Err((found, members))
                if part(&members)
                    || found.iter().any(|f| f.place().is_some_and(|(p, _)| key(p) == key(relative))) =>
            {
                return whole(&found, Vec::new(), members)
            }
            // The package does not use this file, or cannot be read yet.
            _ => {}
        }
    }
    match check(relative, false) {
        Ok((repaired, _)) => own(Vec::new(), repaired),
        Err((mut found, _)) => {
            // A module for others has no main, and is still being written.
            found.retain(|f| f.code() != Some("B004") || !f.msg().starts_with("no 'main'"));
            own(found, Vec::new())
        }
    }
}
