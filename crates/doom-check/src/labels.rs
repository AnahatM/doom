//! Flow-sensitive, interprocedural label inference and capability checking.
//!
//! Each function is analysed once per distinct tuple of argument labels it is called with. All
//! results start at {} and are recomputed until none changes, which gives the least fixpoint.

use crate::routes::{Found, Server};
use crate::scope::Scope;
use crate::types::{Bound, Facts};
use crate::{contracts, sql, Report};
use doom_code::flaws::{names_credential, names_secret, runner};
use doom_code::html::{self, Piece};
use doom_code::id::names_record;
use doom_code::origin::{destination, NetKey, Origin};
use doom_code::route::{self, Access};
use doom_code::served;
use doom_code::sql::{compared, numbers_records, shown, Shown};
use doom_code::url::UrlPart;
use doom_code::{literal_path_covered, Builtin, Cap, Manifest, Pattern, Place};
use doom_syntax::{BinOp, Expr, ExprKind, Stmt, StmtKind, StrLit, UnOp};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A set of labels.
type Label = u8;
/// Untrusted.
const U: Label = 1;
/// Secret.
const S: Label = 2;
/// From a request of someone who signed in, for a route that is not `shared`. It may ask for data of
/// somebody else, so a query that uses it must also use `WHO`.
const PERSONAL: Label = 4;
/// Says who is signed in.
const WHO: Label = 8;
/// Part of a request, so that a password or cookie in it can be known by its name. The runtime
/// labels those when it reads the request.
const REQUEST: Label = 16;
/// Comes from the database, so that a field of it can be the number of a record.
const ROW: Label = 32;
/// The number of a record. Whoever sees one can guess the others.
const NUMBER: Label = 64;
/// Text from outside that passed `expect`. It is no longer untrusted, and still nothing that may run
/// as code.
const CHECKED: Label = 128;

/// Variables defined on every path to this point.
type Env<'a> = BTreeMap<&'a str, Label>;
type Key = (usize, Vec<Label>);

/// Expressions visited before the analysis gives up and refuses the program.
const MAX_WORK: u64 = 50_000_000;

struct Analysis<'a, 'r> {
    scope: &'a Scope<'a>,
    facts: &'a Facts<'a>,
    manifests: &'a [Manifest],
    /// The module whose code is being analysed, and what it declared.
    module: usize,
    manifest: &'a Manifest,
    report: &'r mut Report,
    known: HashMap<Key, Label>,
    order: Vec<Key>,
    returned: Label,
    work: u64,
    /// Capabilities that the code of each module needs.
    used: BTreeSet<(usize, Cap)>,
    /// Servers that each module sends requests to.
    contacted: BTreeSet<(usize, Origin)>,
    /// The function being analysed, and which functions each one calls.
    current: usize,
    calls: BTreeSet<(usize, usize)>,
    /// Built-ins that change something, with the function and line of the call.
    changes: BTreeSet<(usize, u32, Builtin)>,
}

pub(crate) fn analyse(
    scope: &Scope,
    facts: &Facts,
    manifests: &[Manifest],
    server: &Server,
    report: &mut Report,
) {
    let nothing = Manifest::new();
    let mut a = Analysis {
        scope,
        facts,
        manifests,
        module: 0,
        manifest: &nothing,
        report,
        known: HashMap::new(),
        order: Vec::new(),
        returned: 0,
        work: 0,
        used: BTreeSet::new(),
        contacted: BTreeSet::new(),
        current: 0,
        calls: BTreeSet::new(),
        changes: BTreeSet::new(),
    };
    for (i, (_, f)) in scope.functions.iter().enumerate() {
        a.result_of((i, vec![0; f.params.len()]));
    }
    let mut served: Vec<(String, u32, Key)> = server.routes.iter().flat_map(served).collect();
    if let Some((login, line)) = &server.login {
        let answers =
            [("of the function that finds an account", login.account), ("for the log-in page", login.page)];
        served.extend(answers.map(|(what, f)| (what.to_string(), *line, (f, vec![U]))));
    }
    for (_, _, key) in &served {
        a.result_of(key.clone());
        a.used.insert((0, Cap::HttpServe));
    }
    let mut changed = true;
    while changed && a.work < MAX_WORK {
        changed = false;
        let mut next = 0;
        // `order` grows while it is walked: a body may call functions with new labels.
        while let Some(key) = a.order.get(next).cloned() {
            next += 1;
            let label = a.function(&key);
            if let Some(old) = a.known.get_mut(&key) {
                changed |= *old | label != *old;
                *old |= label;
            }
        }
    }
    a.report.module = 0;
    for (what, line, key) in &served {
        if a.known.get(key).is_some_and(|l| l & S != 0) {
            a.report.error(*line, "B030", format!("secret value flows into the answer {what}"));
        }
    }
    for r in &server.routes {
        let handler = served.iter().filter(|(_, line, key)| *line == r.line && key.0 == r.route.handler);
        if handler.into_iter().any(|(_, _, key)| a.known.get(key).is_some_and(|l| l & NUMBER != 0)) {
            let msg = format!("the JSON answer to {} contains {GUESSED}", r.shown());
            a.report.error(r.line, "B042", msg);
        }
    }
    for r in server.routes.iter().filter(|r| r.route.method.only_reads()) {
        let guard = if let Access::Guard(guard) = r.route.access { Some(guard) } else { None };
        a.refuse_changes(&r.shown(), guard.into_iter().chain([r.route.handler]));
    }
    if let Some((login, _)) = &server.login {
        a.refuse_changes("the log-in", [login.account, login.page]);
    }
    for (at, module) in scope.modules.iter().enumerate() {
        a.report.module = at;
        for need in &module.needs {
            if Cap::from_name(&need.cap).is_some_and(|cap| !a.used.contains(&(at, cap))) {
                let msg = format!("'{}' is declared and never used; remove it from 'needs'", need.cap);
                a.report.error(need.line, "B013", msg);
            }
            for key in need
                .params
                .iter()
                .filter(|_| need.cap == Cap::NetKey.name())
                .filter_map(|p| NetKey::parse(p).ok())
            {
                let (secret, to) = (key.secret, (at, key.origin));
                if a.used.contains(&(at, Cap::NetKey)) && !a.contacted.contains(&to) {
                    let msg =
                        format!("the key {secret} is never sent, because no request goes to {}", to.1.host);
                    a.report.error(need.line, "B013", msg);
                }
            }
        }
    }
    a.report.module = 0;
    if a.work >= MAX_WORK {
        a.report.module = 0;
        a.report.error(1, "B001", "program is too complex to analyse");
    }
}

/// What is wrong with the number of a record outside the program, and what to do.
const GUESSED: &str =
    "the number of a record, from which anyone can guess the others; give the table a column \
                       that id.new() fills, and use that";

/// The functions that a route runs, with the labels of what the server passes them.
fn served(found: &Found) -> Vec<(String, u32, Key)> {
    let route = &found.route;
    let request = U | REQUEST;
    let guard = if let Access::Guard(g) = route.access { Some((g, vec![request])) } else { None };
    let handler = match route.access {
        Access::Public => vec![request],
        _ if route.personal() => vec![request | PERSONAL, U | WHO],
        _ => vec![request, U | WHO],
    };
    let what = format!("to {}", found.shown());
    let keys = guard.into_iter().chain([(route.handler, handler)]);
    keys.map(|key| (what.clone(), found.line, key)).collect()
}

/// Keeps the variables both branches define, with the labels of both.
fn join<'a>(env: &mut Env<'a>, second: &Env<'a>) {
    env.retain(|name, l| match second.get(name) {
        Some(m) => {
            *l |= m;
            true
        }
        None => false,
    });
}

/// The label of a part of a request, by its name.
fn credential(l: Label, name: Option<&str>) -> Label {
    if l & REQUEST != 0 && name.is_some_and(names_credential) {
        l | S
    } else {
        l
    }
}

impl<'a> Analysis<'a, '_> {
    /// The current assumption for a call; the first request schedules the analysis.
    fn result_of(&mut self, key: Key) -> Label {
        if let Some(l) = self.known.get(&key) {
            return *l;
        }
        self.known.insert(key.clone(), 0);
        self.order.push(key);
        0
    }

    /// Any web site can make a visitor's browser send a GET request, so nothing it runs may change
    /// anything.
    fn refuse_changes(&mut self, what: &str, functions: impl IntoIterator<Item = usize>) {
        let mut reached: BTreeSet<usize> = functions.into_iter().collect();
        let mut next: Vec<usize> = reached.iter().copied().collect();
        while let Some(f) = next.pop() {
            let calls = self.calls.range((f, 0)..=(f, usize::MAX)).map(|(_, to)| *to);
            next.extend(calls.filter(|to| reached.insert(*to)));
        }
        for (f, line, b) in self.changes.iter().filter(|(f, _, _)| reached.contains(f)) {
            self.report.module = self.scope.functions.get(*f).map_or(0, |(module, _)| *module);
            let msg = format!(
                "{what} runs {}(), but any web site can make a visitor's browser send a GET request; \
                 use a POST route for what changes something",
                b.name()
            );
            self.report.error(*line, "B012", msg);
        }
        self.report.module = 0;
    }

    fn function(&mut self, (index, labels): &Key) -> Label {
        let scope = self.scope;
        self.current = *index;
        let Some((module, f)) = scope.functions.get(*index) else {
            return 0;
        };
        // An effect needs the capability of the module that contains the call.
        let Some(manifest) = self.manifests.get(*module) else {
            return 0;
        };
        (self.module, self.report.module, self.manifest) = (*module, *module, manifest);
        self.returned = 0;
        for p in &f.params {
            self.define(&p.name, f.line);
        }
        let mut env: Env = f.params.iter().map(|p| p.name.as_str()).zip(labels.iter().copied()).collect();
        let entry = env.clone();
        for c in f.contracts.iter().filter(|c| !c.ensures) {
            let l = self.expr(&c.cond, &mut entry.clone());
            self.decides(l, c.line);
        }
        self.block(&f.body, &mut env);
        for c in f.contracts.iter().filter(|c| c.ensures) {
            let mut env = entry.clone();
            if f.result.as_ref().is_some_and(|r| r.name != "Unit") {
                env.insert(contracts::RESULT, self.returned);
            }
            let l = self.expr(&c.cond, &mut env);
            self.decides(l, c.line);
        }
        self.returned
    }

    fn block(&mut self, stmts: &'a [Stmt], env: &mut Env<'a>) {
        for st in stmts {
            match &st.kind {
                StmtKind::Let(name, e) => {
                    let l = self.expr(e, env);
                    self.define(name, st.line);
                    env.insert(name, l);
                }
                StmtKind::Assign(name, e) => {
                    let l = self.expr(e, env);
                    if env.insert(name, l).is_none() {
                        let msg =
                            format!("assignment to undeclared variable '{name}'; declare it with 'let'");
                        self.report.error(st.line, "B002", msg);
                    }
                }
                StmtKind::Return(e) => {
                    if let Some(e) = e {
                        self.returned |= self.expr(e, env);
                    }
                }
                StmtKind::Expr(e) => {
                    self.expr(e, env);
                }
                StmtKind::If(cond, then, other) => {
                    let l = self.expr(cond, env);
                    self.decides(l, st.line);
                    let mut second = env.clone();
                    self.block(then, env);
                    self.block(other, &mut second);
                    join(env, &second);
                }
                StmtKind::Match(value, (name, some), none) => {
                    let l = self.expr(value, env);
                    let mut second = env.clone();
                    self.scoped(&[name], l, st.line, env, |a, env| a.block(some, env));
                    self.block(none, &mut second);
                    join(env, &second);
                }
                StmtKind::While(cond, body) => self.repeat(env, |a, env| {
                    let l = a.expr(cond, env);
                    a.decides(l, st.line);
                    let mut after = env.clone();
                    a.block(body, &mut after);
                    after
                }),
                StmtKind::For(f) => {
                    let l = self.expr(&f.over, env);
                    let names: Vec<&'a str> = f.key.iter().chain([&f.item]).map(String::as_str).collect();
                    if f.key.as_ref() == Some(&f.item) {
                        self.report.error(st.line, "B005", format!("'{}' is named twice", f.item));
                    }
                    self.repeat(env, |a, env| {
                        let mut after = env.clone();
                        a.scoped(&names, l, st.line, &mut after, |a, env| a.block(&f.body, env));
                        after
                    });
                }
            }
        }
    }

    /// Runs a loop body until the labels before it cover those after it.
    fn repeat(&mut self, env: &mut Env<'a>, mut body: impl FnMut(&mut Self, &mut Env<'a>) -> Env<'a>) {
        loop {
            let after = body(self, env);
            let mut changed = false;
            for (name, l) in env.iter_mut() {
                let joined = *l | after.get(name).copied().unwrap_or(0);
                changed |= joined != *l;
                *l = joined;
            }
            if !changed || self.work >= MAX_WORK {
                return;
            }
        }
    }

    /// Runs `f` with `names` defined, and only there. They may not hide a variable: one name means
    /// one thing at any point of a function.
    fn scoped<T>(
        &mut self,
        names: &[&'a str],
        l: Label,
        line: u32,
        env: &mut Env<'a>,
        f: impl FnOnce(&mut Self, &mut Env<'a>) -> T,
    ) -> T {
        for name in names {
            self.define(name, line);
            if env.contains_key(name) {
                self.report.error(line, "B005", format!("'{name}' is already a variable; pick another name"));
            }
        }
        env.extend(names.iter().map(|name| (*name, l)));
        let result = f(self, env);
        for name in names {
            env.remove(name);
        }
        result
    }

    fn define(&mut self, name: &str, line: u32) {
        if self.scope.is_import(self.module, name) {
            let msg = format!("'{name}' is an imported module; pick another name for the variable");
            self.report.error(line, "B005", msg);
        }
    }

    fn variable(&mut self, name: &str, line: u32, env: &Env<'a>) -> Label {
        env.get(name).copied().unwrap_or_else(|| {
            let msg = format!("variable '{name}' is not defined on every path to this use");
            self.report.error(line, "B002", msg);
            0
        })
    }

    fn holes(&mut self, t: &StrLit, line: u32, env: &Env<'a>) -> Label {
        t.holes.iter().fold(0, |l, name| l | self.variable(name, line, env))
    }

    fn all(&mut self, items: &'a [Expr], env: &mut Env<'a>) -> Vec<Label> {
        items.iter().map(|e| self.expr(e, env)).collect()
    }

    fn expr(&mut self, e: &'a Expr, env: &mut Env<'a>) -> Label {
        self.work += 1;
        if self.work >= MAX_WORK {
            return 0;
        }
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) => 0,
            ExprKind::Str(t) => self.holes(t, e.line, env),
            ExprKind::Var(name) => self.variable(name, e.line, env),
            ExprKind::List(items) => self.all(items, env).into_iter().fold(0, |a, b| a | b),
            ExprKind::Unary(op, a) => {
                let l = self.expr(a, env);
                if *op == UnOp::Neg {
                    self.calculates(l, e.line);
                }
                l
            }
            ExprKind::Binary(op, a, b) => {
                let first = self.expr(a, env);
                if matches!(op, BinOp::And | BinOp::Or) {
                    self.decides(first, e.line);
                }
                let mut l = first | self.expr(b, env);
                if matches!(op, BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod)
                    || self.facts.sums.contains(&(self.module, e.id))
                {
                    self.calculates(l, e.line);
                }
                if matches!(op, BinOp::Eq | BinOp::Ne) && (a.plain() == Some("") || b.plain() == Some("")) {
                    l &= !S;
                }
                // Whether two numbers are the same shows neither of them.
                if matches!(op, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) {
                    l & !NUMBER
                } else {
                    l
                }
            }
            ExprKind::Index(a, b) => {
                let l = self.expr(a, env);
                let key = self.expr(b, env);
                self.decides(key, e.line);
                credential(l, b.plain()) | key
            }
            ExprKind::Call(name, args) => {
                let l = self.call(name, args, e.line, env);
                if l & ROW != 0 && self.facts.written.contains_key(&(self.module, e.id)) {
                    l | NUMBER
                } else {
                    l
                }
            }
            ExprKind::Query(_, args) => self.typed(Builtin::DbQuery, args, e.line, env),
            ExprKind::Parse(_, args) => self.typed(Builtin::JsonParse, args, e.line, env),
            ExprKind::Read(_, args) => self.typed(Builtin::JsonRead, args, e.line, env),
            ExprKind::None => 0,
            ExprKind::Some(a) => self.expr(a, env),
            ExprKind::Field(a, name) => {
                let l = credential(self.expr(a, env), Some(name));
                if l & ROW != 0 && self.facts.records.contains(&(self.module, e.id)) {
                    l | NUMBER
                } else {
                    l
                }
            }
            ExprKind::Struct(_, fields) => self.values(fields, env),
            ExprKind::With(a, fields) => self.expr(a, env) | self.values(fields, env),
            ExprKind::Match(value, name, some, none) => {
                let l = self.expr(value, env);
                self.scoped(&[name], l, e.line, env, |a, env| a.expr(some, env)) | self.expr(none, env)
            }
        }
    }

    fn values(&mut self, fields: &'a [(String, Expr)], env: &mut Env<'a>) -> Label {
        fields.iter().fold(0, |l, (_, value)| l | self.expr(value, env))
    }

    /// A call that names a type in brackets.
    fn typed(&mut self, b: Builtin, args: &'a [Expr], line: u32, env: &mut Env<'a>) -> Label {
        if args.len() != 1 {
            self.all(args, env);
            let msg = format!("'{}' expects 1 argument(s), found {}", b.source_name(), args.len());
            self.report.error(line, "B003", msg);
            return U;
        }
        self.builtin(b, args, line, env)
    }

    fn call(&mut self, name: &str, args: &'a [Expr], line: u32, env: &mut Env<'a>) -> Label {
        let builtin = Builtin::from_source(name);
        let scope = self.scope;
        let mut function = None;
        let arity = if let Some(b) = builtin {
            b.source_arity()
        } else {
            match scope.function(self.module, name) {
                Ok(i) => {
                    function = Some(i);
                    scope.functions.get(i).map_or(0, |(_, f)| f.params.len())
                }
                Err(why) => {
                    self.all(args, env);
                    self.report.error(line, "B003", why);
                    return 0;
                }
            }
        };
        if args.len() != arity {
            self.all(args, env);
            self.report.error(
                line,
                "B003",
                format!("'{name}' expects {arity} argument(s), found {}", args.len()),
            );
            return 0;
        }
        match (builtin, function) {
            (Some(b), _) => {
                let l = self.builtin(b, args, line, env);
                let shows = match args {
                    [Expr { kind: ExprKind::Str(t), .. }] if b == Builtin::DbQuery => sql::bind(t),
                    _ => None,
                };
                // A row without a type cannot say which of its cells is the number of a record.
                if shows.is_some_and(|text| shown(&text).iter().any(Shown::record)) {
                    l | NUMBER
                } else {
                    l
                }
            }
            (None, Some(i)) => {
                let labels = self.all(args, env);
                self.calls.insert((self.current, i));
                self.result_of((i, labels))
            }
            (None, None) => 0,
        }
    }

    /// What a program does next must not depend on a secret.
    fn decides(&mut self, l: Label, line: u32) {
        if l & S != 0 {
            let msg =
                "a secret decides what the program does, and whoever watches the program learns the secret; \
                       compare it with secret.equals(a, b), or check a password with password.verify()";
            self.report.error(line, "B036", msg);
        }
    }

    /// A calculation can stop the program, and whether it does depends on the numbers.
    fn calculates(&mut self, l: Label, line: u32) {
        if l & S != 0 {
            let msg =
                "a program cannot calculate with a secret number: where it stops would show how large it is";
            self.report.error(line, "B036", msg);
        }
    }

    fn no_secret(&mut self, l: Label, b: Builtin, line: u32) {
        if l & S != 0 {
            let mut msg = format!(
                "secret value flows into {}(); secrets may only be printed (redacted) or hashed",
                b.source_name()
            );
            if l & U != 0 {
                msg.push_str("; an input named like a password or token counts as a secret");
            }
            self.report.error(line, "B030", msg);
        }
    }

    /// A literal resource name must be listed for `cap`.
    fn listed(&mut self, cap: Cap, what: &str, value: &str, line: u32) {
        if !self.manifest.get(&cap).is_some_and(|p| p.iter().any(|v| v == value)) {
            let msg = format!("{what} {value:?} is not listed in 'needs {}(...)'", cap.name());
            self.report.error(line, "B011", msg);
        }
    }

    fn builtin(&mut self, b: Builtin, args: &'a [Expr], line: u32, env: &mut Env<'a>) -> Label {
        let name = b.name();
        if b.changes() {
            self.changes.insert((self.current, line, b));
        }
        self.used.extend(Cap::ALL.iter().filter(|c| b.uses(**c)).map(|c| (self.module, *c)));
        if let Some(cap) = b.cap().filter(|c| !self.manifest.contains_key(c)) {
            let msg =
                format!("'{name}' needs capability '{}', which this module does not declare", cap.name());
            self.report.error(line, "B010", msg);
        }
        let (Some(first), second) = (args.first(), args.get(1)) else {
            return 0;
        };
        if matches!(b, Builtin::Html | Builtin::DbQuery | Builtin::DbExec) {
            return self.template(b, first, line, env);
        }
        if b.requests() {
            return self.request(b, first, second, line, env);
        }
        if b == Builtin::Redirect {
            return self.redirect(first, line, env);
        }
        let labels = self.all(args, env);
        let l0 = labels.first().copied().unwrap_or(0);
        let l1 = labels.get(1).copied().unwrap_or(0);
        let literal = first.plain();
        match b {
            Builtin::Html
            | Builtin::DbQuery
            | Builtin::DbQueryTyped
            | Builtin::DbExec
            | Builtin::HttpGet
            | Builtin::HttpPost
            | Builtin::HttpTryGet
            | Builtin::HttpTryPost
            | Builtin::Redirect
            | Builtin::Requires
            | Builtin::Ensures
            | Builtin::Map => 0,
            Builtin::TextSplit
            | Builtin::TextJoin
            | Builtin::TextTrim
            | Builtin::TextLower
            | Builtin::TextUpper
            | Builtin::TextContains
            | Builtin::TextStartsWith
            | Builtin::TextEndsWith
            | Builtin::TextReplace
            | Builtin::TextSlice
            | Builtin::TextFind
            | Builtin::TextDecimal
            | Builtin::ListSlice
            | Builtin::ListReverse
            | Builtin::ListSort
            | Builtin::ListContains
            | Builtin::ListRange => self.apart(b, &labels, line),
            Builtin::NotFound | Builtin::Page => l0,
            // What a visitor sends as a password or token must not leave the program as it is.
            Builtin::Input if literal.is_some_and(names_secret) => U | S,
            Builtin::Input => {
                self.decides(l0, line);
                U
            }
            Builtin::Secret => {
                match literal {
                    None => self.report.error(line, "B020", "secret() requires a literal name"),
                    Some(s) => self.listed(Cap::Secrets, "secret", s, line),
                }
                S
            }
            Builtin::Print | Builtin::Log => {
                if l0 & S != 0 {
                    self.report.note(line, format!("{}(): secret value is redacted at output", b.name()));
                }
                0
            }
            Builtin::Respond => {
                self.no_secret(l0, b, line);
                if !matches!(&first.kind, ExprKind::Call(f, _) if f == Builtin::Html.name()) {
                    self.report.note(line, "respond(): value is HTML-escaped unless it was built by html()");
                }
                0
            }
            Builtin::Expect => {
                self.decides(l0, line);
                match second.and_then(Expr::plain) {
                    None => self.report.error(line, "B020", "expect() requires a literal pattern"),
                    Some(pattern) => match Pattern::new(pattern) {
                        Err(why) => self.report.error(line, "B021", format!("expect(): {why}")),
                        Ok(_) => self.report.accept(line, pattern),
                    },
                }
                // A password that has the right form is still a password.
                match l0 & (U | S) {
                    U => l0 & !U | CHECKED,
                    _ => l0,
                }
            }
            Builtin::Hash => {
                if l0 & (U | S) == U | S {
                    let msg = "hash() is too fast to protect a password or token from outside; \
                               use password.hash(), or hmac() with a secret key";
                    self.report.error(line, "B034", msg);
                }
                // Anyone can hash all the small numbers.
                l0 & (PERSONAL | WHO | NUMBER)
            }
            Builtin::PasswordHash => l0 & (PERSONAL | WHO),
            Builtin::PasswordVerify | Builtin::SecretEquals => (l0 | l1) & PERSONAL,
            Builtin::IdNew => 0,
            Builtin::IdParse => {
                self.decides(l0, line);
                l0 & !(U | CHECKED)
            }
            Builtin::RandomBytes => {
                self.decides(l0, line);
                0
            }
            Builtin::TimeNow | Builtin::TimeMonotonic => 0,
            Builtin::Hmac => {
                if l0 & (U | S) != S {
                    let msg = "the key of hmac() must come from secret(); anyone can know this one";
                    self.report.error(line, "B032", msg);
                }
                l1 & (PERSONAL | WHO)
            }
            Builtin::JsonBuild => {
                self.no_secret(l0, b, line);
                l0
            }
            Builtin::JsonParse | Builtin::JsonRead => {
                self.decides(l0, line);
                l0 | U
            }
            Builtin::Len => l0 & (S | PERSONAL),
            Builtin::Str => l0,
            Builtin::Int => {
                self.decides(l0, line);
                l0 & !(U | CHECKED)
            }
            Builtin::Put => {
                self.decides(l1, line);
                labels.iter().fold(0, |a, b| a | b)
            }
            Builtin::Push => labels.iter().fold(0, |a, b| a | b),
            Builtin::Keys => l0,
            Builtin::FsRead | Builtin::FsWrite | Builtin::File => {
                self.no_secret(l0 | l1, b, line);
                if l0 & (PERSONAL | WHO) == PERSONAL {
                    let msg = "this file name uses the request but not who is signed in, so a changed \
                               request could reach the file of someone else; use the second parameter of \
                               the handler in the name, or write 'shared' in the route if everyone who is \
                               signed in may do this";
                    self.report.error(line, "B035", msg);
                }
                let cap = b.cap().unwrap_or(Cap::FsWrite);
                match literal {
                    Some(p) => {
                        if !self.manifest.get(&cap).is_some_and(|roots| literal_path_covered(p, roots)) {
                            let msg = format!("path {p:?} is outside the roots declared for {name}");
                            self.report.error(line, "B011", msg);
                        }
                    }
                    None => {
                        let msg =
                            format!("{name}(): dynamic path is confined to the declared roots at run time");
                        self.report.note(line, msg);
                    }
                }
                match b {
                    Builtin::FsRead => U,
                    Builtin::File => {
                        self.served(first, line);
                        // Whether two answers are the same tells something about their names.
                        l0 & !NUMBER | U
                    }
                    _ => 0,
                }
            }
            Builtin::Exec => {
                self.no_secret(l1, b, line);
                match literal {
                    None => self.report.error(line, "B020", "exec() requires a literal program name"),
                    Some(p) => self.listed(Cap::Exec, "program", p, line),
                }
                if l1 & (U | CHECKED) != 0 && literal.is_some_and(|p| runner(p).is_some()) {
                    let msg = "this program runs text as code, so no text from outside may be in its \
                               arguments, not even after expect()";
                    self.report.error(line, "B022", msg);
                } else if l1 & U != 0 {
                    self.report
                        .note(line, "exec(): untrusted arguments are passed as argv, never through a shell");
                }
                U
            }
            Builtin::NetSend => {
                self.no_secret(l0 | l1, b, line);
                if l0 & U != 0 {
                    let msg = "untrusted value chooses the network destination in net.send()";
                    self.report.error(line, "B031", msg);
                } else if let Some(host) = literal {
                    self.listed(Cap::Net, "host", host, line);
                }
                U
            }
        }
    }

    /// The end of a name that is written in the source says what `file` would send. The runtime looks at
    /// all others.
    fn served(&mut self, path: &Expr, line: u32) {
        let ExprKind::Str(t) = &path.kind else { return };
        let last = t.lits.last().map_or("", String::as_str);
        let served = if t.holes.is_empty() {
            let roots = self.manifest.get(&Cap::FsRead).map(Vec::as_slice).unwrap_or_default();
            // B011 is about a path that is in none of them.
            Place::find(last, roots).is_none_or(|place| served::kind(&place.path()).is_some())
        } else if last.contains(['/', '\\']) {
            last.rsplit(['/', '\\']).next().and_then(served::kind).is_some()
        } else {
            last.rsplit_once('.').is_none_or(|(_, ending)| served::by_ending(ending).is_some())
        };
        if !served {
            let msg = format!(
                "file() does not send this file: a browser could run it, or its name has another meaning on \
                 some systems; it sends {}",
                served::endings()
            );
            self.report.error(line, "B021", msg);
        }
    }

    /// The functions on texts and lists.
    fn apart(&mut self, b: Builtin, labels: &[Label], line: u32) -> Label {
        let l = labels.iter().fold(0, |a, b| a | b);
        if l & S != 0 {
            let msg = format!(
                "{}() would take a secret apart, and each part tells something about it; compare it as a \
                 whole with secret.equals(a, b)",
                b.name()
            );
            self.report.error(line, "B036", msg);
        }
        // What was made from a name is not the name, so it does not say who is signed in.
        let l = if l & WHO != 0 { l & !WHO | PERSONAL } else { l };
        // Whether two numbers are the same shows neither of them.
        if b == Builtin::ListContains {
            l & !NUMBER
        } else {
            l
        }
    }

    /// `http.get`, `http.post` and their `try_` forms: the author writes where the request goes, so that nothing from
    /// outside can choose it.
    fn request(
        &mut self,
        b: Builtin,
        url: &'a Expr,
        body: Option<&'a Expr>,
        line: u32,
        env: &mut Env<'a>,
    ) -> Label {
        let sent = body.map_or(0, |e| self.expr(e, env));
        let ExprKind::Str(t) = &url.kind else {
            let l = self.expr(url, env);
            self.no_secret(l | sent, b, line);
            let msg = format!(
                "{}() needs its URL as literal text, so that nothing else picks the server",
                b.name()
            );
            self.report.error(line, "B020", msg);
            return U;
        };
        let l = self.holes(t, url.line, env);
        self.no_secret(l | sent, b, line);
        let parts: Vec<&str> = t.lits.iter().map(String::as_str).collect();
        match destination(&parts) {
            Err(why) => self.report.error(line, "B020", format!("{}(): {why}", b.name())),
            Ok(origin) => {
                let granted =
                    self.manifest.get(&Cap::Net).into_iter().flatten().filter_map(|p| Origin::parse(p));
                if !granted.into_iter().any(|o| o == origin) {
                    let scheme = if origin.secure { "https" } else { "http" };
                    let msg = format!("{scheme}://{} is not listed in 'needs net(...)'", origin.authority());
                    self.report.error(line, "B011", msg);
                }
                self.contacted.insert((self.module, origin));
            }
        }
        if !t.holes.is_empty() {
            self.report
                .note(line, format!("{}(): {} interpolation(s) percent-encoded", b.name(), t.holes.len()));
        }
        U
    }

    /// The author writes where a redirect goes, so that no link can lead visitors from this server
    /// to another one.
    fn redirect(&mut self, target: &'a Expr, line: u32, env: &mut Env<'a>) -> Label {
        let ExprKind::Str(t) = &target.kind else {
            let msg = "redirect() needs its target as literal text, so that nothing else picks it";
            self.report.error(line, "B020", msg);
            return self.expr(target, env);
        };
        let l = self.holes(t, target.line, env);
        self.no_secret(l, Builtin::Redirect, line);
        let parts: Vec<&str> = t.lits.iter().map(String::as_str).collect();
        if let Err(why) = route::local(&parts) {
            self.report.error(line, "B020", format!("redirect(): {why}"));
        }
        for name in t.holes.iter().filter(|h| env.get(h.as_str()).is_some_and(|l| l & NUMBER != 0)) {
            self.report.error(line, "B042", format!("redirect(): '{name}' is {GUESSED}"));
        }
        l & !NUMBER
    }

    /// `html`, `db.query` and `db.exec`: the argument is a template, not a value.
    fn template(&mut self, b: Builtin, arg: &'a Expr, line: u32, env: &mut Env<'a>) -> Label {
        let name = b.name();
        let result = if b == Builtin::DbQuery { U | ROW } else { 0 };
        let ExprKind::Str(t) = &arg.kind else {
            let msg = format!("'{name}' requires a literal template so that code and data stay separate");
            self.report.error(line, "B020", msg);
            self.expr(arg, env);
            return result;
        };
        let l = self.holes(t, arg.line, env);
        let n = t.holes.len();
        self.no_secret(l, b, line);
        if b == Builtin::Html {
            let parts: Vec<&str> = t.lits.iter().map(String::as_str).collect();
            match html::scan(&parts) {
                Err(why) => self.report.error(line, "B021", format!("html(): {why}")),
                Ok(pieces) => self.references(&pieces, t, line, env),
            }
            if n > 0 {
                self.report.note(line, format!("html(): {n} interpolation(s) HTML-escaped by the compiler"));
            }
            // Escaping makes untrusted text safe in HTML, not trusted: it may not pick a host.
            // People may read the number of a record; what counts is that no link or form uses it.
            return l & !(S | NUMBER);
        }
        if l & (PERSONAL | WHO) == PERSONAL {
            let msg = "this query uses the request but not who is signed in, so a changed request could \
                       reach the data of someone else; use the second parameter of the handler in the query, \
                       or write 'shared' in the route if everyone who is signed in may do this";
            self.report.error(line, "B035", msg);
        }
        if let Some(text) = sql::bind(t) {
            self.records(b, &text, (t, arg), line, env);
        } else {
            let msg = "interpolation inside a quoted SQL string cannot be bound safely; interpolate the whole value";
            self.report.error(line, "B021", msg);
        }
        if n > 0 {
            self.report.note(line, format!("{name}(): {n} interpolation(s) compiled to bound parameters"));
        }
        result
    }

    /// The number of a record may not be part of a link or a form.
    fn references(&mut self, pieces: &[Piece], t: &StrLit, line: u32, env: &Env<'a>) {
        let mut holes = Vec::new();
        for p in pieces {
            match p {
                Piece::Attribute(hole) => holes.push(*hole),
                Piece::Url(parts) => holes.extend(parts.iter().filter_map(|p| match p {
                    UrlPart::Value(hole) => Some(*hole),
                    UrlPart::Literal(_) => None,
                })),
                Piece::Literal(_) | Piece::Markup(_) | Piece::Text(_) => {}
            }
        }
        for name in holes.into_iter().filter_map(|h| t.holes.get(h)) {
            if env.get(name.as_str()).is_some_and(|l| l & NUMBER != 0) {
                self.report.error(line, "B042", format!("html(): '{name}' in an attribute is {GUESSED}"));
            }
        }
    }

    /// Records are not numbered, and a visitor does not ask for one by a number.
    fn records(&mut self, b: Builtin, text: &str, (t, arg): (&StrLit, &Expr), line: u32, env: &Env<'a>) {
        if let Some(column) = numbers_records(text) {
            let msg = format!(
                "the column '{column}' numbers the records, so anyone can guess the others; make it \
                 'TEXT PRIMARY KEY' or 'TEXT', and fill it with id.new()"
            );
            self.report.error(line, "B042", msg);
        }
        let bound = self.facts.bound.get(&(self.module, arg.id));
        for c in compared(text) {
            let Some(column) = c.columns.iter().find(|c| names_record(c)) else { continue };
            let Some(name) = t.holes.get(c.value) else { continue };
            let l = env.get(name.as_str()).copied().unwrap_or(0);
            let kind = bound.and_then(|b| b.get(c.value)).copied().unwrap_or(Bound::Other);
            // Text that passed `expect` may be a reference that another program made.
            let guessed = kind == Bound::Number || (kind == Bound::Other && l & U != 0);
            if l & REQUEST != 0 && guessed {
                let msg = format!(
                    "{}(): '{name}' comes from a visitor and is compared with '{column}', but it could be a \
                     guessed number; turn it into an Id with id.parse()",
                    b.name()
                );
                self.report.error(line, "B042", msg);
            }
        }
    }
}
