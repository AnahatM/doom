//! The `Doomfile` (SPEC.md section 12): what the package is, and what whoever deploys it allows.
//!
//! Every rule here can only make `doom` stricter than it would be without a Doomfile, except
//! `[limits] fuel`, which sets the budget. An entry that is not understood is an error, never skipped.

use crate::dependencies::{self, Dependencies};
use crate::shown::Shown;
use doom_code::flaws::holds_key;
use doom_code::{covered, hex, unusable, valid_root, Cap, Manifest, Program};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use toml::de::{DeTable, DeValue};
use toml::Spanned;

pub(crate) const NAME: &str = "Doomfile";
const POLICY: &str = "policy";
const MAX_SIZE: usize = 1024 * 1024;

#[derive(Debug, Default)]
pub(crate) struct Doomfile {
    /// The file as it is.
    pub text: String,
    /// What messages call the file: `Doomfile` or `policy`.
    called: &'static str,
    pub name: String,
    pub version: String,
    /// The source file whose `main` runs, relative to the Doomfile.
    pub entry: PathBuf,
    /// What the whole package may do, and tighter ceilings with the line that sets them.
    grants: Manifest,
    modules: BTreeMap<String, (u32, Manifest)>,
    pub dependencies: Dependencies,
    pub fuel: Option<u64>,
    /// Requests that a server answers at the same time.
    pub workers: Option<u8>,
    pub require_signature: bool,
    /// Public key files, relative to the Doomfile. If there are any, one of them must have signed.
    pub keys: Vec<PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Problem {
    pub line: u32,
    pub msg: String,
}

pub(crate) type Res<T> = Result<T, Problem>;

/// The Doomfile of the current directory, or `None` if there is none.
///
/// Parent directories are not searched: on a shared machine someone else may be able to write there.
pub(crate) fn here() -> Res<Option<Doomfile>> {
    text(NAME)?.map(|text| from(&text)).transpose()
}

/// The Doomfile with this text.
pub(crate) fn from(text: &str) -> Res<Doomfile> {
    parse(text, NAME).map(|file| Doomfile { text: text.into(), ..file })
}

/// The text of a file with rules in the current directory, or `None` if it is not there.
pub(crate) fn text(name: &str) -> Res<Option<String>> {
    let unreadable = |why: &str| Problem { line: 1, msg: format!("cannot read the {name}: {why}") };
    let bytes = match crate::read_up_to(Path::new(name), MAX_SIZE) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(unreadable(&e.to_string())),
        Ok(None) => return Err(unreadable("it is too large")),
        Ok(Some(bytes)) => bytes,
    };
    String::from_utf8(bytes).map(Some).map_err(|_| unreadable("it is not valid UTF-8"))
}

/// The file of `doom judge --policy`: the `[grants]` of a Doomfile and nothing else.
pub(crate) fn policy(path: &Path) -> Result<Doomfile, String> {
    let wrong = |why: &str| format!("cannot use the policy {}: {why}", path.shown());
    let bytes = crate::read_up_to(path, MAX_SIZE).map_err(|e| wrong(&e.to_string()))?;
    let bytes = bytes.ok_or_else(|| wrong("it is too large"))?;
    let text = std::str::from_utf8(&bytes).map_err(|_| wrong("it is not valid UTF-8"))?;
    parse(text, POLICY).map_err(|p| wrong(&format!("line {}: {}", p.line, p.msg)))
}

/// The directory of the package `file` belongs to, if that is not the current directory: the
/// nearest one at or above the file that has a Doomfile. Its rules would not be applied, so the
/// caller must refuse instead of going on without them.
pub(crate) fn elsewhere(file: &Path, name: &str) -> Option<PathBuf> {
    let full = |p: &Path| p.canonicalize().or_else(|_| std::path::absolute(p)).ok();
    let dir = match file.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let dir = full(dir)?;
    // A Doomfile that cannot be looked at counts as one.
    let package = dir.ancestors().find(|d| !matches!(d.join(name).try_exists(), Ok(false)))?;
    (full(Path::new(".")).as_deref() != Some(package)).then(|| package.to_path_buf())
}

impl Doomfile {
    /// Only a ceiling, for a file that has this name in messages.
    pub fn ceiling(called: &'static str, grants: Manifest) -> Doomfile {
        Doomfile { called, grants, ..Doomfile::default() }
    }

    pub fn grants(&self) -> &Manifest {
        &self.grants
    }

    /// The tighter ceilings, by module.
    pub fn ceilings(&self) -> BTreeMap<String, Manifest> {
        self.modules.iter().map(|(name, (_, ceiling))| (name.clone(), ceiling.clone())).collect()
    }

    /// The ceiling of the whole package as a value.
    pub fn granted(&self) -> Value {
        value(&self.grants)
    }

    /// Why `module` may not have `cap` with these parameters: a build error code and a message.
    pub fn refusals(&self, module: &str, cap: Cap, params: &[String]) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        let own = self.modules.get(module).map(|(_, m)| (m, format!("[grants.module.{module}]")));
        let held = self.dependencies.holder(module);
        let held = held.map(|d| (&d.grants, format!("[dependencies.{}.grants]", d.name)));
        for (ceiling, section) in [(&self.grants, "[grants]".to_string())].into_iter().chain(held).chain(own)
        {
            let who = format!("module {module:?} needs {}", cap.name());
            let Some(allowed) = ceiling.get(&cap) else {
                out.push(("B010", format!("{who}, which {section} in the {} does not allow", self.called)));
                continue;
            };
            for p in params.iter().filter(|p| !covered(cap, p, allowed)) {
                out.push((
                    "B011",
                    format!("{who}({p:?}), which {section} in the {} does not cover", self.called),
                ));
            }
        }
        out
    }

    /// The first reason an artifact may not run here. Its compiler may not have seen this Doomfile.
    pub fn refuses(&self, program: &Program) -> Option<String> {
        let mut needs = program.modules.iter().flat_map(|m| m.manifest.iter().map(move |n| (&m.name, n)));
        needs
            .find_map(|(module, (cap, params))| self.refusals(module, *cap, params).pop())
            .map(|(_, why)| why)
    }

    /// Everything here that decides what a program may do, for a signature. Two files with the same rules
    /// give the same value, and a key counts by what it is and not by the name of its file.
    pub fn rules(&self) -> Result<Value, String> {
        let mut rules = self.without_dependencies()?;
        // An approval from before there were any still counts.
        if let Some(dependencies) = self.dependencies.rules() {
            rules["dependencies"] = dependencies;
        }
        if let Some(workers) = self.workers {
            rules["workers"] = json!(workers);
        }
        Ok(rules)
    }

    pub fn without_dependencies(&self) -> Result<Value, String> {
        let keys = self.keys.iter().map(|k| crate::keys::public(k).map(|k| hex(&k.bytes())));
        Ok(json!({
            "package": self.name,
            "grants": value(&self.grants),
            "modules": self.modules.iter().map(|(m, (_, c))| (m.clone(), value(c))).collect::<Value>(),
            // A number of the file can be larger than a number in JSON may be.
            "fuel": self.fuel.map(|n| n.to_string()),
            "require_signature": self.require_signature,
            "keys": keys.collect::<Result<BTreeSet<_>, _>>()?,
        }))
    }

    /// The same for people, one rule on each line.
    pub fn described(&self) -> Vec<String> {
        let mut out = vec![format!("package {}", self.name)];
        let ceilings = self.modules.iter().map(|(name, (_, c))| (format!("module {name}"), c));
        for (who, ceiling) in [("grants".to_string(), &self.grants)].into_iter().chain(ceilings) {
            out.push(format!("{who}: {}", crate::capabilities(ceiling)));
        }
        out.extend(self.dependencies.described());
        out.push(self.fuel.map_or("fuel: the usual limit".into(), |n| format!("fuel: {n}")));
        out.extend(self.workers.map(|n| format!("workers: {n}")));
        let keys: Vec<_> = self.keys.iter().map(|k| k.display().to_string()).collect();
        out.push(match (self.require_signature, keys.as_slice()) {
            (false, _) => "artifacts: no signature needed".into(),
            (true, []) => "artifacts: signed".into(),
            (true, keys) => format!("artifacts: signed with {}", keys.join(" or ")),
        });
        out
    }

    /// Ceilings for modules the package does not have. They would silently protect nothing.
    pub fn strangers<'a>(&'a self, known: impl Fn(&str) -> bool + 'a) -> impl Iterator<Item = Problem> + 'a {
        self.modules.iter().filter(move |(name, _)| !known(name)).map(|(name, (line, _))| Problem {
            line: *line,
            msg: format!("[grants.module.{name}]: the package has no module '{name}'"),
        })
    }
}

pub(crate) fn value(ceiling: &Manifest) -> Value {
    let sorted = |params: &Vec<String>| params.iter().cloned().collect::<BTreeSet<_>>();
    ceiling.iter().map(|(cap, params)| (cap.name().to_string(), json!(sorted(params)))).collect()
}

type Entry<'v, 'i> = (&'v str, u32, &'v Spanned<DeValue<'i>>);

/// Messages quote the file, so they are reduced to printable ASCII.
fn parse(text: &str, called: &'static str) -> Res<Doomfile> {
    printable(read(text, called))
}

pub(crate) fn printable<T>(found: Res<T>) -> Res<T> {
    found.map_err(|p| {
        let shown = |c: char| {
            if c.is_ascii_control() || !c.is_ascii() {
                c.escape_unicode().collect()
            } else {
                c.to_string()
            }
        };
        Problem { line: p.line, msg: p.msg.chars().map(shown).collect() }
    })
}

fn read(text: &str, called: &'static str) -> Res<Doomfile> {
    let source = Source(text);
    let root = source.root()?;
    let mut file = Doomfile { called, ..Doomfile::default() };
    let mut package = called == POLICY;
    for (key, line, value) in source.entries(root.get_ref()) {
        let section = source.table(key, value)?;
        match key {
            "grants" => source.grants(section, &mut file)?,
            _ if called == POLICY => return problem(line, "a policy has only a [grants] section"),
            "package" => {
                package = true;
                source.package(line, section, &mut file)?;
            }
            "limits" => source.limits(section, &mut file)?,
            "trust" => source.trust(section, &mut file)?,
            "dependencies" => file.dependencies = dependencies::read(&source, section)?,
            _ => return problem(line, format!("unknown section '{key}'")),
        }
    }
    if !package {
        return problem(1, "a [package] section with name, version and entry is missing");
    }
    Ok(file)
}

/// A path that stays in the package and means the same on every platform. Quoting changes a path
/// with a backslash, a quote or an unprintable character.
pub(crate) fn inside(path: &str) -> bool {
    !path.is_empty() && format!("{path:?}").len() == path.len() + 2 && valid_root(path)
}

pub(crate) fn problem<T>(line: u32, msg: impl Into<String>) -> Res<T> {
    Err(Problem { line, msg: msg.into() })
}

/// A number from 1 to `most`.
pub(crate) fn number(key: &str, line: u32, v: &Spanned<DeValue>, most: u64) -> Res<u64> {
    let n = v.get_ref().as_integer().and_then(|n| u64::from_str_radix(n.as_str(), n.radix()).ok());
    n.filter(|n| (1..=most).contains(n))
        .ok_or_else(|| Problem { line, msg: format!("'{key}' must be a number from 1 to {most}") })
}

/// How many requests that only read a server may answer at the same time.
pub(crate) fn workers(key: &str, line: u32, v: &Spanned<DeValue>) -> Res<u8> {
    number(key, line, v, doom_vm::WORKERS as u64).map(|n| n as u8)
}

/// The text of the file, to turn positions into lines.
pub(crate) struct Source<'t>(pub &'t str);

impl<'t> Source<'t> {
    /// The whole file, if it is well-formed and holds no key.
    pub fn root(&self) -> Res<Spanned<DeTable<'t>>> {
        if let Some((_, line)) = self.0.lines().zip(1..).find(|(line, _)| holds_key(line)) {
            return problem(line, "this line contains a key or password; it belongs in DOOM_SECRET_<NAME>");
        }
        DeTable::parse(self.0).map_err(|e| Problem {
            line: self.line(e.span().map_or(0, |s| s.start)),
            msg: e.message().into(),
        })
    }

    fn line(&self, at: usize) -> u32 {
        let before = self.0.as_bytes().iter().take(at).filter(|b| **b == b'\n').count();
        u32::try_from(before).unwrap_or(u32::MAX).saturating_add(1)
    }

    /// The entries of a table in the order of the file, so that the first problem is reported.
    pub fn entries<'v, 'i>(&self, table: &'v DeTable<'i>) -> Vec<Entry<'v, 'i>> {
        let mut all: Vec<_> = table.iter().collect();
        all.sort_by_key(|(key, _)| key.span().start);
        all.into_iter().map(|(key, v)| (key.get_ref().as_ref(), self.line(key.span().start), v)).collect()
    }

    pub fn table<'v, 'i>(&self, key: &str, v: &'v Spanned<DeValue<'i>>) -> Res<&'v DeTable<'i>> {
        let table = v.get_ref().as_table();
        table.ok_or_else(|| Problem {
            line: self.line(v.span().start),
            msg: format!("'{key}' must be a table"),
        })
    }

    pub fn string<'v>(&self, key: &str, v: &'v Spanned<DeValue>) -> Res<&'v str> {
        match v.get_ref().as_str() {
            Some(s) => Ok(s),
            None => problem(self.line(v.span().start), format!("'{key}' must be a string")),
        }
    }

    pub fn strings(&self, key: &str, v: &Spanned<DeValue>) -> Res<Vec<String>> {
        let Some(items) = v.get_ref().as_array() else {
            return problem(self.line(v.span().start), format!("'{key}' must be a list of strings"));
        };
        items.iter().map(|item| self.string(key, item).map(String::from)).collect()
    }

    fn package(&self, at: u32, section: &DeTable, file: &mut Doomfile) -> Res<()> {
        for (key, line, value) in self.entries(section) {
            match key {
                "name" => {
                    file.name = self.string(key, value)?.into();
                    // The name becomes a file name.
                    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
                    if file.name.is_empty() || !file.name.bytes().all(plain) {
                        return problem(line, "'name' may only contain letters, digits, '-' and '_'");
                    }
                }
                "version" => {
                    file.version = self.string(key, value)?.into();
                    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+');
                    if file.version.is_empty() || !file.version.bytes().all(plain) {
                        return problem(line, "'version' must look like \"0.1.0\"");
                    }
                }
                "entry" => {
                    let entry = self.string(key, value)?;
                    if !inside(entry) || !crate::is_source(Path::new(entry)) {
                        return problem(
                            line,
                            "'entry' must be a .doom file inside the package, written with '/'",
                        );
                    }
                    file.entry = entry.into();
                }
                _ => return problem(line, format!("unknown entry '{key}' in [package]")),
            }
        }
        let missing = [
            ("name", file.name.is_empty()),
            ("version", file.version.is_empty()),
            ("entry", file.entry.as_os_str().is_empty()),
        ];
        match missing.iter().find(|(_, missing)| *missing) {
            Some((key, _)) => problem(at, format!("[package] needs '{key}'")),
            None => Ok(()),
        }
    }

    fn grants(&self, section: &DeTable, file: &mut Doomfile) -> Res<()> {
        for (key, line, value) in self.entries(section) {
            if key != "module" {
                self.grant(key, line, value, &mut file.grants)?;
                continue;
            }
            for (module, line, value) in self.entries(self.table(key, value)?) {
                if module.is_empty() || !module.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                    return problem(line, format!("'{module}' cannot be the name of a module"));
                }
                let mut ceiling = Manifest::new();
                for (key, line, value) in self.entries(self.table(module, value)?) {
                    self.grant(key, line, value, &mut ceiling)?;
                }
                file.modules.insert(module.into(), (line, ceiling));
            }
        }
        Ok(())
    }

    /// `db = true`, `net = ["host"]`, or `false` for either.
    pub fn grant(&self, key: &str, line: u32, value: &Spanned<DeValue>, ceiling: &mut Manifest) -> Res<()> {
        let Some(cap) = Cap::from_name(key) else {
            let hint = match value.get_ref().as_table() {
                Some(_) => "; a name with a dot needs quotes, as in \"fs.read\"",
                None => "",
            };
            return problem(line, format!("unknown capability '{key}'{hint}"));
        };
        let params = match (cap, value.get_ref().as_bool()) {
            (_, Some(false)) => return Ok(()),
            (Cap::Db | Cap::Log, Some(true)) => Vec::new(),
            (Cap::Db | Cap::Log, None) => return problem(line, format!("'{key}' must be true or false")),
            _ => self.strings(key, value)?,
        };
        if matches!(cap, Cap::FsRead | Cap::FsWrite) {
            if let Some(root) = params.iter().find(|r| !valid_root(r)) {
                return problem(line, format!("{root:?} must be a relative path that stays inside --root"));
            }
        }
        if let Some((param, why)) = params.iter().find_map(|p| Some((p, unusable(cap, p)?))) {
            return problem(line, format!("{param:?}: {why}"));
        }
        ceiling.insert(cap, params);
        Ok(())
    }

    fn limits(&self, section: &DeTable, file: &mut Doomfile) -> Res<()> {
        for (key, line, value) in self.entries(section) {
            if key == "workers" {
                file.workers = Some(workers(key, line, value)?);
                continue;
            }
            let "fuel" = key else {
                let there = if crate::deployfile::LIMITS.contains(&key) {
                    "; this one belongs into the Deployfile, because it is up to the server and not to the program"
                } else {
                    ""
                };
                return problem(line, format!("unknown entry '{key}' in [limits]{there}"));
            };
            let fuel = value.get_ref().as_integer();
            file.fuel = fuel.and_then(|n| u64::from_str_radix(n.as_str(), n.radix()).ok());
            if file.fuel.is_none() {
                return problem(line, "'fuel' must be a number of instructions");
            }
        }
        Ok(())
    }

    fn trust(&self, section: &DeTable, file: &mut Doomfile) -> Res<()> {
        let mut required = None;
        for (key, line, value) in self.entries(section) {
            match key {
                "require_signature" => match value.get_ref().as_bool() {
                    Some(b) => required = Some((b, line)),
                    None => return problem(line, "'require_signature' must be true or false"),
                },
                "keys" => {
                    let keys = self.strings(key, value)?;
                    if let Some(bad) = keys.iter().find(|k| !inside(k)) {
                        return problem(
                            line,
                            format!("{bad:?} must be a file inside the package, written with '/'"),
                        );
                    }
                    file.keys = keys.into_iter().map(PathBuf::from).collect();
                }
                _ => return problem(line, format!("unknown entry '{key}' in [trust]")),
            }
        }
        if let (Some((false, line)), false) = (required, file.keys.is_empty()) {
            return problem(line, "'keys' are listed, so a signature is required; remove one of the two");
        }
        file.require_signature = required.is_some_and(|(b, _)| b) || !file.keys.is_empty();
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const PACKAGE: &str = "[package]\nname = \"p\"\nversion = \"1\"\nentry = \"src/main.doom\"\n";

    fn with(rest: &str) -> Res<Doomfile> {
        parse(&format!("{PACKAGE}{rest}"), NAME)
    }

    #[test]
    fn the_example_of_the_specification() {
        let spec = include_str!("../../../SPEC.md").replace("\r\n", "\n");
        let start = spec.find("```\n[package]").unwrap() + 4;
        let len = spec[start..].find("```").unwrap();
        let file = parse(&spec[start..start + len], NAME).unwrap();
        assert_eq!((file.name.as_str(), file.version.as_str()), ("userlookup", "0.1.0"));
        assert_eq!(file.entry, Path::new("src/main.doom"));
        assert_eq!((file.fuel, file.require_signature), (Some(2_000_000), true));
        assert_eq!(file.keys, [Path::new("keys/build.doomkey.pub")]);
        assert_eq!(file.grants.len(), 4);
        assert!(file.refusals("main", Cap::Db, &[]).is_empty());
        assert_eq!(file.refusals("util", Cap::Db, &[]).len(), 1);
    }

    #[test]
    fn grants_are_ceilings() {
        let file = with(
            "[grants]\nnet = [\"a\", \"b\"]\n\"fs.read\" = [\"data/\"]\nexec = false\n\
             [grants.module.util]\nnet = [\"b\", \"c\"]\n",
        )
        .unwrap();
        let codes = |module: &str, cap, params: &[&str]| -> Vec<&str> {
            let params: Vec<String> = params.iter().map(|p| p.to_string()).collect();
            file.refusals(module, cap, &params).into_iter().map(|(code, _)| code).collect()
        };
        assert!(codes("main", Cap::Net, &["a", "b"]).is_empty());
        assert_eq!(codes("main", Cap::Net, &["a", "c"]), ["B011"]);
        assert_eq!(codes("main", Cap::Exec, &[]), ["B010"]);
        assert_eq!(codes("main", Cap::Db, &[]), ["B010"]);
        assert!(codes("main", Cap::FsRead, &["data/reports"]).is_empty());
        assert_eq!(codes("main", Cap::FsRead, &["data/../private", "database"]), ["B011", "B011"]);
        // A module must fit both ceilings, and what its own does not mention is not granted.
        assert!(codes("util", Cap::Net, &["b"]).is_empty());
        assert_eq!(codes("util", Cap::Net, &["a"]), ["B011"]);
        assert_eq!(codes("util", Cap::Net, &["c"]), ["B011"]);
        assert_eq!(codes("util", Cap::FsRead, &["data/"]), ["B010"]);
    }

    #[test]
    fn nothing_is_granted_or_required_by_default() {
        let file = with("").unwrap();
        assert_eq!(file.refusals("main", Cap::Db, &[]).len(), 1);
        assert_eq!((file.fuel, file.require_signature, file.keys.len()), (None, false, 0));
        // Naming keys is asking for a signature.
        assert!(with("[trust]\nkeys = [\"k.doomkey.pub\"]\n").unwrap().require_signature);
        assert!(!with("[trust]\nkeys = []\n").unwrap().require_signature);
        assert_eq!(with("[limits]\nfuel = 0x10\n").unwrap().fuel, Some(16));
        assert_eq!(with("[limits]\nfuel = 2_000\n").unwrap().fuel, Some(2_000));
        assert_eq!(with("[limits]\nworkers = 2\n").unwrap().workers, Some(2));
        // An approval from before this entry still counts for a file without it.
        assert!(with("").unwrap().rules().unwrap().get("workers").is_none());
    }

    #[test]
    fn what_is_not_understood_is_an_error_with_its_line() {
        for (line, rest) in [
            (5, "[grant]\ndb = true\n"),
            (6, "[grants]\ndbs = true\n"),
            (6, "[grants]\nfs.read = [\"data/\"]\n"),
            (6, "[grants]\ndb = []\n"),
            (6, "[grants]\nnet = true\n"),
            (6, "[grants]\nnet = \"a\"\n"),
            (6, "[grants]\nnet = [1]\n"),
            (6, "[grants]\n\"fs.read\" = [\"../up\"]\n"),
            (6, "[grants]\n\"fs.write\" = [\"/etc\"]\n"),
            (6, "[grants]\nmodule = true\n"),
            (6, "[grants.module]\nutil = 1\n"),
            (6, "[grants.module.util]\nroot = true\n"),
            (7, "[grants]\ndb = true\ndb = false\n"),
            (6, "[limits]\nmemory = 1\n"),
            (6, "[limits]\nfuel = -1\n"),
            (6, "[limits]\nworkers = 0\n"),
            (6, "[limits]\nworkers = 9\n"),
            (6, "[limits]\nworkers = true\n"),
            (6, "[limits]\nfuel = 1.5\n"),
            (6, "[limits]\nfuel = 99999999999999999999\n"),
            (6, "[trust]\nrequire_signature = \"yes\"\n"),
            (6, "[trust]\nrequire-signature = true\n"),
            (6, "[trust]\nkeys = \"k.doomkey.pub\"\n"),
            (6, "[trust]\nkeys = [\"../k.doomkey.pub\"]\n"),
            (6, "[trust]\nkeys = [\"\"]\n"),
            (7, "[trust]\nkeys = [\"k.doomkey.pub\"]\nrequire_signature = false\n"),
            (5, "limits = 1\n"),
            (5, "authors = []\n"),
            (5, "= 1\n"),
            (6, concat!("[grants]\ndb = true # AKI", "AIOSFODNN7EXAMPLE\n")),
        ] {
            assert_eq!(with(rest).unwrap_err().line, line, "{rest}");
        }
        for bad in [
            "",
            "[package]\nname = \"p\"\nversion = \"1\"\n",
            "[package]\nname = \"p\"\nentry = \"m.doom\"\n",
            "[package]\nversion = \"1\"\nentry = \"m.doom\"\n",
            "[package]\nname = \"../p\"\nversion = \"1\"\nentry = \"m.doom\"\n",
            "[package]\nname = \"p\"\nversion = \"1 2\"\nentry = \"m.doom\"\n",
            "[package]\nname = \"p\"\nversion = \"1\"\nentry = \"../m.doom\"\n",
            "[package]\nname = \"p\"\nversion = \"1\"\nentry = \"/m.doom\"\n",
            "[package]\nname = \"p\"\nversion = \"1\"\nentry = \"m.txt\"\n",
            "[package]\nname = \"p\"\nversion = \"1\"\nentry = 'src\\m.doom'\n",
            "[package]\nname = \"p\"\nversion = \"1\"\nentry = \"\\u001b[2J.doom\"\n",
            "[package]\n\"\\u001b[2J\u{202e}\" = 1\n",
            "[grants.module.\"\\u001b\"]\n",
        ] {
            let msg = parse(bad, NAME).unwrap_err().msg;
            assert!(msg.bytes().all(|b| (b' '..=b'~').contains(&b)), "{msg:?}");
        }
    }
}
