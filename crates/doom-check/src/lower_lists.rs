//! How [`super::Lower`] makes lists. An expression cannot hold a loop, so `[value for item in list]` becomes a
//! function of its own, which gets the list and each variable that it reads.
//!
//! Most lists of Html only ever go into a page. Then their function makes that part of the page at once, as
//! fast as a loop that adds to it.

use super::kept::Kept;
use super::{int, len, unresolved, Lower, Res};
use crate::scope::Scope;
use crate::{Finding, Statement};
use doom_code::ir::{self, Expr as Ir, Stmt as IrStmt};
use doom_code::{limits, Arith, Builtin, Cmp, Const};
use doom_syntax::{AllAny, Each, Expr, ExprKind};
use std::collections::{BTreeSet, HashMap, HashSet};

/// The functions of the compiler itself. They follow those of the program.
pub(super) struct Made<'a> {
    scope: &'a Scope<'a>,
    /// `None` for one that is being made.
    pub functions: Vec<Option<ir::Function>>,
    pub statements: Vec<Statement>,
    /// The names that each module uses, once one of them needs another.
    names: HashMap<usize, HashSet<String>>,
    /// How many functions of each kind a module has.
    counts: HashMap<(usize, String), usize>,
    /// Which one joins the pieces of a page, for each module.
    joins: HashMap<usize, usize>,
    /// Which one reads the name of a variant, for each module and enum.
    parses: HashMap<(usize, usize), usize>,
    /// What the promises of structs need.
    pub kept: Kept<'a>,
}

/// What a function of the compiler does.
struct Code {
    params: usize,
    nlocals: usize,
    body: Vec<IrStmt>,
    /// Where it stands in the source, or 0.
    line: u32,
}

impl<'a> Made<'a> {
    pub fn new(scope: &'a Scope<'a>) -> Self {
        Made {
            scope,
            functions: Vec::new(),
            statements: Vec::new(),
            names: HashMap::new(),
            counts: HashMap::new(),
            joins: HashMap::new(),
            parses: HashMap::new(),
            kept: Kept::new(scope),
        }
    }

    /// Adds a private function to a module, and gives its position among those of the package.
    fn add(&mut self, module: usize, what: &str, code: Code) -> usize {
        let (at, name) = self.reserve(module, what);
        let Code { params, nlocals, body, line } = code;
        let made = ir::Function { module, name, public: false, params, nlocals, body, line, inner: true };
        self.fill(at, made);
        at
    }

    /// The position and the name of a function that is not made yet. The name does not depend on the other
    /// functions, so that two versions of a program can be compared.
    pub fn reserve(&mut self, module: usize, what: &str) -> (usize, String) {
        let all = &self.scope.functions;
        let names = self.names.entry(module).or_insert_with(|| {
            all.iter().filter(|(at, _)| *at == module).map(|(_, f)| f.name.clone()).collect()
        });
        let at = all.len() + self.functions.len();
        let count = self.counts.entry((module, what.into())).or_default();
        let name = loop {
            *count += 1;
            let name = format!("{what}_{count}");
            if names.insert(name.clone()) {
                break name;
            }
        };
        self.functions.push(None);
        (at, name)
    }

    pub fn fill(&mut self, at: usize, made: ir::Function) {
        let place = at.checked_sub(self.scope.functions.len());
        if let Some(place) = place.and_then(|at| self.functions.get_mut(at)) {
            *place = Some(made);
        }
    }

    /// The function that makes one part of a page from a list of pieces.
    pub fn join(&mut self, module: usize) -> usize {
        if let Some(at) = self.joins.get(&module) {
            return *at;
        }
        let (list, whole, at) = (0, 1, 2);
        let ahead = |n: usize| match n {
            0 => Ir::Load(at),
            n => Ir::Arith(Arith::Add, Box::new(Ir::Load(at)), Box::new(int(n))),
        };
        // The page grows at its end, which copies nothing, and by several pieces at a time if there are many.
        let add = |n: usize| {
            let pieces = (0..n).map(|i| Ir::Index(Box::new(Ir::Load(list)), Box::new(ahead(i))));
            let values: Vec<Ir> = [Ir::Load(whole)].into_iter().chain(pieces).collect();
            let longer = page(Builtin::Html, vec![String::new(); values.len() + 1], values);
            let enough = Ir::Cmp(Cmp::Le, Box::new(ahead(n)), len(list));
            IrStmt::While(enough, vec![IrStmt::Store(whole, longer), IrStmt::Store(at, ahead(n))])
        };
        let mut body = vec![IrStmt::Store(whole, nothing()), IrStmt::Store(at, int(0))];
        body.extend([add(8), add(1), IrStmt::Return(Some(Ir::Load(whole)))]);
        let at = self.add(module, "join", Code { params: 1, nlocals: 3, body, line: 0 });
        self.joins.insert(module, at);
        at
    }

    /// The function that finds a variant by its name.
    pub fn parse(&mut self, module: usize, of: usize) -> usize {
        if let Some(at) = self.parses.get(&(module, of)) {
            return *at;
        }
        let mut body = Vec::new();
        for (tag, name) in self.variants(of).into_iter().enumerate() {
            let same = Ir::Cmp(Cmp::Eq, Box::new(Ir::Load(0)), Box::new(Ir::Const(Const::Str(name))));
            let found = Ir::List(vec![Ir::List(vec![int(tag)])]);
            body.push(IrStmt::If(same, vec![IrStmt::Return(Some(found))], Vec::new()));
        }
        body.push(IrStmt::Return(Some(Ir::List(Vec::new()))));
        let name = self.scope.enums.get(of).map_or("", |(_, e)| &e.name);
        let code = Code { params: 1, nlocals: 1, body, line: 0 };
        let at = self.add(module, &format!("parse_{name}"), code);
        self.parses.insert((module, of), at);
        at
    }

    /// The names of the variants of an enum, by their tags.
    pub fn variants(&self, of: usize) -> Vec<String> {
        let variants = self.scope.enums.get(of).map(|(_, e)| e.variants.iter());
        variants.into_iter().flatten().map(|v| v.name.clone()).collect()
    }
}

/// The template `parts` with `values` in its holes.
fn page(html: Builtin, parts: Vec<String>, values: Vec<Ir>) -> Ir {
    Ir::Builtin(html, vec![Ir::Const(Const::List(parts)), Ir::List(values)])
}

/// The page to which the first piece is added.
fn nothing() -> Ir {
    page(Builtin::Html, vec![String::new()], Vec::new())
}

/// Whether the machine goes straight through this expression, so that it sees soon that the variable to
/// which the result is added gets a new value. Then it adds in place.
fn straight(e: &Ir, room: &mut u32) -> bool {
    let Some(left) = room.checked_sub(1) else { return false };
    *room = left;
    match e {
        Ir::And(..) | Ir::Or(..) | Ir::If(..) | Ir::Block(..) => false,
        Ir::Const(_) | Ir::Load(_) => true,
        Ir::List(items) | Ir::Concat(items) | Ir::Call(_, items) | Ir::Builtin(_, items) => {
            items.iter().all(|i| straight(i, room))
        }
        Ir::Not(a) | Ir::Neg(a) | Ir::At(_, a) => straight(a, room),
        Ir::Arith(_, a, b) | Ir::Cmp(_, a, b) | Ir::Index(a, b) => straight(a, room) && straight(b, room),
        Ir::Let(bindings, value) => bindings.iter().all(|(_, e)| straight(e, room)) && straight(value, room),
    }
}

/// The variables that an expression reads and does not name itself.
fn read<'a>(e: &'a Expr, own: &mut Vec<&'a str>, found: &mut BTreeSet<&'a str>) {
    let known = own.len();
    match &e.kind {
        ExprKind::Var(name) => {
            if !own.contains(&name.as_str()) {
                found.insert(name);
            }
        }
        ExprKind::Match(value, name, some, none) => {
            read(value, own, found);
            read(none, own, found);
            own.push(name);
            read(some, own, found);
        }
        ExprKind::Choose(value, arms) => {
            read(value, own, found);
            for arm in arms {
                own.extend(arm.bound().map(|(_, name)| name.as_str()));
                read(&arm.body, own, found);
                own.truncate(known);
            }
        }
        ExprKind::AllAny(each) => {
            read(&each.over, own, found);
            own.push(&each.item);
            read(&each.cond, own, found);
        }
        ExprKind::Each(each) => {
            read(&each.over, own, found);
            own.extend(each.names().map(String::as_str));
            each.cond.iter().chain([&each.value]).for_each(|e| read(e, own, found));
        }
        _ => e.children(&mut |child| read(child, own, found)),
    }
    own.truncate(known);
}

impl<'a> Lower<'a, '_> {
    /// `[value for item in list if condition]`, as a call of the function that makes the list, or the `whole`
    /// part of a page that its pieces are.
    pub(super) fn each(&mut self, each: &'a Each, whole: bool, line: u32) -> Res<Ir> {
        let mut args = vec![self.expr(&each.over)?];
        let mut found = BTreeSet::new();
        let mut own: Vec<&str> = each.names().map(String::as_str).collect();
        each.cond.iter().chain([&each.value]).for_each(|e| read(e, &mut own, &mut found));
        let mut names = HashMap::new();
        for name in found {
            names.insert(name, args.len());
            args.push(self.load(name, line)?);
        }
        let params = args.len();
        let (pages, elsewhere) = (self.pages.clone(), self.elsewhere);
        let line = if elsewhere { 0 } else { line };
        let fresh = Lower::new((self.module, self.function), self.scope, self.facts, self.made);
        let mut inner = Lower { names, used: params, pages, line, elsewhere, ..fresh };
        let made = inner.temporary();
        let empty = if whole { nothing() } else { Ir::List(Vec::new()) };
        let mut body = vec![IrStmt::Store(made, empty)];
        let key = each.key.as_deref();
        let on = |line| (!elsewhere).then_some(IrStmt::Line(line));
        let visit = inner.walk((key, &each.item, Ir::Load(0)), &[], false, &mut body, |lower, _, out| {
            let mut one = Vec::from_iter(on(each.value.line));
            one.extend(lower.at(each.value.line, |lower| lower.add_one(&each.value, whole, made))?);
            match &each.cond {
                Some(cond) => {
                    let asked = lower.at(cond.line, |lower| lower.expr(cond))?;
                    out.extend(on(cond.line));
                    out.push(IrStmt::If(asked, one, Vec::new()));
                }
                None => out.extend(one),
            }
            Ok(())
        })?;
        body.push(visit);
        body.extend(on(line));
        body.push(IrStmt::Return(Some(Ir::Load(made))));
        let nlocals = inner.used;
        if nlocals > limits::LOCALS {
            let msg = "this list needs too many variables".into();
            return Err(Finding { module: self.module, line, code: "B001", msg });
        }
        let what = format!("{}_list", self.function);
        Ok(Ir::Call(self.made.add(self.module, &what, Code { params, nlocals, body, line }), args))
    }

    /// A loop that ends with the first item that decides the answer.
    // On its own, because every nested expression would need its room on the stack too.
    #[inline(never)]
    pub(super) fn all_any(&mut self, each: &'a AllAny) -> Res<Ir> {
        let over = self.expr(&each.over)?;
        let (list, at, answer) = (self.temporary(), self.temporary(), self.temporary());
        let current = Ir::Index(Box::new(Ir::Load(list)), Box::new(Ir::Load(at)));
        let next = Ir::Arith(Arith::Add, Box::new(Ir::Load(at)), Box::new(int(1)));
        let mut body = vec![IrStmt::Store(self.name(&each.item), current), IrStmt::Store(at, next)];
        body.push(IrStmt::Store(answer, self.expr(&each.cond)?));
        let stop = vec![IrStmt::Store(at, *len(list))];
        let (go_on, stop) = if each.all { (Vec::new(), stop) } else { (stop, Vec::new()) };
        body.push(IrStmt::If(Ir::Load(answer), go_on, stop));
        self.free.extend([list, at, answer]);
        let stmts = vec![
            IrStmt::Store(list, over),
            IrStmt::Store(at, int(0)),
            IrStmt::Store(answer, Ir::Const(Const::Bool(each.all))),
            IrStmt::While(Ir::Cmp(Cmp::Lt, Box::new(Ir::Load(at)), len(list)), body),
        ];
        Ok(Ir::Block(stmts, Box::new(Ir::Load(answer))))
    }

    /// Adds one value to the list or the part of a page in `made`.
    fn add_one(&mut self, value: &'a Expr, whole: bool, made: usize) -> Res<Vec<IrStmt>> {
        let value = match &value.kind {
            // The template of a piece goes on behind the ones before it.
            ExprKind::Call(name, args) if whole && name == Builtin::Html.name() => {
                let t = self.template(args, value.line)?;
                let Ir::List(mut values) = self.holes(t)? else { return Err(unresolved(value.line)) };
                values.insert(0, Ir::Load(made));
                let parts = [String::new()].into_iter().chain(t.lits.iter().cloned()).collect();
                return Ok(vec![IrStmt::Store(made, page(self.html(args), parts, values))]);
            }
            _ => self.expr(value)?,
        };
        let add = |value| {
            if whole {
                page(Builtin::Html, vec![String::new(); 3], vec![Ir::Load(made), value])
            } else {
                Ir::Builtin(Builtin::Push, vec![Ir::Load(made), value])
            }
        };
        if straight(&value, &mut 40) {
            return Ok(vec![IrStmt::Store(made, add(value))]);
        }
        let slot = self.temporary();
        self.free.push(slot);
        Ok(vec![IrStmt::Store(slot, value), IrStmt::Store(made, add(Ir::Load(slot)))])
    }
}
