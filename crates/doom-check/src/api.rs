//! What a program answers over HTTP, read from its routes and types, for a description that other programs
//! can use (SPEC.md section 14.16).

use crate::answers::{self, Form};
use crate::contracts::expressions;
use crate::routes::{self, Found};
use crate::scope::{self, Scope};
use crate::types::connected::{names, Shaped};
use crate::types::{self, Facts};
use crate::{declared, named, Report};
use doom_code::described::Described;
use doom_code::route::Access;
use doom_syntax::{Expr, ExprKind, Function, Module};
use std::collections::BTreeSet;

/// A program as others see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Api {
    /// What `///` says above the module.
    pub about: String,
    pub entries: Vec<Entry>,
}

/// One route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub method: &'static str,
    pub path: String,
    /// The names of the values in the path.
    pub values: Vec<String>,
    /// The function that answers, without its module.
    pub handler: String,
    pub about: String,
    pub caller: Caller,
    /// The fields of the address that the handler reads.
    pub query: Vec<String>,
    pub body: Body,
    /// Whether it waits in a row that can be full.
    pub aside: bool,
    pub replies: Vec<(u16, Said)>,
}

/// Who may call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    Public,
    Login,
    /// Whom this function lets in, and the header that it looks at, if it looks at one.
    Guard(String, Option<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    None,
    Json(Described),
    /// The fields of a form.
    Form(Vec<String>),
    /// The fields of a form with files, and the files.
    Files(Vec<String>, Vec<String>),
}

/// What an answer holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Html,
    Redirect,
    File,
    /// JSON, of this type if that is known.
    Json(Option<Described>),
}

/// The routes of a package that has no errors. Otherwise nothing is described.
pub fn api(modules: &[Module]) -> Option<Api> {
    let mut report = Report::default();
    let manifests: Vec<_> = modules.iter().map(|m| declared(m, &mut report)).collect();
    let prelude = scope::prelude();
    let modules = named::resolved(modules, &mut report);
    let scope = Scope::new(&modules, &prelude, &mut report);
    let server = routes::resolve(&scope, &manifests, &mut report);
    let facts = types::check(&scope, &server, &mut report);
    if !report.findings.is_empty() {
        return None;
    }
    let names = names(&scope);
    let written = scope.modules.first()?;
    // Routes are found in the order in which they are written.
    let entries = server.routes.iter().enumerate().zip(&written.routes);
    let entries = entries.map(|((at, found), r)| entry(&scope, &facts, &names, at, found, &r.doc)).collect();
    Some(Api { about: written.doc.clone(), entries })
}

fn entry(scope: &Scope, facts: &Facts, names: &[String], at: usize, found: &Found, doc: &str) -> Entry {
    let route = &found.route;
    let function = |at: usize| scope.functions.get(at).map(|(_, f)| *f);
    let handler = function(route.handler);
    let reads = |field: &str| handler.map(|f| fields(f, field)).unwrap_or_default();
    let caller = match route.access {
        Access::Public => Caller::Public,
        Access::Login => Caller::Login,
        Access::Guard(by) => {
            let by = function(by);
            // More than one header is a matter of its own, which only the text can explain.
            let mut headers = by.map(|f| fields(f, "headers")).unwrap_or_default();
            let only = headers.pop().filter(|_| headers.is_empty());
            Caller::Guard(by.map(|f| f.name.clone()).unwrap_or_default(), only)
        }
    };
    let described = |s: &Shaped| s.described(scope, names, &[]);
    let body = match facts.bodies.get(&at).and_then(described) {
        Some(ty) => Body::Json(ty),
        None if route.upload => {
            let files = handler.and_then(|f| Some((f, f.params.last()?)));
            Body::Files(reads("form"), files.map(|(f, p)| keys(f, &|e| is(e, &p.name))).unwrap_or_default())
        }
        None => match reads("form") {
            none if none.is_empty() => Body::None,
            fields => Body::Form(fields),
        },
    };
    let said = |form: Form| match form {
        Form::Html => Said::Html,
        Form::Redirect => Said::Redirect,
        Form::File => Said::File,
        Form::Json(at) => Said::Json(at.and_then(|at| facts.shapes.get(&at)).and_then(described)),
    };
    let own = handler.map_or("", |f| f.doc.as_str());
    Entry {
        method: route.method.name(),
        path: route.path.to_string(),
        values: route.path.names().map(String::from).collect(),
        handler: handler.map(|f| f.name.clone()).unwrap_or_default(),
        about: if doc.is_empty() { own } else { doc }.into(),
        caller,
        query: reads("query"),
        body,
        aside: route.aside,
        replies: answers::of(scope, route.handler)
            .into_iter()
            .map(|(status, form)| (status, said(form)))
            .collect(),
    }
}

fn is(e: &Expr, name: &str) -> bool {
    matches!(&e.kind, ExprKind::Var(n) if n == name)
}

/// What a function reads from `form`, `query` or `headers` of the request that it gets.
fn fields(f: &Function, field: &str) -> Vec<String> {
    let Some(request) = f.params.first() else { return Vec::new() };
    keys(f, &|e| matches!(&e.kind, ExprKind::Field(of, name) if name == field && is(of, &request.name)))
}

/// The texts with which a function looks into a map.
fn keys(f: &Function, map: &dyn Fn(&Expr) -> bool) -> Vec<String> {
    let mut found = BTreeSet::new();
    expressions(&f.body, &mut |e| {
        if let ExprKind::Index(of, key) = &e.kind {
            if let Some(key) = key.plain().filter(|_| map(of)) {
                found.insert(key.to_string());
            }
        }
    });
    found.into_iter().collect()
}
