//! Known security flaws that show in the code itself (SPEC.md section 6.5): secrets written in the
//! source, and password checks whose answer nobody reads. Messages never repeat the text they found.

use crate::scope::Scope;
use crate::Report;
use doom_code::flaws::{holds_key, names_secret};
use doom_code::Builtin;
use doom_syntax::{BinOp, Expr, ExprKind, Stmt, StmtKind, StrLit};
use std::collections::BTreeMap;

const KEY: &str =
    "this text has the form of a key or password, and everyone who has the program can read it; \
                   read it with secret(\"NAME\")";

struct Flaws<'a, 'r> {
    scope: &'a Scope<'a>,
    report: &'r mut Report,
    module: usize,
    /// How often each variable of the current function is read.
    read: BTreeMap<&'a str, usize>,
    /// Variables that hold the answer of a password check.
    answers: Vec<(&'a str, u32)>,
}

pub(crate) fn check(scope: &Scope, report: &mut Report) {
    for (at, module) in scope.modules.iter().enumerate() {
        report.module = at;
        for (_, line) in module.texts.iter().filter(|(text, _)| holds_key(text)) {
            report.error(*line, "B033", KEY);
        }
    }
    let mut flaws = Flaws { scope, report, module: 0, read: BTreeMap::new(), answers: Vec::new() };
    for (at, c) in scope.modules.iter().enumerate().flat_map(|(at, m)| m.consts.iter().map(move |c| (at, c)))
    {
        flaws.report.module = at;
        match &c.value.kind {
            ExprKind::List(items) => items.iter().for_each(|item| flaws.meets(&c.name, item)),
            _ => flaws.meets(&c.name, &c.value),
        }
    }
    for (module, s) in &scope.structs {
        (flaws.module, flaws.report.module) = (*module, *module);
        s.keeps.iter().for_each(|c| flaws.expr(&c.cond));
    }
    for (module, f) in &scope.functions {
        (flaws.module, flaws.report.module) = (*module, *module);
        flaws.read.clear();
        flaws.answers.clear();
        f.contracts.iter().for_each(|c| flaws.expr(&c.cond));
        flaws.block(&f.name, &f.body);
        for (name, line) in std::mem::take(&mut flaws.answers) {
            if !flaws.read.contains_key(name) {
                flaws.report.error(
                    line,
                    "B041",
                    format!("the answer in '{name}' is never read; test it with 'if'"),
                );
            }
        }
    }
    report.module = 0;
}

/// Whether the value is, or can fall back to, text that is written in the source.
fn written(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Match(_, _, a, b) | ExprKind::If(_, a, b) => written(a) || written(b),
        ExprKind::Choose(_, arms) => arms.iter().any(|arm| written(&arm.body)),
        ExprKind::Each(each) => written(&each.value),
        ExprKind::Some(e) => written(e),
        _ => constant(e).is_some_and(|text| !text.is_empty()),
    }
}

/// Whether the result is still mostly the text that was given.
fn keeps(b: Builtin) -> bool {
    matches!(b, Builtin::TextTrim | Builtin::TextLower | Builtin::TextUpper)
}

/// The text of a literal, also if it is put together from several.
fn constant(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Str(t) => joined(t),
        ExprKind::Binary(BinOp::Add, a, b) => Some(constant(a)? + &constant(b)?),
        ExprKind::Call(f, args) => match (Builtin::from_source(f)?, args.first()?) {
            (Builtin::TextJoin, Expr { kind: ExprKind::List(items), .. }) => {
                items.iter().map(constant).collect()
            }
            (b, text) if keeps(b) || b == Builtin::TextReplace => constant(text),
            _ => None,
        },
        _ => None,
    }
}

/// The text of a literal in which only constants stand.
fn joined(t: &StrLit) -> Option<String> {
    if t.holes.iter().any(|hole| hole.written.is_none()) {
        return None;
    }
    let mut out = t.lits.first()?.clone();
    for (hole, lit) in t.holes.iter().zip(t.lits.iter().skip(1)) {
        out += &constant(hole)?;
        out += lit;
    }
    Some(out)
}

/// What the author calls the value.
fn name_of(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Var(name) | ExprKind::Field(_, name) => Some(name),
        ExprKind::Index(_, key) => key.plain(),
        ExprKind::Call(f, args) => match (Builtin::from_source(f)?, args.first()?) {
            (Builtin::Input, name) => name.plain(),
            (Builtin::Secret, _) => Some("secret"),
            (Builtin::Str | Builtin::Expect | Builtin::Hash, value) => name_of(value),
            (b, value) if keeps(b) => name_of(value),
            _ => None,
        },
        _ => None,
    }
}

impl<'a> Flaws<'a, '_> {
    /// `value` is stored under, compared with or passed as `name`.
    fn meets(&mut self, name: &str, value: &Expr) {
        if names_secret(name) && written(value) {
            let msg = format!(
                "'{name}' gets its value from the source, and everyone who has the program can read it; \
                 read it with secret(\"NAME\"), or rename it if it is not a secret"
            );
            self.report.error(value.line, "B033", msg);
        }
    }

    fn compared(&mut self, a: &Expr, b: &Expr) {
        for (named, value) in [(a, b), (b, a)] {
            self.meets(name_of(named).unwrap_or_default(), value);
        }
    }

    fn block(&mut self, function: &str, stmts: &'a [Stmt]) {
        for s in stmts {
            match &s.kind {
                StmtKind::Let(name, e) | StmtKind::LetElse(name, e, _) => {
                    if matches!(&e.kind, ExprKind::Call(f, _) if f == Builtin::PasswordVerify.name() || f == Builtin::SecretEquals.name())
                    {
                        self.answers.push((name, s.line));
                    }
                    self.meets(name, e);
                    self.expr(e);
                }
                StmtKind::Assign(name, e) => {
                    self.meets(name, e);
                    self.expr(e);
                }
                StmtKind::Return(e) => {
                    if let Some(e) = e {
                        self.meets(function, e);
                        self.expr(e);
                    }
                }
                _ => s.expr().into_iter().for_each(|e| self.expr(e)),
            }
            s.claims().for_each(|c| self.expr(c));
            s.blocks().for_each(|b| self.block(function, b));
        }
    }

    fn call(&mut self, name: &str, args: &'a [Expr]) {
        if Builtin::from_source(name) == Some(Builtin::Put) {
            if let [_, key, value] = args {
                self.meets(key.plain().unwrap_or_default(), value);
            }
        } else if Builtin::from_source(name) == Some(Builtin::SecretEquals) {
            if let [a, b] = args {
                self.compared(a, b);
            }
        } else if matches!(Builtin::from_source(name), Some(Builtin::PasswordHash | Builtin::AccountCreate)) {
            if let [value] | [_, value] = args {
                if written(value) {
                    let msg = "this password is written in the source, and everyone who has the program can read it; \
                               read it with secret(\"NAME\")";
                    self.report.error(value.line, "B033", msg);
                }
            }
        } else if let Some(i) = self.scope.known_function(self.module, name) {
            let params = self.scope.functions.get(i).map_or(&[][..], |(_, f)| f.params.as_slice());
            for (param, value) in params.iter().zip(args) {
                self.meets(&param.name, value);
            }
        }
    }

    fn expr(&mut self, e: &'a Expr) {
        // Every literal was looked at by itself. This finds a key that is put together from several.
        if constant(e).is_some_and(|text| holds_key(&text)) {
            self.report.error(e.line, "B033", KEY);
        }
        match &e.kind {
            ExprKind::Var(name) => *self.read.entry(name).or_default() += 1,
            ExprKind::Binary(BinOp::Eq | BinOp::Ne, a, b) => self.compared(a, b),
            ExprKind::Call(name, args) => self.call(name, args),
            ExprKind::Struct(_, fields) | ExprKind::With(_, fields) => {
                fields.iter().for_each(|(name, value)| self.meets(name, value));
            }
            ExprKind::Variant(at, n, values) => {
                let variant = self.scope.enums.get(*at).and_then(|(_, e)| e.variants.get(*n));
                values.iter().for_each(|value| self.meets(variant.map_or("", |v| &v.name), value));
            }
            _ => {}
        }
        e.children(&mut |child| self.expr(child));
    }
}
