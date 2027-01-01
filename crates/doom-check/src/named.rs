//! Puts what a name stands for in its place, before anything else looks at a package: the value of a constant
//! for `LIMIT` and `prices.LIMIT`, and a variant of an enum for `State.Open` and `State.Paid(5)`.
//!
//! So every check sees a constant exactly as if its value were written there. The one exception is stricter:
//! a template of SQL, HTML or an address has to stand where it is used.

use crate::scope::{account_page, passed_on, ACCOUNT_PAGE, PAGES};
use crate::Report;
use doom_code::Builtin;
use doom_syntax::{Const, Enum, Expr, ExprKind, Module, Stmt};
use std::borrow::Cow;
use std::collections::HashMap;

/// The functions that an enum has whose variants hold nothing.
const NAME: &str = "name";
const PARSE: &str = "parse";
const ALL: &str = "all";

/// How many items all `State.all()` and all lists that are constants write together, each time that they are used.
const MOST: usize = 100_000;

/// The position of a variant that was reported already.
const UNKNOWN: usize = usize::MAX;

#[derive(Default)]
struct Names<'a> {
    imports: HashMap<&'a str, usize>,
    consts: HashMap<&'a str, &'a Const>,
    /// Each with its position among the enums of the package.
    enums: HashMap<&'a str, (usize, &'a Enum)>,
    /// The modules whose public names this one passes on.
    passed: Vec<usize>,
}

struct Resolver<'a, 'r> {
    all: &'a [Names<'a>],
    here: usize,
    /// How many items may still be written.
    room: &'r mut usize,
    report: &'r mut Report,
}

pub(crate) fn resolved<'m>(modules: &'m [Module], report: &mut Report) -> Cow<'m, [Module]> {
    if modules.iter().all(|m| m.consts.is_empty() && m.enums.is_empty() && !asks_for_the_page(m)) {
        return Cow::Borrowed(modules);
    }
    let mut all: Vec<Names> = Vec::with_capacity(modules.len());
    // The one that is built in comes first.
    let mut count = PAGES + 1;
    for ((at, m), passed) in modules.iter().enumerate().zip(passed_on(modules)) {
        report.module = at;
        let mut names = Names { passed, ..Names::default() };
        for import in &m.imports {
            let to = modules.iter().position(|other| other.name == import.name);
            to.map(|to| names.imports.insert(&import.name, to));
        }
        let mut taken: HashMap<&str, &str> = m.functions.iter().map(|f| (&*f.name, "function")).collect();
        taken.extend(m.structs.iter().map(|s| (&*s.name, "type")));
        taken.extend(m.enums.iter().map(|e| (&*e.name, "type")));
        taken.extend(m.imports.iter().map(|i| (&*i.name, "module")));
        for c in &m.consts {
            if names.consts.insert(&c.name, c).is_some() {
                report.error(c.line, "B005", format!("duplicate constant '{}'", c.name));
            }
            if let Some(what) = taken.get(&*c.name) {
                report.error(c.line, "B005", format!("'{}' is already the name of a {what}", c.name));
            }
        }
        // Two enums of one name are reported with the types.
        for e in &m.enums {
            names.enums.entry(&e.name).or_insert((count, e));
            count += 1;
        }
        all.push(names);
    }
    let mut out = modules.to_vec();
    let mut room = MOST;
    for (at, m) in out.iter_mut().enumerate() {
        report.module = at;
        let mut r = Resolver { all: &all, here: at, room: &mut room, report };
        for f in &mut m.functions {
            f.contracts.iter_mut().for_each(|c| r.expr(&mut c.cond));
            r.block(&mut f.body);
        }
        for c in m.structs.iter_mut().flat_map(|s| &mut s.keeps) {
            r.expr(&mut c.cond);
        }
    }
    report.module = 0;
    Cow::Owned(out)
}

/// Whether a function of the module takes an `account.Page`. Without one, nobody has a use for its variants.
fn asks_for_the_page(m: &Module) -> bool {
    m.functions.iter().flat_map(|f| &f.params).any(|p| p.ty.name == ACCOUNT_PAGE)
}

/// What a name with or without a module in front stands for.
enum Meaning<'a> {
    Const(&'a Const),
    Enum(usize, &'a Enum),
}

impl<'a> Resolver<'a, '_> {
    fn block(&mut self, stmts: &mut [Stmt]) {
        for s in stmts {
            if let Some(e) = s.expr_mut() {
                self.expr(e);
            }
            s.claims_mut().into_iter().for_each(|e| self.expr(e));
            s.blocks_mut().into_iter().for_each(|b| self.block(b));
        }
    }

    fn expr(&mut self, e: &mut Expr) {
        e.children_mut(&mut |child| self.expr(child));
        match &mut e.kind {
            ExprKind::Var(_) | ExprKind::Field(..) => self.name(e),
            ExprKind::Call(name, args) => {
                if template(name) && args.first().is_some_and(constant) {
                    let msg = format!(
                        "'{name}' needs its template where it is used, and not as a constant, so that whoever \
                         reads the call sees what is text and what is a value"
                    );
                    self.report.error(e.line, "B020", msg);
                }
                self.call(e);
            }
            ExprKind::Query(_, args) if args.first().is_some_and(constant) => {
                let msg = "'db.query' needs its statement where it is used, and not as a constant";
                self.report.error(e.line, "B020", msg);
            }
            _ => {}
        }
    }

    /// `name`, or `module.name`. `None` if it is neither a constant nor an enum, and an error if it belongs
    /// to another module only.
    fn meaning(&mut self, path: &str, line: u32) -> Option<Meaning<'a>> {
        if path == ACCOUNT_PAGE {
            return Some(Meaning::Enum(PAGES, account_page()));
        }
        let here = self.all.get(self.here)?;
        let (there, name) = match path.split_once('.') {
            None => (here, path),
            Some((module, name)) => (self.all.get(*here.imports.get(module)?)?, name),
        };
        let find = |names: &Names<'a>| match (names.consts.get(name), names.enums.get(name)) {
            (Some(c), _) => Some((Meaning::Const(c), c.public)),
            (_, Some((at, e))) => Some((Meaning::Enum(*at, e), e.public)),
            _ => None,
        };
        let passed = || {
            let passed = there.passed.iter().filter(|_| name != path).filter_map(|to| self.all.get(*to));
            passed.filter_map(find).find(|(_, public)| *public)
        };
        let found = find(there).or_else(passed)?;
        if !found.1 && name != path {
            let msg = format!("'{path}' is private to its module; only 'pub' names can be used here");
            self.report.error(line, "B040", msg);
        }
        Some(found.0)
    }

    /// A constant, or a variant that holds nothing.
    fn name(&mut self, e: &mut Expr) {
        let Some(path) = e.path() else { return };
        if let Some(Meaning::Const(c)) = self.meaning(&path, e.line) {
            e.kind = match &c.value.kind {
                ExprKind::List(items) if self.fits(items.len(), e.line) => {
                    // Each has the place of the whole list, because the constant can be one of another module.
                    let item = |of: &Expr| {
                        let mut item = e.clone();
                        item.kind = of.kind.clone();
                        item
                    };
                    ExprKind::List(items.iter().map(item).collect())
                }
                ExprKind::List(_) => ExprKind::List(Vec::new()),
                kind => kind.clone(),
            };
            e.written = Some(path.into());
        } else if let Some((owner, variant)) = path.rsplit_once('.') {
            if let Some(Meaning::Enum(at, of)) = self.meaning(owner, e.line) {
                e.written = Some(path.as_str().into());
                self.made(e, (at, of), owner, variant, Vec::new());
            }
        }
    }

    fn call(&mut self, e: &mut Expr) {
        let ExprKind::Call(name, args) = &mut e.kind else { return };
        let Some((owner, what)) = name.rsplit_once('.') else { return };
        let Some(Meaning::Enum(at, of)) = self.meaning(owner, e.line) else { return };
        e.written = Some(name.as_str().into());
        let (owner, what, mut args) = (owner.to_string(), what.to_string(), std::mem::take(args));
        if ![NAME, PARSE, ALL].contains(&what.as_str()) {
            return self.made(e, (at, of), &owner, &what, args);
        }
        if of.variants.iter().any(|v| !v.values.is_empty()) {
            let msg = format!(
                "'{owner}' has variants that hold values, so it has no '{owner}.{what}'; take it apart with 'match'"
            );
            self.report.error(e.line, "B040", msg);
        }
        let found = args.len();
        if what == ALL && found == 0 {
            return self.every(e, (at, of));
        }
        match args.pop().filter(|_| found == 1 && what != ALL) {
            Some(arg) if what == NAME => e.kind = ExprKind::VariantName(at, Box::new(arg)),
            Some(arg) => e.kind = ExprKind::VariantParse(at, Box::new(arg)),
            None => {
                let wanted = usize::from(what != ALL);
                let msg = format!("'{owner}.{what}' expects {wanted} argument(s), found {found}");
                self.report.error(e.line, "B003", msg);
                e.kind = ExprKind::Variant(at, UNKNOWN, args);
            }
        }
    }

    /// Whether a list of so many items may still be written.
    fn fits(&mut self, items: usize, line: u32) -> bool {
        let left = self.room.checked_sub(items);
        match left {
            Some(left) => *self.room = left,
            None => {
                let msg = format!(
                    "the lists of all variants and those of constants have more than {MOST} items together"
                );
                self.report.error(line, "B001", msg);
            }
        }
        left.is_some()
    }

    /// `State.all()`: the list that somebody would write by hand, which cannot forget a variant.
    fn every(&mut self, e: &mut Expr, (at, of): (usize, &Enum)) {
        if !self.fits(of.variants.len(), e.line) {
            e.kind = ExprKind::List(Vec::new());
            return;
        }
        let mut one = e.clone();
        one.written = None;
        let each = (0..of.variants.len()).map(|tag| {
            one.kind = ExprKind::Variant(at, tag, Vec::new());
            one.clone()
        });
        e.kind = ExprKind::List(each.collect());
    }

    fn made(&mut self, e: &mut Expr, (at, of): (usize, &Enum), owner: &str, name: &str, args: Vec<Expr>) {
        let Some(n) = of.variants.iter().position(|v| v.name == name) else {
            let known: Vec<&str> = of.variants.iter().take(12).map(|v| v.name.as_str()).collect();
            let more = if of.variants.len() > known.len() { ", ..." } else { "" };
            let call = if name == ALL {
                format!("; write {owner}.all() for the list of them")
            } else {
                String::new()
            };
            let msg = format!("'{owner}' has no variant '{name}'; it has {}{more}{call}", known.join(", "));
            self.report.error(e.line, "B040", msg);
            e.kind = ExprKind::Variant(at, UNKNOWN, args);
            return;
        };
        let wanted = of.variants.get(n).map_or(0, |v| v.values.len());
        if wanted != args.len() {
            let msg = format!("'{owner}.{name}' holds {wanted} value(s), found {}", args.len());
            self.report.error(e.line, "B040", msg);
        }
        e.kind = ExprKind::Variant(at, n, args);
    }
}

/// Whether a constant with a text stood here.
fn constant(e: &Expr) -> bool {
    e.written.is_some() && e.plain().is_some()
}

/// Whether the first argument of a built-in is a template and not a value.
fn template(name: &str) -> bool {
    Builtin::from_source(name).is_some_and(|b| {
        b.requests()
            || matches!(
                b,
                Builtin::Html | Builtin::DbQuery | Builtin::DbExec | Builtin::Redirect | Builtin::TextUrl
            )
    })
}
