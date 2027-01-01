//! Checked form to bytecode.

use crate::accounts::Keeper;
use crate::ir::{self, Expr, Stmt};
use crate::job::Job;
use crate::lines::{Lines, Of};
use crate::route::{Access, Body, Login, Route};
use crate::tool::{Tool, Toolbox};
use crate::{Const, Function, Instr, Program};
use std::collections::HashMap;

/// Generates code. Fails only on a reference to a function or module the package does not contain,
/// which the checker has already excluded.
pub fn generate(package: &ir::Package) -> Result<Program, String> {
    let missing = || "reference to a missing module".to_string();
    let mut modules: Vec<(usize, &crate::Module)> = package.modules.iter().enumerate().collect();
    modules.sort_by(|a, b| a.1.name.cmp(&b.1.name));
    let place = |module: usize| modules.iter().position(|(i, _)| *i == module).ok_or_else(missing);
    let places = (0..modules.len()).map(place).collect::<Result<Vec<_>, _>>()?;
    let place = |module: usize| places.get(module).copied().ok_or_else(missing);

    let mut order = Vec::with_capacity(package.functions.len());
    for (i, f) in package.functions.iter().enumerate() {
        order.push((place(f.module)?, f.name.as_str(), i, f));
    }
    order.sort_by_key(|(module, name, i, _)| (*module, *name, *i));
    let mut positions = vec![0; order.len()];
    for (to, (_, _, from, _)) in order.iter().enumerate() {
        positions.get_mut(*from).into_iter().for_each(|p| *p = to);
    }
    let to =
        |from: usize| positions.get(from).copied().ok_or_else(|| "route to a missing function".to_string());
    let access = |access| match access {
        Access::Guard(guard) => to(guard).map(Access::Guard),
        access => Ok(access),
    };
    let route = |r: &Route| {
        let json = r.json.as_ref().map(|j| {
            let keeps = j.keeps.map(to).transpose()?;
            Ok::<_, String>(Body { shape: j.shape.clone(), keeps })
        });
        let json = json.transpose()?;
        Ok(Route { access: access(r.access)?, handler: to(r.handler)?, json, ..r.clone() })
    };
    let routes = package.routes.iter().map(route).collect::<Result<Vec<_>, String>>()?;
    let login = |l: &Login| {
        let keeper = match &l.keeper {
            Keeper::Program(account) => Keeper::Program(to(*account)?),
            runtime => runtime.clone(),
        };
        Ok::<_, String>(Login { path: l.path.clone(), keeper, page: to(l.page)? })
    };
    let login = package.login.as_ref().map(login).transpose()?;
    let job = |j: &Job| Ok(Job { handler: to(j.handler)?, ..j.clone() });
    let jobs = package.jobs.iter().map(job).collect::<Result<Vec<_>, String>>()?;
    let tool = |t: &Tool| {
        let keeps = t.keeps.map(to).transpose()?;
        Ok(Tool { access: access(t.access)?, handler: to(t.handler)?, keeps, ..t.clone() })
    };
    let toolbox = package.toolbox.as_ref().map(|b| {
        let tools = b.tools.iter().map(tool).collect::<Result<Vec<_>, String>>()?;
        Ok::<_, String>(Toolbox { server: b.server.clone(), path: b.path.clone(), tools })
    });
    let toolbox = toolbox.transpose()?;
    let mut gen = Gen {
        positions,
        consts: Vec::new(),
        index: HashMap::new(),
        code: Vec::new(),
        line: 0,
        lines: Of::default(),
    };
    let mut functions = Vec::new();
    let mut lines = Lines::default();
    for (module, _, _, f) in order {
        (gen.line, gen.lines.inner) = (f.line, f.inner);
        gen.block(&f.body)?;
        gen.constant(Const::None);
        gen.push(Instr::Ret);
        lines.functions.push(std::mem::take(&mut gen.lines));
        functions.push(Function {
            module,
            name: f.name.clone(),
            public: f.public,
            params: f.params,
            nlocals: f.nlocals,
            code: std::mem::take(&mut gen.code),
        });
    }
    Ok(Program {
        entry: place(package.entry)?,
        modules: modules.into_iter().map(|(_, m)| m.clone()).collect(),
        consts: gen.consts,
        functions,
        routes,
        login,
        jobs,
        migrations: package.migrations.clone(),
        lines,
        toolbox,
    })
}

struct Gen {
    /// Where each function of the package is in the program.
    positions: Vec<usize>,
    consts: Vec<Const>,
    index: HashMap<Const, usize>,
    code: Vec<Instr>,
    /// The line of what is written now, and those of the function so far.
    line: u32,
    lines: Of,
}

impl Gen {
    fn push(&mut self, instr: Instr) {
        if self.line > 0 {
            self.lines.push(self.code.len(), self.line);
        }
        self.code.push(instr);
    }

    fn constant(&mut self, c: Const) {
        let next = self.consts.len();
        let i = *self.index.entry(c.clone()).or_insert(next);
        if i == next {
            self.consts.push(c);
        }
        self.push(Instr::Const(i));
    }

    /// Emits a jump whose target is not known yet and returns its position.
    fn hole(&mut self, jump: fn(usize) -> Instr) -> usize {
        self.push(jump(0));
        self.code.len() - 1
    }

    /// Points the jump at `at` to the next instruction.
    fn land(&mut self, at: usize, jump: fn(usize) -> Instr) {
        let here = self.code.len();
        if let Some(slot) = self.code.get_mut(at) {
            *slot = jump(here);
        }
    }

    fn block(&mut self, stmts: &[Stmt]) -> Result<(), String> {
        for s in stmts {
            match s {
                Stmt::Line(line) => self.line = *line,
                Stmt::Store(slot, e) => {
                    self.expr(e)?;
                    self.push(Instr::Store(*slot));
                }
                Stmt::Return(e) => {
                    match e {
                        Some(e) => self.expr(e)?,
                        None => self.constant(Const::None),
                    }
                    self.push(Instr::Ret);
                }
                Stmt::Expr(e) => {
                    self.expr(e)?;
                    self.push(Instr::Pop);
                }
                Stmt::If(cond, then, other) => {
                    self.expr(cond)?;
                    let (skip, line) = (self.hole(Instr::JmpF), self.line);
                    self.block(then)?;
                    if other.is_empty() {
                        self.land(skip, Instr::JmpF);
                    } else {
                        let end = self.hole(Instr::Jmp);
                        self.land(skip, Instr::JmpF);
                        self.block(other)?;
                        self.land(end, Instr::Jmp);
                    }
                    self.line = line;
                }
                Stmt::While(cond, body) => {
                    let top = self.code.len();
                    self.expr(cond)?;
                    let (end, line) = (self.hole(Instr::JmpF), self.line);
                    self.block(body)?;
                    self.push(Instr::Jmp(top));
                    self.land(end, Instr::JmpF);
                    self.line = line;
                }
            }
        }
        Ok(())
    }

    fn all(&mut self, items: &[Expr]) -> Result<(), String> {
        items.iter().try_for_each(|e| self.expr(e))
    }

    /// `a && b`, or `a || b` as `!a` then a jump: the right side runs only if it decides.
    fn short_circuit(&mut self, a: &Expr, b: &Expr, or: bool) -> Result<(), String> {
        self.expr(a)?;
        if or {
            self.push(Instr::Not);
        }
        let decided = self.hole(Instr::JmpF);
        self.expr(b)?;
        let end = self.hole(Instr::Jmp);
        self.land(decided, Instr::JmpF);
        self.constant(Const::Bool(or));
        self.land(end, Instr::Jmp);
        Ok(())
    }

    fn expr(&mut self, e: &Expr) -> Result<(), String> {
        let instr = match e {
            Expr::Const(c) => {
                self.constant(c.clone());
                return Ok(());
            }
            Expr::And(a, b) => return self.short_circuit(a, b, false),
            Expr::Or(a, b) => return self.short_circuit(a, b, true),
            Expr::Let(bindings, value) => {
                for (slot, e) in bindings {
                    self.expr(e)?;
                    self.push(Instr::Store(*slot));
                }
                return self.expr(value);
            }
            Expr::Block(stmts, value) => {
                let line = self.line;
                self.block(stmts)?;
                self.line = line;
                return self.expr(value);
            }
            Expr::If(cond, a, b) => {
                self.expr(cond)?;
                let skip = self.hole(Instr::JmpF);
                self.expr(a)?;
                let end = self.hole(Instr::Jmp);
                self.land(skip, Instr::JmpF);
                self.expr(b)?;
                self.land(end, Instr::Jmp);
                return Ok(());
            }
            Expr::At(line, e) => {
                let around = std::mem::replace(&mut self.line, *line);
                let done = self.expr(e);
                self.line = around;
                return done;
            }
            Expr::Load(slot) => Instr::Load(*slot),
            Expr::List(items) => {
                // Made once at the start of the program, and not each time.
                if let Some(texts) = texts(items) {
                    self.constant(Const::List(texts));
                    return Ok(());
                }
                self.all(items)?;
                Instr::MkList(items.len())
            }
            Expr::Concat(items) => {
                self.all(items)?;
                Instr::Concat(items.len())
            }
            Expr::Not(a) => {
                self.expr(a)?;
                Instr::Not
            }
            Expr::Neg(a) => {
                self.expr(a)?;
                Instr::Neg
            }
            Expr::Arith(op, a, b) => {
                self.expr(a)?;
                self.expr(b)?;
                Instr::Arith(*op)
            }
            Expr::Cmp(op, a, b) => {
                self.expr(a)?;
                self.expr(b)?;
                Instr::Cmp(*op)
            }
            Expr::Index(a, b) => {
                self.expr(a)?;
                self.expr(b)?;
                Instr::Index
            }
            Expr::Call(function, args) => {
                self.all(args)?;
                let func = self.positions.get(*function).copied();
                let func = func.ok_or_else(|| "call to a missing function".to_string())?;
                Instr::Call { func, argc: args.len() }
            }
            Expr::Builtin(b, args) => {
                self.all(args)?;
                Instr::CallB(*b)
            }
        };
        self.push(instr);
        Ok(())
    }
}

/// The texts of a list or struct in which nothing else stands.
fn texts(items: &[Expr]) -> Option<Vec<String>> {
    fn text(e: &Expr) -> Option<String> {
        match e {
            Expr::Const(Const::Str(text)) => Some(text.clone()),
            Expr::At(_, e) => text(e),
            _ => None,
        }
    }
    items.iter().map(text).collect::<Option<Vec<_>>>().filter(|texts| !texts.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_literal_texts_become_a_constant() {
        let text = |t: &str| Expr::Const(Const::Str(t.into()));
        let line = Expr::At(3, Box::new(text("b")));
        assert_eq!(texts(&[text("a"), line]), Some(vec!["a".into(), "b".into()]));
        assert_eq!(texts(&[text("a"), Expr::Load(0)]), None);
        assert_eq!(texts(&[text("a"), Expr::Const(Const::Int(1))]), None);
        assert_eq!(texts(&[]), None);
    }
}
