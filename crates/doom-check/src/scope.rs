//! The modules of a package and what each name means in each of them (SPEC.md section 12).

use crate::advice::{self, Advice};
use crate::Report;
use doom_code::accounts::FRAMES;
use doom_code::Builtin;
use doom_syntax::{Enum, Function, Module, Param, Struct, TypeExpr, Variant};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::OnceLock;

/// Position of `Response` among the structs of every package.
pub(crate) const RESPONSE: usize = 0;
/// Position of `Request`.
pub(crate) const REQUEST: usize = 1;
/// Position of `Time`.
pub(crate) const TIME: usize = 2;

/// Which page of the accounts a form of Doom is for. No module can be called `account`, so nobody has a type of this
/// name.
pub(crate) const ACCOUNT_PAGE: &str = "account.Page";
/// Its position among the enums of every package.
pub(crate) const PAGES: usize = 0;

/// The enum behind [`ACCOUNT_PAGE`].
pub(crate) fn account_page() -> &'static Enum {
    static MADE: OnceLock<Enum> = OnceLock::new();
    MADE.get_or_init(|| Enum {
        name: "Page".into(),
        public: true,
        variants: FRAMES
            .iter()
            .map(|(name, _)| Variant { name: (*name).into(), values: Vec::new(), line: 0 })
            .collect(),
        line: 0,
    })
}

/// The structs that every module can use without an import.
pub(crate) fn prelude() -> Vec<Struct> {
    let plain = |name: &str, arg| TypeExpr { name: name.into(), arg, line: 0 };
    let ty = |name: &str| match name {
        "Map[Str]" => plain("Map", Some(Box::new(plain("Str", None)))),
        name => plain(name, None),
    };
    let field = |(name, t): (&str, &str)| Param { name: name.into(), ty: ty(t), doc: String::new() };
    let made = |name: &str, fields: &[(&str, &str)]| Struct {
        name: name.into(),
        public: true,
        fields: fields.iter().copied().map(field).collect(),
        keeps: Vec::new(),
        doc: String::new(),
        line: 0,
    };
    let map = "Map[Str]";
    vec![
        made("Response", &[("status", "Int"), ("body", "Str")]),
        // The runtime builds a request with its fields in this order.
        made(
            "Request",
            &[
                ("method", "Str"),
                ("path", map),
                ("query", map),
                ("form", map),
                ("headers", map),
                ("body", "Str"),
            ],
        ),
        // So does it with the parts of a moment.
        made(
            "Time",
            &["year", "month", "day", "hour", "minute", "second", "weekday"].map(|name| (name, "Int")),
        ),
    ]
}

const BUILT_IN_TYPES: [&str; 12] =
    ["Int", "Bool", "Str", "Id", "Html", "Json", "Answer", "Upload", "Unit", "List", "Map", "Option"];

/// For each module, the others whose public names it passes on with `pub import`, directly or through one of
/// these.
pub fn passed_on(modules: &[Module]) -> Vec<Vec<usize>> {
    let mut places: HashMap<&str, usize> = HashMap::new();
    if modules.iter().any(|m| m.imports.iter().any(|i| i.public)) {
        for (at, m) in modules.iter().enumerate() {
            places.entry(&m.name).or_insert(at);
        }
    }
    let direct = |at: usize| {
        let imports = modules.get(at).into_iter().flat_map(|m| &m.imports).filter(|i| i.public);
        imports.filter_map(|i| places.get(i.name.as_str()).copied())
    };
    let from = |at: usize| {
        let mut found: Vec<usize> = Vec::new();
        let mut seen = HashSet::from([at]);
        let mut waiting: VecDeque<usize> = direct(at).collect();
        while let Some(next) = waiting.pop_front() {
            if seen.insert(next) {
                found.push(next);
                waiting.extend(direct(next));
            }
        }
        found
    };
    (0..modules.len()).map(from).collect()
}

/// Every function and struct of the package has one position, whichever module it is in.
pub(crate) struct Scope<'a> {
    pub modules: &'a [Module],
    /// Each with the module it belongs to.
    pub functions: Vec<(usize, &'a Function)>,
    pub structs: Vec<(usize, &'a Struct)>,
    pub enums: Vec<(usize, &'a Enum)>,
    /// How many of the structs, at the start, are built in.
    pub built_in: usize,
    names: Vec<Names<'a>>,
    advice: Advice,
}

#[derive(Default)]
struct Names<'a> {
    imports: HashMap<&'a str, usize>,
    functions: HashMap<&'a str, usize>,
    structs: HashMap<&'a str, usize>,
    enums: HashMap<&'a str, usize>,
    consts: HashSet<&'a str>,
    /// The modules whose public names this one passes on.
    passed: Vec<usize>,
}

/// What the name of a type stands for: its position among those of its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Named {
    Struct(usize),
    Enum(usize),
}

impl<'a> Scope<'a> {
    /// The first module is the entry.
    pub fn new(modules: &'a [Module], prelude: &'a [Struct], report: &mut Report) -> Self {
        let mut scope = Scope {
            modules,
            functions: Vec::new(),
            structs: prelude.iter().map(|s| (0, s)).collect(),
            enums: vec![(0, account_page())],
            built_in: prelude.len(),
            names: Vec::new(),
            advice: Advice::default(),
        };
        let passed = passed_on(modules);
        for ((at, module), passed) in modules.iter().enumerate().zip(passed) {
            report.module = at;
            let imports = scope.imports(module, report);
            let functions = scope.declare_functions(at, module, report);
            let structs = scope.declare_structs(at, module, report);
            let enums = scope.declare_enums(at, module, &imports, &structs, report);
            let consts = module.consts.iter().map(|c| c.name.as_str()).collect();
            scope.passes(at, module, &passed, report);
            scope.names.push(Names { imports, functions, structs, enums, consts, passed });
        }
        report.module = 0;
        let main = scope.names.first().and_then(|n| n.functions.get("main"));
        match main.and_then(|i| scope.functions.get(*i)) {
            None => {
                let msg =
                    "no 'main' function; a program begins with fn main() { }, and a module of a package \
                           is checked with its package: doom check, without a name";
                report.error(1, "B004", msg);
            }
            Some((_, f)) if !f.params.is_empty() => report.error(
                f.line,
                "B004",
                "'main' takes no parameters; read what it is given with input(\"name\")",
            ),
            Some((_, f)) if f.result.as_ref().is_some_and(|r| r.name != "Unit") => {
                report.error(f.line, "B004", "'main' returns nothing");
            }
            Some(_) => {}
        }
        scope.refuse_cycles(report);
        scope
    }

    fn imports(&self, module: &'a Module, report: &mut Report) -> HashMap<&'a str, usize> {
        let mut imports = HashMap::new();
        for import in &module.imports {
            let name = import.name.as_str();
            let group = |b: &Builtin| b.name().split_once('.').is_some_and(|(group, _)| group == name);
            let mut found = self.modules.iter().enumerate().filter(|(_, m)| m.name == name);
            match (found.next(), found.next()) {
                _ if Builtin::ALL.iter().any(group) => {
                    let msg = format!("'{name}' is the name of a group of built-ins; rename the module");
                    report.error(import.line, "B005", msg);
                }
                (None, _) => {
                    let msg = format!(
                        "there is no module '{name}'; it would be '{name}.doom' beside the entry file"
                    );
                    report.error(import.line, "B001", msg);
                }
                (Some(_), Some(_)) => {
                    let msg = format!("two modules of this package are named '{name}'");
                    report.error(import.line, "B005", msg);
                }
                (Some((at, _)), None) => {
                    if imports.insert(name, at).is_some() {
                        report.error(import.line, "B005", format!("'{name}' is imported twice"));
                    }
                }
            }
        }
        imports
    }

    /// Every name that a module offers has to mean one thing, whether it is its own or passed on.
    fn passes(&self, at: usize, module: &'a Module, passed: &[usize], report: &mut Report) {
        let Some(import) = module.imports.iter().find(|i| i.public) else { return };
        let names = |m: &'a Module, all: bool| {
            let functions = m.functions.iter().map(|f| (f.public, f.name.as_str()));
            let types = m.structs.iter().map(|s| (s.public, s.name.as_str()));
            let enums = m.enums.iter().map(|e| (e.public, e.name.as_str()));
            let consts = m.consts.iter().map(|c| (c.public, c.name.as_str()));
            let found = functions.chain(types).chain(enums).chain(consts);
            found.filter(move |(public, _)| all || *public).map(|(_, name)| name)
        };
        let mut seen: HashMap<&str, usize> = names(module, true).map(|name| (name, at)).collect();
        for (from, m) in passed.iter().filter_map(|from| Some((*from, self.modules.get(*from)?))) {
            let line =
                module.imports.iter().find(|i| i.public && i.name == m.name).map_or(import.line, |i| i.line);
            for name in names(m, false) {
                let other = *seen.entry(name).or_insert(from);
                let Some(other) = self.modules.get(other).filter(|_| other != from) else { continue };
                let msg = format!(
                    "'{}.{name}' would mean two things, because '{}' and '{}' both have a '{name}'; rename one of them",
                    module.name, other.name, m.name
                );
                report.error(line, "B005", msg);
            }
        }
    }

    fn declare_functions(
        &mut self,
        at: usize,
        module: &'a Module,
        report: &mut Report,
    ) -> HashMap<&'a str, usize> {
        let mut names = HashMap::new();
        for f in &module.functions {
            if Builtin::from_source(&f.name).is_some() {
                report.error(f.line, "B005", format!("'{}' is a built-in and cannot be redefined", f.name));
            }
            if names.contains_key(f.name.as_str()) {
                report.error(f.line, "B005", format!("duplicate function '{}'", f.name));
            } else {
                names.insert(f.name.as_str(), self.functions.len());
            }
            let mut seen = BTreeSet::new();
            for p in f.params.iter().map(|p| &p.name).filter(|p| !seen.insert(p.as_str())) {
                report.error(f.line, "B005", format!("duplicate parameter '{p}'"));
            }
            self.functions.push((at, f));
        }
        names
    }

    fn declare_structs(
        &mut self,
        at: usize,
        module: &'a Module,
        report: &mut Report,
    ) -> HashMap<&'a str, usize> {
        let mut names = HashMap::new();
        for s in &module.structs {
            if BUILT_IN_TYPES.contains(&s.name.as_str()) || self.prelude(&s.name).is_some() {
                report.error(s.line, "B005", format!("'{}' is a built-in type", s.name));
            } else if names.contains_key(s.name.as_str()) {
                report.error(s.line, "B005", format!("duplicate struct '{}'", s.name));
            } else {
                names.insert(s.name.as_str(), self.structs.len());
            }
            self.structs.push((at, s));
        }
        names
    }

    fn declare_enums(
        &mut self,
        at: usize,
        module: &'a Module,
        imports: &HashMap<&'a str, usize>,
        structs: &HashMap<&'a str, usize>,
        report: &mut Report,
    ) -> HashMap<&'a str, usize> {
        let mut names = HashMap::new();
        for e in &module.enums {
            let name = e.name.as_str();
            if BUILT_IN_TYPES.contains(&name) || self.prelude(name).is_some() {
                report.error(e.line, "B005", format!("'{name}' is a built-in type"));
            } else if structs.contains_key(name) || names.contains_key(name) {
                report.error(e.line, "B005", format!("duplicate type '{name}'"));
            } else if imports.contains_key(name) {
                report.error(e.line, "B005", format!("'{name}' is an imported module"));
            } else {
                names.insert(name, self.enums.len());
            }
            let mut seen = BTreeSet::new();
            for v in e.variants.iter().filter(|v| !seen.insert(v.name.as_str())) {
                report.error(v.line, "B005", format!("duplicate variant '{}'", v.name));
            }
            self.enums.push((at, e));
        }
        names
    }

    /// Sets aside modules that import none of the others left, or that none of them imports, until
    /// only cycles remain.
    fn refuse_cycles(&self, report: &mut Report) {
        let mut left: BTreeSet<usize> = (0..self.names.len()).collect();
        let targets = |i: usize| self.names.get(i).into_iter().flat_map(|n| n.imports.values().copied());
        loop {
            let imported: BTreeSet<usize> = left.iter().flat_map(|i| targets(*i)).collect();
            let kept: BTreeSet<usize> = left
                .iter()
                .copied()
                .filter(|i| imported.contains(i) && targets(*i).any(|to| left.contains(&to)))
                .collect();
            if kept.len() == left.len() {
                break;
            }
            left = kept;
        }
        for (i, (module, names)) in self.modules.iter().zip(&self.names).enumerate() {
            for import in module.imports.iter().filter(|_| left.contains(&i)) {
                if names.imports.get(import.name.as_str()).is_some_and(|to| left.contains(to)) {
                    report.module = i;
                    let msg = format!("import of '{}' is part of a cycle of imports", import.name);
                    report.error(import.line, "B001", msg);
                }
            }
        }
    }

    /// What `name` already means in all of module `at`, so that no variable can have it.
    pub fn taken(&self, at: usize, name: &str) -> Option<&'static str> {
        let names = self.names.get(at)?;
        if names.imports.contains_key(name) {
            Some("an imported module")
        } else if names.enums.contains_key(name) {
            Some("an enum")
        } else if names.consts.contains(name) {
            Some("a constant")
        } else {
            None
        }
    }

    /// The function `name` means in module `at`, or why it means none.
    pub fn function(&self, at: usize, name: &str) -> Result<usize, String> {
        self.find_function(at, name).map_err(|why| {
            let own = self.names.get(at).into_iter().flat_map(|n| n.functions.keys().copied());
            why.told("function", name, || self.advice.of(name, || advice::of_function(name, own)))
        })
    }

    /// The same for whoever has no use for the reason.
    pub fn known_function(&self, at: usize, name: &str) -> Option<usize> {
        self.find_function(at, name).ok()
    }

    fn find_function(&self, at: usize, name: &str) -> Result<usize, Missing> {
        let public = |i: usize| self.functions.get(i).is_some_and(|f| f.1.public);
        self.find(at, name, |n| &n.functions, public)
    }

    fn prelude(&self, name: &str) -> Option<usize> {
        self.structs.iter().take(self.built_in).position(|(_, s)| s.name == name)
    }

    /// The struct `name` means in module `at`, or why it means none.
    pub fn structure(&self, at: usize, name: &str) -> Result<usize, String> {
        self.find_structure(at, name).map_err(|why| {
            let own = |n: &Names<'a>| n.structs.keys().chain(n.enums.keys()).copied().collect::<Vec<_>>();
            let own = self.names.get(at).into_iter().flat_map(own);
            why.told("type", name, || self.advice.of(name, || advice::of_type(name, own)))
        })
    }

    pub fn known_structure(&self, at: usize, name: &str) -> Option<usize> {
        self.find_structure(at, name).ok()
    }

    fn find_structure(&self, at: usize, name: &str) -> Result<usize, Missing> {
        let public = |i: usize| self.structs.get(i).is_some_and(|s| s.1.public);
        self.prelude(name).map_or_else(|| self.find(at, name, |n| &n.structs, public), Ok)
    }

    pub fn known_enum(&self, at: usize, name: &str) -> Option<usize> {
        self.find_enum(at, name).ok()
    }

    fn find_enum(&self, at: usize, name: &str) -> Result<usize, Missing> {
        if name == ACCOUNT_PAGE {
            return Ok(PAGES);
        }
        self.find(at, name, |n| &n.enums, |i| self.enums.get(i).is_some_and(|e| e.1.public))
    }

    /// The struct or enum `name` means in module `at`, or why it means none.
    pub fn named(&self, at: usize, name: &str) -> Result<Named, String> {
        match self.find_enum(at, name) {
            Ok(found) => Ok(Named::Enum(found)),
            Err(why @ Missing::Private) => Err(why.told("type", name, String::new)),
            Err(_) => self.structure(at, name).map(Named::Struct),
        }
    }

    /// The module that is written before a name of `owner` in module `at`: itself, or one that passes it on.
    pub fn spelled(&self, at: usize, owner: usize) -> &'a str {
        let imports = self.modules.get(at).into_iter().flat_map(|m| &m.imports);
        let targets = imports.filter_map(|i| self.names.get(at)?.imports.get(i.name.as_str()).copied());
        let mut passing =
            targets.clone().filter(|to| self.names.get(*to).is_some_and(|n| n.passed.contains(&owner)));
        let through = if targets.clone().any(|to| to == owner) { None } else { passing.next() };
        self.modules.get(through.unwrap_or(owner)).map_or("?", |m| m.name.as_str())
    }

    fn find(
        &self,
        at: usize,
        name: &str,
        of: impl for<'n> Fn(&'n Names<'a>) -> &'n HashMap<&'a str, usize>,
        public: impl Fn(usize) -> bool,
    ) -> Result<usize, Missing> {
        let here = self.names.get(at).ok_or(Missing::Here)?;
        let Some((module, name)) = name.split_once('.') else {
            return of(here).get(name).copied().ok_or(Missing::Here);
        };
        let there = here.imports.get(module).and_then(|to| self.names.get(*to)).ok_or(Missing::Module)?;
        match of(there).get(name) {
            Some(i) if public(*i) => Ok(*i),
            Some(_) => Err(Missing::Private),
            None => {
                let passed = there.passed.iter().filter_map(|to| self.names.get(*to));
                let mut found = passed.filter_map(|n| of(n).get(name).copied()).filter(|i| public(*i));
                found.next().ok_or(Missing::There)
            }
        }
    }
}

/// Why a name means nothing.
#[derive(Clone, Copy)]
enum Missing {
    Here,
    /// The module before the dot was not imported.
    Module,
    /// The module has something of this name, and keeps it for itself.
    Private,
    /// The module has nothing of this name.
    There,
}

impl Missing {
    fn told(self, kind: &str, whole: &str, instead: impl FnOnce() -> String) -> String {
        let (module, name) = whole.split_once('.').unwrap_or(("", whole));
        match self {
            Missing::Here => format!("unknown {kind} '{whole}'{}", instead()),
            Missing::Module => match instead() {
                nothing if nothing.is_empty() => {
                    format!("unknown {kind} '{whole}'; no module '{module}' is imported here")
                }
                advice => format!("unknown {kind} '{whole}'{advice}"),
            },
            Missing::Private => {
                format!("'{name}' is private to module '{module}'; only 'pub' names can be used here")
            }
            Missing::There => format!("module '{module}' has no {kind} '{name}'"),
        }
    }
}
