//! Resolves a package that passed every check into the form the code generator takes.
//!
//! Part B needs few new instructions: a struct is a list of its fields, an Option is a list of one
//! or no value, and `match` and `for` become tests and loops over those.

use crate::routes::Server;
use crate::scope::Scope;
use crate::types::Facts;
use crate::{contracts, sql, Finding};
use doom_code::ir::{self, Expr as Ir, Stmt as IrStmt};
use doom_code::{limits, Arith, Builtin, Cmp, Const, Manifest, Module};
use doom_syntax::{BinOp, Expr, ExprKind, For, Function, Stmt, StmtKind, StrLit, UnOp};
use std::collections::HashMap;

type Res<T> = Result<T, Finding>;

pub(crate) fn package(
    scope: &Scope,
    facts: &Facts,
    manifests: Vec<Manifest>,
    server: Server,
) -> Res<ir::Package> {
    let mut functions = Vec::new();
    // An `ensures` stands before every `return`, so a long one and many of these multiply.
    let mut room = MAX_CONTRACTS;
    for (module, f) in &scope.functions {
        functions.push(
            function(*module, f, scope, facts, &mut room).map_err(|e| Finding { module: *module, ..e })?,
        );
    }
    let modules = scope.modules.iter().zip(manifests);
    let modules = modules.map(|(m, manifest)| Module { name: m.name.clone(), manifest }).collect();
    let routes = server.routes.into_iter().map(|f| f.route).collect();
    Ok(ir::Package { modules, entry: 0, functions, routes, login: server.login.map(|(l, _)| l) })
}

/// The parts of all `ensures` of a program together, each counted once for every `return`.
const MAX_CONTRACTS: usize = 1_000_000;

fn function(
    module: usize,
    f: &Function,
    scope: &Scope,
    facts: &Facts,
    room: &mut usize,
) -> Res<ir::Function> {
    let names = HashMap::new();
    let mut lower =
        Lower { module, scope, facts, names, used: f.params.len(), free: Vec::new(), ensures: None };
    let mut body = lower.contracts(f, room)?;
    lower.names = parameters(f);
    for s in &f.body {
        lower.stmt(s, &mut body)?;
    }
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
    })
}

fn parameters(f: &Function) -> HashMap<&str, usize> {
    f.params.iter().enumerate().map(|(i, p)| (p.name.as_str(), i)).collect()
}

struct Lower<'a> {
    module: usize,
    scope: &'a Scope<'a>,
    facts: &'a Facts<'a>,
    /// Variables are function-scoped: one slot per name.
    names: HashMap<&'a str, usize>,
    used: usize,
    /// Slots of finished temporaries.
    free: Vec<usize>,
    /// Where the result waits while each `ensures` is checked, and these checks.
    ensures: Option<(usize, Vec<IrStmt>)>,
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

/// Whether the Option in `slot` holds a value.
fn holds(slot: usize) -> Ir {
    Ir::Cmp(Cmp::Eq, len(slot), Box::new(int(1)))
}

impl<'a> Lower<'a> {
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
    fn contracts(&mut self, f: &'a Function, room: &mut usize) -> Res<Vec<IrStmt>> {
        let mut out = Vec::new();
        for c in f.contracts.iter().filter(|c| !c.ensures) {
            self.names = parameters(f);
            out.push(IrStmt::Expr(Ir::Builtin(Builtin::Requires, vec![self.expr(&c.cond)?])));
        }
        let ensures: Vec<_> = f.contracts.iter().filter(|c| c.ensures).collect();
        if ensures.is_empty() {
            return Ok(out);
        }
        let parts: usize = ensures.iter().map(|c| contracts::parts(&c.cond)).sum();
        let cost = parts.saturating_mul(contracts::returns(&f.body) + 1);
        *room = room.checked_sub(cost).ok_or_else(|| Finding {
            module: 0,
            line: f.line,
            code: "B001",
            msg: format!("'{}' has too many returns for contracts of this size", f.name),
        })?;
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
        for c in ensures {
            self.names = names.clone();
            checks.push(IrStmt::Expr(Ir::Builtin(Builtin::Ensures, vec![self.expr(&c.cond)?])));
        }
        self.ensures = Some((result, checks));
        Ok(out)
    }

    fn block(&mut self, stmts: &'a [Stmt]) -> Res<Vec<IrStmt>> {
        let mut out = Vec::new();
        for s in stmts {
            self.stmt(s, &mut out)?;
        }
        Ok(out)
    }

    fn stmt(&mut self, s: &'a Stmt, out: &mut Vec<IrStmt>) -> Res<()> {
        let one = match &s.kind {
            StmtKind::Let(name, e) | StmtKind::Assign(name, e) => {
                let e = self.expr(e)?;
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
            StmtKind::If(c, a, b) => IrStmt::If(self.expr(c)?, self.block(a)?, self.block(b)?),
            StmtKind::While(c, body) => IrStmt::While(self.expr(c)?, self.block(body)?),
            StmtKind::Expr(e) => IrStmt::Expr(self.expr(e)?),
            StmtKind::Match(value, (name, some), none) => {
                let value = self.expr(value)?;
                let option = self.temporary();
                out.push(IrStmt::Store(option, value));
                let mut then = vec![IrStmt::Store(self.name(name), item(option, 0))];
                for s in some {
                    self.stmt(s, &mut then)?;
                }
                let other = self.block(none)?;
                self.free.push(option);
                IrStmt::If(holds(option), then, other)
            }
            StmtKind::For(f) => self.iterate(f, out)?,
        };
        out.push(one);
        Ok(())
    }

    /// `for` as a `while` over the positions of a list: of the list itself, or of a map's keys.
    fn iterate(&mut self, f: &'a For, out: &mut Vec<IrStmt>) -> Res<IrStmt> {
        let over = self.expr(&f.over)?;
        let (source, list, at) = (self.temporary(), self.temporary(), self.temporary());
        out.push(IrStmt::Store(source, over));
        let walked = match f.key {
            Some(_) => Ir::Builtin(Builtin::Keys, vec![Ir::Load(source)]),
            None => Ir::Load(source),
        };
        out.push(IrStmt::Store(list, walked));
        out.push(IrStmt::Store(at, int(0)));
        let current = Ir::Index(Box::new(Ir::Load(list)), Box::new(Ir::Load(at)));
        let mut body = Vec::new();
        match &f.key {
            None => body.push(IrStmt::Store(self.name(&f.item), current)),
            Some(key) => {
                let key = self.name(key);
                body.push(IrStmt::Store(key, current));
                let found = Ir::Index(Box::new(Ir::Load(source)), Box::new(Ir::Load(key)));
                let value = Ir::Index(Box::new(found), Box::new(int(0)));
                body.push(IrStmt::Store(self.name(&f.item), value));
            }
        }
        body.push(IrStmt::Store(at, Ir::Arith(Arith::Add, Box::new(Ir::Load(at)), Box::new(int(1)))));
        for s in &f.body {
            self.stmt(s, &mut body)?;
        }
        self.free.extend([source, list, at]);
        Ok(IrStmt::While(Ir::Cmp(Cmp::Lt, Box::new(Ir::Load(at)), len(list)), body))
    }

    fn all(&mut self, items: &'a [Expr]) -> Res<Vec<Ir>> {
        items.iter().map(|e| self.expr(e)).collect()
    }

    fn load(&self, name: &str, line: u32) -> Res<Ir> {
        self.names.get(name).map(|s| Ir::Load(*s)).ok_or_else(|| unresolved(line))
    }

    fn holes(&self, t: &StrLit, line: u32) -> Res<Ir> {
        t.holes.iter().map(|h| self.load(h, line)).collect::<Res<_>>().map(Ir::List)
    }

    /// The parts of `text {hole} text`.
    fn text(&self, t: &StrLit, line: u32) -> Res<Ir> {
        if let Some(s) = t.plain() {
            return Ok(Ir::Const(Const::Str(s.into())));
        }
        let mut parts = Vec::new();
        for (i, lit) in t.lits.iter().enumerate() {
            if !lit.is_empty() {
                parts.push(Ir::Const(Const::Str(lit.clone())));
            }
            if let Some(hole) = t.holes.get(i) {
                parts.push(self.load(hole, line)?);
            }
        }
        Ok(Ir::Concat(parts))
    }

    fn boxed(&mut self, e: &'a Expr) -> Res<Box<Ir>> {
        self.expr(e).map(Box::new)
    }

    fn expr(&mut self, e: &'a Expr) -> Res<Ir> {
        Ok(match &e.kind {
            ExprKind::Int(n) => Ir::Const(Const::Int(*n)),
            ExprKind::Bool(b) => Ir::Const(Const::Bool(*b)),
            ExprKind::Str(t) => self.text(t, e.line)?,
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
            ExprKind::Query(_, args) => self.query(e, args)?,
            ExprKind::Parse(_, args) => self.shaped(Builtin::JsonParse, e, args)?,
            ExprKind::Read(_, args) => self.shaped(Builtin::JsonRead, e, args)?,
            ExprKind::None => Ir::List(Vec::new()),
            ExprKind::Some(a) => Ir::List(vec![self.expr(a)?]),
            ExprKind::Field(base, _) => {
                let at = *self.facts.read.get(&(self.module, e.id)).ok_or_else(|| unresolved(e.line))?;
                Ir::Index(self.boxed(base)?, Box::new(int(at)))
            }
            ExprKind::Struct(_, fields) => self.structure(e, None, fields)?,
            ExprKind::With(base, fields) => self.structure(e, Some(base), fields)?,
            ExprKind::Match(value, name, some, none) => self.match_value(value, name, some, none)?,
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
        let places =
            facts.built.get(&(self.module, e.id)).and_then(|s| facts.fields.get(*s)).ok_or_else(missing)?;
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
        Ok(if bindings.is_empty() { built } else { Ir::Let(bindings, Box::new(built)) })
    }

    fn template<'t>(&self, args: &'t [Expr], line: u32) -> Res<&'t StrLit> {
        match args.first().map(|a| &a.kind) {
            Some(ExprKind::Str(t)) => Ok(t),
            _ => Err(unresolved(line)),
        }
    }

    fn query(&mut self, e: &'a Expr, args: &'a [Expr]) -> Res<Ir> {
        let t = self.template(args, e.line)?;
        let text = sql::bind(t).ok_or_else(|| unresolved(e.line))?;
        let columns = self.facts.columns.get(&(self.module, e.id)).ok_or_else(|| unresolved(e.line))?;
        let args = vec![
            Ir::Const(Const::Str(text)),
            self.holes(t, e.line)?,
            Ir::Const(Const::List(columns.clone())),
        ];
        Ok(Ir::Builtin(Builtin::DbQueryTyped, args))
    }

    /// A call that takes the shape of a type along.
    fn shaped(&mut self, b: Builtin, e: &'a Expr, args: &'a [Expr]) -> Res<Ir> {
        let shape = self.facts.shapes.get(&(self.module, e.id)).ok_or_else(|| unresolved(e.line))?;
        let mut args = self.all(args)?;
        args.push(Ir::Const(Const::List(shape.clone())));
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
            Some(b @ (Builtin::Html | Builtin::DbQuery | Builtin::DbExec)) => {
                let t = self.template(args, line)?;
                let code = if b == Builtin::Html {
                    Const::List(t.lits.clone())
                } else {
                    Const::Str(sql::bind(t).ok_or_else(|| unresolved(line))?)
                };
                Ir::Builtin(b, vec![Ir::Const(code), self.holes(t, line)?])
            }
            Some(b) if b.requests() || b == Builtin::Redirect => {
                let t = self.template(args, line)?;
                let mut all = vec![Ir::Const(Const::List(t.lits.clone())), self.holes(t, line)?];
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
