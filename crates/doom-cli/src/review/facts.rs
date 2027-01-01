//! What a program may do, from its source or from an artifact.

use super::claims::{Claims, Owner, Written};
use super::code::{authors, Code, Name, Reach, Reader};
use super::tools::{self, Share, Tool};
use super::{data, Refused};
use crate::doomfile::{self, Doomfile};
use crate::finding::Finding;
use crate::package::{self, Package, Sources};
use crate::shown::Shown;
use crate::{
    approval, compile, confined, dependencies, deploy, deployfile, is_source, keys, ruled, Extent, Sealed,
};
use doom_check::{called, Found, Kind};
use doom_code::accounts::{self, Accounts};
use doom_code::job::When;
use doom_code::route::{Access, Live};
use doom_code::{hex, Builtin, Cap, Instr, Manifest, Program};
use doom_judge::{judge, Judged, Trust};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// A line of a source file, if there is a source.
pub(crate) type Place = Option<(PathBuf, u32)>;

#[derive(Default)]
pub(crate) struct Facts {
    pub name: String,
    pub version: Option<String>,
    pub artifact: bool,
    pub pages: Vec<Page>,
    pub login: Option<Login>,
    pub jobs: Vec<Job>,
    /// What AI agents may call, and where.
    pub tools: Vec<Tool>,
    pub agents_at: Option<String>,
    /// Where something about a person may go to an AI model.
    pub shares: Vec<Share>,
    pub modules: Vec<Module>,
    /// What each function does, and where it begins.
    pub code: BTreeMap<Name, Code>,
    pub lines: BTreeMap<Name, Place>,
    /// Functions that the compiler made for no other one, if there is a source.
    pub made: BTreeSet<Name>,
    /// The parameters of each function, if there is a source.
    pub takes: BTreeMap<Name, Vec<String>>,
    /// What `main` can set off.
    pub main: Reach,
    /// The digest of the text of each module.
    pub sources: BTreeMap<String, String>,
    /// Every `expect`: where the author vouches for text from outside.
    pub accepted: Vec<Accepted>,
    pub promises: Vec<Promise>,
    /// Every contract as it is written, if there is a source.
    pub written: Option<Claims>,
    /// Every struct, with its module, if there is a source.
    pub structs: BTreeSet<Name>,
    pub migrations: Vec<data::Change>,
    pub tables: data::Tables,
    /// What somebody else wrote, by name.
    pub dependencies: BTreeMap<String, Dependency>,
    /// The Doomfile, if this is a package.
    pub rules: Option<Rules>,
    /// The Deployfile, if this is a server and no program.
    pub server: Option<Server>,
}

/// What a Deployfile decides about every program.
pub(crate) struct Server {
    /// As in an approval, so that keys count by what they are.
    pub rules: Value,
    pub grants: Manifest,
    pub shown: Vec<String>,
    /// The id of the key that approved it.
    pub approved: Option<String>,
}

pub(crate) struct Page {
    pub method: &'static str,
    pub path: String,
    pub access: Who,
    pub shared: bool,
    /// Whether it takes a form with files.
    pub upload: bool,
    pub aside: bool,
    /// Seconds since the last password after which it is asked for again.
    pub fresh: Option<u32>,
    pub live: Live,
    pub handler: String,
    pub reach: Reach,
    pub place: Place,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Who {
    Public,
    Login,
    /// The function that decides, and a digest of its code and of all that it calls.
    Guard(String, String),
}

pub(crate) struct Login {
    pub path: String,
    pub keeper: Keeper,
    pub page: String,
}

/// Who keeps the accounts.
pub(crate) enum Keeper {
    /// The function that finds one, and a digest of its code and of all that it calls.
    Program(String, String),
    Runtime(Accounts),
}

/// What a server does by itself.
pub(crate) struct Job {
    pub when: When,
    pub handler: String,
    pub reach: Reach,
    pub place: Place,
}

pub(crate) struct Module {
    pub name: String,
    /// The dependency that it belongs to.
    pub held: Option<String>,
    pub needs: Manifest,
    pub place: BTreeMap<Cap, Place>,
    pub uses: Vec<Use>,
}

pub(crate) struct Use {
    pub cap: Cap,
    pub call: &'static str,
    pub function: String,
    pub place: Place,
    /// The line of the source.
    pub text: Option<String>,
}

pub(crate) struct Accepted {
    pub module: String,
    pub function: String,
    pub pattern: String,
    pub place: Place,
}

#[derive(Clone)]
pub(crate) struct Promise {
    pub module: String,
    pub function: String,
    pub kind: String,
    pub what: Option<String>,
    pub proved: bool,
    pub place: Place,
}

#[derive(PartialEq, Eq)]
pub(crate) struct Dependency {
    /// The digest of each module.
    pub modules: BTreeMap<String, String>,
    pub grants: Option<Manifest>,
}

/// What the Doomfile allows and asks for.
pub(crate) struct Rules {
    pub grants: Manifest,
    pub modules: BTreeMap<String, Manifest>,
    pub fuel: Option<u64>,
    /// Requests that a server answers at the same time.
    pub workers: Option<u8>,
    pub signed: bool,
    /// The files with the keys, and the key in each if it could be read.
    pub keys: BTreeMap<String, Option<String>>,
    pub approved: bool,
    /// The id of the key that approved the rules, if it is known.
    pub approver: Option<String>,
}

fn wrong(msg: impl Into<String>) -> Refused {
    Refused::Found(vec![Finding::error(msg)])
}

/// The facts about a folder with a package, a source file, an artifact or a package for a server. Without a
/// path, those about the package here.
pub(crate) fn gather(path: Option<&Path>) -> Result<Facts, Refused> {
    let path = path.unwrap_or(Path::new("."));
    if deploy::has_extension(path, deploy::PACKAGE) {
        let (rules, files) = deploy::contents(path).map_err(|why| match why {
            deploy::Stop::Found(found) => Refused::Found(found),
            deploy::Stop::Refused(code, msg) => Refused::Judged(code.into(), msg),
        })?;
        return source(&rules.entry.clone(), Some(&rules), Sources::Given(&files), false);
    }
    let named = path.file_name().is_some_and(|n| n == deployfile::NAME);
    if named || path.is_dir() && !path.join(doomfile::NAME).exists() && path.join(deployfile::NAME).exists() {
        let own = if named { path.parent().filter(|p| !p.as_os_str().is_empty()) } else { Some(path) };
        return within(own.unwrap_or(Path::new(".")), server);
    }
    if path.is_dir() {
        return inside(path, None);
    }
    if is_source(path) {
        let own = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let own = own.canonicalize().map_err(|e| wrong(format!("cannot read {}: {e}", path.shown())))?;
        let above = own.ancestors().take_while(|d| confined::allows(d));
        let package = above.into_iter().find(|d| d.join(doomfile::NAME).is_file()).unwrap_or(&own);
        let name = path.file_name().unwrap_or_default();
        let relative = own.strip_prefix(package).unwrap_or(Path::new("")).join(name);
        return inside(package, Some(&relative));
    }
    artifact(path)
}

/// The rules of a package are those of the current directory, so this goes there for a while.
fn within(dir: &Path, work: impl FnOnce() -> Result<Facts, Refused>) -> Result<Facts, Refused> {
    let cannot = |e: std::io::Error| wrong(format!("cannot look into {}: {e}", dir.shown()));
    let here = std::env::current_dir().map_err(cannot)?;
    std::env::set_current_dir(dir).map_err(cannot)?;
    let found = work();
    std::env::set_current_dir(here).map_err(cannot)?;
    found
}

fn inside(dir: &Path, entry: Option<&Path>) -> Result<Facts, Refused> {
    within(dir, || {
        let rules = ruled(&[], None).map_err(Refused::Found)?;
        let entry = entry.map(PathBuf::from).or(rules.as_ref().map(|r| r.entry.clone()));
        let entry = entry.ok_or_else(|| {
            wrong(format!(
                "there is no {} in {}; name a source file or an artifact",
                doomfile::NAME,
                dir.shown()
            ))
        })?;
        let mut facts = source(&entry, rules.as_ref(), Sources::Disk, false)?;
        if let Some((of, rules)) = facts.rules.as_mut().zip(rules.as_ref()) {
            let read = |k: &PathBuf| keys::public(k).ok().map(|k| hex(&k.bytes()));
            of.keys = rules.keys.iter().map(|k| (k.display().to_string(), read(k))).collect();
            of.approver = approver(approval::Of::Package, &|| rules.rules())?;
            of.approved = of.approver.is_some();
        }
        Ok(facts)
    })
}

/// Who approved the rules here, if anybody did.
fn approver(of: approval::Of, rules: &dyn Fn() -> Result<Value, String>) -> Result<Option<String>, Refused> {
    of.check(Some(rules), None).map_err(wrong)
}

/// The Deployfile of the current directory.
fn server() -> Result<Facts, Refused> {
    let at = |p: doomfile::Problem| Finding::new(Path::new(deployfile::NAME), p.line, "B001", &p.msg);
    let found = deployfile::here().map_err(|p| Refused::Found(vec![at(p)]))?;
    let file = found.ok_or_else(|| wrong(format!("there is no {} here", deployfile::NAME)))?;
    let server = Server {
        rules: file.rules().map_err(wrong)?,
        grants: file.ceiling.grants().clone(),
        shown: file.described().map_err(wrong)?,
        approved: approver(approval::Of::Server, &|| file.rules())?,
    };
    Ok(Facts { name: deployfile::NAME.into(), server: Some(server), ..Facts::default() })
}

fn source(entry: &Path, rules: Option<&Doomfile>, from: Sources, approved: bool) -> Result<Facts, Refused> {
    let package = package::load(entry, rules, from).map_err(Refused::Found)?;
    let Sealed { judged, contracts, statements, .. } =
        compile(&package, rules, Extent::Whole(None), None, &[]).map_err(Refused::Found)?;
    let mut facts = common(&judged);
    if let Some(rules) = rules {
        facts.version = Some(rules.version.clone());
        facts.name.clone_from(&rules.name);
        facts.rules = Some(Rules {
            grants: rules.grants().clone(),
            modules: rules.ceilings(),
            fuel: rules.fuel,
            workers: rules.workers,
            signed: rules.require_signature,
            keys: rules.keys.iter().map(|k| (k.display().to_string(), None)).collect(),
            approved,
            approver: None,
        });
        facts.dependencies = rules
            .dependencies
            .iter()
            .map(|d| {
                let dependency = Dependency { modules: d.modules.clone(), grants: Some(d.grants.clone()) };
                (d.name.clone(), dependency)
            })
            .collect();
    }
    let lines = &judged.program().lines.functions;
    let made = judged.program().functions.iter().zip(lines).filter(|(_, of)| of.inner);
    facts.made = made.map(|(f, _)| super::code::name_of(judged.program(), f)).collect();
    placed(&mut facts, &package, rules);
    let entry = package.modules.first().zip(package.files.first());
    facts.migrations = data::changes(&judged.program().migrations, |name| {
        entry.and_then(|(m, f)| Some((f.path.clone(), m.migrations.iter().find(|m| m.name == name)?.line)))
    });
    facts.tables = data::tables(&statements, &judged.program().migrations);
    let at = |module: usize, line: u32| package.files.get(module).map(|f| (f.path.clone(), line));
    let named = |module: usize| package.modules.get(module).map(|m| m.name.clone()).unwrap_or_default();
    facts.promises = contracts
        .iter()
        .map(|p| Promise {
            module: named(p.module),
            function: p.function.clone(),
            kind: p.kind.name().into(),
            what: Some(p.what.clone()),
            proved: p.found == Found::Proved,
            place: at(p.module, p.line),
        })
        .collect();
    let reader = Reader::new(judged.program());
    let mut written = Claims::new();
    for c in doom_check::claimed(&package.modules) {
        let name = if c.kind == Kind::Keeps { c.owner } else { format!("{}()", c.owner) };
        let calls = c.calls.into_iter().map(|(module, f)| {
            let digest = reader.named(&(named(module), f.clone()));
            (format!("{f}()"), digest)
        });
        let calls = calls.collect();
        let one = Written { what: c.what, text: c.text, parts: c.parts, calls, place: at(c.module, c.line) };
        written.entry(Owner { module: named(c.module), name, kind: c.kind }).or_default().push(one);
    }
    facts.written = Some(written);
    let structs =
        package.modules.iter().flat_map(|m| m.structs.iter().map(|s| (m.name.clone(), s.name.clone())));
    facts.structs = structs.collect();
    Ok(facts)
}

/// A type as it is written.
fn spelled(ty: &doom_syntax::TypeExpr) -> String {
    match &ty.arg {
        Some(arg) => format!("{}[{}]", ty.name, spelled(arg)),
        None => ty.name.clone(),
    }
}

/// Adds the lines and texts of the source to what the program does.
fn placed(facts: &mut Facts, package: &Package, rules: Option<&Doomfile>) {
    let entry = package.modules.first().zip(package.files.first());
    for page in &mut facts.pages {
        let method = |m: &str| m == page.method;
        let written = |r: &&doom_syntax::Route| method(&r.method) && r.path.written() == page.path;
        page.place = entry.and_then(|(m, f)| Some((f.path.clone(), m.routes.iter().find(written)?.line)));
    }
    for job in &mut facts.jobs {
        let time = |j: &doom_syntax::Job| if j.daily { When::daily(&j.time) } else { When::every(&j.time) };
        job.place = entry.and_then(|(m, f)| {
            // With several modules, each name has its module before it.
            let runs = |h: &str| job.handler == h || job.handler == format!("{}.{h}", m.name);
            let written = m.jobs.iter().find(|j| time(j) == Ok(job.when) && runs(&j.handler));
            Some((f.path.clone(), written?.line))
        });
    }
    for tool in &mut facts.tools {
        let line = |m: &doom_syntax::Module| Some(m.tools.iter().find(|t| t.name == tool.name)?.line);
        tool.place = entry.and_then(|(m, f)| Some((f.path.clone(), line(m)?)));
    }
    facts.shares.clear();
    for (m, f) in package.modules.iter().zip(&package.files) {
        let shared = called(&f.text).into_iter().filter(|c| c.builtin == Builtin::PersonalShare);
        facts.shares.extend(shared.map(|c| Share {
            module: m.name.clone(),
            function: c.function,
            place: Some((f.path.clone(), c.line)),
        }));
    }
    let files: HashMap<&str, (&doom_syntax::Module, &package::File)> =
        package.modules.iter().zip(&package.files).map(|(m, f)| (m.name.as_str(), (m, f))).collect();
    let own = |f: &package::File| dependencies::digest(&f.text);
    facts.sources = files.iter().map(|(name, (_, file))| (name.to_string(), own(file))).collect();
    for (module, file) in files.values() {
        let place = |f: &doom_syntax::Function| Some((file.path.clone(), f.line));
        let lines = module.functions.iter().map(|f| ((module.name.clone(), f.name.clone()), place(f)));
        facts.lines.extend(lines);
        let takes = |f: &doom_syntax::Function| {
            f.params.iter().map(|p| format!("{}: {}", p.name, spelled(&p.ty))).collect::<Vec<_>>()
        };
        let takes = module.functions.iter().map(|f| ((module.name.clone(), f.name.clone()), takes(f)));
        facts.takes.extend(takes);
    }
    for module in &mut facts.modules {
        module.held = rules.and_then(|r| r.dependencies.holder(&module.name)).map(|d| d.name.clone());
        let Some((parsed, file)) = files.get(module.name.as_str()) else { continue };
        for need in &parsed.needs {
            if let Some(cap) = Cap::from_name(&need.cap) {
                module.place.entry(cap).or_insert(Some((file.path.clone(), need.line)));
            }
        }
        let lines: Vec<&str> = file.text.lines().collect();
        module.uses.clear();
        for call in called(&file.text) {
            for cap in module.needs.keys().filter(|cap| call.builtin.uses(**cap)) {
                module.uses.push(Use {
                    cap: *cap,
                    call: call.builtin.source_name(),
                    function: call.function.clone(),
                    place: Some((file.path.clone(), call.line)),
                    text: written(&lines, call.line),
                });
            }
        }
    }
    // The lines with an `expect`, by function.
    let mut vouched: HashMap<(&str, String), Vec<(&str, u32)>> = HashMap::new();
    for (name, (_, file)) in &files {
        let lines: Vec<&str> = file.text.lines().collect();
        for c in called(&file.text).into_iter().filter(|c| c.builtin == Builtin::Expect) {
            let text = lines.get(c.line.saturating_sub(1) as usize).copied().unwrap_or_default();
            vouched.entry((*name, c.function)).or_default().push((text, c.line));
        }
    }
    for a in &mut facts.accepted {
        let Some((_, file)) = files.get(a.module.as_str()) else { continue };
        let Some(lines) = vouched.get(&(a.module.as_str(), a.function.clone())) else { continue };
        // The pattern can be written with escapes, and then it is one of these.
        let found = lines.iter().find(|(text, _)| text.contains(&a.pattern)).or(lines.first());
        a.place = found.map(|(_, line)| (file.path.clone(), *line));
    }
}

/// A line of the source. If a long text begins in it, all of that text on one line, because the text says what
/// the call does.
fn written(lines: &[&str], line: u32) -> Option<String> {
    /// Characters that are shown of a long text.
    const MOST: usize = 300;
    let mut rest = lines.iter().skip(line.saturating_sub(1) as usize).map(|l| l.trim());
    let first = rest.next()?;
    if !first.ends_with("\"\"\"") {
        return Some(first.into());
    }
    let mut out = first.to_string();
    for line in rest {
        if out.chars().count() > MOST {
            return Some(out.chars().take(MOST).chain("...".chars()).collect());
        }
        let gap = if line.starts_with("\"\"\"") || out.ends_with("\"\"\"") { "" } else { " " };
        out = format!("{out}{gap}{line}");
        if line.starts_with("\"\"\"") {
            break;
        }
    }
    Some(out)
}

fn artifact(path: &Path) -> Result<Facts, Refused> {
    let refused = |code: &str, msg: String| Refused::Judged(code.into(), msg);
    if !deploy::has_extension(path, "doomed") {
        let what = "a folder with a Doomfile, a .doom file, a .doomed artifact or a .doompack";
        return Err(wrong(format!("{} is not something to review; give {what}", path.shown())));
    }
    let bytes = crate::read_up_to(path, doom_judge::MAX_ARTIFACT)
        .map_err(|e| refused("J001", format!("cannot read {}: {e}", path.shown())))?
        .ok_or_else(|| refused("J001", "artifact is too large".into()))?;
    let trust = Trust { build_key: None, keys: &[], require_signature: false };
    let judged = judge(&bytes, trust).map_err(|r| refused(r.code, r.msg))?;
    let mut facts = common(&judged);
    facts.artifact = true;
    let (verdict, program) = (judged.verdict(), judged.program());
    let package = &verdict["package"];
    facts.version = package["version"].as_str().map(String::from);
    if let Some(name) = package["name"].as_str() {
        facts.name = name.into();
    }
    let sources: HashMap<&str, &str> = verdict["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| Some((s["module"].as_str()?, s["source_sha256"].as_str()?)))
        .collect();
    for (module, held) in package["dependencies"].as_object().into_iter().flatten() {
        let Some(held) = held.as_str() else { continue };
        let empty = || Dependency { modules: BTreeMap::new(), grants: None };
        let digest = sources.get(module.as_str()).copied().unwrap_or_default().to_string();
        facts.dependencies.entry(held.into()).or_insert_with(empty).modules.insert(module.clone(), digest);
        for m in facts.modules.iter_mut().filter(|m| m.name == *module) {
            m.held = Some(held.into());
        }
    }
    facts.promises = verdict["contracts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| Promise {
            module: module_of(c, program),
            function: c["function"].as_str().unwrap_or_default().into(),
            kind: c["kind"].as_str().unwrap_or_default().into(),
            what: None,
            proved: c["proved"] == true,
            place: None,
        })
        .collect();
    // A contract that the verdict does not tell of is in the bytecode all the same.
    for ((module, function), code) in &facts.code {
        for kind in ["requires", "ensures"] {
            // The bytecode does not say which kind a check is that is no 'requires'.
            let same = |p: &&Promise| {
                (&p.module, &p.function, p.kind != "requires") == (module, function, kind != "requires")
            };
            let told = facts.promises.iter().filter(same).count();
            let there = code.promises.iter().filter(|(k, _)| *k == kind).count();
            let there = if kind == "ensures" { there + code.checks } else { there };
            let untold = Promise {
                module: module.clone(),
                function: function.clone(),
                kind: kind.into(),
                what: None,
                proved: false,
                place: None,
            };
            facts.promises.extend(std::iter::repeat_n(untold, there.saturating_sub(told)));
        }
    }
    facts.sources = sources.into_iter().map(|(m, d)| (m.to_string(), d.to_string())).collect();
    if let (true, Some(digest)) = (facts.sources.is_empty(), verdict["source_sha256"].as_str()) {
        facts.sources.extend(program.modules.first().map(|m| (m.name.clone(), digest.to_string())));
    }
    Ok(facts)
}

fn module_of(entry: &Value, program: &Program) -> String {
    let only = || program.modules.first().map(|m| m.name.clone()).unwrap_or_default();
    entry["module"].as_str().map_or_else(only, String::from)
}

/// What the bytecode shows.
fn common(judged: &Judged) -> Facts {
    let program = judged.program();
    let function = |i: usize| program.functions.get(i).map(|f| program.shown(f)).unwrap_or_default();
    let reader = Reader::new(program);
    let code = reader.codes();
    let reach = |f: usize| reader.reach(f, &code);
    let who = |access| match access {
        Access::Public => Who::Public,
        Access::Login => Who::Login,
        Access::Guard(by) => Who::Guard(function(by), reader.whole(by)),
    };
    let tools = program.toolbox.iter().flat_map(|b| &b.tools).map(|t| Tool {
        name: t.name.clone(),
        access: who(t.access),
        shared: t.shared,
        reads: t.reads,
        aside: t.aside,
        about: told(t),
        takes: arguments(t),
        handler: function(t.handler),
        reach: reach(t.handler),
        place: None,
    });
    let pages = program.routes.iter().map(|r| Page {
        method: r.method.name(),
        path: r.path.to_string(),
        access: who(r.access),
        shared: r.shared,
        upload: r.upload,
        aside: r.aside,
        fresh: r.fresh,
        live: r.live,
        handler: function(r.handler),
        reach: reach(r.handler),
        place: None,
    });
    let modules = program.modules.iter().enumerate().map(|(at, m)| Module {
        name: m.name.clone(),
        held: None,
        needs: m.manifest.clone(),
        place: BTreeMap::new(),
        uses: uses(program, at, &m.manifest),
    });
    let jobs = program.jobs.iter().map(|j| Job {
        when: j.when,
        handler: function(j.handler),
        reach: reach(j.handler),
        place: None,
    });
    let modules: Vec<Module> = modules.collect();
    let main = program.main().map(reach).unwrap_or_default();
    let pages: Vec<Page> = pages.collect();
    let tools: Vec<Tool> = tools.collect();
    let jobs: Vec<Job> = jobs.collect();
    // From here on, a part that the compiler made belongs to the function that it was made for.
    let code = reader.joined(code);
    let accepted = code.iter().flat_map(|((module, function), code)| {
        code.accepted.iter().map(|(pattern, _)| Accepted {
            module: module.clone(),
            function: function.clone(),
            pattern: pattern.clone(),
            place: None,
        })
    });
    Facts {
        name: program.modules.get(program.entry).map(|m| m.name.clone()).unwrap_or_default(),
        pages,
        tools,
        agents_at: program.toolbox.as_ref().map(|b| b.path.to_string()),
        shares: tools::shares(program),
        login: program.login.as_ref().map(|l| Login {
            path: l.path.to_string(),
            keeper: match &l.keeper {
                accounts::Keeper::Program(by) => Keeper::Program(function(*by), reader.whole(*by)),
                accounts::Keeper::Runtime(accounts) => Keeper::Runtime(accounts.clone()),
            },
            page: function(l.page),
        }),
        jobs,
        modules,
        accepted: accepted.collect(),
        migrations: data::changes(&program.migrations, |_| None),
        tables: data::tables(&[], &program.migrations),
        main,
        code,
        ..Facts::default()
    }
}

/// What a tool says about itself and all that it takes: the place, and the text. Agents act on this.
fn told(t: &doom_code::tool::Tool) -> Vec<(String, String)> {
    let mut out = vec![(String::new(), t.about.clone())];
    for (at, about) in t.takes.about.iter().enumerate() {
        let of = if at == 0 { String::new() } else { format!("{}.", about.name) };
        if at != 0 {
            out.push((about.name.clone(), about.text.clone()));
        }
        let names = t.takes.shape.structs.get(at).into_iter().flatten().map(|(name, _)| name);
        out.extend(names.zip(&about.fields).map(|(name, text)| (format!("{of}{name}"), text.clone())));
    }
    out.retain(|(_, text)| !text.is_empty());
    out
}

/// The arguments of a tool, such as `customer: Str, lines: List[Line]`.
fn arguments(t: &doom_code::tool::Tool) -> String {
    let fields = t.takes.shape.structs.first().into_iter().flatten();
    let shown = |ty: &doom_code::shape::Type| {
        let text = ty.to_string();
        // A struct is a number there.
        match doom_code::described::held(ty).and_then(|at| Some((at + 1, t.takes.about.get(at)?))) {
            Some((number, about)) => text.replace(&number.to_string(), &about.name),
            None => text,
        }
    };
    fields.map(|(name, ty)| format!("{name}: {}", shown(ty))).collect::<Vec<_>>().join(", ")
}

/// The functions of a module that use what it declares.
fn uses(program: &Program, module: usize, needs: &Manifest) -> Vec<Use> {
    let mut found = BTreeSet::new();
    let authors = authors(program);
    for (at, f) in program.functions.iter().enumerate().filter(|(_, f)| f.module == module) {
        let author = authors.get(at).and_then(|at| program.functions.get(*at)).unwrap_or(f);
        for b in f.code.iter().filter_map(|i| if let Instr::CallB(b) = i { Some(b) } else { None }) {
            for cap in needs.keys().filter(|cap| b.uses(**cap)) {
                found.insert((*cap, author.name.clone(), b.source_name()));
            }
        }
    }
    let one = |(cap, function, call)| Use { cap, call, function, place: None, text: None };
    found.into_iter().map(one).collect()
}
