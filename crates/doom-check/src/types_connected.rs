//! The types that cross into JSON: bodies of routes, arguments of tools and schemas for models (SPEC.md
//! sections 14.1, 14.16 and 14.17).

use super::{Id, Ty, Types, ANSWER, ERROR, INT, JSON};
use crate::routes::Found;
use crate::scope::{Scope, REQUEST};
use crate::tools::FoundTool;
use doom_code::described::{fits, held, Described, ABOUT};
use doom_code::route::Access;
use doom_code::shape::{Shape, Type};
use doom_syntax::TypeExpr;
use std::collections::HashSet;

/// Stands for the arguments of a tool among the structs of a shape.
const OWN: usize = usize::MAX;

/// A type as [`doom_code::shape`] writes it, and the structs that it mentions, in the same order.
#[derive(Debug, Clone, Default)]
pub(crate) struct Shaped {
    pub texts: Vec<String>,
    pub structs: Vec<usize>,
}

/// One name for each struct of the package, for everybody who reads a schema. Two modules can have a struct
/// of the same name.
pub(crate) fn names(scope: &Scope) -> Vec<String> {
    let mut taken = HashSet::new();
    let one = |(at, (module, s)): (usize, &(usize, &doom_syntax::Struct))| {
        let twice = scope.structs.iter().enumerate().any(|(i, (_, other))| i != at && other.name == s.name);
        let owner = scope.modules.get(*module).map_or("", |m| m.name.as_str());
        let mut name = if twice && *module != 0 { format!("{owner}_{}", s.name) } else { s.name.clone() };
        while !taken.insert(name.clone()) {
            name.push('_');
        }
        name
    };
    scope.structs.iter().enumerate().map(one).collect()
}

impl Shaped {
    pub fn shape(&self) -> Option<Shape> {
        Shape::parse(&self.texts.iter().map(String::as_str).collect::<Vec<_>>())
    }

    /// The type with what the source says about it. `own` are the descriptions of the arguments of a tool.
    pub fn described(&self, scope: &Scope, names: &[String], own: &[String]) -> Option<Described> {
        let mut about = Vec::new();
        for at in &self.structs {
            if *at == OWN {
                about.extend([String::new(), String::new()]);
                about.extend_from_slice(own);
                continue;
            }
            let (_, s) = scope.structs.get(*at)?;
            about.extend([names.get(*at)?.clone(), s.doc.clone()]);
            about.extend(s.fields.iter().map(|f| f.doc.clone()));
        }
        let [texts, about] = [&self.texts, &about].map(|l| l.iter().map(String::as_str).collect::<Vec<_>>());
        Described::parse(&texts, &about)
    }
}

fn readable(shaped: Shaped) -> Result<Shaped, String> {
    if shaped.shape().is_some_and(|s| s.holds_json()) {
        return Err("Json is a text that is ready to be sent; what is read has a type with fields".into());
    }
    Ok(shaped)
}

/// Why no service holds a model to this form, if that is so.
fn unfit(shape: &Shape) -> Option<&'static str> {
    if !matches!(shape.root, Type::Struct(_)) {
        return Some("a model answers in the form of a struct; put the value into a field of one");
    }
    let map = |ty: &Type| {
        let mut ty = ty;
        while let Type::List(inner) | Type::Option(inner) = ty {
            ty = inner;
        }
        matches!(ty, Type::Map(_))
    };
    if shape.structs.iter().flatten().any(|(_, ty)| map(ty)) {
        return Some(
            "a model has to know the name of every field, so there can be no Map; use a List of a struct",
        );
    }
    // Sets aside structs that hold none of the others left, until only those remain that hold themselves.
    let mut left: Vec<usize> = (0..shape.structs.len()).collect();
    loop {
        let holds = |at: &usize| {
            let fields = shape.structs.get(*at).into_iter().flatten();
            fields.filter_map(|(_, ty)| held(ty)).any(|to| left.contains(&to))
        };
        let kept: Vec<usize> = left.iter().copied().filter(holds).collect();
        if kept.len() == left.len() {
            break;
        }
        left = kept;
    }
    (!left.is_empty()).then_some(
        "a type that holds itself has no schema for a model; use a List in which each item names another one",
    )
}

impl<'a> Types<'a, '_> {
    /// The shape of a type that crosses into or out of JSON, or why it cannot.
    pub(super) fn shaped(&self, t: Id) -> Result<Shaped, String> {
        let mut met = Vec::new();
        let root = self.json(t, &mut met)?;
        self.fields(root, met, &[])
    }

    /// The same for a type that is read.
    pub(super) fn read(&self, t: Id) -> Result<Shaped, String> {
        self.shaped(t).and_then(readable)
    }

    /// Structs in the order they are met. Each is described once, so they may hold each other.
    fn fields(&self, root: String, mut met: Vec<usize>, own: &[(&'a str, Id)]) -> Result<Shaped, String> {
        let mut texts = vec![root];
        while let Some(s) = met.get(texts.len() - 1).copied() {
            let fields = if s == OWN { own } else { self.structs.get(s).map_or(&[][..], Vec::as_slice) };
            let mut found = Vec::with_capacity(fields.len());
            for (name, t) in fields {
                let of = if s == OWN { "argument" } else { "field" };
                let owner = if s == OWN { String::new() } else { format!(" of {}", self.struct_name(s)) };
                let text = self.json(*t, &mut met).map_err(|e| format!("{of} '{name}'{owner}: {e}"))?;
                found.push(format!("{name}:{text}"));
            }
            texts.push(found.join(","));
        }
        Ok(Shaped { texts, structs: met })
    }

    /// Descriptions become a part of the artifact, so they have a limit.
    fn all_told(&mut self, shaped: &Shaped) {
        let scope = self.scope;
        for (module, s) in shaped.structs.iter().filter_map(|at| scope.structs.get(*at)) {
            if [&s.doc].into_iter().chain(s.fields.iter().map(|f| &f.doc)).any(|doc| !fits(doc)) {
                let here = std::mem::replace(&mut self.report.module, *module);
                self.report.error(s.line, "B001", format!("a description has at most {ABOUT} characters"));
                self.report.module = here;
            }
        }
    }

    /// `json.schema[T]()`.
    pub(super) fn schema(&mut self, ty: &TypeExpr, at: u32, line: u32) -> Id {
        let t = self.written(ty);
        if self.kind(t) == Ty::Error {
            return ERROR;
        }
        let fit = |s: Shaped| match s.shape().as_ref().and_then(unfit) {
            Some(why) => Err(why.to_string()),
            None => Ok(s),
        };
        match self.read(t).and_then(fit) {
            Err(why) => self.error(line, format!("json.schema[...]: {why}")),
            Ok(shaped) => {
                self.all_told(&shaped);
                self.facts.shapes.insert((self.module, at), shaped);
                JSON
            }
        }
    }

    /// The last parameter of the handler of the route with this number is the JSON that the route takes. Says
    /// whether it can be.
    pub(super) fn body_of(&mut self, route: usize, found: &Found) -> bool {
        let params = self.signatures.get(found.route.handler).map(|(params, _)| params.clone());
        let Some(last) = params.and_then(|p| p.last().copied()) else { return false };
        // Another check says that the request itself is no body.
        if !matches!(self.kind(last), Ty::Struct(s) if s != REQUEST)
            && !matches!(self.kind(last), Ty::List(_) | Ty::Map(_))
        {
            return false;
        }
        match self.read(last) {
            Ok(shaped) => drop(self.facts.bodies.insert(route, shaped)),
            Err(why) => {
                self.error(found.line, format!("{} takes JSON: {why}", found.shown()));
            }
        }
        true
    }

    /// The parameters of a function become the arguments of a tool. The first one says who is calling, if the
    /// tool has a guard.
    pub(super) fn tool(&mut self, at: usize, found: &FoundTool) {
        self.enter(0);
        let scope = self.scope;
        let signed_in = found.access != Access::Public;
        let Some((params, result)) = self.signatures.get(found.handler).cloned() else { return };
        let Some((_, f)) = scope.functions.get(found.handler) else { return };
        if !matches!(self.kind(result), Ty::Json | Ty::Str | Ty::Answer | Ty::Error) {
            let msg = format!(
                "{} needs a function that answers with Json, Str, or an Answer that json.answer() makes, found {}",
                found.shown(),
                self.show(result)
            );
            self.error(found.line, msg);
        }
        let skip = usize::from(signed_in);
        if signed_in && !params.first().is_some_and(|p| matches!(self.kind(*p), Ty::Str | Ty::Error)) {
            let msg = format!(
                "{} has a guard, so the first parameter of '{}' is 'user: Str', which says who is calling",
                found.shown(),
                f.name
            );
            self.error(found.line, msg);
        }
        let own: Vec<(&'a str, Id)> =
            f.params.iter().map(|p| p.name.as_str()).zip(params.iter().copied()).skip(skip).collect();
        if own.iter().any(|(_, t)| self.kind(*t) == Ty::Struct(REQUEST)) {
            let msg = format!(
                "{} gets its arguments as parameters and no Request: '{}' has them after 'user: Str', if there \
                 is a guard",
                found.shown(),
                f.name
            );
            self.error(found.line, msg);
            return;
        }
        if f.params.iter().any(|p| !fits(&p.doc)) {
            self.report.error(f.line, "B001", format!("a description has at most {ABOUT} characters"));
        }
        match self.fields("1".into(), vec![OWN], &own).and_then(readable) {
            Ok(shaped) => {
                self.all_told(&shaped);
                self.facts.arguments.insert(at, shaped);
            }
            Err(why) => drop(self.error(found.line, format!("{}: {why}", found.shown()))),
        }
        if let Some(guard) = found.guard() {
            self.guard(guard, &found.shown(), found.line);
        }
    }

    /// `json.answer(status, x)`.
    pub(super) fn json_answer(&mut self, types: &[Id], line: u32) -> Id {
        if let [status, _] = types {
            self.want(*status, INT, "the status of json.answer()", line);
        }
        ANSWER
    }
}
