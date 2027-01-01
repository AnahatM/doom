//! Dependencies (SPEC.md section 12.5): modules that somebody else wrote, copied into the package.
//!
//! The Doomfile pins the text of each of their modules and says what they may do. Nothing is fetched from
//! anywhere, and code that was changed since a person looked at it does not build.

use crate::doomfile::{self, inside, problem, Doomfile, Res, Source};
use crate::finding::Finding;
use crate::library::{Library, LICENCE};
use crate::package::MAX_SOURCE;
use crate::shown::Shown;
use crate::{capabilities, package, temporary};
use doom_code::{sha256_hex, Builtin, Cap, Manifest};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use toml::de::DeTable;

/// Where `doom add` puts them.
const FOLDER: &str = "vendor";

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Dependency {
    /// Its public module. The others of its folder are for its own use.
    pub name: String,
    /// The folder with its modules, relative to the Doomfile.
    pub path: PathBuf,
    /// The digest of each module.
    pub modules: BTreeMap<String, String>,
    pub grants: Manifest,
}

impl Dependency {
    /// The file with a module, written with '/' everywhere so that messages are the same.
    pub fn file(&self, module: &str) -> PathBuf {
        format!("{}/{module}.doom", self.path.display()).into()
    }
}

#[derive(Debug, Default)]
pub(crate) struct Dependencies(BTreeMap<String, Dependency>);

/// The digest of a module. Ends of lines count alike, because version control changes them.
pub(crate) fn digest(text: &str) -> String {
    sha256_hex(text.replace("\r\n", "\n").as_bytes())
}

fn identifier(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && name.len() <= 64
}

fn digits(sha256: &str) -> bool {
    sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Dependencies {
    pub fn get(&self, name: &str) -> Option<&Dependency> {
        self.0.get(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Dependency> {
        self.0.values()
    }

    /// The dependency to which this module belongs.
    pub fn holder(&self, module: &str) -> Option<&Dependency> {
        self.iter().find(|d| d.modules.contains_key(module))
    }

    pub fn lists(&self, dependency: &str, module: &str) -> bool {
        self.get(dependency).is_some_and(|d| d.modules.contains_key(module))
    }

    /// Whether a module of a dependency is the one that was added.
    pub fn verify(&self, owner: &str, module: &str, digest: &str, path: &Path) -> Result<(), Finding> {
        match self.get(owner).and_then(|d| d.modules.get(module)) {
            Some(pinned) if pinned == digest => Ok(()),
            _ => {
                let msg = format!("this module of the dependency '{owner}' is not the one that was added; its text has the digest {digest}");
                Err(Finding::new(path, 1, "B015", &msg))
            }
        }
    }

    /// What a person approves, or `None` without dependencies.
    pub fn rules(&self) -> Option<Value> {
        let one = |d: &Dependency| {
            (d.name.clone(), json!({ "modules": d.modules, "grants": doomfile::value(&d.grants) }))
        };
        (!self.0.is_empty()).then(|| self.iter().map(one).collect())
    }

    pub fn described(&self) -> impl Iterator<Item = String> + '_ {
        self.iter().map(|d| {
            let short =
                |(name, sha): (&String, &String)| format!("{name} {}", sha.get(..12).unwrap_or_default());
            let modules: Vec<String> = d.modules.iter().map(short).collect();
            format!("dependency {}: {}  ({})", d.name, capabilities(&d.grants), modules.join(", "))
        })
    }
}

/// The section `[dependencies]` of a Doomfile.
pub(crate) fn read(source: &Source, section: &DeTable) -> Res<Dependencies> {
    let mut found = Dependencies::default();
    for (name, at, value) in source.entries(section) {
        if !identifier(name) {
            return problem(at, format!("'{name}' cannot be the name of a module"));
        }
        let mut d = Dependency { name: name.into(), ..Dependency::default() };
        for (key, line, value) in source.entries(source.table(name, value)?) {
            match key {
                "path" => {
                    let path = source.string(key, value)?;
                    if !inside(path) {
                        return problem(line, "'path' must be a folder inside the package, written with '/'");
                    }
                    d.path = path.trim_end_matches('/').into();
                }
                "sha256" => {
                    for (module, line, value) in source.entries(source.table(key, value)?) {
                        let sha256 = source.string(module, value)?;
                        if !identifier(module) || !digits(sha256) {
                            return problem(
                                line,
                                format!("'{module}' needs the 64 lowercase hex digits that doom add writes"),
                            );
                        }
                        if let Some(other) = found.holder(module) {
                            let msg = format!(
                                "the dependencies '{}' and '{name}' both have a module '{module}'",
                                other.name
                            );
                            return problem(line, msg);
                        }
                        d.modules.insert(module.into(), sha256.into());
                    }
                }
                "grants" => {
                    for (key, line, value) in source.entries(source.table(key, value)?) {
                        if key == Cap::HttpServe.name() {
                            return problem(line, "only the program itself has routes");
                        }
                        source.grant(key, line, value, &mut d.grants)?;
                    }
                }
                _ => return problem(line, format!("unknown entry '{key}' in [dependencies.{name}]")),
            }
        }
        if d.path.as_os_str().is_empty() {
            return problem(at, format!("[dependencies.{name}] needs 'path'"));
        }
        if !d.modules.contains_key(name) {
            return problem(
                at,
                format!("[dependencies.{name}.sha256] needs the digest of '{name}'; doom add writes it"),
            );
        }
        found.0.insert(name.into(), d);
    }
    Ok(found)
}

/// What `doom add` did.
pub(crate) struct Added {
    pub dependency: Dependency,
    /// What its modules say that they need.
    pub needs: Manifest,
    pub approved: bool,
}

/// Where the modules of a dependency come from.
enum Origin<'a> {
    Folder(&'a Path),
    /// From doom itself.
    Own(&'static Library),
}

impl<'a> Origin<'a> {
    fn of(folder: &'a Path) -> Result<Self, String> {
        let Some(library) = Library::named(folder) else { return Ok(Origin::Folder(folder)) };
        if folder.symlink_metadata().is_ok() {
            // Nobody should get other code than they think.
            let name = folder.display();
            return Err(format!(
                "'{name}' is a library of doom and also here; write ./{name} for the one here, or give it another name to add the library"
            ));
        }
        Ok(Origin::Own(library))
    }

    /// How a message names one of its modules.
    fn file(&self, module: &str) -> PathBuf {
        match self {
            Origin::Folder(folder) => folder.join(format!("{module}.doom")),
            Origin::Own(_) => format!("{module}.doom").into(),
        }
    }

    fn has(&self, module: &str) -> bool {
        match self {
            Origin::Folder(_) => std::fs::symlink_metadata(self.file(module)).is_ok_and(|m| m.is_file()),
            Origin::Own(library) => library.module(module).is_some(),
        }
    }

    fn text(&self, module: &str, room: &mut usize) -> Result<String, String> {
        match self {
            Origin::Folder(_) => package::text(&self.file(module), room).map_err(|e| e.to_string()),
            Origin::Own(library) => Ok(library.module(module).unwrap_or_default().into()),
        }
    }

    /// Writes the files with a licence, because a licence travels with the code.
    fn licences(&self, to: &Path) -> io::Result<()> {
        let folder = match self {
            Origin::Folder(folder) => folder,
            Origin::Own(_) => return std::fs::write(to.join("LICENSE"), LICENCE),
        };
        for file in std::fs::read_dir(folder)? {
            let file = file?;
            let name = file.file_name().to_string_lossy().to_ascii_uppercase();
            let legal = ["LICENSE", "LICENCE", "COPYING", "NOTICE"].iter().any(|l| name.starts_with(l));
            if legal && file.file_type()?.is_file() && file.metadata()?.len() < 1 << 20 {
                std::fs::copy(file.path(), to.join(file.file_name()))?;
            }
        }
        Ok(())
    }
}

/// Copies the module `name` from `folder`, and the modules it needs from there, into the package here, and
/// writes its entry in the Doomfile. The bare name of a library of doom stands for that library.
pub(crate) fn add(folder: &Path, name: Option<&str>, grant: bool, replace: bool) -> Result<Added, String> {
    let shown = |p: doomfile::Problem| format!("{}:{}: {}", doomfile::NAME, p.line, p.msg);
    let rules = doomfile::here().map_err(shown)?;
    let rules = rules.ok_or("there is no Doomfile here; run doom add in the folder of the package")?;
    let origin = Origin::of(folder)?;
    let name = match (name, &origin) {
        (Some(name), _) => name.to_string(),
        (None, Origin::Own(_)) => folder.display().to_string(),
        (None, Origin::Folder(folder)) => folder
            .canonicalize()
            .ok()
            .and_then(|f| f.file_name()?.to_str().map(String::from))
            .unwrap_or_default(),
    };
    let group = |b: &Builtin| b.name().split('.').next() == Some(name.as_str());
    if !identifier(&name) || Builtin::ALL.iter().any(group) {
        return Err(format!("{name:?} cannot be the name of a module; name the one to use with --as"));
    }
    let old = rules.dependencies.get(&name);
    if old.is_some() && !replace {
        return Err(format!(
            "the dependency '{name}' is here already; give --replace to put this one in its place"
        ));
    }
    let (files, needs) = gather(&origin, &name, &rules)?;
    let mut dependency = Dependency {
        path: format!("{FOLDER}/{name}").into(),
        modules: files.iter().map(|(module, text)| (module.clone(), digest(text))).collect(),
        // What was allowed stays allowed, and nothing is added to it.
        grants: old.map(|d| d.grants.clone()).unwrap_or_default(),
        name: name.clone(),
    };
    if grant {
        dependency.grants = needs.clone();
    }
    let text = entry(&rules, &dependency)?;
    store(&origin, &dependency, &files, old, &text)?;
    let approved = crate::approval::NAMES.iter().any(|n| Path::new(n).exists());
    Ok(Added { dependency, needs, approved })
}

type Gathered = (BTreeMap<String, String>, Manifest);

/// The module and those of its folder that it imports, and what all of them need.
fn gather(origin: &Origin, name: &str, rules: &Doomfile) -> Result<Gathered, String> {
    let (mut files, mut needs) = (BTreeMap::new(), Manifest::new());
    let mut room = MAX_SOURCE;
    let mut waiting = VecDeque::from([name.to_string()]);
    while let Some(module) = waiting.pop_front() {
        if files.contains_key(&module) {
            continue;
        }
        let file = origin.file(&module);
        if !origin.has(&module) {
            return Err(format!(
                "there is no file {}; name the folder that holds the modules, and the one to use with --as",
                file.shown()
            ));
        }
        let text = origin.text(&module, &mut room)?;
        let parsed =
            doom_syntax::parse(&text).map_err(|e| Finding::new(&file, e.line, "B001", &e.msg).to_string())?;
        if parsed.name != module {
            return Err(format!("{} must begin with 'module {module}'", file.shown()));
        }
        let holder = rules.dependencies.holder(&module).filter(|d| d.name != name);
        if let Some(other) = holder {
            return Err(format!("the dependency '{}' already has a module '{module}'", other.name));
        }
        let own = rules.entry.with_file_name(format!("{module}.doom"));
        if own.exists() || rules.entry.file_stem().is_some_and(|s| s == module.as_str()) {
            return Err(format!("this package already has a module '{module}': {}", own.shown()));
        }
        for need in &parsed.needs {
            let cap = Cap::from_name(&need.cap).ok_or(format!("{}: unknown capability", file.shown()))?;
            if cap == Cap::HttpServe {
                return Err(format!("{} is a server and not a module for others", file.shown()));
            }
            let all: &mut Vec<String> = needs.entry(cap).or_default();
            all.extend(need.params.iter().cloned());
            all.sort();
            all.dedup();
        }
        for import in &parsed.imports {
            if origin.has(&import.name) {
                waiting.push_back(import.name.clone());
            } else if import.public {
                return Err(format!(
                    "{}:{}: 'pub import' passes on modules of the same folder, and '{}' is none",
                    file.shown(),
                    import.line,
                    import.name
                ));
            } else if rules.dependencies.get(&import.name).is_none() {
                return Err(format!(
                    "{}:{}: this module needs '{}', which is not in its folder; add that one first",
                    file.shown(),
                    import.line,
                    import.name
                ));
            }
        }
        files.insert(module, text);
    }
    Ok((files, needs))
}

/// The Doomfile with this dependency. Every other line stays as it is.
fn entry(rules: &Doomfile, d: &Dependency) -> Result<String, String> {
    let start = format!("[dependencies.{}", d.name);
    let mut skipping = false;
    let mut text = String::new();
    for line in rules.text.lines() {
        if line.trim_start().starts_with('[') {
            let rest = line.trim_start().strip_prefix(&start);
            skipping = rest.is_some_and(|r| r.starts_with([']', '.']));
        }
        if !skipping {
            text += line;
            text.push('\n');
        }
    }
    let text = format!("{}\n\n{}", text.trim_end(), section(d));
    // Whatever somebody wrote into the file, only this dependency may have changed.
    let made = doomfile::from(&text)
        .map_err(|p| format!("the Doomfile cannot be changed: line {}: {}", p.line, p.msg))?;
    let others = |r: &Doomfile| -> Vec<Dependency> {
        r.dependencies.iter().filter(|other| other.name != d.name).cloned().collect()
    };
    let same = others(&made) == others(rules)
        && made.dependencies.get(&d.name) == Some(d)
        && made.without_dependencies()? == rules.without_dependencies()?;
    if same {
        Ok(text)
    } else {
        Err("the Doomfile has a form that cannot be changed safely; write [dependencies] as sections".into())
    }
}

/// What the Doomfile says about one dependency.
fn section(d: &Dependency) -> String {
    let start = format!("[dependencies.{}", d.name);
    let path = d.path.to_string_lossy().replace('\\', "/");
    let mut text = format!("{start}]\npath = \"{path}\"\n\n{start}.sha256]\n");
    d.modules.iter().for_each(|(module, sha256)| text += &format!("{module} = \"{sha256}\"\n"));
    text += &format!("\n{start}.grants]        # what it may do at most\n");
    for (cap, params) in &d.grants {
        let value = match cap {
            Cap::Db | Cap::Log => "true".into(),
            _ => format!("[{}]", params.iter().map(|p| quoted(p)).collect::<Vec<_>>().join(", ")),
        };
        text += &format!("{} = {value}\n", quoted(cap.name()));
    }
    text
}

/// A library of doom in a new package: its files, and what stands in the Doomfile. It gets no permission.
pub(crate) fn beforehand(library: &'static Library) -> (Vec<(String, &'static str)>, String) {
    let folder = format!("{FOLDER}/{}", library.name);
    let mut files: Vec<_> =
        library.modules().map(|(name, text)| (format!("{folder}/{name}.doom"), text)).collect();
    files.push((format!("{folder}/LICENSE"), LICENCE));
    let d = Dependency {
        name: library.name.into(),
        path: folder.into(),
        modules: library.modules().map(|(name, text)| (name.into(), digest(text))).collect(),
        ..Dependency::default()
    };
    (files, section(&d))
}

fn quoted(text: &str) -> String {
    let one = |c: char| match c {
        '"' | '\\' => format!("\\{c}"),
        c if c.is_control() => format!("\\u{:04X}", u32::from(c)),
        c => c.to_string(),
    };
    format!("\"{}\"", text.chars().map(one).collect::<String>())
}

/// Writes the folder and then the Doomfile, each complete before it takes its place.
fn store(
    origin: &Origin,
    d: &Dependency,
    files: &BTreeMap<String, String>,
    old: Option<&Dependency>,
    text: &str,
) -> Result<(), String> {
    let failed = |e: io::Error| format!("nothing was added: {e}");
    if std::fs::symlink_metadata(FOLDER).is_ok_and(|m| !m.is_dir()) {
        return Err(format!("{FOLDER} is not a folder"));
    }
    if d.path.symlink_metadata().is_ok() && old.is_none_or(|old| old.path != d.path) {
        return Err(format!("{} is here already, and the Doomfile does not say what it is", d.path.shown()));
    }
    std::fs::create_dir_all(FOLDER).map_err(failed)?;
    let new = Path::new(FOLDER).join(temporary("new").map_err(failed)?);
    let write = || -> io::Result<()> {
        std::fs::create_dir(&new)?;
        for (module, text) in files {
            std::fs::File::create_new(new.join(format!("{module}.doom")))?.write_all(text.as_bytes())?;
        }
        origin.licences(&new)
    };
    let away = Path::new(FOLDER).join(temporary("old").map_err(failed)?);
    let replaced = old.is_some_and(|old| old.path == d.path) && d.path.exists();
    let done = write().and_then(|()| {
        if replaced {
            std::fs::rename(&d.path, &away)?;
        }
        std::fs::rename(&new, &d.path)?;
        crate::fmt::replace(Path::new(doomfile::NAME), text)
    });
    if let Err(e) = done {
        let _ = std::fs::remove_dir_all(&new);
        if replaced && away.exists() {
            let _ = std::fs::remove_dir_all(&d.path);
            let _ = std::fs::rename(&away, &d.path);
        } else if !replaced {
            let _ = std::fs::remove_dir_all(&d.path);
        }
        return Err(failed(e));
    }
    if replaced {
        let _ = std::fs::remove_dir_all(&away);
    }
    Ok(())
}
