//! What structs promise, as code (SPEC.md section 6.9). A value that the program makes is checked where it is
//! made. One that comes from outside, from JSON or the database, can hold others, so functions that the
//! compiler adds go through all of it.

use super::lists::Made;
use super::{ensures, item, len, unresolved, Lower, Res};
use crate::contracts::{self, Promises};
use crate::scope::Scope;
use crate::Finding;
use doom_code::ir::{self, Expr as Ir, Stmt as IrStmt};
use doom_code::{Arith, Builtin, Cmp, Const};
use doom_syntax::{Expr, ExprKind, TypeExpr};
use std::collections::{BTreeMap, HashMap};

/// The parts of all promises of a program together, each counted once wherever it is checked. An `ensures`
/// stands before every `return` and a promise wherever a value is made, so long ones and many of these
/// multiply.
const MAX_PARTS: usize = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Around {
    List,
    Map,
    Option,
}

/// A type with a struct inside, such as `List[Option[Order]]`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Holder {
    around: Vec<Around>,
    of: usize,
}

/// What the functions of a program share while they are taken apart, for the promises of its structs.
pub(super) struct Kept<'a> {
    promises: Promises<'a>,
    /// Parts that are left of [`MAX_PARTS`].
    room: usize,
    /// Where the function for a type is among all functions.
    places: BTreeMap<Holder, usize>,
}

impl<'a> Kept<'a> {
    pub fn new(scope: &'a Scope<'a>) -> Self {
        Kept { promises: Promises::new(scope), room: MAX_PARTS, places: BTreeMap::new() }
    }
}

impl Made<'_> {
    /// Takes the size of code that a contract adds.
    pub fn pay(&mut self, parts: usize, line: u32, what: &str) -> Res<()> {
        let msg = || format!("{what} for contracts of this size");
        let left = self.kept.room.checked_sub(parts);
        self.kept.room = left.ok_or_else(|| Finding { module: 0, line, code: "B001", msg: msg() })?;
        Ok(())
    }
}

/// `if !holds { return false }`.
fn refuse(holds: Ir) -> IrStmt {
    let answer = IrStmt::Return(Some(Ir::Const(Const::Bool(false))));
    IrStmt::If(Ir::Not(Box::new(holds)), vec![answer], Vec::new())
}

impl<'a> Lower<'a, '_> {
    /// The type `ty` of a module, if a value of it can hold a struct with a promise.
    fn holder(&self, module: usize, ty: &TypeExpr) -> Option<Holder> {
        let mut around = Vec::new();
        let mut ty = ty;
        while let Some(inner) = &ty.arg {
            around.push(match ty.name.as_str() {
                "List" => Around::List,
                "Map" => Around::Map,
                _ => Around::Option,
            });
            ty = inner;
        }
        let of = self.scope.known_structure(module, &ty.name)?;
        self.made.kept.promises.held(of).next().map(|_| Holder { around, of })
    }

    /// The function that says whether a value of this type keeps every promise in it.
    fn keeper(&mut self, holder: &Holder, line: u32) -> Res<usize> {
        if let Some(at) = self.made.kept.places.get(holder) {
            return Ok(*at);
        }
        let (module, s) = self.scope.structs.get(holder.of).ok_or_else(|| unresolved(line))?;
        let around: String = holder.around.iter().map(|a| format!("{a:?}_")).collect();
        let (at, name) = self.made.reserve(*module, &format!("keeps_{around}{}", s.name));
        self.made.kept.places.insert(holder.clone(), at);
        let fresh = Lower::new((*module, &s.name), self.scope, self.facts, self.made);
        // Whoever makes the value is stopped, and not this function.
        let mut inner = Lower { used: 1, elsewhere: true, ..fresh };
        let mut body = Vec::new();
        inner.keeps_all(holder, line, &mut body)?;
        body.push(IrStmt::Return(Some(Ir::Const(Const::Bool(true)))));
        // A function of another module may ask too.
        let (public, nlocals) = (true, inner.used);
        let (line, inner) = (0, true);
        let made = ir::Function { module: *module, name, public, params: 1, nlocals, body, line, inner };
        self.made.fill(at, made);
        Ok(at)
    }

    /// Whether the value in `slot` keeps what its struct promises. `None` if it promises nothing.
    pub(super) fn promise(&mut self, of: usize, slot: usize, line: u32) -> Res<Option<Ir>> {
        let scope = self.scope;
        let Some((module, s)) = scope.structs.get(of).filter(|(_, s)| !s.keeps.is_empty()) else {
            return Ok(None);
        };
        let mut calls = false;
        let mut parts = 0;
        for c in &s.keeps {
            contracts::inside(&c.cond, &mut |e| {
                parts += 1;
                calls |= match &e.kind {
                    ExprKind::Call(f, _) => Builtin::from_source(f).is_none(),
                    // The compiler makes a function for each of these.
                    ExprKind::Each(_) | ExprKind::VariantParse(..) => true,
                    _ => false,
                };
            });
        }
        // The functions of another module can be private.
        if calls && *module != self.module {
            let function = self.keeper(&Holder { around: Vec::new(), of }, line)?;
            return Ok(Some(Ir::Call(function, vec![Ir::Load(slot)])));
        }
        let what = format!("values of '{}' are made in too many places", s.name);
        self.made.pay(parts, line, &what)?;
        let mut names: HashMap<&'a str, usize> = HashMap::new();
        let mut fields = Vec::new();
        for (at, f) in s.fields.iter().enumerate() {
            if s.keeps.iter().any(|c| contracts::mentions(&c.cond, &f.name)) {
                let field = self.temporary();
                names.insert(&f.name, field);
                fields.push((field, item(slot, at)));
            }
        }
        let names = std::mem::replace(&mut self.names, names);
        let home = std::mem::replace(&mut self.module, *module);
        let elsewhere = self.elsewhere;
        self.elsewhere |= home != *module;
        let found: Res<Vec<Ir>> = s.keeps.iter().map(|c| self.expr(&c.cond)).collect();
        (self.names, self.module, self.elsewhere) = (names, home, elsewhere);
        self.free.extend(fields.iter().map(|f| f.0));
        let both = |a, b| Ir::And(Box::new(a), Box::new(b));
        let holds = found?.into_iter().reduce(both).ok_or_else(|| unresolved(line))?;
        Ok(Some(Ir::Let(fields, Box::new(holds))))
    }

    /// A value that was just made. The program is stopped if it does not keep what its struct promises.
    // On its own, because every nested expression would need its room on the stack too.
    #[inline(never)]
    pub(super) fn promised(&mut self, of: usize, built: Ir, line: u32) -> Res<Ir> {
        if self.scope.structs.get(of).is_none_or(|(_, s)| s.keeps.is_empty()) {
            return Ok(built);
        }
        let slot = self.temporary();
        let holds = self.promise(of, slot, line)?;
        self.free.push(slot);
        Ok(match holds {
            None => built,
            Some(holds) => checked(slot, built, holds),
        })
    }

    /// A value from outside. `refused` is what becomes of one that does not keep every promise in it.
    // On its own, because every nested expression would need its room on the stack too.
    #[inline(never)]
    pub(super) fn received(&mut self, e: &'a Expr, ty: &TypeExpr, built: Ir) -> Res<Ir> {
        let Some(mut holder) = self.holder(self.module, ty) else { return Ok(built) };
        let slot = self.temporary();
        self.free.push(slot);
        let value = || Box::new(Ir::Load(slot));
        let mut keeps =
            |holder: &Holder, value| -> Res<Ir> { Ok(Ir::Call(self.keeper(holder, e.line)?, vec![value])) };
        Ok(match &e.kind {
            // The rows of a query. The program put them there, so it is a fault of the program.
            ExprKind::Query(..) => {
                holder.around.insert(0, Around::List);
                checked(slot, built, keeps(&holder, Ir::Load(slot))?)
            }
            ExprKind::Read(..) => {
                let some = Ir::Cmp(Cmp::Eq, len(slot), Box::new(Ir::Const(Const::Int(1))));
                let wrong = Ir::Not(Box::new(keeps(&holder, item(slot, 0))?));
                let none = Ir::Builtin(Builtin::JsonRead, nothing(&built));
                let wrong = Ir::And(Box::new(some), Box::new(wrong));
                Ir::Let(vec![(slot, built)], Box::new(Ir::If(Box::new(wrong), Box::new(none), value())))
            }
            _ => {
                let holds = keeps(&holder, Ir::Load(slot))?;
                let stop = Ir::Builtin(Builtin::JsonParse, nothing(&built));
                Ir::Let(vec![(slot, built)], Box::new(Ir::If(Box::new(holds), value(), Box::new(stop))))
            }
        })
    }

    /// The function that says whether values of these types, one for each parameter, keep every promise in them.
    /// `None` if there is none to keep.
    pub(super) fn arguments(&mut self, types: &[&TypeExpr], line: u32) -> Res<Option<usize>> {
        let mut checks = Vec::new();
        for (at, ty) in types.iter().enumerate() {
            if let Some(holder) = self.holder(self.module, ty) {
                checks.push((at, self.keeper(&holder, line)?));
            }
        }
        if let ([(_, only)], [_]) = (checks.as_slice(), types) {
            return Ok(Some(*only));
        }
        if checks.is_empty() {
            return Ok(None);
        }
        let mut body: Vec<IrStmt> =
            checks.into_iter().map(|(at, keeps)| refuse(Ir::Call(keeps, vec![Ir::Load(at)]))).collect();
        body.push(IrStmt::Return(Some(Ir::Const(Const::Bool(true)))));
        let (at, name) = self.made.reserve(self.module, "keeps_arguments");
        let (module, params) = (self.module, types.len());
        let made =
            ir::Function { module, name, public: true, params, nlocals: params, body, line: 0, inner: true };
        self.made.fill(at, made);
        Ok(Some(at))
    }

    /// Statements that return `false` if the parameter does not keep every promise in it.
    fn keeps_all(&mut self, holder: &Holder, line: u32, out: &mut Vec<IrStmt>) -> Res<()> {
        let Some((first, rest)) = holder.around.split_first() else {
            let scope = self.scope;
            let (module, s) = scope.structs.get(holder.of).ok_or_else(|| unresolved(line))?;
            for (at, f) in s.fields.iter().enumerate() {
                if let Some(inner) = self.holder(*module, &f.ty) {
                    out.push(refuse(Ir::Call(self.keeper(&inner, line)?, vec![item(0, at)])));
                }
            }
            // Last, because it may rely on what its fields keep.
            if let Some(holds) = self.promise(holder.of, 0, line)? {
                out.push(refuse(holds));
            }
            return Ok(());
        };
        let inner = Holder { around: rest.to_vec(), of: holder.of };
        let inner = self.keeper(&inner, line)?;
        if *first == Around::Option {
            let some = Ir::Cmp(Cmp::Eq, len(0), Box::new(Ir::Const(Const::Int(1))));
            out.push(IrStmt::If(some, vec![refuse(Ir::Call(inner, vec![item(0, 0)]))], Vec::new()));
            return Ok(());
        }
        let (list, at) = (self.temporary(), self.temporary());
        let keys = Ir::Builtin(Builtin::Keys, vec![Ir::Load(0)]);
        out.push(IrStmt::Store(list, if *first == Around::Map { keys } else { Ir::Load(0) }));
        out.push(IrStmt::Store(at, Ir::Const(Const::Int(0))));
        let mut value = Ir::Index(Box::new(Ir::Load(list)), Box::new(Ir::Load(at)));
        if *first == Around::Map {
            let found = Ir::Index(Box::new(Ir::Load(0)), Box::new(value));
            value = Ir::Index(Box::new(found), Box::new(Ir::Const(Const::Int(0))));
        }
        let next = Ir::Arith(Arith::Add, Box::new(Ir::Load(at)), Box::new(Ir::Const(Const::Int(1))));
        let body = vec![refuse(Ir::Call(inner, vec![value])), IrStmt::Store(at, next)];
        out.push(IrStmt::While(Ir::Cmp(Cmp::Lt, Box::new(Ir::Load(at)), len(list)), body));
        Ok(())
    }
}

fn checked(slot: usize, built: Ir, holds: Ir) -> Ir {
    Ir::Block(vec![IrStmt::Store(slot, built), ensures(holds)], Box::new(Ir::Load(slot)))
}

/// The arguments of `json.parse` or `json.read`, with a text that is no JSON: a value that breaks a promise
/// has the same end as one of the wrong form.
fn nothing(built: &Ir) -> Vec<Ir> {
    let mut args = if let Ir::Builtin(_, args) = built { args.clone() } else { Vec::new() };
    args.splice(..args.len().min(1), [Ir::Const(Const::Str(String::new()))]);
    args
}
