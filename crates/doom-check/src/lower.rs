//! Resolves a package that passed every check into the form the code generator takes.
//!
//! Part B needs few new instructions: a struct is a list of its fields, an Option is a list of one
//! or no value, and `match`, `for`, `all` and `any` become tests and loops over those.

#[path = "lower_connected.rs"]
mod connected;
#[path = "lower_forms.rs"]
mod forms;
#[path = "lower_kept.rs"]
mod kept;
#[path = "lower_lists.rs"]
mod lists;
#[path = "lower_pages.rs"]
mod pages;

use crate::routes::Server;
use crate::scope::Scope;
use crate::types::Facts;
use crate::{contracts, sql, Finding, Statement};
use doom_code::ir::{self, Expr as Ir, Stmt as IrStmt};
use doom_code::{limits, Arith, Builtin, Cmp, Const, Manifest, Module};
use doom_syntax::{BinOp, Claim, Expr, ExprKind, For, Function, Stmt, StmtKind, StrLit, TypeExpr, UnOp};
use forms::Rest;
use lists::Made;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

type Res<T> = Result<T, Finding>;

pub(crate) fn package<'a>(
    scope: &'a Scope<'a>,
    facts: &'a Facts<'a>,
    manifests: Vec<Manifest>,
    server: Server,
) -> Res<(ir::Package, Vec<Statement>)> {
    let mut functions = Vec::new();
    let mut made = Made::new(scope);
    for (module, f) in &scope.functions {
        let lowered = function(*module, f, scope, facts, &mut made);
        functions.push(lowered.map_err(|e| Finding { module: *module, ..e })?);
    }
    let routes = connected::routes(server.routes, scope, facts, &mut made)?;
    let toolbox = connected::toolbox(server.tools, scope, facts, &mut made)?;
    functions.extend(std::mem::take(&mut made.functions).into_iter().flatten());
    let modules = scope.modules.iter().zip(manifests);
    let modules = modules.map(|(m, manifest)| Module { name: m.name.clone(), manifest }).collect();
    let login = server.login.map(|(l, _)| l);
    let jobs = server.jobs.into_iter().map(|(j, _)| j).collect();
    let migrations = Vec::new();
    let package = ir::Package { modules, entry: 0, functions, routes, login, jobs, migrations, toolbox };
    Ok((package, made.statements))
}

fn function<'a>(
    module: usize,
    f: &'a Function,
    scope: &'a Scope<'a>,
    facts: &'a Facts<'a>,
    made: &mut Made<'a>,
) -> Res<ir::Function> {
    let pages = Rc::new(pages::pages(module, f, facts));
    let mut lower =
        Lower { used: f.params.len(), pages, ..Lower::new((module, &f.name), scope, facts, made) };
    let mut body = lower.contracts(f)?;
    lower.names = parameters(f);
    lower.sequence(&f.body, None, &mut body)?;
    if let (Some((_, checks)), true) = (&lower.ensures, f.result.as_ref().is_none_or(|r| r.name == "Unit")) {
        // It can also end without a `return`.
        body.extend(checks.iter().cloned());
    }
    if lower.used > limits::LOCALS {
        return Err(Finding {
            module,
            line: f.line,
            code: "B001",
            msg: format!("'{}' has too many variables", f.name),
        });
    }
    Ok(ir::Function {
        module,
        name: f.name.clone(),
        public: f.public,
        params: f.params.len(),
        nlocals: lower.used,
        body,
        line: f.line,
        inner: false,
    })
}

fn parameters(f: &Function) -> HashMap<&str, usize> {
    f.params.iter().enumerate().map(|(i, p)| (p.name.as_str(), i)).collect()
}

/// How a loop around this place is left.
struct Leave {
    /// Whether the rest of the body still runs, if that is not clear from where it stands.
    on: Option<usize>,
    /// What makes this the last time.
    stop: IrStmt,
}

struct Lower<'a, 'm> {
    module: usize,
    /// Where the statement or expression around this place stands.
    line: u32,
    /// Whether lines say nothing here, because this stands in the file of another function.
    elsewhere: bool,
    /// The function that is taken apart.
    function: &'a str,
    scope: &'a Scope<'a>,
    facts: &'a Facts<'a>,
    /// Variables are function-scoped: one slot per name.
    names: HashMap<&'a str, usize>,
    used: usize,
    /// Slots of finished temporaries.
    free: Vec<usize>,
    /// Where the result waits while each `ensures` is checked, and these checks.
    ensures: Option<(usize, Vec<IrStmt>)>,
    /// `None` for a loop that always runs to the end of its body.
    loops: Vec<Option<Leave>>,
    /// The lists that are made as a part of a page, and the holes in which they stand.
    pages: Rc<HashSet<u32>>,
    made: &'m mut Made<'a>,
}

/// Only reachable if the analysis missed something; refuse rather than guess.
fn unresolved(line: u32) -> Finding {
    Finding { module: 0, line, code: "B002", msg: "expression could not be resolved".into() }
}

fn int(n: usize) -> Ir {
    Ir::Const(Const::Int(i64::try_from(n).unwrap_or(i64::MAX)))
}

fn item(slot: usize, n: usize) -> Ir {
    Ir::Index(Box::new(Ir::Load(slot)), Box::new(int(n)))
}

fn len(slot: usize) -> Box<Ir> {
    Box::new(Ir::Builtin(Builtin::Len, vec![Ir::Load(slot)]))
}

/// The check of a contract that a function keeps itself.
fn ensures(holds: Ir) -> IrStmt {
    IrStmt::Expr(Ir::Builtin(Builtin::Ensures, vec![holds]))
}

/// `while more { body }`, with `checks` whenever it asks whether to go on: before the first round and after
/// each one, wherever a round ends. A loop that a `break` can leave does not ask again then, so it has a
/// variable that says whether it `goes` on.
fn repeated(
    checks: Vec<IrStmt>,
    more: Ir,
    body: Vec<IrStmt>,
    goes: Option<usize>,
    out: &mut Vec<IrStmt>,
) -> IrStmt {
    let Some(goes) = goes else {
        let head = if checks.is_empty() { more } else { Ir::Block(checks, Box::new(more)) };
        return IrStmt::While(head, body);
    };
    let set = |to| IrStmt::Store(goes, Ir::Const(Const::Bool(to)));
    out.push(set(true));
    let mut once = checks;
    if matches!(more, Ir::Const(Const::Bool(true))) {
        once.extend(body);
    } else {
        once.push(IrStmt::If(more, body, vec![set(false)]));
    }
    IrStmt::While(Ir::Load(goes), once)
}

/// Whether the Option in `slot` holds a value.
fn holds(slot: usize) -> Ir {
    Ir::Cmp(Cmp::Eq, len(slot), Box::new(int(1)))
}

impl<'a, 'm> Lower<'a, 'm> {
    fn new(
        (module, function): (usize, &'a str),
        scope: &'a Scope<'a>,
        facts: &'a Facts<'a>,
        made: &'m mut Made<'a>,
    ) -> Self {
        let (names, free, loops) = (HashMap::new(), Vec::new(), Vec::new());
        Lower {
            module,
            line: 0,
            elsewhere: false,
            function,
            scope,
            facts,
            names,
            used: 0,
            free,
            ensures: None,
            loops,
            pages: Rc::default(),
            made,
        }
    }

    fn name(&mut self, name: &'a str) -> usize {
        let next = self.used;
        let slot = *self.names.entry(name).or_insert(next);
        self.used = self.used.max(slot + 1);
        slot
    }

    fn temporary(&mut self) -> usize {
        self.free.pop().unwrap_or_else(|| {
            self.used += 1;
            self.used - 1
        })
    }

    /// The checks where a function begins, and those that wait for its result. Both see the parameters as
    /// the caller gave them.
    fn contracts(&mut self, f: &'a Function) -> Res<Vec<IrStmt>> {
        let mut out = Vec::new();
        for c in f.contracts.iter().filter(|c| !c.ensures) {
            self.names = parameters(f);
            out.push(IrStmt::Line(c.line));
            out.push(IrStmt::Expr(Ir::Builtin(Builtin::Requires, vec![self.expr(&c.cond)?])));
        }
        let kept: Vec<_> = f.contracts.iter().filter(|c| c.ensures).collect();
        if kept.is_empty() {
            return Ok(out);
        }
        let parts: usize = kept.iter().map(|c| contracts::parts(&c.cond)).sum();
        let cost = parts.saturating_mul(contracts::returns(&f.body) + 1);
        self.made.pay(cost, f.line, &format!("'{}' has too many returns", f.name))?;
        let mut names = parameters(f);
        let changed = contracts::assigned(&f.body);
        for (from, p) in f.params.iter().enumerate().filter(|(_, p)| changed.contains(p.name.as_str())) {
            let copy = self.temporary();
            names.insert(&p.name, copy);
            out.push(IrStmt::Store(copy, Ir::Load(from)));
        }
        let result = self.temporary();
        names.insert(contracts::RESULT, result);
        let mut checks = Vec::new();
        for c in kept {
            self.names = names.clone();
            checks.extend([IrStmt::Line(c.line), ensures(self.expr(&c.cond)?)]);
        }
        self.ensures = Some((result, checks));
        Ok(out)
    }

    /// Does `work` for something that stands on this line.
    fn at<T>(&mut self, line: u32, work: impl FnOnce(&mut Self) -> T) -> T {
        let around = std::mem::replace(&mut self.line, line);
        let done = work(self);
        self.line = around;
        done
    }

    /// A statement, and `rest` at the end of the way that goes on, if there is any.
    fn stmt(&mut self, s: &'a Stmt, rest: Option<&Rest<'_, 'a>>, out: &mut Vec<IrStmt>) -> Res<()> {
        out.push(IrStmt::Line(s.line));
        self.at(s.line, |lower| lower.one(s, rest, out))
    }

    fn one(&mut self, s: &'a Stmt, rest: Option<&Rest<'_, 'a>>, out: &mut Vec<IrStmt>) -> Res<()> {
        let one = match &s.kind {
            StmtKind::Let(name, e) | StmtKind::Assign(name, e) => {
                let e = match &e.kind {
                    ExprKind::Each(each) if self.pages.contains(&e.id) => self.each(each, true, e.line)?,
                    _ => self.expr(e)?,
                };
                IrStmt::Store(self.name(name), e)
            }
            StmtKind::Return(e) => {
                let e = e.as_ref().map(|e| self.expr(e)).transpose()?;
                match &self.ensures {
                    None => IrStmt::Return(e),
                    Some((result, checks)) => {
                        out.push(IrStmt::Store(*result, e.unwrap_or(Ir::Const(Const::None))));
                        out.extend(checks.iter().cloned());
                        IrStmt::Return(Some(Ir::Load(*result)))
                    }
                }
            }
            StmtKind::If(c, a, b) => {
                let c = self.expr(c)?;
                IrStmt::If(c, self.branch(a, rest, Vec::new())?, self.branch(b, rest, Vec::new())?)
            }
            StmtKind::Check(e) => ensures(self.expr(e)?),
            StmtKind::While(l) => self.repeat(l, out)?,
            StmtKind::Break => return self.leave(true, s.line, out),
            StmtKind::Continue => return self.leave(false, s.line, out),
            StmtKind::LetElse(name, value, other) => self.let_else(name, value, other, rest, out)?,
            StmtKind::Choose(value, arms) => return self.choose_stmt(value, arms, rest, out),
            StmtKind::Expr(e) => IrStmt::Expr(self.expr(e)?),
            StmtKind::Match(value, (name, some), none) => {
                let value = self.expr(value)?;
                let option = self.temporary();
                out.push(IrStmt::Store(option, value));
                let named = vec![IrStmt::Store(self.name(name), item(option, 0))];
                let then = self.branch(some, rest, named)?;
                let other = self.branch(none, rest, Vec::new())?;
                self.free.push(option);
                IrStmt::If(holds(option), then, other)
            }
            StmtKind::For(l) => {
                let For { key, item, over, invariants, body } = &**l;
                let over = self.expr(over)?;
                let ends = !invariants.is_empty() && body.iter().any(forms::leaves);
                self.walk((key.as_deref(), item, over), invariants, ends, out, |lower, stop, out| {
                    lower.repeated(body, stop, out)
                })?
            }
        };
        out.push(one);
        Ok(())
    }

    /// What has to hold whenever a loop asks whether to go on.
    fn invariants(&mut self, invariants: &'a [Claim]) -> Res<Vec<IrStmt>> {
        let mut checks = Vec::new();
        for c in invariants {
            checks.extend([IrStmt::Line(c.line), ensures(self.expr(&c.cond)?)]);
        }
        checks.extend((!checks.is_empty()).then_some(IrStmt::Line(self.line)));
        Ok(checks)
    }

    /// `for` as a `while` over the positions of a list: of the list itself, or of a map's keys. `body` also
    /// gets what makes this the last time. With `ends` it may use that to leave the loop.
    fn walk(
        &mut self,
        (key, name, over): (Option<&'a str>, &'a str, Ir),
        invariants: &'a [Claim],
        ends: bool,
        out: &mut Vec<IrStmt>,
        body: impl FnOnce(&mut Self, IrStmt, &mut Vec<IrStmt>) -> Res<()>,
    ) -> Res<IrStmt> {
        let (source, list, at) = (self.temporary(), self.temporary(), self.temporary());
        out.push(IrStmt::Store(source, over));
        let walked = match key {
            Some(_) => Ir::Builtin(Builtin::Keys, vec![Ir::Load(source)]),
            None => Ir::Load(source),
        };
        out.push(IrStmt::Store(list, walked));
        out.push(IrStmt::Store(at, int(0)));
        let more = Ir::Cmp(Cmp::Lt, Box::new(Ir::Load(at)), len(list));
        // Without contracts a loop needs no variable to say that it is over: the position says it.
        let goes = if ends && !invariants.is_empty() { Some(self.temporary()) } else { None };
        let counts = contracts::counts(invariants);
        self.names.extend(counts.then_some((contracts::DONE, at)));
        let checks = self.invariants(invariants)?;
        if counts {
            self.names.remove(contracts::DONE);
        }
        let stop = match goes {
            Some(goes) => IrStmt::Store(goes, Ir::Const(Const::Bool(false))),
            None => IrStmt::Store(at, *len(list)),
        };
        let current = Ir::Index(Box::new(Ir::Load(list)), Box::new(Ir::Load(at)));
        let mut once = Vec::new();
        match key {
            None => once.push(IrStmt::Store(self.name(name), current)),
            Some(key) => {
                let key = self.name(key);
                once.push(IrStmt::Store(key, current));
                let found = Ir::Index(Box::new(Ir::Load(source)), Box::new(Ir::Load(key)));
                let value = Ir::Index(Box::new(found), Box::new(int(0)));
                once.push(IrStmt::Store(self.name(name), value));
            }
        }
        once.push(IrStmt::Store(at, Ir::Arith(Arith::Add, Box::new(Ir::Load(at)), Box::new(int(1)))));
        body(self, stop, &mut once)?;
        self.free.extend([source, list, at]);
        self.free.extend(goes);
        Ok(repeated(checks, more, once, goes, out))
    }

    fn all(&mut self, items: &'a [Expr]) -> Res<Vec<Ir>> {
        items.iter().map(|e| self.expr(e)).collect()
    }

    fn load(&self, name: &str, line: u32) -> Res<Ir> {
        self.names.get(name).map(|s| Ir::Load(*s)).ok_or_else(|| unresolved(line))
    }

    /// The values of a template.
    fn holes(&mut self, t: &'a StrLit) -> Res<Ir> {
        let mut values = Vec::with_capacity(t.holes.len());
        for hole in &t.holes {
            let value = self.expr(hole)?;
            let pieces =
                !self.pages.contains(&hole.id) && self.facts.pieces.contains(&(self.module, hole.id));
            values.push(if pieces { Ir::Call(self.made.join(self.module), vec![value]) } else { value });
        }
        Ok(Ir::List(values))
    }

    /// The parts of `text {hole} text`.
    fn text(&mut self, t: &'a StrLit) -> Res<Ir> {
        if let Some(s) = t.plain() {
            return Ok(Ir::Const(Const::Str(s.into())));
        }
        let mut parts = Vec::new();
        for (i, lit) in t.lits.iter().enumerate() {
            if !lit.is_empty() {
                parts.push(Ir::Const(Const::Str(lit.clone())));
            }
            if let Some(hole) = t.holes.get(i) {
                parts.push(self.expr(hole)?);
            }
        }
        Ok(Ir::Concat(parts))
    }

    fn boxed(&mut self, e: &'a Expr) -> Res<Box<Ir>> {
        self.expr(e).map(Box::new)
    }

    fn expr(&mut self, e: &'a Expr) -> Res<Ir> {
        // A variable or a constant cannot stop the program.
        if self.elsewhere
            || e.line == self.line
            || matches!(e.kind, ExprKind::Var(_) | ExprKind::Int(_) | ExprKind::Bool(_))
        {
            return self.here(e);
        }
        let there = self.at(e.line, |lower| lower.here(e))?;
        Ok(Ir::At(e.line, Box::new(there)))
    }

    fn here(&mut self, e: &'a Expr) -> Res<Ir> {
        Ok(match &e.kind {
            ExprKind::Int(n) => Ir::Const(Const::Int(*n)),
            ExprKind::Bool(b) => Ir::Const(Const::Bool(*b)),
            ExprKind::Str(t) => self.text(t)?,
            ExprKind::Var(name) => self.load(name, e.line)?,
            ExprKind::List(items) => Ir::List(self.all(items)?),
            ExprKind::Unary(UnOp::Neg, a) => Ir::Neg(self.boxed(a)?),
            ExprKind::Unary(UnOp::Not, a) => Ir::Not(self.boxed(a)?),
            ExprKind::Index(a, b) => Ir::Index(self.boxed(a)?, self.boxed(b)?),
            ExprKind::Binary(op, a, b) => {
                let (a, b) = (self.boxed(a)?, self.boxed(b)?);
                binary(*op, a, b)
            }
            ExprKind::Call(name, args) => self.call(e, name, args)?,
            ExprKind::Query(row, args) => {
                let rows = self.query(e, row, args)?;
                self.received(e, row, rows)?
            }
            ExprKind::Parse(ty, args) => {
                let value = self.shaped(Builtin::JsonParse, e, args)?;
                self.received(e, ty, value)?
            }
            ExprKind::Read(ty, args) => {
                let value = self.shaped(Builtin::JsonRead, e, args)?;
                self.received(e, ty, value)?
            }
            ExprKind::Schema(..) => self.schema(e)?,
            ExprKind::None => Ir::List(Vec::new()),
            ExprKind::Some(a) => Ir::List(vec![self.expr(a)?]),
            ExprKind::Field(base, _) if self.facts.answered.contains_key(&(self.module, e.id)) => {
                // The status, and what is sent with it.
                let body = self.facts.answered.get(&(self.module, e.id)) == Some(&true);
                let part = Ir::Index(self.boxed(base)?, Box::new(int(body.into())));
                if body {
                    Ir::Builtin(Builtin::Str, vec![part])
                } else {
                    part
                }
            }
            ExprKind::Field(base, _) => {
                let (_, at) = *self.facts.read.get(&(self.module, e.id)).ok_or_else(|| unresolved(e.line))?;
                Ir::Index(self.boxed(base)?, Box::new(int(at)))
            }
            ExprKind::Struct(_, fields) => self.structure(e, None, fields)?,
            ExprKind::With(base, fields) => self.structure(e, Some(base), fields)?,
            ExprKind::Match(value, name, some, none) => self.match_value(value, name, some, none)?,
            ExprKind::If(cond, a, b) => Ir::If(self.boxed(cond)?, self.boxed(a)?, self.boxed(b)?),
            ExprKind::Choose(value, arms) => self.choose(value, arms)?,
            ExprKind::Each(each) => self.each(each, false, e.line)?,
            ExprKind::AllAny(each) => self.all_any(each)?,
            ExprKind::Variant(_, tag, values) => {
                Ir::List([int(*tag)].into_iter().chain(self.all(values)?).collect())
            }
            ExprKind::VariantName(of, value) => {
                let names = Ir::Const(Const::List(self.made.variants(*of)));
                let tag = Ir::Index(self.boxed(value)?, Box::new(int(0)));
                Ir::Index(Box::new(names), Box::new(tag))
            }
            ExprKind::VariantParse(of, text) => {
                let text = self.expr(text)?;
                Ir::Call(self.made.parse(self.module, *of), vec![text])
            }
        })
    }

    fn match_value(&mut self, value: &'a Expr, name: &'a str, some: &'a Expr, none: &'a Expr) -> Res<Ir> {
        let value = self.expr(value)?;
        let option = self.temporary();
        let name = self.name(name);
        let some = Ir::Let(vec![(name, item(option, 0))], self.boxed(some)?);
        let none = self.boxed(none)?;
        self.free.push(option);
        Ok(Ir::Let(vec![(option, value)], Box::new(Ir::If(Box::new(holds(option)), Box::new(some), none))))
    }

    /// A struct literal, or a copy of `base` with some fields replaced. Values are evaluated in the
    /// order they are written.
    fn structure(&mut self, e: &'a Expr, base: Option<&'a Expr>, fields: &'a [(String, Expr)]) -> Res<Ir> {
        let missing = || unresolved(e.line);
        let facts = self.facts;
        let of = *facts.built.get(&(self.module, e.id)).ok_or_else(missing)?;
        let places = facts.fields.get(of).ok_or_else(missing)?;
        let mut bindings = Vec::new();
        let mut parts: Vec<Option<Ir>> = vec![None; places.len()];
        if let Some(base) = base {
            let base = self.expr(base)?;
            let slot = self.temporary();
            bindings.push((slot, base));
            parts = (0..places.len()).map(|i| Some(item(slot, i))).collect();
        }
        let at: Vec<usize> = fields
            .iter()
            .map(|(name, _)| places.get(name.as_str()).copied().ok_or_else(missing))
            .collect::<Res<_>>()?;
        let in_order = at.windows(2).all(|w| matches!(w, [a, b] if a < b));
        for (at, (_, value)) in at.into_iter().zip(fields) {
            let mut value = self.expr(value)?;
            if !in_order {
                let slot = self.temporary();
                bindings.push((slot, std::mem::replace(&mut value, Ir::Load(slot))));
            }
            *parts.get_mut(at).ok_or_else(missing)? = Some(value);
        }
        self.free.extend(bindings.iter().map(|b| b.0));
        let built = Ir::List(parts.into_iter().collect::<Option<_>>().ok_or_else(missing)?);
        let built = if bindings.is_empty() { built } else { Ir::Let(bindings, Box::new(built)) };
        self.promised(of, built, e.line)
    }

    fn template<'t>(&self, args: &'t [Expr], line: u32) -> Res<&'t StrLit> {
        match args.first().map(|a| &a.kind) {
            Some(ExprKind::Str(t)) => Ok(t),
            _ => Err(unresolved(line)),
        }
    }

    /// What fills the template of `html(...)`.
    fn html(&self, args: &[Expr]) -> Builtin {
        let choice = args.first().is_some_and(|t| self.facts.choices.contains(&(self.module, t.id)));
        if choice {
            Builtin::HtmlChoice
        } else {
            Builtin::Html
        }
    }

    /// Keeps a statement for whoever has a database to try it.
    fn says(&mut self, sql: &str, t: &StrLit, reads: bool, row: Option<(&TypeExpr, &[String])>) {
        let fields = row.map(|(row, types)| {
            let of =
                self.scope.structure(self.module, &row.name).ok().and_then(|at| self.scope.structs.get(at));
            let names = of.iter().flat_map(|(_, s)| &s.fields).map(|f| f.name.clone());
            names.zip(types.iter().cloned()).collect()
        });
        self.made.statements.push(Statement {
            module: self.module,
            function: self.function.into(),
            sql: sql.into(),
            text: t.clone(),
            reads,
            fields,
            migration: None,
        });
    }

    fn query(&mut self, e: &'a Expr, row: &TypeExpr, args: &'a [Expr]) -> Res<Ir> {
        let t = self.template(args, e.line)?;
        let text = sql::bind(&t.parts()).ok_or_else(|| unresolved(e.line))?;
        let columns = self.facts.columns.get(&(self.module, e.id)).ok_or_else(|| unresolved(e.line))?;
        self.says(&text, t, true, Some((row, columns)));
        let args = vec![Ir::Const(Const::Str(text)), self.holes(t)?, Ir::Const(Const::List(columns.clone()))];
        Ok(Ir::Builtin(Builtin::DbQueryTyped, args))
    }

    /// A call that takes the shape of a type along.
    fn shaped(&mut self, b: Builtin, e: &'a Expr, args: &'a [Expr]) -> Res<Ir> {
        let shape = self.facts.shapes.get(&(self.module, e.id)).ok_or_else(|| unresolved(e.line))?;
        let mut args = self.all(args)?;
        args.push(Ir::Const(Const::List(shape.texts.clone())));
        Ok(Ir::Builtin(b, args))
    }

    fn call(&mut self, e: &'a Expr, name: &str, args: &'a [Expr]) -> Res<Ir> {
        let line = e.line;
        Ok(match Builtin::from_source(name) {
            None => {
                let function = self.scope.function(self.module, name).map_err(|_| unresolved(line))?;
                Ir::Call(function, self.all(args)?)
            }
            Some(b @ Builtin::JsonBuild) => self.shaped(b, e, args)?,
            Some(Builtin::JsonAnswer) => self.json_answer(e, args)?,
            Some(b @ (Builtin::Html | Builtin::DbQuery | Builtin::DbExec)) => {
                let t = self.template(args, line)?;
                let code = if b == Builtin::Html {
                    Const::List(t.lits.clone())
                } else {
                    let text = sql::bind(&t.parts()).ok_or_else(|| unresolved(line))?;
                    self.says(&text, t, b == Builtin::DbQuery, None);
                    Const::Str(text)
                };
                let b = if b == Builtin::Html { self.html(args) } else { b };
                Ir::Builtin(b, vec![Ir::Const(code), self.holes(t)?])
            }
            Some(b) if b.requests() || matches!(b, Builtin::Redirect | Builtin::TextUrl) => {
                let t = self.template(args, line)?;
                let mut all = vec![Ir::Const(Const::List(t.lits.clone())), self.holes(t)?];
                for body in args.iter().skip(1) {
                    all.push(self.expr(body)?);
                }
                Ir::Builtin(b, all)
            }
            Some(b) => Ir::Builtin(b, self.all(args)?),
        })
    }
}

fn binary(op: BinOp, a: Box<Ir>, b: Box<Ir>) -> Ir {
    match op {
        BinOp::Or => Ir::Or(a, b),
        BinOp::And => Ir::And(a, b),
        BinOp::Eq => Ir::Cmp(Cmp::Eq, a, b),
        BinOp::Ne => Ir::Cmp(Cmp::Ne, a, b),
        BinOp::Lt => Ir::Cmp(Cmp::Lt, a, b),
        BinOp::Le => Ir::Cmp(Cmp::Le, a, b),
        BinOp::Gt => Ir::Cmp(Cmp::Gt, a, b),
        BinOp::Ge => Ir::Cmp(Cmp::Ge, a, b),
        BinOp::Add => Ir::Arith(Arith::Add, a, b),
        BinOp::Sub => Ir::Arith(Arith::Sub, a, b),
        BinOp::Mul => Ir::Arith(Arith::Mul, a, b),
        BinOp::Div => Ir::Arith(Arith::Div, a, b),
        BinOp::Mod => Ir::Arith(Arith::Mod, a, b),
    }
}
