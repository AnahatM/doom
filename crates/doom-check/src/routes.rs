//! The routes of a web server and its jobs (SPEC.md section 14): what each entry names, and that every route
//! says who may use it.

use crate::scope::Scope;
use crate::tools::{self, Tools};
use crate::Report;
use doom_code::accounts::{self, Accounts, Factor, Keeper, Mail};
use doom_code::job::{self, Job, When};
use doom_code::route::{alone, Access, Live, Login, Method, Path, Route};
use doom_code::{Cap, Manifest};
use doom_syntax::{Access as Written, ExprKind, Keeper as Kept, Live as Asks, SecondFactor, StrLit};

/// A route whose names all mean something.
pub(crate) struct Found {
    pub route: Route,
    /// Whether it takes JSON. The types say of which type.
    pub json: bool,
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
    /// Each job and its line.
    pub jobs: Vec<(Job, u32)>,
    pub tools: Tools,
}

/// A path as the author wrote it.
pub(crate) fn text(t: &StrLit) -> Result<String, &'static str> {
    if t.lits.iter().any(|l| l.contains(['{', '}'])) {
        return Err("a value in a path is written {name}");
    }
    let mut text = String::new();
    let mut holes = t.holes.iter();
    for lit in &t.lits {
        text.push_str(lit);
        if let Some(hole) = holes.next() {
            let ExprKind::Var(name) = &hole.kind else {
                return Err("a value in a path has a name without a dot");
            };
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
    let page = function(&l.page);
    let keeper = match &l.keeper {
        Kept::Program(account) => function(account).map(Keeper::Program),
        Kept::Runtime(a) => kept(a, l.line, report).map(Keeper::Runtime),
    };
    Some((Login { path: path?, keeper: keeper?, page: page? }, l.line))
}

/// The accounts that the runtime keeps.
fn kept(a: &doom_syntax::Accounts, line: u32, report: &mut Report) -> Option<Accounts> {
    let factor = match a.second_factor {
        None => Factor::None,
        Some(SecondFactor::Allowed) => Factor::Allowed,
        Some(SecondFactor::Required) => Factor::Required,
    };
    if let Some(why) = a.mail.as_ref().and_then(|site| Mail::site(site).err()) {
        report.error(line, "B001", why);
        return None;
    }
    Some(Accounts { factor, mail: a.mail.clone().map(|site| Mail { site, open: a.open }) })
}

/// What accounts of the runtime need: a database to be kept in, and a way to send mail.
fn needed(server: &Option<(Login, u32)>, manifests: &[Manifest], report: &mut Report) {
    let Some((Login { keeper: Keeper::Runtime(accounts), .. }, line)) = server else { return };
    let has = |cap| manifests.first().is_some_and(|m| m.contains_key(&cap));
    if !has(Cap::Db) {
        let msg =
            "Doom keeps the accounts in the database, so this module needs capability 'db', which it does \
                   not declare";
        report.error(*line, "B010", msg);
    }
    if accounts.mail.is_some() && !has(Cap::Mail) {
        let msg = "links by e-mail need capability 'mail' with the server that takes them, such as \
                   mail(\"smtp.example.com\"), which this module does not declare";
        report.error(*line, "B010", msg);
    }
}

/// The jobs of the entry module, if every name in them means something.
fn jobs(scope: &Scope, report: &mut Report) -> Vec<(Job, u32)> {
    let mut found: Vec<(Job, u32)> = Vec::new();
    let Some(module) = scope.modules.first() else { return found };
    for j in &module.jobs {
        let when = if j.daily { When::daily(&j.time) } else { When::every(&j.time) };
        let when = when.map_err(|why| report.error(j.line, "B001", why)).ok();
        let handler = scope.function(0, &j.handler).map_err(|why| report.error(j.line, "B003", why)).ok();
        let (Some(when), Some(handler)) = (when, handler) else { continue };
        let job = Job { when, handler };
        if let Some((_, line)) = found.iter().find(|(other, _)| *other == job) {
            report.error(j.line, "B005", format!("line {line} runs the same function at the same time"));
        }
        found.push((job, j.line));
    }
    let Some(first) = module.jobs.first() else { return found };
    if module.jobs.len() > job::MOST {
        report.error(first.line, "B001", format!("a program has at most {} jobs", job::MOST));
    }
    if scope.modules.iter().all(|m| m.routes.is_empty() && m.toolboxes.is_empty()) {
        let msg = "jobs run beside a server, and a program without a route ends after main; add a route, or do this in main";
        report.error(first.line, "B001", msg);
    }
    found
}

pub(crate) fn resolve(scope: &Scope, manifests: &[Manifest], report: &mut Report) -> Server {
    let mut found: Vec<Found> = Vec::new();
    let login = login(scope, report);
    needed(&login, manifests, report);
    let declared = scope.modules.first().is_some_and(|m| !m.logins.is_empty());
    let fresh = scope.modules.first().is_some_and(|m| m.routes.iter().any(|r| r.fresh.is_some()));
    let pages = login.as_ref().map(|(l, _)| l.pages(fresh)).unwrap_or_default();
    for (at, module) in scope.modules.iter().enumerate().rev() {
        report.module = at;
        let lines = module.routes.iter().map(|r| r.line).chain(module.logins.iter().map(|l| l.line));
        for line in lines.chain(module.jobs.iter().map(|j| j.line)) {
            if at != 0 {
                let msg = "routes and jobs stand in the module that is run, so that one file shows everything that can happen";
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
            if r.upload && method.is_some_and(|m| !m.uploads()) {
                report.error(r.line, "B001", "only a route with POST or PUT takes files");
            }
            if r.json && method.is_some_and(|m| !m.takes_json()) {
                report.error(r.line, "B001", "only a route with POST, PUT or PATCH takes JSON");
            }
            let live = match &r.live {
                Asks::No => Live::No,
                Asks::Asked => Live::Asked,
                Asks::Every(time) => {
                    Live::every(time).map_err(|why| report.error(r.line, "B001", why)).unwrap_or_default()
                }
            };
            if r.json && r.live != Asks::No {
                report.error(
                    r.line,
                    "B001",
                    "a page sends forms and no JSON, so a route is 'json' or 'live'",
                );
            }
            if method.is_some_and(|m| !live.fits(m)) {
                let msg = if matches!(live, Live::Every(_)) {
                    "only a page that is asked for with GET can ask for itself again; write 'live' without a time"
                } else {
                    "a page sends only GET and POST, so only these routes can be live"
                };
                report.error(r.line, "B001", msg);
            }
            if r.aside && method.is_some_and(|m| m != Method::Post) {
                let msg = "only a route with POST runs aside: a GET is never in the way of others, and the other methods change something here";
                report.error(r.line, "B001", msg);
            }
            if r.aside && r.upload {
                report.error(
                    r.line,
                    "B001",
                    "a route that runs aside takes no files, because many could wait there",
                );
            }
            let path = text(&r.path).and_then(|p| Path::parse(&p));
            let path = path.map_err(|why| report.error(r.line, "B001", why)).ok();
            let since = r.fresh.as_deref().map(accounts::fresh).transpose();
            let since = since.map_err(|why| report.error(r.line, "B001", why)).unwrap_or_default();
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
            let (shared, upload, aside) = (r.shared, r.upload, r.aside);
            let route = Route {
                method,
                path,
                access,
                shared,
                upload,
                live,
                json: None,
                aside,
                fresh: since,
                handler,
            };
            let route = Found { route, json: r.json, line: r.line };
            if login.as_ref().is_some_and(|(l, _)| l.owns(&route.route.path, &pages)) {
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
    let all: Vec<Route> = found.iter().map(|f| f.route.clone()).collect();
    if let Some(f) = found.iter().find(|f| f.route.live != Live::No).filter(|_| alone(&all)) {
        let msg = "a POST is live for the page that sends it; write 'live' on the GET route of this page too";
        report.error(f.line, "B001", msg);
    }
    let jobs = jobs(scope, report);
    if let Some(l) = scope.modules.first().and_then(|m| m.logins.first()) {
        if !scope.modules.iter().flat_map(|m| &m.routes).any(|r| r.access == Written::Login) {
            let msg =
                "this log-in protects nothing; write 'login' in the routes for people who are signed in";
            report.error(l.line, "B013", msg);
        }
    }
    let tools = tools::resolve(scope, manifests, &found, login.as_ref().map(|(l, _)| l), report);
    Server { routes: found, login, jobs, tools }
}
