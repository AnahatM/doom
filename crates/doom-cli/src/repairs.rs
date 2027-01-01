//! Repairs for `doom check --fix`, `--json` and editors (SPEC.md section 2.9).
//!
//! The compiler proposes a change, and it counts only if the changed program was checked again, no longer has
//! the finding, and has none that it did not have before.

use crate::doomfile::Doomfile;
use crate::finding::Finding;
use crate::package::{self, Package, Sources, Texts};
use crate::shown::Shown;
use crate::{checked, fmt, testing};
use doom_check::repair::{Repairs, REPAIRED};
use doom_code::flaws::holds_key;
use doom_code::hides_something;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// How many repairs are tried one by one if they do not work together. Each costs a check of the program.
const ALONE: usize = 20;
/// How often a repair may lead to another one.
const ROUNDS: usize = 20;

type Changed = BTreeMap<PathBuf, String>;

/// A change to one file, for people, programs and editors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Edit {
    pub file: PathBuf,
    /// In bytes of the text that was checked.
    pub at: Range<usize>,
    /// Lines and columns from 1, in characters. The end is the first character that stays.
    from: (usize, usize),
    to: (usize, usize),
    old: String,
    pub new: String,
}

/// A repair that was made.
pub(crate) struct Repaired {
    finding: Finding,
    edits: Vec<Edit>,
}

/// Where the sources are, and which of them have another text for now.
pub(crate) struct Draft<'a> {
    entry: &'a Path,
    rules: Option<&'a Doomfile>,
    whole: bool,
    from: Sources<'a>,
    changed: Changed,
    /// The texts of these files before the first change.
    before: Changed,
}

/// Where each line of a text begins, so that a place is found without reading all of it.
struct Lines<'t> {
    text: &'t str,
    starts: Vec<usize>,
}

impl<'t> Lines<'t> {
    fn new(text: &'t str) -> Self {
        let after = text.match_indices('\n').map(|(at, _)| at + 1);
        Lines { text, starts: std::iter::once(0).chain(after).collect() }
    }

    fn position(&self, at: usize) -> (usize, usize) {
        let line = self.starts.partition_point(|start| *start <= at);
        let start = line.checked_sub(1).and_then(|i| self.starts.get(i)).copied().unwrap_or(0);
        (line, self.text.get(start..at).map_or(0, |t| t.chars().count()) + 1)
    }
}

impl Edit {
    fn new(file: &Path, lines: &Lines, at: Range<usize>, new: String) -> Edit {
        let old = lines.text.get(at.clone()).unwrap_or_default().to_string();
        Edit { file: file.into(), from: lines.position(at.start), to: lines.position(at.end), at, old, new }
    }

    pub fn json(&self) -> Value {
        let place = |(line, column): (usize, usize)| json!({ "line": line, "column": column });
        json!({
            "file": self.file.shown(),
            "start": place(self.from),
            "end": place(self.to),
            "old": self.old,
            "new": self.new,
        })
    }

    /// Whether the text still says there what it said when it was checked.
    pub fn fits(&self, text: &str) -> bool {
        text.get(self.at.clone()) == Some(&self.old)
    }

    /// What it does, on one line.
    pub fn told(&self) -> String {
        let short = |s: &str| {
            let line = s.split_whitespace().collect::<Vec<_>>().join(" ");
            match line.char_indices().nth(100) {
                Some((at, _)) => format!("{}...", line.get(..at).unwrap_or_default()),
                None => line,
            }
        };
        match (short(&self.old), short(&self.new)) {
            (old, new) if new.is_empty() => format!("removed {old}"),
            (old, new) if old.is_empty() => format!("added {new}"),
            (old, new) => format!("changed {old} to {new}"),
        }
    }
}

impl Repaired {
    pub fn json(&self) -> Value {
        let mut out = json!({
            "code": self.finding.code(),
            "message": self.finding.msg(),
            "edits": self.edits.iter().map(Edit::json).collect::<Vec<_>>(),
        });
        if let Some((file, line)) = self.finding.place() {
            out["file"] = json!(file.shown());
            out["line"] = json!(line);
        }
        out
    }

    pub fn told(&self) -> Vec<String> {
        let code = self.finding.code().unwrap_or_default();
        let one = |e: &Edit| format!("{}:{}: fixed[{code}]: {}", e.file.shown(), e.from.0, e.told());
        self.edits.iter().map(one).collect()
    }
}

/// What makes two findings the same. Lines move when text is added or removed.
fn same(f: &Finding) -> (Option<&Path>, Option<&str>, &str) {
    (f.place().map(|(file, _)| file), f.code(), f.msg())
}

/// Whether these findings are gone, and nothing is found that was not found before. A finding can hide another
/// one, and then the repair waits until somebody has corrected what is behind it.
fn gone<'f>(repaired: impl Iterator<Item = &'f Finding>, before: &[Finding], after: &[Finding]) -> bool {
    let mut left: HashMap<_, i64> = HashMap::new();
    before.iter().for_each(|f| *left.entry(same(f)).or_default() += 1);
    repaired.for_each(|f| *left.entry(same(f)).or_default() -= 1);
    after.iter().for_each(|f| *left.entry(same(f)).or_default() -= 1);
    left.values().all(|n| *n >= 0)
}

impl<'a> Draft<'a> {
    /// `whole` says that the program has all modules of the Doomfile.
    pub fn new(entry: &'a Path, rules: Option<&'a Doomfile>, whole: bool, from: Sources<'a>) -> Draft<'a> {
        Draft { entry, rules, whole, from, changed: Changed::new(), before: Changed::new() }
    }

    /// Runs `work` with sources that have the changes in them.
    fn with<T>(&self, changed: &Changed, work: impl FnOnce(Sources) -> T) -> T {
        if let Sources::Given(texts) = self.from {
            let mut texts: Texts = texts.clone();
            for (path, text) in changed {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                texts.insert(name, text.clone());
            }
            return work(Sources::Given(&texts));
        }
        let from = self.from;
        let open = |path: &Path| changed.get(path).cloned().or_else(|| from.open(path));
        work(Sources::Open(&open))
    }

    fn load(&self) -> Option<Package> {
        self.with(&self.changed, |from| package::load(self.entry, self.rules, from)).ok()
    }

    fn findings(&self, changed: &Changed) -> Vec<Finding> {
        self.with(changed, |from| {
            if testing::is_test(self.entry) {
                return testing::check(self.entry, self.rules, from).err().unwrap_or_default();
            }
            let checked = package::load(self.entry, self.rules, from)
                .and_then(|p| checked(&p, self.rules, self.whole).map(drop));
            checked.err().unwrap_or_default()
        })
    }

    /// The first proposal of the compiler for a finding, if it may be made here.
    fn proposed(
        &self,
        package: &Package,
        (repairs, lines): (&Repairs, &[Lines]),
        finding: &Finding,
    ) -> Option<Vec<Edit>> {
        let ((path, line), code) = (finding.place()?, finding.code()?);
        let module = package.files.iter().position(|f| f.path == path)?;
        let proposal = repairs.proposals(module, line, code, finding.msg()).into_iter().next()?;
        let mut edits = Vec::new();
        for e in proposal {
            let (file, module) = (package.files.get(e.module)?, package.modules.get(e.module)?);
            let lines = lines.get(e.module)?;
            // What somebody else wrote is pinned, and stays as it was looked at.
            if self.rules.is_some_and(|r| r.dependencies.holder(&module.name).is_some()) {
                return None;
            }
            edits.push(Edit::new(&file.path, lines, e.at, e.new));
        }
        // Nobody could agree to a change that they do not see.
        let bad = |text: &str| holds_key(text) || hides_something(text);
        (!edits.iter().any(|e| bad(&e.old) || bad(&e.new))).then_some(edits)
    }

    /// The texts after these edits, or nothing if two of them meet.
    fn after<'e>(&self, package: &Package, edits: impl Iterator<Item = &'e Edit>) -> Option<Changed> {
        let mut by_file: BTreeMap<&Path, Vec<&Edit>> = BTreeMap::new();
        edits.for_each(|e| by_file.entry(&e.file).or_default().push(e));
        let mut changed = self.changed.clone();
        for (path, mut edits) in by_file {
            let text = &package.files.iter().find(|f| f.path == path)?.text;
            edits.sort_by_key(|e| (e.at.start, e.at.end));
            let (mut out, mut at) = (String::with_capacity(text.len()), 0);
            for e in edits {
                out += text.get(at..e.at.start)?;
                out += &e.new;
                at = e.at.end;
            }
            out += text.get(at..)?;
            changed.insert(path.into(), out);
        }
        Some(changed)
    }

    /// Repairs for these findings of a program, by their position, and the texts with all of them.
    fn repairs(
        &self,
        package: &Package,
        before: &[Finding],
    ) -> (BTreeMap<usize, Vec<Edit>>, Option<Changed>) {
        let nothing = (BTreeMap::new(), None);
        // The call that would use a capability may be the one that was not understood.
        let unclear = before.iter().any(|f| matches!(f.code(), Some("B001" | "B003")));
        let wanted = |f: &Finding| {
            f.code().is_some_and(|c| REPAIRED.contains(&c)) && !(unclear && f.code() == Some("B013"))
        };
        if !before.iter().any(wanted) {
            return nothing;
        }
        let texts = package.files.iter().map(|f| f.text.as_str());
        let words = Repairs::new(texts.clone());
        let lines: Vec<Lines> = texts.map(Lines::new).collect();
        let mut found: BTreeMap<usize, Vec<Edit>> = before
            .iter()
            .enumerate()
            .filter(|(_, f)| wanted(f))
            .filter_map(|(i, f)| Some((i, self.proposed(package, (&words, &lines), f)?)))
            .collect();
        if found.is_empty() {
            return nothing;
        }
        // One check for all is enough most of the time.
        if let Some(changed) = self.after(package, found.values().flatten()) {
            let repaired = found.keys().filter_map(|i| before.get(*i));
            if gone(repaired, before, &self.findings(&changed)) {
                return (found, Some(changed));
            }
        }
        let mut first = None;
        let mut left = ALONE;
        found.retain(|i, edits| {
            left = left.saturating_sub(1);
            let changed = self.after(package, edits.iter()).filter(|_| left > 0);
            let works = changed.filter(|c| gone(before.get(*i).into_iter(), before, &self.findings(c)));
            let kept = works.is_some();
            first = first.take().or(works);
            kept
        });
        // Each works by itself, and the next round finds out about the others.
        (found, first)
    }

    /// Adds to each finding the repair that it could have by itself.
    pub fn offer(&self, findings: &mut [Finding]) {
        if !findings.iter().any(|f| f.code().is_some_and(|c| REPAIRED.contains(&c))) {
            return;
        }
        let Some(package) = self.load() else { return };
        let (repairs, _) = self.repairs(&package, findings);
        for (i, edits) in repairs {
            if let Some(f) = findings.get_mut(i) {
                f.edits = edits;
            }
        }
    }

    /// Repairs one finding after the other until none is left that has a repair. Gives what was done, and what
    /// is wrong then.
    pub fn repair_all(&mut self) -> (Vec<Repaired>, Vec<Finding>) {
        let mut done = Vec::new();
        let mut findings = self.findings(&self.changed);
        for _ in 0..ROUNDS {
            let Some(package) = self.load() else { break };
            let (repairs, changed) = self.repairs(&package, &findings);
            let Some(changed) = changed else { break };
            let together = self.after(&package, repairs.values().flatten()).as_ref() == Some(&changed);
            for (i, edits) in repairs.into_iter().take(if together { usize::MAX } else { 1 }) {
                done.extend(findings.get(i).map(|f| Repaired { finding: f.clone(), edits }));
            }
            for f in package.files.iter().filter(|f| changed.contains_key(&f.path)) {
                self.before.entry(f.path.clone()).or_insert_with(|| f.text.clone());
            }
            self.changed = changed;
            findings = self.findings(&self.changed);
        }
        (done, findings)
    }

    /// Writes the changed files. If one of them is not as it was read, none is written.
    pub fn write(&self) -> Result<(), Finding> {
        for (path, before) in &self.before {
            if !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
                return Err(Finding::error(format!("{} is not a regular file", path.shown())));
            }
            if package::text(path, &mut package::MAX_SOURCE.clone())? != *before {
                let msg = format!("{} was changed in the meantime; nothing was written", path.shown());
                return Err(Finding::error(msg));
            }
        }
        for (path, text) in &self.changed {
            fmt::replace(path, text)
                .map_err(|e| Finding::error(format!("cannot write {}: {e}", path.shown())))?;
        }
        Ok(())
    }
}
