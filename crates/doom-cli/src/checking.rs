//! `doom check`, also with `--fix` (SPEC.md sections 2.1 and 2.9).

use crate::finding::{self, Built, Finding};
use crate::repairs::{Draft, Repaired};
use crate::{entry, package::Sources, reported, ruled, say, tell, tell_document, REFUSED};
use serde_json::json;
use std::path::{Path, PathBuf};

const REFUSAL: &str = "check failed: this program would not be built";

type Done = Result<Built, Vec<Finding>>;

/// Runs `work` with the sources of a program, if its rules can be read.
fn with_draft<T>(source: Option<&Path>, work: impl FnOnce(Draft) -> T) -> Result<T, Vec<Finding>> {
    let rules = ruled(source.map(PathBuf::from).as_slice(), None)?;
    let entry = entry(source, rules.as_ref())?;
    Ok(work(Draft::new(&entry, rules.as_ref(), true, Sources::Disk)))
}

/// The same result, in which each finding has the repair that it can have.
pub(crate) fn offered(done: Done, source: Option<&Path>) -> Done {
    done.map_err(|mut findings| {
        // If the rules cannot be read, a finding says so already.
        let _ = with_draft(source, |draft| draft.offer(&mut findings));
        findings
    })
}

/// What the command line says about the program.
#[derive(Clone, Copy)]
pub(crate) struct Given<'a> {
    pub source: Option<&'a Path>,
    pub approver: Option<&'a Path>,
    pub database: Option<&'a Path>,
}

impl Given<'_> {
    fn check(&self) -> Done {
        crate::check(self.source, self.approver, self.database)
    }
}

pub(crate) fn check(given: Given, as_json: bool) -> u8 {
    let done = offered(given.check(), given.source);
    let repaired = done.as_ref().err().map_or(0, |f| f.iter().filter(|f| !f.edits.is_empty()).count());
    let only_tables = done.as_ref().err().is_some_and(|found| found.iter().all(|f| f.code() == Some("B046")));
    let refusal = match repaired {
        _ if only_tables => "check failed: the database would refuse this".into(),
        0 => REFUSAL.into(),
        1 => format!("{REFUSAL}\none finding has a safe repair: doom check --fix"),
        n => format!("{REFUSAL}\n{n} findings have a safe repair: doom check --fix"),
    };
    reported(done, as_json, &refusal)
}

/// Repairs what has one right answer, writes it unless this is only a try, and reports what is left.
pub(crate) fn fix(given: Given, dry_run: bool, as_json: bool) -> u8 {
    let (done, repaired) = fixed(given, dry_run);
    let written = !dry_run && !repaired.is_empty();
    let code = if done.is_ok() { 0 } else { REFUSED };
    if as_json {
        let mut document = finding::document(&done);
        document["fixed"] = repaired.iter().map(Repaired::json).collect();
        document["written"] = json!(written);
        tell_document(document);
        return code;
    }
    repaired.iter().flat_map(Repaired::told).for_each(tell);
    if written || repaired.is_empty() {
        return reported(done, false, REFUSAL);
    }
    let left = done.err().unwrap_or_default();
    left.iter().for_each(say);
    let s = if left.len() == 1 { "" } else { "s" };
    say(format_args!("nothing was written; {} finding{s} would be left", left.len()));
    code
}

/// What is wrong afterwards, and what was repaired. After a try there is no program that is right, so the
/// first is always a list of findings, which can be empty.
pub(crate) fn fixed(given: Given, dry_run: bool) -> (Done, Vec<Repaired>) {
    let first = given.check();
    let Err(before) = &first else { return (first, Vec::new()) };
    let worked = with_draft(given.source, |mut draft| {
        let (repaired, left) = draft.repair_all();
        if repaired.is_empty() || left.len() > before.len() {
            return Ok(None);
        }
        if !dry_run {
            draft.write()?;
        }
        Ok(Some((repaired, left)))
    });
    match worked.and_then(|done| done.map_err(|why: Finding| vec![why])) {
        Ok(None) => (first, Vec::new()),
        Ok(Some((repaired, left))) if dry_run => (Err(left), repaired),
        // From the files as they are now.
        Ok(Some((repaired, _))) => (given.check(), repaired),
        Err(found) => (Err(found), Vec::new()),
    }
}
