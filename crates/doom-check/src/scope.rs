//! The modules of a package and what each name means in each of them (SPEC.md section 12).

use crate::Report;
use doom_code::Builtin;
use doom_syntax::{Function, Module, Param, Struct, TypeExpr};
use std::collections::{BTreeSet, HashMap};

/// Position of `Response` among the structs of every package.
pub(crate) const RESPONSE: usize = 0;
/// Position of `Request`.
pub(crate) const REQUEST: usize = 1;

/// The structs that every module can use without an import.
pub(crate) fn prelude() -> Vec<Struct> {
    let plain = |name: &str, arg| TypeExpr { name: name.into(), arg, line: 0 };
    let ty = |name: &str| match name {
        "Map[Str]" => plain("Map", Some(Box::new(plain("Str", None)))),
        name => plain(name, None),
    };
    let field = |(name, t): (&str, &str)| Param { name: name.into(), ty: ty(t) };
    let made = |name: &str, fields: &[(&str, &str)]| Struct {
        name: name.into(),
        public: true,
        fields: fields.iter().copied().map(field).collect(),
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
    ]
}

const BUILT_IN_TYPES: [&str; 11] =
    ["Int", "Bool", "Str", "Id", "Html", "Json", "Answer", "Unit", "List", "Map", "Option"];

/// Every function and struct of the package has one position, whichever module it is in.
pub(crate) struct Scope<'a> {
    pub modules: &'a [Module],
    /// Each with the module it belongs to.
    pub functions: Vec<(usize, &'a Function)>,
    pub structs: Vec<(usize, &'a Struct)>,
    /// How many of the structs, at the start, are built in.
    pub built_in: usize,
    names: Vec<Names<'a>>,
}

#[derive(Default)]
struct Names<'a> {
    imports: HashMap<&'a str, usize>,
    functions: HashMap<&'a str, usize>,
    structs: HashMap<&'a str, usize>,
}

impl<'a> Scope<'a> {
    /// The first module is the entry.
    pub fn new(modules: &'a [Module], prelude: &'a [Struct], report: &mut Report) -> Self {
        let mut scope = Scope {
            modules,
            functions: Vec::new(),
            structs: prelude.iter().map(|s| (0, s)).collect(),
            built_in: prelude.len(),
            names: Vec::new(),
        };
        for (at, module) in modules.iter().enumerate() {
            report.module = at;
            let imports = scope.imports(module, report);
            let functions = scope.declare_functions(at, module, report);
            let structs = scope.declare_structs(at, module, report);
            scope.names.push(Names { imports, functions, structs });
        }
        report.module = 0;
        let main = scope.names.first().and_then(|n| n.functions.get("main"));
        match main.and_then(|i| scope.functions.get(*i)) {
            None => report.error(1, "B004", "no 'main' function"),
            Some((_, f)) if !f.params.is_empty() => {
                report.error(f.line, "B004", "'main' takes no parameters")
            }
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

    /// Whether `name` is an imported module in module `at`.
    pub fn is_import(&self, at: usize, name: &str) -> bool {
        self.names.get(at).is_some_and(|n| n.imports.contains_key(name))
    }

    /// The function `name` means in module `at`, or why it means none.
    pub fn function(&self, at: usize, name: &str) -> Result<usize, String> {
        let public = |i: usize| self.functions.get(i).is_some_and(|f| f.1.public);
        self.find(at, name, "function", |n| &n.functions, public)
    }

    fn prelude(&self, name: &str) -> Option<usize> {
        self.structs.iter().take(self.built_in).position(|(_, s)| s.name == name)
    }

    /// The struct `name` means in module `at`, or why it means none.
    pub fn structure(&self, at: usize, name: &str) -> Result<usize, String> {
        if let Some(i) = self.prelude(name) {
            return Ok(i);
        }
        let public = |i: usize| self.structs.get(i).is_some_and(|s| s.1.public);
        self.find(at, name, "type", |n| &n.structs, public)
    }

    fn find(
        &self,
        at: usize,
        name: &str,
        kind: &str,
        of: impl for<'n> Fn(&'n Names<'a>) -> &'n HashMap<&'a str, usize>,
        public: impl Fn(usize) -> bool,
    ) -> Result<usize, String> {
        let unknown = || format!("unknown {kind} '{name}'");
        let here = self.names.get(at).ok_or_else(unknown)?;
        let Some((module, name)) = name.split_once('.') else {
            return of(here).get(name).copied().ok_or_else(unknown);
        };
        let there = here.imports.get(module).and_then(|to| self.names.get(*to));
        let there = there.ok_or_else(|| format!("{}; no module '{module}' is imported here", unknown()))?;
        match of(there).get(name) {
            Some(i) if public(*i) => Ok(*i),
            Some(_) => {
                Err(format!("'{name}' is private to module '{module}'; only 'pub' names can be used here"))
            }
            None => Err(format!("module '{module}' has no {kind} '{name}'")),
        }
    }
}
