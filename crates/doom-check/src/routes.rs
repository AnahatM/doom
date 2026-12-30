//! The routes of a web server (SPEC.md section 14): what each entry names, and that every entry says
//! who may use it.

use crate::scope::Scope;
use crate::Report;
use doom_code::route::{Access, Login, Method, Path, Route};
use doom_code::{Cap, Manifest};
use doom_syntax::{Access as Written, StrLit};

/// A route whose names all mean something.
pub(crate) struct Found {
    pub route: Route,
    pub line: u32,
}

impl Found {
    /// How messages call it.
    pub fn shown(&self) -> String {
        format!("{} {}", self.route.method.name(), self.route.path)
    }
}

/// What the entry module says about the server.
#[derive(Default)]
pub(crate) struct Server {
    pub routes: Vec<Found>,
    /// The log-in and the line that declares it.
    pub login: Option<(Login, u32)>,
}

/// A path as the author wrote it.
fn text(t: &StrLit) -> Result<String, &'static str> {
    if t.lits.iter().any(|l| l.contains(['{', '}'])) {
        return Err("a value in a path is written {name}");
    }
    let mut text = String::new();
    let mut holes = t.holes.iter();
    for lit in &t.lits {
        text.push_str(lit);
        if let Some(name) = holes.next() {
            text.push_str(&format!("{{{name}}}"));
        }
    }
    Ok(text)
}

/// The log-in of the entry module, if every name in it means something.
fn login(scope: &Scope, report: &mut Report) -> Option<(Login, u32)> {
    let mut all = scope.modules.first()?.logins.iter();
    let l = all.next()?;
    for other in all {
        let msg = format!("a program has one log-in, and line {} declares it already", l.line);
        report.error(other.line, "B005", msg);
    }
    let path = text(&l.path).and_then(|p| Login::path(&p));
    let path = path.map_err(|why| report.error(l.line, "B001", why)).ok();
    let mut function =
        |name: &str| scope.function(0, name).map_err(|why| report.error(l.line, "B003", why)).ok();
    let (account, page) = (function(&l.account), function(&l.page));
    Some((Login { path: path?, account: account?, page: page? }, l.line))
}

pub(crate) fn resolve(scope: &Scope, manifests: &[Manifest], report: &mut Report) -> Server {
    let mut found: Vec<Found> = Vec::new();
    let login = login(scope, report);
    let declared = scope.modules.first().is_some_and(|m| !m.logins.is_empty());
    for (at, module) in scope.modules.iter().enumerate().rev() {
        report.module = at;
        let lines = module.routes.iter().map(|r| r.line).chain(module.logins.iter().map(|l| l.line));
        for line in lines {
            if at != 0 {
                let msg = "routes stand in the module that is run, so that one file shows everything that can be reached";
                report.error(line, "B001", msg);
            } else if !manifests.first().is_some_and(|m| m.contains_key(&Cap::HttpServe)) {
                let msg = "a server needs capability 'http.serve', which this module does not declare";
                report.error(line, "B010", msg);
            }
        }
        for r in module.routes.iter().filter(|_| at == 0) {
            let method = Method::from_name(&r.method);
            if method.is_none() {
                let known = Method::ALL.map(Method::name).join(", ");
                report.error(r.line, "B001", format!("unknown method '{}'; there are {known}", r.method));
            }
            let path = text(&r.path).and_then(|p| Path::parse(&p));
            let path = path.map_err(|why| report.error(r.line, "B001", why)).ok();
            let mut function =
                |name: &str| scope.function(at, name).map_err(|why| report.error(r.line, "B003", why)).ok();
            let handler = function(&r.handler);
            let access = match &r.access {
                Written::Public => Some(Access::Public),
                Written::Guard(by) => function(by).map(Access::Guard),
                Written::Login => Some(Access::Login),
            };
            if r.access == Written::Login && !declared {
                let msg = "this module declares no log-in; write login \"/login\" => account, page, where \
                           account finds the password hash of a person and page makes the page around the form";
                report.error(r.line, "B001", msg);
            }
            let (Some(method), Some(path), Some(handler), Some(access)) = (method, path, handler, access)
            else {
                continue;
            };
            let route =
                Found { route: Route { method, path, access, shared: r.shared, handler }, line: r.line };
            if login.as_ref().is_some_and(|(l, _)| l.owns(&route.route.path)) {
                let msg = format!("{} is a request that the log-in answers", route.shown());
                report.error(r.line, "B005", msg);
            }
            if let Some(other) = found.iter().find(|f| f.route.meets(&route.route)) {
                let msg = format!(
                    "{} could answer the same request as {} in line {}",
                    route.shown(),
                    other.shown(),
                    other.line
                );
                report.error(r.line, "B005", msg);
            }
            found.push(route);
        }
    }
    report.module = 0;
    if let Some(l) = scope.modules.first().and_then(|m| m.logins.first()) {
        if !scope.modules.iter().flat_map(|m| &m.routes).any(|r| r.access == Written::Login) {
            let msg =
                "this log-in protects nothing; write 'login' in the routes for people who are signed in";
            report.error(l.line, "B013", msg);
        }
    }
    Server { routes: found, login }
}
