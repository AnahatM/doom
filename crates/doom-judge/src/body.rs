//! Decodes a sealed body into typed form, checking every shape and operand on the way.

use crate::login::{self, flag};
use crate::{migrations, refuse, tools, Refusal, Res};
use doom_code::accounts;
use doom_code::job::{self, Job, When};
use doom_code::lines::Lines;
use doom_code::route::{self, Access, Body, Live, Login, Method, Path, Route};
use doom_code::unusable;
use doom_code::{
    limits, Arith, Builtin, Cap, Cmp, Const, Function, Instr, Manifest, Module, Program, MAGIC, VERSION,
    VERSION_ACCOUNTS, VERSION_CONNECTED, VERSION_DATA, VERSION_LIBRARY, VERSION_MODULES, VERSION_SERVER,
};
use serde_json::{Map, Value};

pub(crate) fn decode(body: &Map<String, Value>) -> Res<Program> {
    let version =
        match (body.get("magic").and_then(Value::as_str), body.get("version").and_then(Value::as_u64)) {
            (Some(MAGIC), Some(v @ VERSION..=VERSION_SERVER)) => v,
            _ => return refuse("J007", "unsupported artifact version"),
        };
    let packaged = version >= VERSION_MODULES;
    let malformed = || Refusal { code: "J001", msg: "malformed body".into() };
    let entry = body.get("module").and_then(Value::as_str).ok_or_else(malformed)?;
    let consts = body.get("consts").and_then(Value::as_array).ok_or_else(malformed)?;
    let parts = if packaged {
        let known = ["magic", "version", "module", "modules", "consts", "verdict"];
        let newer: &[&str] = match version {
            VERSION_CONNECTED.. => &["routes", "login", "jobs", "tools"],
            VERSION_LIBRARY.. => &["routes", "login"],
            _ => &[],
        };
        let newest: &[&str] = if version >= VERSION_DATA { &["migrations"] } else { &[] };
        only_keys(body, &[&known, newer, newest].concat())?;
        modules(body.get("modules").and_then(Value::as_object).ok_or_else(malformed)?, version)?
    } else {
        vec![(entry, body)]
    };

    let mut modules = Vec::with_capacity(parts.len());
    // The header of every function is needed before any call can be checked.
    let mut heads = Vec::new();
    for (at, (name, part)) in parts.iter().enumerate() {
        let manifest = part.get("manifest").and_then(Value::as_object).ok_or_else(malformed)?;
        let manifest = manifest.iter().map(capability).collect::<Res<Manifest>>()?;
        if version < VERSION_CONNECTED && manifest.contains_key(&Cap::NetHeader) {
            return refuse("J004", "capability is not part of this artifact version");
        }
        modules.push(Module { name: (*name).into(), manifest });
        let functions = part.get("functions").and_then(Value::as_object).ok_or_else(malformed)?;
        let mut order: Vec<(&String, &Value)> = functions.iter().collect();
        order.sort_by(|a, b| a.0.cmp(b.0));
        for (name, f) in order {
            let Some(f) = f.as_object() else {
                return refuse("J001", format!("function {name:?} is malformed"));
            };
            let public = packaged && public(name, f)?;
            heads.push(Head { module: at, name, public, params: size(f.get("params")), f });
        }
    }
    let consts = consts.iter().map(constant).collect::<Res<Vec<_>>>()?;
    let entry = modules.iter().position(|m| m.name == entry);
    let entry = entry.ok_or(Refusal { code: "J001", msg: "the module to run is missing".into() })?;
    match find(&heads, entry, "main").and_then(|i| heads.get(i)) {
        Some(h) if h.params == Some(0) => {}
        _ => return refuse("J001", "missing or malformed 'main'"),
    }
    let all = All { heads: &heads, modules: &modules, consts: consts.len(), version };
    let functions = heads.iter().map(|h| function(h, &all)).collect::<Res<Vec<_>>>()?;
    // Older versions with one module may have keys of their own.
    let (routes, login) =
        if version >= VERSION_LIBRARY { server(body, entry, &all)? } else { (Vec::new(), None) };
    let jobs = if version >= VERSION_SERVER { jobs(body, entry, &all)? } else { Vec::new() };
    let toolbox = body.get("tools").filter(|_| version >= VERSION_CONNECTED);
    let toolbox = toolbox.map(|t| tools::decode(t, entry, &all, &routes, login.as_ref())).transpose()?;
    let migrations = match body.get("migrations").filter(|_| version >= VERSION_DATA) {
        Some(found) => migrations::read(found, modules.get(entry).map(|m| &m.manifest))?,
        None => Vec::new(),
    };
    // The table of lines is part of the verdict, and is read there.
    let lines = Lines::default();
    Ok(Program { modules, entry, consts, functions, routes, login, jobs, migrations, lines, toolbox })
}

/// What the server does by itself. Without routes and tools it would end after `main`, and no job would ever run.
fn jobs(body: &Map<String, Value>, entry: usize, all: &All) -> Res<Vec<Job>> {
    let Some(found) = body.get("jobs") else { return Ok(Vec::new()) };
    let malformed = || Refusal { code: "J001", msg: "malformed job".into() };
    let found = found.as_array().filter(|j| (1..=job::MOST).contains(&j.len())).ok_or_else(malformed)?;
    if !["routes", "tools"].iter().any(|key| body.contains_key(*key)) {
        return refuse("J001", "jobs without a server");
    }
    let mut jobs: Vec<Job> = Vec::with_capacity(found.len());
    for j in found {
        let j = j.as_object().ok_or_else(malformed)?;
        only_keys(j, &["every", "daily", "handler"])?;
        let text = |key: &str| j.get(key).map(|v| v.as_str().ok_or_else(malformed)).transpose();
        let when = match (text("every")?, text("daily")?) {
            (Some(time), None) => When::every(time).map(|when| (when, time)),
            (None, Some(time)) => When::daily(time).map(|when| (when, time)),
            _ => return Err(malformed()),
        };
        // A time has one form only.
        let (when, _) = when.ok().filter(|(when, time)| when.time() == *time).ok_or_else(malformed)?;
        let handler = text("handler")?.ok_or_else(malformed)?;
        let job = Job { when, handler: reachable(handler, 0, entry, all, "a job")? };
        if jobs.contains(&job) {
            return refuse("J001", "the same job stands there twice");
        }
        jobs.push(job);
    }
    Ok(jobs)
}

/// The function of this name with so many parameters, if the server may call it: it may call what the entry
/// module may call.
pub(crate) fn reachable(name: &str, params: usize, entry: usize, all: &All, by: &str) -> Res<usize> {
    let head = all.callee(name).and_then(|at| Some((at, all.heads.get(at)?)));
    let head = head.filter(|(_, h)| h.params == Some(params) && (h.module == entry || h.public));
    head.map(|(at, _)| at)
        .ok_or(Refusal { code: "J004", msg: format!("{by} needs a function it does not have") })
}

/// What the server answers. The log-in comes with the routes, because none may take its requests.
fn server(body: &Map<String, Value>, entry: usize, all: &All) -> Res<(Vec<Route>, Option<Login>)> {
    let (found, login) = (body.get("routes"), body.get("login"));
    if found.is_none() && login.is_none() {
        return Ok((Vec::new(), None));
    }
    if !all.modules.get(entry).is_some_and(|m| m.manifest.contains_key(&Cap::HttpServe)) {
        return refuse("J006", "routes without the capability 'http.serve' in the module that runs");
    }
    let malformed = || Refusal { code: "J001", msg: "malformed route or log-in".into() };
    let function = |name: &str, params: usize, by: &str| reachable(name, params, entry, all, by);
    let read = |l: &Value| {
        let manifest = all.modules.get(entry).map(|m| &m.manifest);
        login::read(l, all.version >= VERSION_ACCOUNTS, manifest, |name, params| {
            function(name, params, "the log-in")
        })
    };
    let login = login.map(read).transpose()?;
    let found = found.and_then(Value::as_array).filter(|r| !r.is_empty()).ok_or_else(malformed)?;
    let mut routes: Vec<Route> = Vec::with_capacity(found.len());
    for r in found {
        let r = r.as_object().ok_or_else(malformed)?;
        let newer: &[&str] = if all.version >= VERSION_CONNECTED {
            &["upload", "fresh", "json", "keeps", "live", "aside"]
        } else {
            &[]
        };
        let known = ["method", "path", "handler", "guard", "login", "public", "shared"];
        only_keys(r, &[&known, newer].concat())?;
        let text = |key: &str| text_of(r, key);
        let flag = |key: &str| flag(r, key);
        let method = text("method").and_then(Method::from_name).ok_or_else(malformed)?;
        let path = text("path").and_then(|p| Path::parse(p).ok()).ok_or_else(malformed)?;
        let shown = format!("{} {path}", method.name());
        let shared = flag("shared")?;
        let guard = r.get("guard").map(|_| text("guard").ok_or_else(malformed)).transpose()?;
        let access = match (flag("public")?, flag("login")?, guard) {
            (true, false, None) if !shared => Access::Public,
            (false, true, None) if login.is_some() => Access::Login,
            (false, false, Some(name)) => Access::Guard(function(name, 1, &shown)?),
            _ => {
                let msg = format!("{shown}: a route is either public, guarded or behind the log-in");
                return refuse("J001", msg);
            }
        };
        let upload = flag("upload")?;
        if upload && !method.uploads() {
            return refuse("J001", format!("{shown}: only POST and PUT take files"));
        }
        let fresh = r.get("fresh").map(|_| fresh(text("fresh")).ok_or_else(malformed)).transpose()?;
        if fresh.is_some() && access != Access::Login {
            return refuse(
                "J001",
                format!("{shown}: only a route behind the log-in asks for the password again"),
            );
        }
        let json = r.get("json").map(|j| tools::body_type(j).ok_or_else(malformed)).transpose()?;
        if json.is_some() && (upload || !method.takes_json()) {
            return refuse("J001", format!("{shown}: only POST, PUT and PATCH take JSON, and no files then"));
        }
        let keeps = match r.get("keeps") {
            None => None,
            Some(Value::String(name)) if json.is_some() => Some(function(name, 1, &shown)?),
            Some(_) => return Err(malformed()),
        };
        let json = json.map(|shape| Body { shape, keeps });
        // `true`, or the time in its one form.
        let live = match r.get("live") {
            None => Live::No,
            Some(Value::Bool(true)) => Live::Asked,
            Some(every) => {
                let text = every.as_str().ok_or_else(malformed)?;
                let live = Live::every(text).map_err(|_| malformed())?;
                Some(live).filter(|l| l.time().as_deref() == Some(text)).ok_or_else(malformed)?
            }
        };
        if live != Live::No && json.is_some() {
            return refuse("J001", format!("{shown}: a page sends no JSON"));
        }
        if !live.fits(method) {
            return refuse("J001", format!("{shown}: this method has no live page"));
        }
        let aside = flag("aside")?;
        if aside && (method != Method::Post || upload) {
            return refuse("J001", format!("{shown}: only a POST without files runs aside"));
        }
        let mut route = Route { method, path, access, shared, upload, json, live, aside, fresh, handler: 0 };
        // Behind a guard or the log-in, a handler also takes who is signed in.
        let handler = text("handler").ok_or_else(malformed)?;
        route.handler = function(handler, route.params(), &shown)?;
        if routes.iter().any(|other| other.meets(&route)) {
            return refuse("J001", format!("{shown}: two routes meet"));
        }
        routes.push(route);
    }
    if let Some(l) = &login {
        let pages = l.pages(routes.iter().any(|r| r.fresh.is_some()));
        if let Some(r) = routes.iter().find(|r| l.owns(&r.path, &pages)) {
            let shown = format!("{} {}", r.method.name(), r.path);
            return refuse("J001", format!("{shown}: the log-in answers this request"));
        }
    }
    if route::alone(&routes) {
        return refuse("J001", "live routes without a page that is live");
    }
    Ok((routes, login))
}

/// The seconds after `fresh`, which have one form only.
fn fresh(text: Option<&str>) -> Option<u32> {
    let seconds = accounts::fresh(text?).ok()?;
    (Some(job::written(seconds).as_str()) == text).then_some(seconds)
}

/// The modules of a package, sorted by name.
fn modules(found: &Map<String, Value>, version: u64) -> Res<Vec<(&str, &Map<String, Value>)>> {
    // A single module has the form of version 1 or 2, so that a program has one form only.
    if found.is_empty() || (version == VERSION_MODULES && found.len() < 2) {
        return refuse("J001", "a package has at least two modules");
    }
    let mut parts = Vec::with_capacity(found.len());
    for (name, part) in found {
        let Some(part) = part.as_object().filter(|_| identifier(name)) else {
            return refuse("J001", format!("module {name:?} is malformed"));
        };
        only_keys(part, &["manifest", "functions"])?;
        parts.push((name.as_str(), part));
    }
    parts.sort_by_key(|(name, _)| *name);
    Ok(parts)
}

/// Whether a function of a package may be called from other modules.
fn public(name: &str, f: &Map<String, Value>) -> Res<bool> {
    only_keys(f, &["params", "nlocals", "code", "public"])?;
    match f.get("public").and_then(Value::as_bool).filter(|_| identifier(name)) {
        Some(public) => Ok(public),
        None => refuse("J001", format!("function {name:?} is malformed")),
    }
}

pub(crate) fn text_of<'v>(object: &'v Map<String, Value>, key: &str) -> Option<&'v str> {
    object.get(key).and_then(Value::as_str)
}

/// A key the judge does not know could mean something to another reader of the same artifact.
pub(crate) fn only_keys(object: &Map<String, Value>, known: &[&str]) -> Res<()> {
    match object.keys().find(|k| !known.contains(&k.as_str())) {
        Some(key) => refuse("J001", format!("unknown key {key:?}")),
        None => Ok(()),
    }
}

/// Names of a package are identifiers, so `module.function` can be read in one way only.
fn identifier(s: &str) -> bool {
    !s.starts_with(|c: char| c.is_ascii_digit())
        && !s.is_empty()
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// What every function is checked against.
pub(crate) struct All<'a> {
    /// Sorted by module and then name.
    heads: &'a [Head<'a>],
    pub modules: &'a [Module],
    consts: usize,
    version: u64,
}

impl All<'_> {
    /// The function that `module.name` stands for.
    fn callee(&self, name: &str) -> Option<usize> {
        let (module, name) = name.split_once('.')?;
        let module = self.modules.binary_search_by(|m| m.name.as_str().cmp(module)).ok()?;
        find(self.heads, module, name)
    }
}

fn find(heads: &[Head], module: usize, name: &str) -> Option<usize> {
    heads.binary_search_by(|h| (h.module, h.name).cmp(&(module, name))).ok()
}

struct Head<'a> {
    module: usize,
    name: &'a str,
    /// Always false if the artifact has one module.
    public: bool,
    params: Option<usize>,
    f: &'a Map<String, Value>,
}

/// A non-negative integer.
fn size(v: Option<&Value>) -> Option<usize> {
    v?.as_u64().and_then(|n| usize::try_from(n).ok())
}

fn capability((name, params): (&String, &Value)) -> Res<(Cap, Vec<String>)> {
    let Some(cap) = Cap::from_name(name) else {
        return refuse("J004", format!("unknown capability {name:?}"));
    };
    match strings(params) {
        Some(params) => match params.iter().find_map(|p| unusable(cap, p)) {
            Some(why) => refuse("J004", format!("capability {name:?}: {why}")),
            None if cap == Cap::HttpServe && params.len() != 1 => {
                refuse("J004", "a server has exactly one port")
            }
            None if cap == Cap::Mail && params.len() != 1 => {
                refuse("J004", "a module has exactly one mail server")
            }
            None => Ok((cap, params)),
        },
        None => refuse("J001", format!("malformed capability {name:?}")),
    }
}

pub(crate) fn strings(v: &Value) -> Option<Vec<String>> {
    v.as_array()?.iter().map(|s| s.as_str().map(String::from)).collect()
}

fn constant(v: &Value) -> Res<Const> {
    let short = |s: &str| s.len() <= limits::TEXT || s.chars().count() <= limits::TEXT;
    let c = match v {
        Value::Null => Some(Const::None),
        Value::Bool(b) => Some(Const::Bool(*b)),
        Value::Number(n) => n.as_i64().map(Const::Int),
        Value::String(s) => short(s).then(|| Const::Str(s.clone())),
        Value::Array(_) => {
            strings(v).filter(|l| l.len() <= limits::LIST && l.iter().all(|s| short(s))).map(Const::List)
        }
        Value::Object(_) => None,
    };
    c.ok_or_else(|| Refusal { code: "J004", msg: "illegal constant".into() })
}

fn function(h: &Head, all: &All) -> Res<Function> {
    let module = all.modules.get(h.module);
    let module = module.ok_or(Refusal { code: "J001", msg: "function without a module".into() })?;
    let shown = if all.modules.len() == 1 { h.name.into() } else { format!("{}.{}", module.name, h.name) };
    let malformed = || Refusal { code: "J004", msg: format!("{shown:?}: malformed function") };
    let code = h.f.get("code").and_then(Value::as_array).filter(|c| !c.is_empty()).ok_or_else(malformed)?;
    let params = h.params.ok_or_else(malformed)?;
    let nlocals = size(h.f.get("nlocals")).ok_or_else(malformed)?;
    if params > nlocals || nlocals > limits::LOCALS {
        return Err(malformed());
    }
    let cx = Context { all, module: h.module, manifest: &module.manifest, nlocals, len: code.len() };
    let code = code
        .iter()
        .enumerate()
        .map(|(pc, i)| {
            cx.instr(i).map_err(|(code, what)| Refusal { code, msg: format!("{shown:?} at {pc}: {what}") })
        })
        .collect::<Res<Vec<_>>>()?;
    Ok(Function { module: h.module, name: h.name.into(), public: h.public, params, nlocals, code })
}

struct Context<'a> {
    all: &'a All<'a>,
    /// The module of the function being read, and what that module declared.
    module: usize,
    manifest: &'a Manifest,
    nlocals: usize,
    len: usize,
}

impl Context<'_> {
    /// The function a CALL names: `name`, or `module.name` since version 3.
    fn callee(&self, name: &str) -> Option<usize> {
        if self.all.version < VERSION_MODULES {
            return find(self.all.heads, self.module, name);
        }
        self.all.callee(name)
    }

    fn instr(&self, v: &Value) -> Result<Instr, (&'static str, &'static str)> {
        let Some([op, a, b]) = v.as_array().map(Vec::as_slice) else {
            return Err(("J004", "instruction is not a list of three"));
        };
        let op = op.as_str().ok_or(("J004", "illegal instruction"))?;
        let b = size(Some(b)).ok_or(("J004", "bad second operand"))?;
        match op {
            "CALL" => {
                let func = a.as_str().and_then(|n| self.callee(n));
                let func = func.ok_or(("J004", "call to an unknown function"))?;
                let callee = self.all.heads.get(func).ok_or(("J004", "call to an unknown function"))?;
                if callee.params != Some(b) {
                    return Err(("J004", "wrong number of arguments"));
                }
                if callee.module != self.module && !callee.public {
                    return Err(("J004", "call to a private function of another module"));
                }
                return Ok(Instr::Call { func, argc: b });
            }
            "CALLB" => {
                let f =
                    a.as_str().and_then(Builtin::from_name).ok_or(("J004", "call to an unknown built-in"))?;
                if f.since() > self.all.version {
                    return Err(("J004", "built-in is not part of this artifact version"));
                }
                if f.runtime_arity() != b {
                    return Err(("J004", "wrong number of arguments for a built-in"));
                }
                if f.cap().is_some_and(|c| !self.manifest.contains_key(&c)) {
                    return Err(("J006", "built-in used without its capability in the manifest"));
                }
                return Ok(Instr::CallB(f));
            }
            _ => {}
        }
        let a = size(Some(a)).ok_or(("J004", "bad operand"))?;
        let below = |limit: usize, i: Instr, what| if a < limit { Ok(i) } else { Err(("J004", what)) };
        match op {
            "CONST" => below(self.all.consts, Instr::Const(a), "constant out of range"),
            "LOAD" => below(self.nlocals, Instr::Load(a), "local out of range"),
            "STORE" => below(self.nlocals, Instr::Store(a), "local out of range"),
            "JMP" => below(self.len, Instr::Jmp(a), "jump out of range"),
            "JMPF" => below(self.len, Instr::JmpF(a), "jump out of range"),
            "MKLIST" => below(limits::LIST + 1, Instr::MkList(a), "operand too large"),
            "CONCAT" => below(limits::LIST + 1, Instr::Concat(a), "operand too large"),
            "POP" => Ok(Instr::Pop),
            "NOT" => Ok(Instr::Not),
            "NEG" => Ok(Instr::Neg),
            "RET" => Ok(Instr::Ret),
            "INDEX" => Ok(Instr::Index),
            "ADD" => Ok(Instr::Arith(Arith::Add)),
            "SUB" => Ok(Instr::Arith(Arith::Sub)),
            "MUL" => Ok(Instr::Arith(Arith::Mul)),
            "DIV" => Ok(Instr::Arith(Arith::Div)),
            "MOD" => Ok(Instr::Arith(Arith::Mod)),
            "EQ" => Ok(Instr::Cmp(Cmp::Eq)),
            "NE" => Ok(Instr::Cmp(Cmp::Ne)),
            "LT" => Ok(Instr::Cmp(Cmp::Lt)),
            "LE" => Ok(Instr::Cmp(Cmp::Le)),
            "GT" => Ok(Instr::Cmp(Cmp::Gt)),
            "GE" => Ok(Instr::Cmp(Cmp::Ge)),
            _ => Err(("J004", "unknown instruction")),
        }
    }
}
