//! Flow-sensitive, interprocedural label inference and capability checking.
//!
//! Each function is analysed once per distinct tuple of argument labels it is called with. All
//! results start at {} and are recomputed until none changes, which gives the least fixpoint.

#[path = "labels_accounts.rs"]
mod accounts;
#[path = "labels_connected.rs"]
mod connected;
#[path = "labels_library.rs"]
mod library;
#[path = "labels_who.rs"]
mod who;

use crate::advice::{self, Advice};
use crate::contracts::Promises;
use crate::routes::{Found, Server};
use crate::scope::Scope;
use crate::types::{Bound, Facts};
use crate::{contracts, sql, Report};
use connected::Questions;
use doom_code::accounts::Keeper;
use doom_code::flaws::{names_credential, names_secret, runner};
use doom_code::html::{self, Piece};
use doom_code::id::names_record;
use doom_code::label::{
    doubtful, Bits as Label, CHECKED, LACKS, NUMBER, OWN, PERSON, PERSONAL, PRIVATE, REQUEST, ROW, S, U,
    UNSURE, WHO,
};
use doom_code::origin::{destination, NetHeader, NetKey, Origin};
use doom_code::route::{self, Access};
use doom_code::served;
use doom_code::sql::{compared, numbers_records, shown, Shown};
use doom_code::url::UrlPart;
use doom_code::{literal_path_covered, status, Builtin, Cap, Manifest, Name, Pattern, Place};
use doom_syntax::{AllAny, Arm, BinOp, Claim, Expr, ExprKind, Stmt, StmtKind, StrLit, TypeExpr, UnOp};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use who::{
    asked_with, converted, derived, joined, nameless, parts, says_who, strange, together, Joined, Slot,
};

/// What stays on whatever is made from a text about somebody.
const ABOUT: Label = PERSONAL | WHO | LACKS | UNSURE | PERSON;

/// Variables defined on every path to this point.
type Env<'a> = BTreeMap<&'a str, Label>;
type Key = (usize, Vec<Label>);
/// What messages call it, its line, and a function that the server runs for it.
type Served = (String, u32, Key);

/// How deep a place may be for another function to be analysed from there. One function alone can be deeper.
const DEEP: usize = 24;
/// Expressions visited, and variables copied, before the analysis gives up and refuses the program.
const MAX_WORK: u64 = 50_000_000;

struct Analysis<'a, 'r> {
    scope: &'a Scope<'a>,
    facts: &'a Facts<'a>,
    manifests: &'a [Manifest],
    /// The module whose code is being analysed, and what it declared.
    module: usize,
    manifest: &'a Manifest,
    report: &'r mut Report,
    /// Each function with the labels it is called with, by its number, and what is known about it.
    calls_to: HashMap<Key, usize>,
    known: Vec<Known>,
    /// The numbers of those that this round came to, in order.
    order: Vec<usize>,
    /// Those that have to be looked at again, because the result of something they call changed.
    waiting: BTreeSet<usize>,
    /// The number of the one being analysed.
    reading: Option<usize>,
    /// How many blocks and expressions stand around this place, in all functions that are being analysed.
    depth: usize,
    returned: Label,
    work: u64,
    /// Capabilities that the code of each module needs.
    used: BTreeSet<(usize, Cap)>,
    /// Servers that each module sends requests to.
    contacted: BTreeSet<(usize, Origin)>,
    /// The function being analysed, and which functions each one calls.
    current: usize,
    /// The same with the labels of its arguments.
    running: Key,
    questions: Questions,
    calls: BTreeSet<(usize, usize)>,
    /// What has to hold for a value from outside.
    kept: Promises<'a>,
    /// Structs whose promises are being read. One that needs itself is refused elsewhere, and has no end.
    promising: Vec<usize>,
    /// The page around the form of the log-in, and the name of its parameter with the form.
    form: Option<(usize, &'a str)>,
    /// Built-ins that change something, with the function and line of the call.
    changes: BTreeSet<(usize, u32, Builtin)>,
    advice: Advice,
    /// For each loop around this place, what the variables before it can hold where a `break` or `continue`
    /// leaves its body.
    loops: Vec<Env<'a>>,
    /// What the fields of structs and the variants of enums are ever given: `WHO`, `PERSONAL`, `UNSURE` and `LACKS`. A value
    /// has one label for all that it holds.
    given: BTreeMap<Slot, Label>,
    /// Which functions read each of them, by their numbers.
    readers: BTreeMap<Slot, BTreeSet<usize>>,
}

/// One function, called with certain labels.
struct Known {
    key: Key,
    /// The label of its result, as far as it is known.
    label: Label,
    /// Which others call it.
    callers: BTreeSet<usize>,
    asked: bool,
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
        calls_to: HashMap::new(),
        known: Vec::new(),
        order: Vec::new(),
        waiting: BTreeSet::new(),
        reading: None,
        depth: 0,
        returned: 0,
        work: 0,
        used: BTreeSet::new(),
        contacted: BTreeSet::new(),
        current: 0,
        running: (0, Vec::new()),
        questions: Questions::default(),
        calls: BTreeSet::new(),
        kept: Promises::new(scope),
        promising: Vec::new(),
        form: server.login.as_ref().and_then(|(login, _)| {
            let (_, page) = scope.functions.get(login.page)?;
            let name = page.params.last()?.name.as_str();
            // The value of something else with this name can stand anywhere.
            (!shown_in(&page.body, name)).then_some((login.page, name))
        }),
        changes: BTreeSet::new(),
        advice: Advice::default(),
        loops: Vec::new(),
        given: BTreeMap::new(),
        readers: BTreeMap::new(),
    };
    let tools = &server.tools.all;
    let mut served: Vec<Served> = server.routes.iter().flat_map(served).collect();
    served.extend(tools.iter().flat_map(|t| connected::served(scope, t)));
    if let Some((login, line)) = &server.login {
        let (page, account) = match login.keeper {
            Keeper::Program(account) => (vec![connected::BEFORE], Some(account)),
            // The title and the form. Some forms have the name and the sessions of the person who sees them.
            Keeper::Runtime(_) => {
                let which = scope.functions.get(login.page).is_some_and(|(_, f)| f.params.len() == 3);
                let said = if which { vec![LACKS, LACKS] } else { vec![LACKS] };
                ([said, vec![connected::BEFORE | PERSON]].concat(), None)
            }
        };
        let typed = vec![connected::BEFORE];
        let account = account.map(|f| ("of the function that finds an account", (f, typed)));
        let answers = account.into_iter().chain([("for the log-in page", (login.page, page))]);
        served.extend(answers.map(|(what, key)| (what.to_string(), *line, key)));
        if let Keeper::Runtime(accounts) = &login.keeper {
            a.used.insert((0, Cap::Db));
            if accounts.mail.is_some() {
                a.used.insert((0, Cap::Mail));
            }
        }
    }
    if !served.is_empty() {
        a.used.insert((0, Cap::HttpServe));
    }
    if scope.modules.first().is_some_and(|m| !m.migrations.is_empty()) {
        a.used.insert((0, Cap::Db));
    }
    let before = a.report.clone();
    let mut changed = true;
    while changed && a.work < MAX_WORK {
        changed = false;
        // Only what the last round finds is said, because labels were missing in the ones before.
        *a.report = before.clone();
        a.sent(server, &served);
        a.order.clear();
        a.questions = Questions::default();
        a.known.iter_mut().for_each(|k| k.asked = false);
        for (i, (_, s)) in scope.structs.iter().enumerate().filter(|(_, (_, s))| !s.keeps.is_empty()) {
            a.promises(i, 0, &[], s.line);
        }
        for (i, (_, f)) in scope.functions.iter().enumerate() {
            a.result_of((i, vec![0; f.params.len()]));
        }
        for (_, _, key) in &served {
            a.result_of(key.clone());
        }
        let mut next = 0;
        // `order` grows while it is walked: a body may call functions with new labels.
        while let Some(at) = a.order.get(next).copied() {
            next += 1;
            changed |= a.settle(at);
        }
        changed |= !a.waiting.is_empty();
        // A change goes from a function to its callers, or from a field to those that read it, and not through the
        // whole program for each step. Those that came last are mostly called by the others, which wait for them, and for whatever was not looked at yet.
        loop {
            let at = a.order.get(next).copied();
            next += usize::from(at.is_some());
            let Some(at) = at.or_else(|| a.waiting.pop_last()) else { break };
            a.settle(at);
        }
    }
    a.report.module = 0;
    for (what, line, key) in &served {
        if a.label_of(key) & S != 0 {
            a.report.error(*line, "B030", format!("secret value flows into the answer {what}"));
        }
    }
    for r in &server.routes {
        let handler = served.iter().filter(|(_, line, key)| *line == r.line && key.0 == r.route.handler);
        if handler.into_iter().any(|(_, _, key)| a.label_of(key) & NUMBER != 0) {
            let msg = format!("the JSON answer to {} contains {GUESSED}", r.shown());
            a.report.error(r.line, "B042", msg);
        }
    }
    for r in server.routes.iter().filter(|r| r.route.method.only_reads()) {
        let guard = if let Access::Guard(guard) = r.route.access { Some(guard) } else { None };
        a.refuse_changes(&r.shown(), OPEN, guard.into_iter().chain([r.route.handler]));
    }
    for r in server.routes.iter().filter(|r| r.route.aside) {
        let guard = if let Access::Guard(guard) = r.route.access { Some(guard) } else { None };
        a.refuse(&r.shown(), ASIDE, guard.into_iter().chain([r.route.handler]), Builtin::changes_here);
    }
    if let Some((login, _)) = &server.login {
        let account = if let Keeper::Program(account) = login.keeper { Some(account) } else { None };
        a.refuse_changes("the log-in", OPEN, account.into_iter().chain([login.page]));
    }
    a.check_tools(tools, &served);
    a.check_questions();
    for (at, module) in scope.modules.iter().enumerate() {
        a.report.module = at;
        for need in &module.needs {
            if Cap::from_name(&need.cap).is_some_and(|cap| !a.used.contains(&(at, cap))) {
                let msg = format!("'{}' is declared and never used; remove it from 'needs'", need.cap);
                a.report.error(need.line, "B013", msg);
            }
            let fixed = |p: &String| match Cap::from_name(&need.cap) {
                Some(Cap::NetKey) => {
                    NetKey::parse(p).ok().map(|k| (format!("the key {}", k.secret), k.origin))
                }
                Some(Cap::NetHeader) => {
                    NetHeader::parse(p).ok().map(|h| (format!("the header {}", h.header), h.origin))
                }
                _ => None,
            };
            for (what, origin) in need.params.iter().filter_map(fixed) {
                let to = (at, origin);
                let used = |cap| a.used.contains(&(at, cap));
                if Cap::from_name(&need.cap).is_some_and(used) && !a.contacted.contains(&to) {
                    let msg = format!("{what} is never sent, because no request goes to {}", to.1.host);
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

/// Why a page only looks.
const OPEN: &str =
    "any web site can make a visitor's browser send a GET request; use a POST route for what changes something";

/// Why what runs aside changes nothing here.
const ASIDE: &str =
    "it runs aside, beside the changes, where it may ask other servers with http and change nothing here; \
                     store what comes back with another POST route or tool, or leave out 'aside'";

/// What is wrong with a text in which a name has something directly beside it.
const BESIDE: &str =
    "has something directly beside the name of who is signed in, and 'an' with 'n' behind it is the \
                      name 'ann' too; put a character between them, such as \"{user}:{x}\", use hash(user)";

/// What is wrong with the number of a record outside the program, and what to do.
const GUESSED: &str =
    "the number of a record, from which anyone can guess the others; give the table a column \
                       that id.new() fills, and use that";

/// The functions that a route runs, with the labels of what the server passes them.
fn served(found: &Found) -> Vec<Served> {
    let route = &found.route;
    let request = U | REQUEST | LACKS;
    let guard = if let Access::Guard(g) = route.access { Some((g, vec![connected::ASKED])) } else { None };
    let sent = if route.personal() { request | PERSONAL | OWN } else { request };
    let sent = if route.access == Access::Public { sent } else { sent | PRIVATE };
    let mut handler = vec![sent];
    if route.access != Access::Public {
        handler.push(if route.personal() { U | WHO | PERSON } else { U | WHO | PRIVATE });
    }
    if route.upload || found.json {
        // Everything about a file is what a field of a form would be, and so is what stands in the JSON.
        handler.push(sent);
    }
    let what = format!("to {}", found.shown());
    let keys = guard.into_iter().chain([(route.handler, handler)]);
    keys.map(|key| (what.clone(), found.line, key)).collect()
}

/// Keeps the variables both branches define, with the labels of both.
fn join<'a>(env: &mut Env<'a>, second: &Env<'a>) {
    crate::meet(env, second, |a, b| a | b);
}

/// Whether a variable of this name gets a value somewhere in these statements.
fn shown_in(stmts: &[Stmt], name: &str) -> bool {
    stmts.iter().any(|s| {
        let here = match &s.kind {
            StmtKind::Let(n, _) | StmtKind::LetElse(n, ..) | StmtKind::Assign(n, _) => n == name,
            StmtKind::Match(_, (n, _), _) => n == name,
            StmtKind::Choose(_, arms) => arms.iter().any(|arm| arm.bound().any(|(_, n)| n == name)),
            StmtKind::For(f) => f.key.as_deref() == Some(name) || f.item == name,
            _ => false,
        };
        here || s.blocks().any(|b| shown_in(b, name))
    })
}

/// Adds the labels of `other` to the variables of `env`. Says whether that changed any.
fn cover(env: &mut Env, other: &Env) -> bool {
    let mut changed = false;
    for (name, l) in env.iter_mut() {
        let joined = *l | other.get(name).copied().unwrap_or(0);
        changed |= joined != *l;
        *l = joined;
    }
    changed
}

/// The label of a part of a request, by its name.
fn credential(l: Label, name: Option<&str>) -> Label {
    if l & REQUEST != 0 && name.is_some_and(names_credential) {
        l | S
    } else {
        l
    }
}

/// The labels of several values together.
fn every(labels: &[Label]) -> Label {
    labels.iter().fold(0, |all, l| all | l)
}

/// What messages call the value in a hole.
fn called(hole: &Expr) -> String {
    hole.path().unwrap_or_default()
}

impl<'a> Analysis<'a, '_> {
    /// The current assumption for a call. The first request analyses the function at once, so that a caller learns the
    /// results of many calls that depend on each other in one go, or schedules it if this place is deep already.
    fn result_of(&mut self, key: Key) -> Label {
        self.work += key.1.len() as u64;
        let at = if let Some(at) = self.calls_to.get(&key) {
            *at
        } else {
            let at = self.known.len();
            self.known.push(Known { key: key.clone(), label: 0, callers: BTreeSet::new(), asked: false });
            self.calls_to.insert(key, at);
            if self.reading.is_some() && self.depth < DEEP {
                if let Some(known) = self.known.get_mut(at) {
                    known.asked = true;
                }
                let here = (self.module, self.report.module, self.manifest, self.current, self.reading);
                let running = self.running.clone();
                let returned = self.returned;
                let promising = std::mem::take(&mut self.promising);
                self.settle(at);
                self.promising = promising;
                (self.module, self.report.module, self.manifest, self.current, self.reading) = here;
                self.running = running;
                self.returned = returned;
            }
            at
        };
        let Some(known) = self.known.get_mut(at) else { return 0 };
        if !std::mem::replace(&mut known.asked, true) {
            self.order.push(at);
        }
        known.callers.extend(self.reading);
        known.label
    }

    fn label_of(&self, key: &Key) -> Label {
        self.calls_to.get(key).and_then(|at| self.known.get(*at)).map_or(0, |k| k.label)
    }

    /// Analyses the one with this number, and says whether more is known about its result than before.
    fn settle(&mut self, at: usize) -> bool {
        let Some(known) = self.known.get_mut(at) else { return false };
        let key = known.key.clone();
        self.waiting.remove(&at);
        self.reading = Some(at);
        let label = self.function(&key);
        self.reading = None;
        let Some(known) = self.known.get_mut(at) else { return false };
        if known.label | label == known.label {
            return false;
        }
        known.label |= label;
        self.waiting.extend(&known.callers);
        true
    }

    /// A copy costs work too. Otherwise a function with many variables and branches would take minutes.
    fn copy(&mut self, env: &Env<'a>) -> Env<'a> {
        self.work += env.len() as u64;
        env.clone()
    }

    /// Nothing that these functions run may change anything. `why` ends the message.
    fn refuse_changes(&mut self, what: &str, why: &str, functions: impl IntoIterator<Item = usize>) {
        self.refuse(what, why, functions, Builtin::changes);
    }

    /// The same for only some of the built-ins that change something.
    fn refuse(
        &mut self,
        what: &str,
        why: &str,
        functions: impl IntoIterator<Item = usize>,
        refused: impl Fn(Builtin) -> bool,
    ) {
        let mut reached: BTreeSet<usize> = functions.into_iter().collect();
        let mut next: Vec<usize> = reached.iter().copied().collect();
        while let Some(f) = next.pop() {
            let calls = self.calls.range((f, 0)..=(f, usize::MAX)).map(|(_, to)| *to);
            next.extend(calls.filter(|to| reached.insert(*to)));
        }
        for (f, line, b) in self.changes.iter().filter(|(f, _, b)| reached.contains(f) && refused(*b)) {
            self.report.module = self.scope.functions.get(*f).map_or(0, |(module, _)| *module);
            let msg = format!("{what} runs {}(), but {why}", b.name());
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
        self.running = (*index, labels.clone());
        for p in &f.params {
            self.define(&p.name, f.line);
        }
        let mut env: Env = f.params.iter().map(|p| p.name.as_str()).zip(labels.iter().copied()).collect();
        let entry = self.copy(&env);
        for c in f.contracts.iter().filter(|c| !c.ensures) {
            let mut env = self.copy(&entry);
            let l = self.expr(&c.cond, &mut env);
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
        self.depth += 1;
        self.statements(stmts, env);
        self.depth -= 1;
    }

    fn statements(&mut self, stmts: &'a [Stmt], env: &mut Env<'a>) {
        for st in stmts {
            // The program is refused then, whatever else is in it.
            if self.work >= MAX_WORK {
                return;
            }
            match &st.kind {
                StmtKind::Let(name, e) => {
                    let l = self.expr(e, env);
                    self.define(name, st.line);
                    env.insert(name, l);
                }
                StmtKind::LetElse(name, value, other) => {
                    let l = self.expr(value, env);
                    // This block leaves, so what it changes counts only where it goes to.
                    let mut own = self.copy(env);
                    self.block(other, &mut own);
                    self.define(name, st.line);
                    env.insert(name, l);
                }
                StmtKind::Break | StmtKind::Continue => {
                    if let Some(left) = self.loops.last_mut() {
                        cover(left, env);
                    }
                }
                StmtKind::Choose(value, arms) => {
                    let l = self.expr(value, env);
                    let start = std::mem::take(env);
                    for (n, arm) in arms.iter().enumerate() {
                        let mut own = self.copy(&start);
                        self.arm(value, arm, l, &mut own, |a, env| a.block(&arm.body, env));
                        if n == 0 {
                            *env = own;
                        } else {
                            join(env, &own);
                        }
                    }
                }
                StmtKind::Assign(name, e) => {
                    let l = self.expr(e, env);
                    if env.insert(name, l).is_none() {
                        let msg = match self.scope.taken(self.module, name) {
                            Some(what) => format!("'{name}' is {what} and never changes"),
                            None => {
                                format!("assignment to undeclared variable '{name}'; declare it with 'let'")
                            }
                        };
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
                    let mut second = self.copy(env);
                    self.block(then, env);
                    self.block(other, &mut second);
                    join(env, &second);
                }
                StmtKind::Match(value, (name, some), none) => {
                    let l = self.expr(value, env);
                    let mut second = self.copy(env);
                    self.scoped(&[name], l, st.line, env, |a, env| a.block(some, env));
                    self.block(none, &mut second);
                    join(env, &second);
                }
                StmtKind::Check(cond) => {
                    let l = self.expr(cond, env);
                    self.decides(l, st.line);
                }
                StmtKind::While(w) => self.repeat(env, |a, env| {
                    a.claims(&w.invariants, env);
                    let l = a.expr(&w.cond, env);
                    a.decides(l, st.line);
                    a.claims(&w.decreases, env);
                    let mut after = a.copy(env);
                    a.block(&w.body, &mut after);
                    after
                }),
                StmtKind::For(f) => {
                    let l = self.expr(&f.over, env);
                    let names: Vec<&'a str> = f.key.iter().chain([&f.item]).map(String::as_str).collect();
                    if f.key.as_ref() == Some(&f.item) {
                        self.report.error(st.line, "B005", format!("'{}' is named twice", f.item));
                    }
                    self.repeat(env, |a, env| {
                        if contracts::counts(&f.invariants) {
                            let mut env = a.copy(env);
                            env.insert(contracts::DONE, l & (S | PERSONAL) | LACKS);
                            a.claims(&f.invariants, &mut env);
                        } else {
                            a.claims(&f.invariants, env);
                        }
                        let mut after = a.copy(env);
                        a.scoped(&names, l, st.line, &mut after, |a, env| a.block(&f.body, env));
                        after
                    });
                }
            }
        }
    }

    /// Conditions of which each one decides whether the program goes on.
    fn claims(&mut self, claims: impl IntoIterator<Item = &'a Claim>, env: &mut Env<'a>) {
        for c in claims {
            let l = self.expr(&c.cond, env);
            self.decides(l, c.line);
        }
    }

    /// Whether what a struct promises holds decides whether its value is made. A field that is not given has
    /// the label `l`.
    fn promises(&mut self, at: usize, l: Label, given: &[(&str, Label)], line: u32) {
        let scope = self.scope;
        let Some((module, s)) = scope.structs.get(at).filter(|(_, s)| !s.keeps.is_empty()) else { return };
        if self.promising.contains(&at) {
            return;
        }
        let label =
            |name: &str| given.iter().find(|(n, _)| *n == name).map_or(credential(l, Some(name)), |g| g.1);
        let mut env: Env = s.fields.iter().map(|f| (f.name.as_str(), label(&f.name))).collect();
        let here = (self.module, self.report.module);
        (self.module, self.report.module) = (*module, *module);
        self.promising.push(at);
        let found = s.keeps.iter().fold(0, |l, c| l | self.expr(&c.cond, &mut env));
        self.promising.pop();
        (self.module, self.report.module) = here;
        self.decides(found, line);
    }

    /// Runs a loop body until the labels before it cover those after it.
    fn repeat(&mut self, env: &mut Env<'a>, mut body: impl FnMut(&mut Self, &mut Env<'a>) -> Env<'a>) {
        loop {
            let left = self.copy(env);
            self.loops.push(left);
            let after = body(self, env);
            let left = self.loops.pop().unwrap_or_default();
            // `|` and not `||`, because both have to be counted in.
            let changed = cover(env, &after) | cover(env, &left);
            if !changed || self.work >= MAX_WORK {
                return;
            }
        }
    }

    /// Runs `f` with the names that an arm gives to what its variant holds.
    fn arm<A, T>(
        &mut self,
        value: &Expr,
        arm: &'a Arm<A>,
        l: Label,
        env: &mut Env<'a>,
        f: impl FnOnce(&mut Self, &mut Env<'a>) -> T,
    ) -> T {
        let names: Vec<&'a str> = arm.bound().map(|(_, name)| name.as_str()).collect();
        let mut seen = BTreeSet::new();
        for name in names.iter().filter(|name| !seen.insert(**name)) {
            self.report.error(arm.line, "B005", format!("'{name}' is named twice"));
        }
        let held = self.held(value, arm, l);
        self.scoped(&names, l, arm.line, env, |a, env| {
            env.extend(held);
            f(a, env)
        })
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
        if let Some(what) = self.scope.taken(self.module, name) {
            let msg = format!("'{name}' is {what}; pick another name for the variable");
            self.report.error(line, "B005", msg);
        }
    }

    fn variable(&mut self, name: &str, line: u32, env: &Env<'a>) -> Label {
        env.get(name).copied().unwrap_or_else(|| {
            // One that is set later or on another path is only in the wrong place.
            let set = |f: &(usize, &doom_syntax::Function)| shown_in(&f.1.body, name);
            let msg = if self.scope.functions.get(self.current).is_some_and(set) {
                format!("variable '{name}' is not defined on every path to this use; give it a value with 'let' before the 'if' or the loop")
            } else {
                let find = || advice::of_variable(name, env.keys().copied());
                // The same name can mean something else in another function.
                let own = self.advice.of(&format!("{} {name}", self.current), find);
                format!("there is no variable '{name}' here{own}")
            };
            self.report.error(line, "B002", msg);
            0
        })
    }

    /// The label of each value in a template.
    fn holes(&mut self, t: &'a StrLit, env: &mut Env<'a>) -> Vec<Label> {
        self.all(&t.holes, env)
    }

    /// Refuses a secret in a template, at the place where it stands.
    fn no_secret_in(&mut self, t: &StrLit, labels: &[Label], b: Builtin) {
        for (hole, l) in t.holes.iter().zip(labels) {
            self.no_secret(*l, b, hole.line);
        }
    }

    fn all(&mut self, items: &'a [Expr], env: &mut Env<'a>) -> Vec<Label> {
        items.iter().map(|e| self.expr(e, env)).collect()
    }

    fn expr(&mut self, e: &'a Expr, env: &mut Env<'a>) -> Label {
        self.work += 1;
        if self.work >= MAX_WORK {
            return 0;
        }
        self.depth += 1;
        let l = self.label(e, env);
        self.depth -= 1;
        l
    }

    fn label(&mut self, e: &'a Expr, env: &mut Env<'a>) -> Label {
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) => LACKS,
            ExprKind::Str(t) => {
                let labels = self.holes(t, env);
                joined(&parts(t, &labels))
            }
            ExprKind::Var(name) => self.variable(name, e.line, env),
            ExprKind::List(items) => every(&self.all(items, env)),
            ExprKind::Variant(of, variant, items) => self.variant((*of, *variant), items, env),
            ExprKind::Unary(op, a) => {
                let l = self.expr(a, env);
                if *op == UnOp::Neg {
                    self.calculates(l, e.line);
                    derived(l)
                } else {
                    l
                }
            }
            ExprKind::Binary(op, a, b) => {
                let first = self.expr(a, env);
                if matches!(op, BinOp::And | BinOp::Or) {
                    self.decides(first, e.line);
                }
                let second = self.expr(b, env);
                let compares =
                    matches!(op, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge);
                let mut l = match op {
                    BinOp::And | BinOp::Or => first | second,
                    _ if compares => nameless(first | second),
                    _ if self.joins(*op, e) => {
                        let part = |e: &Expr, l| match e.plain() {
                            Some(text) if !text.is_empty() => Joined::Literal,
                            _ => Joined::Value(l),
                        };
                        joined(&[part(a, first), part(b, second)])
                    }
                    _ => derived(first | second),
                };
                if matches!(op, BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod)
                    || self.facts.sums.contains(&(self.module, e.id))
                {
                    self.calculates(l, e.line);
                }
                if matches!(op, BinOp::Eq | BinOp::Ne) && (a.plain() == Some("") || b.plain() == Some("")) {
                    l &= !S;
                }
                // Whether two numbers are the same shows neither of them.
                if compares {
                    l & !NUMBER
                } else {
                    l
                }
            }
            ExprKind::Index(a, b) => {
                let l = self.expr(a, env);
                let key = self.expr(b, env);
                self.decides(key, e.line);
                // What stands under a name is not that name.
                asked_with(credential(l, b.plain()), key)
            }
            ExprKind::Call(name, args) => {
                let l = self.call(name, args, e.line, env);
                if l & ROW != 0 && self.facts.written.contains_key(&(self.module, e.id)) {
                    l | NUMBER
                } else {
                    l
                }
            }
            ExprKind::Query(ty, args) => self.typed(Builtin::DbQuery, ty, args, e.line, env),
            ExprKind::Parse(ty, args) => self.typed(Builtin::JsonParse, ty, args, e.line, env),
            ExprKind::Read(ty, args) => self.typed(Builtin::JsonRead, ty, args, e.line, env),
            ExprKind::Schema(_, args) => {
                if !args.is_empty() {
                    self.all(args, env);
                    let msg = format!("'json.schema' expects 0 argument(s), found {}", args.len());
                    self.report.error(e.line, "B003", msg);
                }
                0
            }
            ExprKind::None => 0,
            ExprKind::Some(a) => self.expr(a, env),
            ExprKind::Field(a, name) => {
                let l = credential(self.expr(a, env), Some(name));
                let l = self.field(e, l);
                if l & ROW != 0 && self.facts.records.contains(&(self.module, e.id)) {
                    l | NUMBER
                } else {
                    l
                }
            }
            ExprKind::Struct(_, fields) => self.values(e, 0, fields, env),
            ExprKind::With(a, fields) => self.with(e, a, fields, env),
            ExprKind::Match(value, name, some, none) => {
                let l = self.expr(value, env);
                self.scoped(&[name], l, e.line, env, |a, env| a.expr(some, env)) | self.expr(none, env)
            }
            ExprKind::If(cond, a, b) => {
                let l = self.expr(cond, env);
                self.decides(l, e.line);
                self.expr(a, env) | self.expr(b, env)
            }
            ExprKind::Choose(value, arms) => {
                let l = self.expr(value, env);
                arms.iter()
                    .fold(0, |all, arm| all | self.arm(value, arm, l, env, |a, env| a.expr(&arm.body, env)))
            }
            ExprKind::Each(each) => {
                let l = self.expr(&each.over, env);
                let names: Vec<&'a str> = each.names().map(String::as_str).collect();
                if each.key.as_ref() == Some(&each.item) {
                    self.report.error(e.line, "B005", format!("'{}' is named twice", each.item));
                }
                self.scoped(&names, l, e.line, env, |a, env| {
                    if let Some(cond) = &each.cond {
                        let l = a.expr(cond, env);
                        a.decides(l, cond.line);
                    }
                    a.expr(&each.value, env)
                })
            }
            ExprKind::VariantName(_, a) => nameless(self.expr(a, env)),
            ExprKind::VariantParse(_, text) => {
                let l = self.expr(text, env);
                self.decides(l, e.line);
                // Which variant it is came from outside, and the variants stand in the source.
                nameless(l & !(U | CHECKED))
            }
            ExprKind::AllAny(each) => self.all_any(each, e.line, env),
        }
    }

    /// `all item in list: condition`: whether it goes on after an item depends on the item.
    // On its own, because every nested expression would need its room on the stack too.
    #[inline(never)]
    fn all_any(&mut self, each: &'a AllAny, line: u32, env: &mut Env<'a>) -> Label {
        let l = self.expr(&each.over, env);
        let c = self.scoped(&[&each.item], l, line, env, |a, env| a.expr(&each.cond, env));
        self.decides(c, line);
        nameless(l | c) & !NUMBER
    }

    /// A call that names a type in brackets.
    fn typed(&mut self, b: Builtin, ty: &TypeExpr, args: &'a [Expr], line: u32, env: &mut Env<'a>) -> Label {
        if args.len() != 1 {
            self.all(args, env);
            let msg = format!("'{}' expects 1 argument(s), found {}", b.source_name(), args.len());
            self.report.error(line, "B003", msg);
            return U | LACKS;
        }
        let l = self.builtin(b, args, line, env);
        for at in self.kept.within(self.module, ty) {
            self.promises(at, l, &[], line);
        }
        derived(l)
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
                    let of_value = name.split_once('.').filter(|(value, _)| env.contains_key(value));
                    let why = of_value.map_or(why, |(value, method)| advice::of_method(value, method));
                    self.all(args, env);
                    self.report.error(line, "B003", why);
                    return 0;
                }
            }
        };
        if args.len() != arity {
            self.all(args, env);
            let mut msg = format!("'{name}' expects {arity} argument(s), found {}", args.len());
            if let Some((_, f)) = function.and_then(|i| scope.functions.get(i)) {
                let names: Vec<&str> = f.params.iter().map(|p| p.name.as_str()).collect();
                msg += &format!(": {name}({})", names.join(", "));
            }
            self.report.error(line, "B003", msg);
            return 0;
        }
        match (builtin, function) {
            (Some(b), _) => {
                let l = self.builtin(b, args, line, env);
                let l = if b.name_after() == Name::Kept { l } else { derived(l) };
                let shows = match args {
                    [Expr { kind: ExprKind::Str(t), .. }] if b == Builtin::DbQuery => sql::bind(&t.parts()),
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
                let to = (i, labels);
                self.questions.called(&self.running, line, &to);
                self.result_of(to)
            }
            (None, None) => 0,
        }
    }

    /// What a program does next must not depend on a secret.
    fn decides(&mut self, l: Label, line: u32) {
        if l & S != 0 {
            let msg =
                "a secret decides what the program does, and whoever watches the program learns the secret; \
                       compare it with secret.equals(a, b), or check a password with password.verify(); \
                       == \"\" may ask whether it is empty, and password.hash() refuses one that is too short";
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
        if matches!(b, Builtin::Redirect | Builtin::TextUrl) {
            return self.own_path(b, first, line, env);
        }
        let labels = self.all(args, env);
        let l0 = labels.first().copied().unwrap_or(0);
        let l1 = labels.get(1).copied().unwrap_or(0);
        let literal = first.plain();
        match b {
            Builtin::Html
            | Builtin::HtmlChoice
            | Builtin::DbQuery
            | Builtin::DbQueryTyped
            | Builtin::DbExec
            | Builtin::HttpGet
            | Builtin::HttpPost
            | Builtin::HttpTryGet
            | Builtin::HttpTryPost
            | Builtin::Redirect
            | Builtin::TextUrl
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
            Builtin::TextRepeat
            | Builtin::TextPad
            | Builtin::TextPadEnd
            | Builtin::ListJoin
            | Builtin::TextCount
            | Builtin::TextLines
            | Builtin::TextLine
            | Builtin::ListSum
            | Builtin::ListMin
            | Builtin::ListMax
            | Builtin::ListUnique
            | Builtin::ListIndex
            | Builtin::TimeText
            | Builtin::TimeDay
            | Builtin::TimeParse
            | Builtin::TimeParts
            | Builtin::TimeOf
            | Builtin::TimeFormat
            | Builtin::TimeAddMonths => {
                self.form(b, second, line);
                self.apart(b, &labels, line)
            }
            Builtin::FsExists | Builtin::FsList | Builtin::FsLines => {
                self.decides(l1, line);
                self.no_secret(l0, b, line);
                // The name has to say by itself whose file it is. And which lines are read is a part of the
                // question, like the name.
                self.path(b, first, l0, line);
                self.path(b, first, asked_with(l0, l1), line);
                U | (l0 | l1) & PERSON
            }
            Builtin::UploadName
            | Builtin::UploadSize
            | Builtin::UploadKind
            | Builtin::UploadText
            | Builtin::UploadSave
            | Builtin::UploadSample => self.upload(b, args, (l0, l1), line),
            Builtin::MailSend => self.mail(args, &labels, line),
            Builtin::AccountCreate | Builtin::AccountInvite | Builtin::AccountRemove => {
                self.account(b, &labels, line)
            }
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
                // The machine does it also for a text that was joined before. Here it can be seen where it stands.
                if let (Builtin::Print, ExprKind::Str(t)) = (b, &first.kind) {
                    let kept = |(at, l): &(usize, Label)| l & (U | CHECKED) != 0 && t.beside(*at);
                    let n = self.holes(t, env).into_iter().enumerate().filter(kept).count();
                    if n > 0 {
                        self.report.note(line, format!("print(): {n} interpolation(s) kept on one line"));
                    }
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
                l0 & (ABOUT | NUMBER)
            }
            Builtin::PasswordHash => l0 & ABOUT,
            Builtin::PasswordVerify | Builtin::SecretEquals => (l0 | l1) & (PERSONAL | OWN),
            Builtin::IdNew => 0,
            Builtin::IdParse => {
                self.decides(l0, line);
                converted(l0)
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
                l1 & ABOUT
            }
            Builtin::JsonSchema => 0,
            Builtin::JsonAnswer => {
                self.no_secret(l1, b, line);
                match &first.kind {
                    ExprKind::Int(n) if status::given(*n).is_some() => {}
                    ExprKind::Int(n) => {
                        let msg = format!("json.answer(): {n} is not one of the statuses {}", status::list());
                        self.report.error(line, "B021", msg);
                    }
                    _ => {
                        let msg = format!(
                            "json.answer() requires its status as a number in the source, one of {}",
                            status::list()
                        );
                        self.report.error(line, "B020", msg);
                    }
                }
                l1
            }
            Builtin::PersonalShare => self.share(l0, line),
            Builtin::PersonalRefuse => {
                if l0 & PRIVATE != 0 {
                    self.questions.asked(&self.running, line);
                }
                l0
            }
            Builtin::JsonBuild => {
                self.no_secret(l0, b, line);
                l0
            }
            Builtin::JsonParse | Builtin::JsonRead => {
                self.decides(l0, line);
                l0 | U
            }
            // How long a text is may go to a model, and says no more about somebody.
            Builtin::Len => l0 & (S | PERSONAL | OWN),
            Builtin::Str => l0,
            Builtin::Int => {
                self.decides(l0, line);
                converted(l0)
            }
            Builtin::Put => {
                self.decides(l1, line);
                labels.iter().fold(0, |a, b| a | b)
            }
            Builtin::Push => labels.iter().fold(0, |a, b| a | b),
            Builtin::Keys => l0,
            Builtin::FsRead | Builtin::FsWrite | Builtin::FsAppend | Builtin::File => {
                self.no_secret(l0 | l1, b, line);
                self.path(b, first, l0, line);
                match b {
                    Builtin::FsRead => U | l0 & PERSON,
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
                U | l1 & (PERSON | PERSONAL)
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

    /// What a literal path means for the module, and who may ask for a path that uses a request.
    fn path(&mut self, b: Builtin, path: &Expr, l: Label, line: u32) {
        let name = b.name();
        if strange(l) && l & UNSURE != 0 {
            self.report.error(line, "B035", format!("this file name {BESIDE}"));
        } else if strange(l) {
            let msg = "this file name uses the request but not who is signed in, so a changed request could \
                       reach the file of someone else; use the second parameter of the handler in the name, \
                       or write 'shared' in the route if everyone who is signed in may do this";
            self.report.error(line, "B035", msg);
        }
        let cap = b.cap().unwrap_or(Cap::FsWrite);
        match path.plain() {
            Some(p) => {
                let roots = self.manifest.get(&cap).map(Vec::as_slice).unwrap_or_default();
                if !literal_path_covered(p, roots) {
                    let msg =
                        format!("path {p:?} is outside the roots declared for {name}: {}", roots.join(", "));
                    self.report.error(line, "B011", msg);
                }
            }
            None => {
                let msg = format!("{name}(): dynamic path is confined to the declared roots at run time");
                self.report.note(line, msg);
            }
        }
    }

    /// Whether the end of a name that is written in the source is one of those that `whole` and `ending`
    /// accept. The runtime looks at all others.
    fn ends_well(
        &self,
        path: &Expr,
        cap: Cap,
        whole: impl Fn(&str) -> bool,
        ending: impl Fn(&str) -> bool,
    ) -> bool {
        let ExprKind::Str(t) = &path.kind else { return true };
        let last = t.lits.last().map_or("", String::as_str);
        if t.holes.is_empty() {
            let roots = self.manifest.get(&cap).map(Vec::as_slice).unwrap_or_default();
            // B011 is about a path that is in none of them.
            Place::find(last, roots).is_none_or(|place| whole(&place.path()))
        } else if last.contains(['/', '\\']) {
            last.rsplit(['/', '\\']).next().is_some_and(whole)
        } else {
            last.rsplit_once('.').is_none_or(|(_, end)| ending(end))
        }
    }

    /// Refuses a name for which `file` would send nothing.
    fn served(&mut self, path: &Expr, line: u32) {
        let whole = |name: &str| served::kind(name).is_some();
        let ending = |ending: &str| served::by_ending(ending).is_some();
        if !self.ends_well(path, Cap::FsRead, whole, ending) {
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
        let labels = self.holes(t, env);
        self.no_secret_in(t, &labels, b);
        self.no_secret(sent, b, line);
        let parts = t.parts();
        match destination(&parts) {
            Err(why) => {
                // A program has no way to say that a variable holds the right server.
                let own =
                    if parts.first() == Some(&"") { "; write the server itself, not a variable" } else { "" };
                self.report.error(line, "B020", format!("{}(): {why}{own}", b.name()));
            }
            Ok(origin) => {
                let granted =
                    self.manifest.get(&Cap::Net).into_iter().flatten().filter_map(|p| Origin::parse(p));
                if !granted.into_iter().any(|o| o == origin) {
                    let scheme = if origin.secure { "https" } else { "http" };
                    let address = format!("{scheme}://{}", origin.authority());
                    let msg = format!("{address} is not listed in 'needs net(...)'; write net({address:?})");
                    self.report.error(line, "B011", msg);
                }
                self.contacted.insert((self.module, origin));
            }
        }
        if !t.holes.is_empty() {
            self.report
                .note(line, format!("{}(): {} interpolation(s) percent-encoded", b.name(), t.holes.len()));
        }
        // What another server says about a person is still about them.
        // What it says can also be what somebody had sent to it.
        U | (every(&labels) | sent) & (PERSON | PERSONAL)
    }

    /// `redirect` and `text.url`: the author writes where it goes, so that no value can lead visitors from this
    /// server to another one.
    fn own_path(&mut self, b: Builtin, target: &'a Expr, line: u32, env: &mut Env<'a>) -> Label {
        let name = b.name();
        let ExprKind::Str(t) = &target.kind else {
            let msg = format!("{name}() needs its target as literal text, so that nothing else picks it");
            self.report.error(line, "B020", msg);
            return self.expr(target, env);
        };
        let labels = self.holes(t, env);
        self.no_secret_in(t, &labels, b);
        if let Err(why) = route::local(&t.parts()) {
            self.report.error(line, "B020", format!("{name}(): {why}"));
        }
        for (hole, _) in t.holes.iter().zip(&labels).filter(|(_, l)| *l & NUMBER != 0) {
            self.report.error(hole.line, "B042", format!("{name}(): '{}' is {GUESSED}", called(hole)));
        }
        every(&labels) & !NUMBER
    }

    /// `html`, `db.query` and `db.exec`: the argument is a template, not a value.
    fn template(&mut self, b: Builtin, arg: &'a Expr, line: u32, env: &mut Env<'a>) -> Label {
        let name = b.name();
        let result = if b == Builtin::DbQuery { U | ROW } else { 0 };
        let ExprKind::Str(t) = &arg.kind else {
            let msg = format!(
                "'{name}' requires a literal template so that code and data stay separate; write one text at \
                 the call, with values in holes: {name}(\"... {{value}} ...\")"
            );
            self.report.error(line, "B020", msg);
            self.expr(arg, env);
            return result;
        };
        let labels = self.holes(t, env);
        let l = together(labels.iter().copied());
        let n = t.holes.len();
        self.no_secret_in(t, &labels, b);
        if b == Builtin::Html {
            match html::scan(&t.parts()) {
                Err(why) => {
                    let own = if why.ends_with("could run as code or load it") {
                        "; put it between tags, or in title, alt, value or href, or choose between two whole texts \
                         with 'if'"
                    } else {
                        ""
                    };
                    let line = t.line_of(&why, |parts| html::scan(parts).err());
                    self.report.error(line, "B021", format!("html(): {why}{own}"));
                }
                Ok(found) => {
                    if let Some(name) = found.mixed {
                        let msg = format!(
                            "html(): '{name}' says something by being there, so it takes one value and nothing \
                             beside it, a Bool: {name}=\"{{x}}\""
                        );
                        self.report.error(line, "B021", msg);
                    }
                    self.whole_form(&found.caught, t);
                    self.references(&found.pieces, t, &labels);
                }
            }
            if n > 0 {
                self.report.note(line, format!("html(): {n} interpolation(s) HTML-escaped by the compiler"));
            }
            // Escaping makes untrusted text safe in HTML, not trusted: it may not pick a host.
            // People may read the number of a record; what counts is that no link or form uses it.
            return joined(&parts(t, &labels)) & !(S | NUMBER);
        }
        let doubt = labels.iter().any(|l| doubtful(*l));
        let nobody = !labels.iter().any(|l| says_who(*l));
        if doubt && nobody {
            let from = t.holes.iter().zip(&labels).find(|(_, l)| doubtful(**l));
            let msg = format!("a value of this query {BESIDE}, or give the query each value by itself");
            self.report.error(from.map_or(line, |(hole, _)| hole.line), "B035", msg);
        } else if l & PERSONAL != 0 && nobody {
            let msg = "this query uses the request but not who is signed in, so a changed request could \
                       reach the data of someone else; use the second parameter of the handler in the query, \
                       or write 'shared' in the route if everyone who is signed in may do this";
            let from = t.holes.iter().zip(&labels).find(|(_, l)| *l & PERSONAL != 0);
            self.report.error(from.map_or(line, |(hole, _)| hole.line), "B035", msg);
        }
        if let Some(text) = sql::bind(&t.parts()) {
            self.records(b, &text, (t, arg), &labels);
        } else {
            let msg =
                "interpolation inside a quoted SQL string cannot be bound safely; interpolate the whole \
                       value: let pattern = \"%{word}%\", then LIKE {pattern}";
            let line = t.line_of(&(), |parts| sql::bind(parts).is_none().then_some(()));
            self.report.error(line, "B021", msg);
        }
        if n > 0 {
            self.report.note(line, format!("{name}(): {n} interpolation(s) compiled to bound parameters"));
        }
        // The rows of a question about somebody are about them.
        if b == Builtin::DbQuery {
            result | l & PERSON
        } else {
            result
        }
    }

    /// The form of the log-in may not stand where a browser takes it apart, or sends what is typed into it to the
    /// program.
    fn whole_form(&mut self, caught: &[(usize, &'static str)], t: &StrLit) {
        let Some((_, form)) = self.form.filter(|(page, _)| *page == self.current) else { return };
        for (hole, element) in caught {
            let Some(hole) = t.holes.get(*hole).filter(|hole| hole.path().as_deref() == Some(form)) else {
                continue;
            };
            let element = if element.contains(' ') { element.to_string() } else { format!("<{element}>") };
            let msg = format!(
                "html(): '{form}' stands inside of {element}, where the form of the log-in does not stay whole, \
                 so somebody else could get what people type into it; put it between tags such as <main>"
            );
            self.report.error(hole.line, "B021", msg);
        }
    }

    /// The number of a record may not be part of a link or a form.
    fn references(&mut self, pieces: &[Piece], t: &StrLit, labels: &[Label]) {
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
        for at in holes.into_iter().filter(|h| labels.get(*h).is_some_and(|l| l & NUMBER != 0)) {
            let Some(hole) = t.holes.get(at) else { continue };
            let msg = format!("html(): '{}' in an attribute is {GUESSED}", called(hole));
            self.report.error(hole.line, "B042", msg);
        }
    }

    /// Records are not numbered, and a visitor does not ask for one by a number.
    fn records(&mut self, b: Builtin, text: &str, (t, arg): (&StrLit, &Expr), labels: &[Label]) {
        if let Some(column) = numbers_records(text) {
            // A statement that is cut off after a column has no other column behind the comma.
            let line = t.line_of(&column, |parts| {
                numbers_records(sql::bind(parts)?.trim_end().trim_end_matches(','))
            });
            self.report.numbered(line, &column);
        }
        let bound = self.facts.bound.get(&(self.module, arg.id));
        for c in compared(text) {
            let Some(column) = c.columns.iter().find(|c| names_record(c)) else { continue };
            let Some(hole) = t.holes.get(c.value) else { continue };
            let l = labels.get(c.value).copied().unwrap_or(0);
            let kind = bound.and_then(|b| b.get(c.value)).copied().unwrap_or(Bound::Other);
            // Text that passed `expect` may be a reference that another program made.
            let guessed = kind == Bound::Number || (kind == Bound::Other && l & U != 0);
            if l & REQUEST != 0 && guessed {
                let msg = format!(
                    "{}(): '{}' comes from a visitor and is compared with '{column}', but it could be a \
                     guessed number; turn it into an Id with id.parse()",
                    b.name(),
                    called(hole)
                );
                self.report.error(hole.line, "B042", msg);
            }
        }
    }
}
