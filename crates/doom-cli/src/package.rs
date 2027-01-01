//! Finds and parses the source files of a program: one file, and every module it imports.
//!
//! `import util` means the file `util.doom` in the directory of the entry file, or else the dependency `util`
//! of the Doomfile, and nothing else. A module of a dependency sees the modules of its own folder and the
//! other dependencies, and never those of the program.

use crate::dependencies::{digest, Dependencies};
use crate::doomfile::Doomfile;
use crate::finding::Finding;
use crate::shown::Shown;
use crate::{is_source, read_up_to};
use doom_code::lines::valid_file;
use doom_code::{sha256_hex, Builtin, Program};
use doom_syntax::Module;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// All source files together, in bytes.
pub(crate) const MAX_SOURCE: usize = 16 * 1024 * 1024;

#[derive(Clone)]
pub(crate) struct File {
    pub path: PathBuf,
    pub sha256: String,
    pub text: String,
}

/// The entry module, then the modules it needs. `files` has the same order.
pub(crate) struct Package {
    pub modules: Vec<Module>,
    pub files: Vec<File>,
}

impl Package {
    /// How messages of a running program call the file of each of its modules. An artifact says nothing about
    /// the folders of this computer, so a path that leads out of here is left out.
    pub fn shown_files(&self, program: &Program) -> Vec<String> {
        let shown = |name: &str| {
            let file = self.modules.iter().zip(&self.files).find(|(m, _)| m.name == name).map(|(_, f)| f);
            let path = file.map(|f| f.path.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            let path = path.trim_start_matches("./");
            let last = path.rsplit('/').next().unwrap_or_default();
            let usable = [path, last].into_iter().find(|name| valid_file(name));
            usable.map_or_else(|| format!("{name}.doom"), String::from)
        };
        program.modules.iter().map(|m| shown(&m.name)).collect()
    }
}

/// Source files that somebody handed over, by name. Each module has a name of its own, so the folders do not
/// matter.
pub(crate) type Texts = BTreeMap<String, String>;

/// Where the texts come from.
#[derive(Clone, Copy)]
pub(crate) enum Sources<'a> {
    Disk,
    /// From these texts, and from nothing else.
    Given(&'a Texts),
    /// From the disk, except for the files that somebody is writing in an editor.
    Open(&'a dyn Fn(&Path) -> Option<String>),
}

impl Sources<'_> {
    /// The text of a source file, if there is `room` for it.
    pub fn text(&self, path: &Path, room: &mut usize) -> Result<String, Finding> {
        let found = match self {
            Sources::Disk => None,
            Sources::Given(texts) => {
                let found = path.file_name().and_then(|n| texts.get(n.to_str()?)).cloned();
                Some(found.ok_or_else(|| Finding::new(path, 1, "B001", "the package lacks this file"))?)
            }
            Sources::Open(open) => open(path),
        };
        let Some(text) = found else { return text(path, room) };
        let left = room.checked_sub(text.len());
        *room = left.ok_or_else(|| Finding::new(path, 1, "B001", "the source is too large"))?;
        Ok(text)
    }

    /// The text of a file that somebody is writing, if this is one.
    pub fn open(&self, path: &Path) -> Option<String> {
        match self {
            Sources::Open(open) => open(path),
            _ => None,
        }
    }

    fn regular(&self, path: &Path) -> bool {
        matches!(self, Sources::Given(_)) || std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
    }

    /// The names beside the entry of the program, and whether each is a regular file.
    fn beside(&self, entry: &Path, needs: &Dependencies) -> Result<HashMap<OsString, bool>, Vec<Finding>> {
        match self {
            // The Doomfile says which of them belong to a dependency.
            Sources::Given(texts) => {
                let own = |name: &&String| needs.holder(name.trim_end_matches(".doom")).is_none();
                Ok(texts.keys().filter(own).map(|name| (name.into(), true)).collect())
            }
            _ => list(entry),
        }
    }
}

pub(crate) fn load(entry: &Path, rules: Option<&Doomfile>, from: Sources) -> Result<Package, Vec<Finding>> {
    let none = Dependencies::default();
    let needs = rules.map_or(&none, |r| &r.dependencies);
    let mut package = Package { modules: Vec::new(), files: Vec::new() };
    let mut room = MAX_SOURCE;
    let mut problems = Vec::new();
    let mut siblings = None;
    // Where each module is, and to which dependency it belongs.
    let mut places: BTreeMap<String, (PathBuf, Option<&str>)> = BTreeMap::new();
    let mut missing = Vec::new();
    let mut waiting = VecDeque::from([(entry.to_path_buf(), None::<String>, None::<&str>)]);
    while let Some((path, name, owner)) = waiting.pop_front() {
        let found = from.text(&path, &mut room).and_then(|text| {
            if let (Some(name), Some(owner)) = (&name, owner) {
                needs.verify(owner, name, &digest(&text), &path)?;
            }
            let module =
                doom_syntax::parse(&text).map_err(|e| Finding::new(&path, e.line, "B001", &e.msg))?;
            Ok((module, text))
        });
        let (module, text) = match found {
            Ok(found) => found,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        match name {
            Some(name) if module.name != name => {
                let msg = format!("this file is imported as '{name}', so it must begin with 'module {name}'");
                problems.push(Finding::new(&path, 1, "B001", &msg));
            }
            _ => {}
        }
        places.entry(module.name.clone()).or_insert_with(|| (path.clone(), owner));
        for import in &module.imports {
            let name = import.name.as_str();
            // The checker reports the names of built-ins and modules that were not found.
            if Builtin::ALL.iter().any(|b| b.name().split('.').next() == Some(name)) {
                continue;
            }
            // Names in one folder are different, so this is the module that is there already.
            if owner.is_none() && places.get(name).is_some_and(|(_, holder)| holder.is_none()) {
                continue;
            }
            let file = format!("{name}.doom");
            let mut wrong = |code: &str, msg: String| {
                problems.push(Finding::new(&path, import.line, code, &msg));
            };
            let foreign = needs.get(name).map(|d| (d.file(name), Some(d.name.as_str())));
            let found = match owner {
                Some(owner) if needs.lists(owner, name) => {
                    needs.get(owner).map(|d| (d.file(name), Some(owner)))
                }
                Some(_) => foreign,
                None => {
                    let siblings = match &siblings {
                        Some(found) => found,
                        None => siblings.insert(from.beside(entry, needs)?),
                    };
                    match (siblings.get(&OsString::from(&file)), foreign) {
                        (Some(_), Some(_)) => {
                            wrong("B005", format!("'{name}' is both a module of this program and a dependency; rename the module"));
                            continue;
                        }
                        (Some(true), None) => Some((entry.with_file_name(file), None)),
                        (Some(false), None) => {
                            wrong("B001", format!("'{file}' is not a regular file"));
                            continue;
                        }
                        (None, foreign) => foreign,
                    }
                }
            };
            let holder = owner;
            let Some((at, owner)) = found else {
                missing.push((path.clone(), import.line, import.name.clone()));
                continue;
            };
            if import.public && owner != holder {
                let msg = format!(
                    "'pub import' passes on modules of the same folder, and '{name}' is a dependency; whoever needs it \
                     imports it"
                );
                wrong("B001", msg);
            }
            match places.get(name) {
                Some((known, _)) if *known == at => {}
                Some((known, _)) => {
                    let msg = format!(
                        "two modules are called '{name}': {} and {}; each needs a name of its own",
                        known.shown(),
                        at.shown()
                    );
                    wrong("B005", msg);
                }
                None if owner.is_some() && !from.regular(&at) => {
                    wrong("B001", format!("'{}' of the dependency is not a regular file", at.shown()));
                }
                None => {
                    places.insert(import.name.clone(), (at.clone(), owner));
                    waiting.push_back((at, Some(import.name.clone()), owner));
                }
            }
        }
        package.files.push(File { path, sha256: sha256_hex(text.as_bytes()), text });
        package.modules.push(module);
    }
    // The checker knows modules by their names only, so it would find one that is not in reach from there.
    let known: BTreeSet<&str> = package.modules.iter().map(|m| m.name.as_str()).collect();
    for (path, line, name) in missing.iter().filter(|(_, _, name)| known.contains(name.as_str())) {
        let msg = match needs.holder(name) {
            Some(d) => {
                format!("'{name}' is an inner module of the dependency '{}'; import '{}'", d.name, d.name)
            }
            None => format!("a dependency cannot import '{name}', a module of the program that uses it"),
        };
        problems.push(Finding::new(path, *line, "B001", &msg));
    }
    if problems.is_empty() {
        Ok(package)
    } else {
        Err(problems)
    }
}

/// The names beside the entry file, and whether each is a regular file.
///
/// Looking a name up in this list, instead of opening it, means that spelling counts on every
/// platform, and that device names and links never stand in for a module.
fn list(entry: &Path) -> Result<HashMap<OsString, bool>, Vec<Finding>> {
    let dir = match entry.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let read = || -> std::io::Result<_> {
        std::fs::read_dir(dir)?
            .map(|e| e.and_then(|e| Ok((e.file_name(), e.file_type()?.is_file()))))
            .collect()
    };
    read().map_err(|e| vec![Finding::error(format!("cannot list {}: {e}", dir.shown()))])
}

/// Every source file beside the entry file, by name.
pub(crate) fn sources(entry: &Path) -> Result<Vec<PathBuf>, Vec<Finding>> {
    let mut names: Vec<_> =
        list(entry)?.into_iter().filter(|(_, regular)| *regular).map(|(n, _)| n).collect();
    names.sort();
    Ok(names.into_iter().map(|n| entry.with_file_name(n)).filter(|p| is_source(p)).collect())
}

/// The text of a source file, if there is `room` for it.
pub(crate) fn text(path: &Path, room: &mut usize) -> Result<String, Finding> {
    let bytes = read_up_to(path, *room)
        .map_err(|e| Finding::error(format!("cannot read {}: {e}", path.shown())))?
        .ok_or_else(|| Finding::new(path, 1, "B001", "the source is too large"))?;
    *room -= bytes.len();
    String::from_utf8(bytes).map_err(|e| {
        let before = e.as_bytes().get(..e.utf8_error().valid_up_to()).unwrap_or_default();
        let line = before.iter().filter(|b| **b == b'\n').count() as u32 + 1;
        Finding::new(path, line, "B001", "source is not valid UTF-8")
    })
}
