//! Static types (SPEC.md section 11).
//!
//! Functions state the types of their parameters and results, so each body is checked once and on
//! its own. The types of locals are inferred by unification. Labels are a separate pass: a type
//! says what a value is, a label says where it came from.

#[path = "types_connected.rs"]
pub(crate) mod connected;
#[path = "types_forms.rs"]
mod forms;
#[path = "types_library.rs"]
mod library;

use crate::routes::{Found, Server};
use crate::scope::{Named, Scope, PAGES, REQUEST, RESPONSE};
use crate::{advice, contracts, sql, Report};
use connected::Shaped;
use doom_code::accounts::Keeper;
use doom_code::html::{self, Piece};
use doom_code::id::names_record;
use doom_code::job::Job;
use doom_code::route::{Access, Live, Login};
use doom_code::sql::{shown, Shown};
use doom_code::{limits, Builtin};
use doom_syntax::{
    AllAny, BinOp, Expr, ExprKind, For, Function, Stmt, StmtKind, StrLit, Struct, TypeExpr, UnOp, UNWRAPPED,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

/// Position in [`Types::table`].
type Id = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ty {
    /// Not known yet. The number bounds how many links lead here.
    Unknown(u32),
    Same(Id),
    /// Something was already reported about this value; it fits everywhere.
    Error,
    Int,
    Bool,
    Str,
    /// A random reference to a record.
    Id,
    Html,
    /// Text that `json()` wrote.
    Json,
    /// What a handler answers if a page alone does not say it.
    Answer,
    /// A file that a visitor sent.
    Upload,
    Unit,
    /// An element of a list literal such as `[1, "a"]`, or a cell of an untyped query. It cannot
    /// be written in source, and only its text form can be used.
    Mixed,
    List(Id),
    Map(Id),
    Option(Id),
    Struct(usize),
    Enum(usize),
}

const TAKE_OUT: &str = "; open the Option first: x ?? value, let y = x else { return }, or match x { ... }";
const UNTYPED: &str =
    "a row of this query has no names; declare a struct with a field for each column, and write \
                       db.query[Name](\"SELECT ...\")";
const PLAIN: [Ty; 11] = [
    Ty::Error,
    Ty::Int,
    Ty::Bool,
    Ty::Str,
    Ty::Html,
    Ty::Unit,
    Ty::Mixed,
    Ty::Json,
    Ty::Answer,
    Ty::Id,
    Ty::Upload,
];
const ERROR: Id = 0;
const INT: Id = 1;
const BOOL: Id = 2;
const STR: Id = 3;
const HTML: Id = 4;
const UNIT: Id = 5;
const MIXED: Id = 6;
const JSON: Id = 7;
const ANSWER: Id = 8;
const ID: Id = 9;
const UPLOAD: Id = 10;

/// `None` when the paths that lead here gave the variable different types.
type Env<'a> = BTreeMap<&'a str, Option<Id>>;

/// A module, and an expression in it.
pub(crate) type At = (usize, u32);

/// What the later stages need to know about types.
#[derive(Debug, Default)]
pub(crate) struct Facts<'a> {
    /// For each struct, the position of each field.
    pub fields: Vec<HashMap<&'a str, usize>>,
    /// The struct and the field position read by each `x.field`.
    pub read: HashMap<At, (usize, usize)>,
    /// Each `answer.status` and `answer.body`, and whether it is the latter.
    pub answered: HashMap<At, bool>,
    /// Each `+` that adds numbers.
    pub sums: HashSet<At>,
    /// The struct built by each literal and each `with`.
    pub built: HashMap<At, usize>,
    /// The column types of each typed query.
    pub columns: HashMap<At, Vec<String>>,
    /// The shape each `json`, `json.parse` and `json.read` passes to the runtime.
    pub shapes: HashMap<At, Shaped>,
    /// The type of the JSON that each route takes, by the position of the route.
    pub bodies: HashMap<usize, Shaped>,
    /// The arguments of each tool, by its position.
    pub arguments: HashMap<usize, Shaped>,
    /// Each `x.field` that reads the number of a record, if `x` came from the database.
    pub records: HashSet<At>,
    /// Each `json` that writes the number of a record if its value came from the database, and the
    /// name of a field that holds one.
    pub written: HashMap<At, &'a str>,
    /// Each `x[i]` whose `x` is a list.
    pub lists: HashSet<At>,
    /// The type inside each `[]`, `map()` and `none`, which nothing in it shows.
    pub inside: HashMap<At, Shape>,
    /// What each value in a SQL template is, by the template.
    pub bound: HashMap<At, Vec<Bound>>,
    /// The enum that each `match` takes apart, by the value.
    pub chosen: HashMap<At, usize>,
    /// Each hole of an HTML template that holds a list of pieces.
    pub pieces: HashSet<At>,
    /// Each HTML template in which a value can leave out its attribute, or stands in a `<meta>`.
    pub choices: HashSet<At>,
}

/// A type, as far as the prover knows what to do with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Shape {
    Int,
    Bool,
    Str,
    List(Rc<Shape>),
    Map(Rc<Shape>),
    Option(Rc<Shape>),
    Struct(usize),
    Enum(usize),
    Other,
}

/// What a type means in a module.
pub(crate) fn shape(scope: &Scope, module: usize, t: &TypeExpr) -> Shape {
    let inner = || Rc::new(t.arg.as_ref().map_or(Shape::Other, |a| shape(scope, module, a)));
    match t.name.as_str() {
        "Int" => Shape::Int,
        "Bool" => Shape::Bool,
        "Str" => Shape::Str,
        "List" => Shape::List(inner()),
        "Map" => Shape::Map(inner()),
        "Option" => Shape::Option(inner()),
        name => {
            let known = scope.known_structure(module, name).map(Shape::Struct);
            known.or_else(|| scope.known_enum(module, name).map(Shape::Enum)).unwrap_or(Shape::Other)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Bound {
    /// Nobody can guess it.
    Id,
    Number,
    Other,
}

/// Checks that wait until the whole body has been seen.
enum Later {
    /// Must have a text form.
    Text(&'static str, Id),
    /// Must be able to become a SQL parameter.
    Parameter(Id),
    /// The values of the SQL template with this number.
    Bound(u32, Vec<Id>),
    /// Must be something `int()` converts.
    Number(Id),
    /// Must have a length.
    Length(Id),
    /// Must have an order, as an item of a list that is sorted.
    Ordered(Id),
    /// Must be one plain value, because this function compares it.
    Single(&'static str, Id),
    Equal(Id, Id),
    /// Must be escaped text where it stands: markup is only understood between tags.
    Plain(Id),
    /// Can also be a list of Html, which stands for its items: the hole with this number.
    Pieces(u32, Id),
    /// The whole value of an attribute, in the template with this number. An Option can leave it out.
    Optional(u32, Id),
    /// The same for the attribute of this name, which is there or not.
    Flag(u32, Box<str>, Id),
    /// Must have a JSON form, for the expression with this number.
    Json(u32, Id),
    /// The same, or JSON that is written already.
    Answer(u32, Id),
    /// Must be something a request can send.
    Body(Id),
    /// The type inside the empty value of the expression with this number.
    Inside(u32, Id),
}

struct Types<'a, 'r> {
    scope: &'a Scope<'a>,
    /// The module being checked.
    module: usize,
    /// Field names and types of each struct, in order.
    structs: Vec<Vec<(&'a str, Id)>>,
    /// The types of what each variant of each enum holds.
    enums: Vec<Vec<Vec<Id>>>,
    /// The variables where each loop around this place begins again.
    loops: Vec<Env<'a>>,
    signatures: Vec<(Vec<Id>, Id)>,
    table: Vec<Ty>,
    later: Vec<(u32, Later)>,
    result: Id,
    /// Fields that a query fills with the number of a record: struct and position.
    numbers: BTreeSet<(usize, usize)>,
    /// The structs that each `json` writes.
    writes: Vec<(At, Vec<usize>)>,
    facts: Facts<'a>,
    report: &'r mut Report,
}

pub(crate) fn check<'a>(scope: &'a Scope<'a>, server: &Server, report: &mut Report) -> Facts<'a> {
    let mut t = Types {
        scope,
        module: 0,
        structs: Vec::new(),
        enums: Vec::new(),
        loops: Vec::new(),
        signatures: Vec::new(),
        table: PLAIN.to_vec(),
        later: Vec::new(),
        result: UNIT,
        numbers: BTreeSet::new(),
        writes: Vec::new(),
        facts: Facts::default(),
        report,
    };
    t.declare_structs();
    for (module, f) in &scope.functions {
        t.enter(*module);
        let params = f.params.iter().map(|p| t.written(&p.ty)).collect();
        let result = match &f.result {
            Some(r) if r.name == "Unit" && r.arg.is_none() => UNIT,
            Some(r) => t.written(r),
            None => UNIT,
        };
        if f.public {
            t.refuse_private(&f.name, f.params.iter().map(|p| &p.ty).chain(&f.result));
        }
        t.signatures.push((params, result));
    }
    server.routes.iter().enumerate().for_each(|(at, r)| t.route(at, r));
    server.tools.all.iter().enumerate().for_each(|(at, found)| t.tool(at, found));
    server.login.iter().for_each(|(l, line)| t.login(l, *line));
    server.jobs.iter().for_each(|(j, line)| t.job(j, *line));
    for (i, (module, s)) in scope.structs.iter().enumerate().filter(|(_, (_, s))| !s.keeps.is_empty()) {
        t.enter(*module);
        t.promises(i, s);
    }
    for (i, (module, f)) in scope.functions.iter().enumerate() {
        t.enter(*module);
        t.function(i, f);
    }
    t.numbered();
    t.facts
}

impl<'a> Types<'a, '_> {
    fn error(&mut self, line: u32, msg: impl Into<String>) -> Id {
        self.report.error(line, "B040", msg);
        ERROR
    }

    fn enter(&mut self, module: usize) {
        (self.module, self.report.module) = (module, module);
    }

    // ---- references to records

    /// Whether a value of this type, or the one in an Option, is a whole number.
    fn whole(&self, t: Id) -> bool {
        match self.kind(t) {
            Ty::Int => true,
            Ty::Option(inner) => self.kind(inner) == Ty::Int,
            _ => false,
        }
    }

    /// Collects where the numbers of records are read and written. A field holds one if a query fills
    /// it with one, or if its own name says so.
    fn numbered(&mut self) {
        let mut numbers = std::mem::take(&mut self.numbers);
        for (s, fields) in self.structs.iter().enumerate() {
            let named = |(_, (name, t)): &(usize, &(&str, Id))| names_record(name) && self.whole(*t);
            numbers.extend(fields.iter().enumerate().filter(named).map(|(at, _)| (s, at)));
        }
        let read = self.facts.read.iter().filter(|(_, field)| numbers.contains(field));
        self.facts.records = read.map(|(at, _)| *at).collect();
        for (at, structs) in &self.writes {
            let mut found = structs.iter().filter_map(|s| numbers.range((*s, 0)..=(*s, usize::MAX)).next());
            let field = found.next().and_then(|(s, at)| self.structs.get(*s)?.get(*at));
            if let Some((name, _)) = field {
                self.facts.written.insert(*at, name);
            }
        }
    }

    // ---- declarations

    fn declare_structs(&mut self) {
        let scope = self.scope;
        for (module, s) in &scope.structs {
            self.enter(*module);
            if s.public {
                self.refuse_private(&s.name, s.fields.iter().map(|f| &f.ty));
            }
            let mut at = HashMap::new();
            let mut fields = Vec::new();
            for f in &s.fields {
                if at.insert(f.name.as_str(), fields.len()).is_some() {
                    self.report.error(f.ty.line, "B005", format!("duplicate field '{}'", f.name));
                }
                fields.push((f.name.as_str(), self.written(&f.ty)));
            }
            self.structs.push(fields);
            self.facts.fields.push(at);
        }
        for (module, e) in &scope.enums {
            self.enter(*module);
            if e.public {
                self.refuse_private(&e.name, e.variants.iter().flat_map(|v| &v.values));
            }
            let held = e.variants.iter().map(|v| v.values.iter().map(|t| self.written(t)).collect());
            let held = held.collect();
            self.enums.push(held);
        }
        self.refuse_endless();
    }

    /// Other modules could receive a value of a private type but never name it.
    fn refuse_private<'t>(&mut self, name: &str, types: impl Iterator<Item = &'t TypeExpr>) {
        for mut t in types {
            while let Some(inner) = &t.arg {
                t = inner;
            }
            let public = match self.scope.named(self.module, &t.name) {
                Ok(Named::Struct(i)) => self.scope.structs.get(i).map(|(_, s)| s.public),
                Ok(Named::Enum(i)) => self.scope.enums.get(i).map(|(_, e)| e.public),
                Err(_) => None,
            };
            if public == Some(false) {
                self.error(t.line, format!("'{name}' is public, so its type '{}' must be 'pub' too", t.name));
            }
        }
    }

    /// A struct that holds itself directly could never be built. For an enum the rule is the same, so that
    /// both are read in one way. The enums are counted after the structs.
    fn refuse_endless(&mut self) {
        let structs = self.structs.len();
        let mut waiting = vec![0usize; structs + self.enums.len()];
        let mut holders = vec![Vec::new(); waiting.len()];
        let fields = self.structs.iter().map(|fields| fields.iter().map(|f| f.1).collect::<Vec<_>>());
        let values = self.enums.iter().map(|variants| variants.concat());
        for (i, held) in fields.chain(values).enumerate() {
            for t in held {
                let held = match self.kind(t) {
                    Ty::Struct(held) => held,
                    Ty::Enum(held) => structs + held,
                    _ => continue,
                };
                holders.get_mut(held).into_iter().for_each(|h: &mut Vec<usize>| h.push(i));
                waiting.get_mut(i).into_iter().for_each(|n| *n += 1);
            }
        }
        let mut ready: Vec<usize> = (0..waiting.len()).filter(|i| waiting.get(*i) == Some(&0)).collect();
        while let Some(i) = ready.pop() {
            for holder in holders.get(i).cloned().unwrap_or_default() {
                if let Some(n) = waiting.get_mut(holder) {
                    *n -= 1;
                    if *n == 0 {
                        ready.push(holder);
                    }
                }
            }
        }
        let scope = self.scope;
        let structs = scope.structs.iter().map(|(module, s)| (*module, s.line, &s.name));
        let all = structs.chain(scope.enums.iter().map(|(module, e)| (*module, e.line, &e.name)));
        for ((module, line, name), _) in all.zip(waiting).filter(|(_, n)| *n > 0) {
            self.enter(module);
            let msg = format!("no '{name}' could ever be built, because it would contain itself; use Option");
            self.report.error(line, "B040", msg);
        }
    }

    /// The type a source annotation names.
    fn written(&mut self, t: &TypeExpr) -> Id {
        let container: Option<fn(Id) -> Ty> = match t.name.as_str() {
            "List" => Some(Ty::List),
            "Map" => Some(Ty::Map),
            "Option" => Some(Ty::Option),
            _ => None,
        };
        match (container, &t.arg) {
            (Some(of), Some(arg)) => {
                let inner = self.written(arg);
                self.new_type(of(inner))
            }
            (Some(_), None) => {
                self.error(t.line, format!("'{0}' needs the type it holds, such as {0}[Int]", t.name))
            }
            (None, Some(_)) => {
                let own = advice::of_type(&t.name, std::iter::empty());
                self.error(t.line, format!("'{}' takes no type in brackets{own}", t.name))
            }
            (None, None) => match t.name.as_str() {
                "Int" => INT,
                "Bool" => BOOL,
                "Str" => STR,
                "Id" => ID,
                "Html" => HTML,
                "Json" => JSON,
                "Answer" => ANSWER,
                "Upload" => UPLOAD,
                "Unit" => self.error(t.line, "'Unit' can only be the result of a function"),
                name => match self.scope.named(self.module, name) {
                    Ok(Named::Struct(i)) => self.new_type(Ty::Struct(i)),
                    Ok(Named::Enum(i)) => self.new_type(Ty::Enum(i)),
                    Err(why) => self.error(t.line, why),
                },
            },
        }
    }

    /// The types of the parameters and the result of a function, unless one of them was reported.
    fn signature(&self, at: usize) -> Option<(Vec<Ty>, Ty)> {
        let (params, result) = self.signatures.get(at)?;
        let (params, result) = (params.iter().map(|p| self.kind(*p)).collect::<Vec<_>>(), self.kind(*result));
        (result != Ty::Error && !params.contains(&Ty::Error)).then_some((params, result))
    }

    /// Whether a result says something about a person with `Option[Str]`.
    fn maybe_str(&self, result: Ty) -> bool {
        matches!(result, Ty::Option(who) if matches!(self.kind(who), Ty::Str | Ty::Error))
    }

    /// A guard says who is signed in, and only then does its handler run, with that answer.
    fn route(&mut self, at: usize, found: &Found) {
        self.enter(0);
        let request = Ty::Struct(REQUEST);
        let access = found.route.access;
        let signed_in = access != Access::Public;
        let wanted: &[Ty] = if signed_in { &[request, Ty::Str] } else { &[request] };
        if let Some((mut params, result)) = self.signature(found.route.handler) {
            let upload = found.route.upload;
            let takes = !upload || self.is_files(params.pop());
            let takes = takes && (!found.json || (self.body_of(at, found) && params.pop().is_some()));
            if !takes || params != wanted || !matches!(result, Ty::Html | Ty::Json | Ty::Answer) {
                let who = if signed_in { ", user: Str" } else { "" };
                let last = match (upload, found.json) {
                    (true, _) => ", files: Map[Upload]",
                    (_, true) => ", body: SomeStruct",
                    _ => "",
                };
                let msg = format!(
                    "{} needs a handler 'fn(req: Request{who}{last}) -> Html', '-> Json' or '-> Answer'; {}",
                    found.shown(),
                    match result {
                        Ty::Str => "make a page from a text with html(\"...\")",
                        _ if found.json && !takes => {
                            "the last parameter is what the JSON has to be: a struct, a List or a Map"
                        }
                        _ if signed_in && params.len() == 1 => {
                            "the second parameter says who is signed in, and belongs into its queries"
                        }
                        _ => "this one has other parameters or another result",
                    }
                );
                self.error(found.line, msg);
            }
        }
        let answer = self.signature(found.route.handler).map(|(_, result)| result);
        if found.route.live != Live::No && matches!(answer, Some(Ty::Json)) {
            self.error(
                found.line,
                format!("{} is live, so it answers with a page: -> Html or -> Answer", found.shown()),
            );
        }
        if let Access::Guard(guard) = access {
            self.guard(guard, &found.shown(), found.line);
        }
    }

    /// Checks the function that says who is there, for a route or a tool.
    fn guard(&mut self, guard: usize, by: &str, line: u32) {
        if let Some((params, result)) = self.signature(guard) {
            if params != [Ty::Struct(REQUEST)] || !self.maybe_str(result) {
                let msg = format!(
                    "{by} needs a guard 'fn(req: Request) -> Option[Str]' that says who is signed in, or none"
                );
                self.error(line, msg);
            }
        }
    }

    /// Nobody waits for the answer of a job, and nobody gives it anything.
    fn job(&mut self, job: &Job, line: u32) {
        self.enter(0);
        if self
            .signature(job.handler)
            .is_some_and(|(params, result)| !params.is_empty() || result != Ty::Unit)
        {
            let msg =
                "a job needs a function without parameters and result, 'fn() { ... }'; what it finds out \
                       belongs into the database or the log";
            self.error(line, msg);
        }
    }

    fn login(&mut self, login: &Login, line: u32) {
        self.enter(0);
        let Keeper::Program(account) = login.keeper else {
            if let Some((params, result)) = self.signature(login.page) {
                // Which page it is comes first, for whoever wants to know.
                let said = params.strip_prefix(&[Ty::Enum(PAGES)]).unwrap_or(&params);
                if said != [Ty::Str, Ty::Html] || result != Ty::Html {
                    let msg = "a log-in with accounts needs a function 'fn(title: Str, form: Html) -> Html' that makes \
                               the page around each form of Doom, or 'fn(page: account.Page, title: Str, form: Html) \
                               -> Html' to know which page it is";
                    self.error(line, msg);
                }
            }
            return;
        };
        if let Some((params, result)) = self.signature(account) {
            if params != [Ty::Str] || !self.maybe_str(result) {
                let msg = "the log-in needs first a function 'fn(name: Str) -> Option[Str]' that gives the \
                           stored password hash of a person, or none";
                self.error(line, msg);
            }
        }
        if let Some((params, result)) = self.signature(login.page) {
            if params != [Ty::Html] || result != Ty::Html {
                let msg = "the log-in needs second a function 'fn(form: Html) -> Html' that makes the page \
                           around the form";
                self.error(line, msg);
            }
        }
    }

    // ---- inference
    //
    // A type is a chain: a container holds one other type and a struct is a name. Every walk stops
    // after `limits::NESTING` steps, the depth at which values stop too.

    fn new_type(&mut self, t: Ty) -> Id {
        self.table.push(t);
        self.table.len() - 1
    }

    fn unknown(&mut self) -> Id {
        self.new_type(Ty::Unknown(0))
    }

    fn resolve(&self, mut id: Id) -> (Id, Ty) {
        loop {
            match self.table.get(id) {
                Some(Ty::Same(next)) => id = *next,
                Some(t) => return (id, *t),
                None => return (ERROR, Ty::Error),
            }
        }
    }

    fn kind(&self, id: Id) -> Ty {
        self.resolve(id).1
    }

    /// The innermost type of a chain, or `None` if it is nested too deeply.
    fn innermost(&self, mut id: Id) -> Option<(Id, Ty)> {
        for _ in 0..=limits::NESTING {
            match self.resolve(id) {
                (_, Ty::List(t) | Ty::Map(t) | Ty::Option(t)) => id = t,
                found => return Some(found),
            }
        }
        None
    }

    fn set(&mut self, id: Id, t: Ty) {
        if let Some(slot) = self.table.get_mut(id) {
            *slot = t;
        }
    }

    /// Makes both types the same if they can be. Leaves them alone if not.
    fn unify(&mut self, mut a: Id, mut b: Id) -> bool {
        for _ in 0..=limits::NESTING {
            let ((x, s), (y, t)) = (self.resolve(a), self.resolve(b));
            if x == y {
                return true;
            }
            match (s, t) {
                (Ty::Error, _) | (_, Ty::Error) => return true,
                (Ty::Unknown(m), Ty::Unknown(n)) => {
                    let (from, to) = if m > n { (y, x) } else { (x, y) };
                    self.set(from, Ty::Same(to));
                    self.set(to, Ty::Unknown(m.max(n) + u32::from(m == n)));
                    return true;
                }
                (Ty::Unknown(_), _) | (_, Ty::Unknown(_)) => {
                    let (var, known) = if matches!(s, Ty::Unknown(_)) { (x, y) } else { (y, x) };
                    // A type that would hold itself, as in `l = push(l, l)`.
                    if self.innermost(known).is_none_or(|(end, _)| end == var) {
                        return false;
                    }
                    self.set(var, Ty::Same(known));
                    return true;
                }
                (Ty::List(p), Ty::List(q)) | (Ty::Map(p), Ty::Map(q)) | (Ty::Option(p), Ty::Option(q)) => {
                    (a, b) = (p, q);
                }
                _ => return s == t,
            }
        }
        false
    }

    /// A struct's name as the module being checked writes it.
    fn struct_name(&self, i: usize) -> String {
        match self.scope.structs.get(i) {
            Some((module, s)) if *module == self.module || i < self.scope.built_in => s.name.clone(),
            Some((module, s)) => format!("{}.{}", self.scope.spelled(self.module, *module), s.name),
            None => "?".into(),
        }
    }

    fn show(&self, mut id: Id) -> String {
        let named;
        let mut open = String::new();
        let mut depth = 0;
        let name = loop {
            let (outer, inner) = match self.kind(id) {
                Ty::List(t) => ("List[", t),
                Ty::Map(t) => ("Map[", t),
                Ty::Option(t) => ("Option[", t),
                Ty::Int => break "Int",
                Ty::Bool => break "Bool",
                Ty::Str => break "Str",
                Ty::Id => break "Id",
                Ty::Html => break "Html",
                Ty::Json => break "Json",
                Ty::Answer => break "Answer",
                Ty::Upload => break "Upload",
                Ty::Unit => break "Unit",
                Ty::Mixed => break "mixed",
                Ty::Struct(i) => {
                    named = self.struct_name(i);
                    break named.as_str();
                }
                Ty::Enum(i) => {
                    named = self.enum_name(i);
                    break named.as_str();
                }
                Ty::Unknown(_) | Ty::Same(_) | Ty::Error => break "?",
            };
            if depth == 8 {
                break "...";
            }
            depth += 1;
            open.push_str(outer);
            id = inner;
        };
        format!("{open}{name}{}", "]".repeat(depth))
    }

    fn container(&mut self, of: fn(Id) -> Ty, inner: Id, line: u32) -> Id {
        let id = self.new_type(of(inner));
        if self.innermost(id).is_none() {
            return self.error(line, "this type is nested too deeply");
        }
        id
    }

    /// How to make the wanted type out of the one that is there, if that is known.
    fn convert(&self, found: Id, wanted: Id) -> &'static str {
        match (self.kind(found), self.kind(wanted)) {
            (Ty::Option(_), Ty::Option(_)) => "",
            (Ty::Option(_), _) => TAKE_OUT,
            (Ty::Str, Ty::Int) => {
                "; read it with int(x), which stops if it is no number, or with text.decimal(x, 0), which gives an Option"
            }
            (Ty::Int | Ty::Bool | Ty::Id, Ty::Str) => "; write str(x), or \"{x}\"",
            (Ty::Str, Ty::Id) => "; id.parse(x) gives an Option[Id]",
            (Ty::Str, Ty::Html) => "; write html(\"<p>{x}</p>\")",
            (Ty::Html | Ty::Json, Ty::Answer) => "; write page(x)",
            (Ty::Int, Ty::Bool) => "; compare it, as in x > 0",
            (Ty::Str, Ty::Bool) => "; compare it, as in x != \"\"",
            (_, Ty::Option(_)) => "; write some(x)",
            _ => "",
        }
    }

    fn want(&mut self, found: Id, wanted: Id, what: &str, line: u32) -> bool {
        let fits = self.unify(found, wanted);
        if !fits {
            let own = self.convert(found, wanted);
            let msg = format!("{what} needs {}, found {}{own}", self.show(wanted), self.show(found));
            self.error(line, msg);
        }
        fits
    }

    fn check_later(&mut self) {
        // Values of no known type that are the whole value of an attribute.
        let mut mixed = Vec::new();
        for (line, check) in std::mem::take(&mut self.later) {
            match check {
                Later::Text(what, t) => self.shows(what, t, line),
                Later::Parameter(t) => {
                    if !matches!(
                        self.kind(t),
                        Ty::Int | Ty::Bool | Ty::Str | Ty::Id | Ty::Html | Ty::Json | Ty::Mixed | Ty::Error
                    ) {
                        let advice = self.advice(t);
                        let msg =
                            format!("a SQL value is Str, Id, Int or Bool, found {}{advice}", self.show(t));
                        self.error(line, msg);
                    }
                }
                Later::Bound(at, values) => {
                    let bound = |t: &Id| match self.kind(*t) {
                        Ty::Id => Bound::Id,
                        Ty::Int => Bound::Number,
                        _ => Bound::Other,
                    };
                    let bound = values.iter().map(bound).collect();
                    self.facts.bound.insert((self.module, at), bound);
                }
                Later::Number(t) => {
                    if !matches!(self.kind(t), Ty::Int | Ty::Str | Ty::Mixed | Ty::Error) {
                        self.error(line, format!("int() needs Str or Int, found {}", self.show(t)));
                    }
                }
                Later::Length(t) => {
                    if !matches!(
                        self.kind(t),
                        Ty::Str | Ty::Html | Ty::Json | Ty::List(_) | Ty::Map(_) | Ty::Mixed | Ty::Error
                    ) {
                        self.error(line, format!("len() needs Str, List or Map, found {}", self.show(t)));
                    }
                }
                Later::Ordered(t) => {
                    // Nothing was ever put into the list if the type is not known.
                    if !matches!(self.kind(t), Ty::Int | Ty::Str | Ty::Unknown(_) | Ty::Error) {
                        let msg =
                            format!("list.sort() needs List[Int] or List[Str], found List[{}]", self.show(t));
                        self.error(line, msg);
                    }
                }
                Later::Single(what, t) => {
                    let single = match self.kind(t) {
                        // The type is not known if nothing was ever put into the list.
                        Ty::Int | Ty::Bool | Ty::Str | Ty::Id | Ty::Unknown(_) | Ty::Error => true,
                        Ty::Enum(e) => self.enums.get(e).is_some_and(|all| all.iter().all(Vec::is_empty)),
                        _ => false,
                    };
                    if !single {
                        let msg = format!(
                            "{what} an Int, Bool, Str or Id, or an enum whose variants hold nothing, found {}",
                            self.show(t)
                        );
                        self.error(line, msg);
                    }
                }
                Later::Plain(t) => self.no_markup(t, line),
                Later::Optional(template, t) => {
                    self.no_markup(t, line);
                    match self.kind(t) {
                        Ty::Option(inner) if matches!(self.kind(inner), Ty::Unknown(_)) => {}
                        // A list would be written with its brackets.
                        Ty::Option(inner) if matches!(self.kind(inner), Ty::List(_)) => {
                            let msg = format!("an attribute has one value or none, found {}", self.show(t));
                            self.error(line, msg);
                        }
                        Ty::Option(inner) => {
                            if self.kind(inner) == Ty::Mixed {
                                mixed.push((template, line));
                            }
                            self.shows("an attribute", inner, line);
                        }
                        // Beside an attribute that can be left out, the runtime takes a list for an Option.
                        Ty::List(inner) if !matches!(self.innermost(t), Some((_, Ty::Html))) => {
                            let join =
                                if self.kind(inner) == Ty::Str { "; write text.join(x, \" \")" } else { "" };
                            let msg =
                                format!("an attribute has one value or none, found {}{join}", self.show(t));
                            self.error(line, msg);
                        }
                        other => {
                            if other == Ty::Mixed {
                                mixed.push((template, line));
                            }
                            self.shows("an interpolation", t, line);
                            continue;
                        }
                    }
                    self.facts.choices.insert((self.module, template));
                }
                Later::Flag(template, name, t) => {
                    if !matches!(self.kind(t), Ty::Bool | Ty::Error) {
                        let msg = format!(
                            "'{name}' says something by being there, so its value is a Bool, found {}{}",
                            self.show(t),
                            self.convert(t, BOOL)
                        );
                        self.error(line, msg);
                    }
                    self.facts.choices.insert((self.module, template));
                }
                Later::Pieces(hole, t) => {
                    if let Ty::List(inner) = self.kind(t) {
                        if self.kind(inner) == Ty::Html {
                            self.facts.pieces.insert((self.module, hole));
                        } else if matches!(self.innermost(inner), Some((_, Ty::Html))) {
                            let msg = format!("html() joins a List[Html], found {}", self.show(t));
                            self.error(line, msg);
                        }
                    }
                }
                Later::Inside(at, t) => {
                    let inner = match self.kind(t) {
                        Ty::List(t) | Ty::Map(t) | Ty::Option(t) => self.outline(t, 0),
                        _ => Shape::Other,
                    };
                    self.facts.inside.insert((self.module, at), inner);
                }
                Later::Json(at, t) => {
                    // Whoever writes JSON twice by mistake gets a text in quotes, or data that nobody expects.
                    let twice = matches!(self.innermost(t), Some((_, Ty::Json)));
                    let shaped = if twice {
                        Err("Json is written already; as a part of something else it is the field of a struct"
                            .into())
                    } else {
                        self.shaped(t)
                    };
                    self.shape("json()", at, shaped, line);
                }
                Later::Answer(at, t) => self.shape("json.answer()", at, self.shaped(t), line),
                Later::Body(t) => {
                    let form = matches!(self.kind(t), Ty::Map(v) if self.unify(v, STR));
                    if !form && !matches!(self.kind(t), Ty::Str | Ty::Json | Ty::Error) {
                        let msg = format!(
                            "a request sends Str, Json or a form as Map[Str], found {}",
                            self.show(t)
                        );
                        self.error(line, msg);
                    }
                }
                Later::Equal(a, b) => {
                    let same = self.unify(a, b) && !matches!(self.innermost(a), None | Some((_, Ty::Unit)));
                    let same = same && !self.holds_upload(a);
                    if !same && (self.text(a).is_err() || self.text(b).is_err()) {
                        let msg = format!("{} cannot be compared with {}", self.show(a), self.show(b));
                        self.error(line, msg);
                    }
                }
            }
        }
        for (template, line) in mixed {
            if self.facts.choices.contains(&(self.module, template)) {
                // It could be a list, which the runtime would take for an Option.
                let msg = "the type of this value is not known, and beside an attribute that can be left out it has to be; give str(x) a name with 'let' first";
                self.error(line, msg);
            }
        }
    }

    fn shows(&mut self, what: &str, t: Id, line: u32) {
        if let Err(why) = self.text(t) {
            self.error(line, format!("{what} needs a value with a text form; {why}"));
        }
    }

    fn no_markup(&mut self, t: Id, line: u32) {
        if matches!(self.innermost(t), Some((_, Ty::Html))) {
            self.error(line, "Html fits only between tags; an attribute or a title needs a Str");
        }
    }

    fn outline(&self, t: Id, depth: u32) -> Shape {
        let inner = |t| Rc::new(self.outline(t, depth + 1));
        match self.kind(t) {
            _ if depth > 8 => Shape::Other,
            Ty::Int => Shape::Int,
            Ty::Bool => Shape::Bool,
            Ty::Str => Shape::Str,
            Ty::List(t) => Shape::List(inner(t)),
            Ty::Map(t) => Shape::Map(inner(t)),
            Ty::Option(t) => Shape::Option(inner(t)),
            Ty::Struct(s) => Shape::Struct(s),
            Ty::Enum(e) => Shape::Enum(e),
            _ => Shape::Other,
        }
    }

    /// Records the shape of a type that crosses into or out of JSON.
    fn shape(&mut self, what: &str, at: u32, shaped: Result<Shaped, String>, line: u32) {
        match shaped {
            Ok(shaped) => {
                self.writes.push(((self.module, at), shaped.structs.clone()));
                self.facts.shapes.insert((self.module, at), shaped);
            }
            Err(why) => drop(self.error(line, format!("{what}: {why}"))),
        }
    }

    /// A type as [`doom_code::shape`] writes it.
    fn json(&self, t: Id, met: &mut Vec<usize>) -> Result<String, String> {
        let mut id = t;
        let mut open = String::new();
        let mut optional = false;
        for depth in 0..=limits::NESTING as usize {
            let (outer, inner) = match self.kind(id) {
                Ty::List(t) => ("List[", t),
                Ty::Map(t) => ("Map[", t),
                Ty::Option(_) if optional => {
                    return Err("null could mean two things in an Option of an Option".into());
                }
                Ty::Option(t) => ("Option[", t),
                found => {
                    let name = match found {
                        Ty::Int | Ty::Error => "Int".into(),
                        // Nothing was ever put into it, so any type will do.
                        Ty::Unknown(_) if depth > 0 => "Int".into(),
                        Ty::Bool => "Bool".into(),
                        Ty::Str => "Str".into(),
                        Ty::Id => "Id".into(),
                        Ty::Json => "Json".into(),
                        Ty::Struct(s) => {
                            let at = met.iter().position(|m| *m == s).unwrap_or(met.len());
                            if at == met.len() {
                                met.push(s);
                            }
                            (at + 1).to_string()
                        }
                        Ty::Unknown(_) => return Err("the type of this one is not known".into()),
                        _ => return Err(format!("{} has no JSON form{}", self.show(id), self.advice(id))),
                    };
                    return Ok(format!("{open}{name}{}", "]".repeat(depth)));
                }
            };
            optional = outer == "Option[";
            open.push_str(outer);
            id = inner;
        }
        Err("this type is nested too deeply".into())
    }

    /// Whether values of this type have a text form: scalars, and lists of them.
    fn text(&self, t: Id) -> Result<(), String> {
        let mut id = t;
        for step in 0..=limits::NESTING {
            match self.kind(id) {
                Ty::Int | Ty::Bool | Ty::Str | Ty::Id | Ty::Html | Ty::Json | Ty::Mixed | Ty::Error => {
                    return Ok(())
                }
                Ty::List(inner) => id = inner,
                // A list nothing was ever put into.
                Ty::Unknown(_) if step > 0 => return Ok(()),
                Ty::Unknown(_) => return Err("the type of this one is not known".into()),
                _ => break,
            }
        }
        Err(format!("{} has none{}", self.show(t), self.advice(t)))
    }

    // ---- statements

    fn function(&mut self, index: usize, f: &'a Function) {
        let Some((params, result)) = self.signatures.get(index).cloned() else { return };
        let mut env: Env =
            f.params.iter().map(|p| p.name.as_str()).zip(params.into_iter().map(Some)).collect();
        for c in &f.contracts {
            let mut env = env.clone();
            if c.ensures && !matches!(self.kind(result), Ty::Unit) {
                env.insert(contracts::RESULT, Some(result));
            }
            self.condition(&c.cond, &mut env);
        }
        self.result = result;
        let ends = self.block(&f.body, &mut env);
        if !ends && !matches!(self.kind(result), Ty::Unit | Ty::Error) {
            let msg = format!(
                "'{}' can end without returning {}; every way through it ends with 'return ...', also the last line",
                f.name,
                self.show(result)
            );
            self.error(f.line, msg);
        }
        self.check_later();
    }

    /// What a struct keeps speaks of its fields.
    fn promises(&mut self, at: usize, s: &'a Struct) {
        let fields = self.structs.get(at).into_iter().flatten();
        let env: Env = fields.map(|(name, t)| (*name, Some(*t))).collect();
        for c in &s.keeps {
            self.condition(&c.cond, &mut env.clone());
        }
        self.check_later();
    }

    /// Whether every path through the statements leaves them by `return`, `break` or `continue`.
    fn block(&mut self, stmts: &'a [Stmt], env: &mut Env<'a>) -> bool {
        let mut ends = false;
        for s in stmts {
            ends |= self.stmt(s, env);
        }
        ends
    }

    fn stmt(&mut self, s: &'a Stmt, env: &mut Env<'a>) -> bool {
        match &s.kind {
            StmtKind::Let(name, e) => {
                let t = self.expr(e, env);
                env.insert(name, Some(t));
            }
            StmtKind::Assign(name, e) => {
                let t = self.expr(e, env);
                if env.contains_key(name.as_str()) {
                    let old = self.variable(name, s.line, env);
                    if !self.unify(old, t) {
                        let own = self.convert(t, old);
                        let msg = format!("'{name}' is {}, not {}{own}", self.show(old), self.show(t));
                        self.error(s.line, msg);
                    }
                }
            }
            StmtKind::Return(e) => {
                let t = e.as_ref().map_or(UNIT, |e| self.expr(e, env));
                let result = self.result;
                if !self.unify(t, result) {
                    let own = self.convert(t, result);
                    let msg =
                        format!("this function returns {}, not {}{own}", self.show(result), self.show(t));
                    self.error(s.line, msg);
                }
                return true;
            }
            StmtKind::Expr(e) => {
                let t = self.expr(e, env);
                if self.kind(t) == Ty::Bool {
                    let msg = "this answers yes or no and nobody reads the answer; test it with 'if'";
                    self.report.error(s.line, "B041", msg);
                }
            }
            StmtKind::If(cond, then, other) => {
                self.condition(cond, env);
                let mut second = env.clone();
                let ends = (self.block(then, env), self.block(other, &mut second));
                return self.join(env, second, ends);
            }
            StmtKind::Match(value, (name, some), none) => {
                let inner = self.optional(value, env);
                let mut second = env.clone();
                let old = env.insert(name, Some(inner));
                let ends = self.block(some, env);
                restore(env, name, old);
                let ends = (ends, self.block(none, &mut second));
                return self.join(env, second, ends);
            }
            StmtKind::LetElse(name, value, other) => {
                let inner = self.opened(value, "'let ... else'", env);
                if !self.block(other, &mut env.clone()) {
                    let msg = format!(
                        "after this 'else' the variable '{name}' would have no value, so the block has to end \
                         with 'return', 'break' or 'continue' on every path; 'option ?? value' gives another value"
                    );
                    self.error(s.line, msg);
                }
                env.insert(name, Some(inner));
            }
            StmtKind::Choose(value, arms) => {
                let of = self.chosen(value, arms, env);
                let start = env.clone();
                let mut ends = true;
                for arm in arms {
                    let mut own = start.clone();
                    let left = self.arm(of, arm, &mut own, |t, env| t.block(&arm.body, env));
                    // `env` is what the arms before this one left behind, if one of them goes on.
                    ends = self.join(env, own, (ends, left));
                }
                return ends;
            }
            StmtKind::Break | StmtKind::Continue => {
                // Both go to a place where the variables have to be as they were before the loop.
                if let Some(mut start) = self.loops.pop() {
                    self.repeat(&mut start, env.clone(), s.line);
                    self.loops.push(start);
                }
                return true;
            }
            StmtKind::Check(cond) => self.condition(cond, env),
            StmtKind::While(l) => {
                for c in &l.invariants {
                    self.condition(&c.cond, env);
                }
                self.condition(&l.cond, env);
                if let Some(c) = &l.decreases {
                    let t = self.expr(&c.cond, env);
                    self.want(t, INT, "'decreases'", c.line);
                }
                let after = env.clone();
                self.body(&l.body, env, after, s.line, |_| {});
            }
            StmtKind::For(f) => self.iterate(f, s.line, env),
        }
        false
    }

    /// The body of a loop, which begins with `after`. `clean` removes the names that only it has.
    fn body(
        &mut self,
        body: &'a [Stmt],
        env: &mut Env<'a>,
        mut after: Env<'a>,
        line: u32,
        clean: impl FnOnce(&mut Env<'a>),
    ) {
        self.loops.push(std::mem::take(env));
        self.block(body, &mut after);
        clean(&mut after);
        *env = self.loops.pop().unwrap_or_default();
        self.repeat(env, after, line);
    }

    fn condition(&mut self, cond: &'a Expr, env: &mut Env<'a>) {
        let t = self.expr(cond, env);
        self.want(t, BOOL, "a condition", cond.line);
    }

    fn iterate(&mut self, f: &'a For, line: u32, env: &mut Env<'a>) {
        let item = self.visited(&f.over, f.key.is_some(), line, env);
        if !f.invariants.is_empty() {
            let mut env = env.clone();
            if contracts::counts(&f.invariants) && env.insert(contracts::DONE, Some(INT)).is_some() {
                let msg = "in an 'invariant' of a 'for', 'done' is the number of rounds that are over; pick \
                           another name for the variable";
                self.report.error(line, "B005", msg);
            }
            for c in &f.invariants {
                self.condition(&c.cond, &mut env);
            }
        }
        let mut after = env.clone();
        let old_key = f.key.as_ref().map(|k| (k, after.insert(k, Some(STR))));
        let old_item = after.insert(&f.item, Some(item));
        self.body(&f.body, env, after, line, |after| {
            restore(after, &f.item, old_item);
            if let Some((key, old)) = old_key {
                restore(after, key, old);
            }
        });
    }

    /// The type of the items that `for` finds in `over`.
    fn visited(&mut self, over: &'a Expr, keys: bool, line: u32, env: &mut Env<'a>) -> Id {
        let over = self.expr(over, env);
        let item = self.unknown();
        let (wanted, form) =
            if keys { (Ty::Map(item), "'for key, value in'") } else { (Ty::List(item), "'for item in'") };
        let wanted = self.new_type(wanted);
        if self.want(over, wanted, form, line) {
            item
        } else {
            ERROR
        }
    }

    /// Merges the state at the end of two branches into `env`, the state of the first.
    fn join(&mut self, env: &mut Env<'a>, second: Env<'a>, ends: (bool, bool)) -> bool {
        if ends.0 {
            *env = second;
        } else if !ends.1 {
            crate::meet(env, &second, |a, b| match (a, b) {
                (Some(a), Some(b)) if self.unify(a, b) => Some(a),
                _ => None,
            });
        }
        ends.0 && ends.1
    }

    /// A loop body may run again, so it must leave every variable with the type it had.
    fn repeat(&mut self, env: &mut Env<'a>, after: Env<'a>, line: u32) {
        for (name, before) in env.iter_mut() {
            let after = after.get(name).copied().flatten();
            match (*before, after) {
                (Some(a), Some(b)) if self.unify(a, b) => {}
                (None, _) => {}
                (Some(a), b) => {
                    let now = b.map_or("different types".into(), |b| self.show(b));
                    let msg = format!("'{name}' is {} before this loop and {now} after it", self.show(a));
                    self.error(line, msg);
                    *before = Some(ERROR);
                }
            }
        }
    }

    // ---- expressions

    /// Undefined variables are reported with the labels.
    fn variable(&mut self, name: &str, line: u32, env: &Env<'a>) -> Id {
        match env.get(name) {
            None => ERROR,
            Some(Some(t)) => *t,
            Some(None) => {
                self.error(line, format!("the type of '{name}' depends on the path that leads here"))
            }
        }
    }

    fn all(&mut self, items: &'a [Expr], env: &mut Env<'a>) -> Vec<Id> {
        items.iter().map(|e| self.expr(e, env)).collect()
    }

    /// Checks each value in a template, and gives their types.
    fn holes(&mut self, t: &'a StrLit, env: &mut Env<'a>, check: fn(Id) -> Later) -> Vec<Id> {
        let one = |hole: &'a Expr| {
            let t = self.expr(hole, env);
            self.later.push((hole.line, check(t)));
            t
        };
        t.holes.iter().map(one).collect()
    }

    // Small functions for the larger forms keep the stack used by nested expressions small.
    fn expr(&mut self, e: &'a Expr, env: &mut Env<'a>) -> Id {
        match &e.kind {
            ExprKind::Int(_) => INT,
            ExprKind::Bool(_) => BOOL,
            ExprKind::Str(t) => {
                self.holes(t, env, |t| Later::Text("an interpolation", t));
                STR
            }
            ExprKind::Var(name) => self.variable(name, e.line, env),
            ExprKind::List(items) => {
                let list = self.list(items, e.line, env);
                if items.is_empty() {
                    self.later.push((e.line, Later::Inside(e.id, list)));
                }
                list
            }
            ExprKind::Unary(op, a) => {
                let t = self.expr(a, env);
                let (wanted, what) = match op {
                    UnOp::Neg => (INT, "'-'"),
                    UnOp::Not => (BOOL, "'!'"),
                };
                self.want(t, wanted, what, e.line);
                wanted
            }
            ExprKind::Binary(op, a, b) => {
                let (s, t) = (self.expr(a, env), self.expr(b, env));
                let result = self.binary(*op, s, t, e.line);
                if *op == BinOp::Add && self.kind(result) == Ty::Int {
                    self.facts.sums.insert((self.module, e.id));
                }
                result
            }
            ExprKind::Index(a, b) => {
                let (of, at) = (self.expr(a, env), self.expr(b, env));
                if matches!(self.kind(of), Ty::List(_)) {
                    self.facts.lists.insert((self.module, e.id));
                }
                self.index(of, at, e.line)
            }
            ExprKind::Call(name, args) if name == Builtin::JsonBuild.source_name() => {
                for t in self.all(args, env) {
                    self.later.push((e.line, Later::Json(e.id, t)));
                }
                JSON
            }
            ExprKind::Call(name, args) if name == Builtin::JsonAnswer.name() => {
                let types = self.all(args, env);
                if let [_, value] = types.as_slice() {
                    self.later.push((e.line, Later::Answer(e.id, *value)));
                }
                self.json_answer(&types, e.line)
            }
            ExprKind::Call(name, args) => {
                let result = self.call(name, args, e.line, env);
                if name == Builtin::Map.source_name() {
                    self.later.push((e.line, Later::Inside(e.id, result)));
                }
                result
            }
            ExprKind::Query(row, args) => self.query(e, row, args, env),
            ExprKind::Parse(ty, args) => {
                for t in self.all(args, env) {
                    self.want(t, STR, "json.parse[...]", e.line);
                }
                let result = self.written(ty);
                self.shape("json.parse[...]", e.id, self.read(result), e.line);
                result
            }
            ExprKind::Read(ty, args) => {
                for t in self.all(args, env) {
                    self.want(t, STR, "json.read[...]", e.line);
                }
                let result = self.written(ty);
                self.shape("json.read[...]", e.id, self.read(result), e.line);
                self.container(Ty::Option, result, e.line)
            }
            ExprKind::Schema(ty, args) => {
                self.all(args, env);
                self.schema(ty, e.id, e.line)
            }
            ExprKind::None => {
                let inner = self.unknown();
                let none = self.new_type(Ty::Option(inner));
                self.later.push((e.line, Later::Inside(e.id, none)));
                none
            }
            ExprKind::Some(a) => {
                let inner = self.expr(a, env);
                self.container(Ty::Option, inner, e.line)
            }
            ExprKind::Struct(name, fields) => self.literal(e, name, fields, env),
            ExprKind::Field(base, name) => {
                let t = self.expr(base, env);
                self.field(e, t, name)
            }
            ExprKind::With(base, fields) => self.with(e, base, fields, env),
            ExprKind::Match(value, name, some, none) => {
                self.match_value(e.line, value, name, some, none, env)
            }
            ExprKind::If(cond, a, b) => {
                self.condition(cond, env);
                let values = [self.expr(a, env), self.expr(b, env)];
                self.same(&values, "the values of this 'if'", e.line)
            }
            ExprKind::Choose(value, arms) => self.choose(value, arms, e.line, env),
            ExprKind::Each(each) => self.each(each, e.line, env),
            ExprKind::Variant(of, at, values) => self.variant(*of, *at, values, env),
            ExprKind::VariantName(of, value) => {
                let t = self.expr(value, env);
                let wanted = self.new_type(Ty::Enum(*of));
                self.want(t, wanted, "'name'", e.line);
                STR
            }
            ExprKind::VariantParse(of, text) => {
                let t = self.expr(text, env);
                self.want(t, STR, "'parse'", e.line);
                let inner = self.new_type(Ty::Enum(*of));
                self.new_type(Ty::Option(inner))
            }
            ExprKind::AllAny(each) => self.all_any(each, e.line, env),
        }
    }

    fn list(&mut self, items: &'a [Expr], line: u32, env: &mut Env<'a>) -> Id {
        let types = self.all(items, env);
        let item = self.unknown();
        if types.iter().all(|t| self.unify(item, *t)) {
            return self.container(Ty::List, item, line);
        }
        for t in types {
            self.later.push((line, Later::Text("each item of a list with items of different types", t)));
        }
        self.new_type(Ty::List(MIXED))
    }

    fn binary(&mut self, op: BinOp, a: Id, b: Id, line: u32) -> Id {
        let what = match op {
            BinOp::Or => "'||'",
            BinOp::And => "'&&'",
            BinOp::Eq | BinOp::Ne => {
                self.unify(a, b);
                self.later.push((line, Later::Equal(a, b)));
                return BOOL;
            }
            BinOp::Lt => "'<'",
            BinOp::Le => "'<='",
            BinOp::Gt => "'>'",
            BinOp::Ge => "'>='",
            BinOp::Add => return self.add(a, b, line),
            BinOp::Sub => "'-'",
            BinOp::Mul => "'*'",
            BinOp::Div => "'/'",
            BinOp::Mod => "'%'",
        };
        let logic = matches!(op, BinOp::Or | BinOp::And);
        let operand = if logic { BOOL } else { INT };
        self.want(a, operand, what, line);
        self.want(b, operand, what, line);
        match op {
            BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => INT,
            _ => BOOL,
        }
    }

    fn add(&mut self, a: Id, b: Id, line: u32) -> Id {
        let operand = match (self.kind(a), self.kind(b)) {
            (Ty::Error, _) | (_, Ty::Error) => return ERROR,
            (Ty::Int, Ty::Int | Ty::Unknown(_)) | (Ty::Unknown(_), Ty::Int) => INT,
            (Ty::Str, Ty::Str | Ty::Unknown(_)) | (Ty::Unknown(_), Ty::Str) => STR,
            (Ty::Html, Ty::Str | Ty::Html) | (Ty::Str, Ty::Html) => {
                return self
                    .error(line, "'+' does not join Html; put the parts in one html(\"...\") template")
            }
            _ => {
                let own = match (self.kind(a), self.kind(b)) {
                    (Ty::Option(_), _) | (_, Ty::Option(_)) => TAKE_OUT,
                    (Ty::Str, _) | (_, Ty::Str) => {
                        "; join texts with \"... {x}\", or add numbers with int(x) + 1"
                    }
                    (Ty::List(_), _) => "; add an item with push(xs, x)",
                    _ => "",
                };
                let msg =
                    format!("'+' needs two Int or two Str, found {} and {}{own}", self.show(a), self.show(b));
                return self.error(line, msg);
            }
        };
        self.unify(a, operand);
        self.unify(b, operand);
        operand
    }

    fn index(&mut self, of: Id, at: Id, line: u32) -> Id {
        match self.kind(of) {
            Ty::List(item) => {
                if self.kind(item) == Ty::Mixed && self.kind(at) == Ty::Str {
                    return self.error(line, UNTYPED);
                }
                self.want(at, INT, "the index of a list", line);
                item
            }
            Ty::Map(item) => {
                self.want(at, STR, "the key of a map", line);
                self.container(Ty::Option, item, line)
            }
            Ty::Error => ERROR,
            Ty::Mixed => {
                self.error(line, "the type of this value is not known; use a typed query or a struct")
            }
            _ => {
                let own = match self.kind(of) {
                    Ty::Str => "; take a part of a text with text.slice(s, from, to)",
                    Ty::Struct(_) => "; read a field with x.name",
                    Ty::Option(_) => TAKE_OUT,
                    _ => "",
                };
                let msg = format!("only List and Map can be indexed, found {}{own}", self.show(of));
                self.error(line, msg)
            }
        }
    }

    /// The struct a type names, reporting `what` needs one if it does not.
    fn struct_of(&mut self, t: Id, what: &str, line: u32) -> Option<usize> {
        match self.kind(t) {
            Ty::Struct(i) => return Some(i),
            Ty::Error => {}
            Ty::List(item) if self.kind(item) == Ty::Mixed => drop(self.error(line, UNTYPED)),
            other => {
                let own = match other {
                    Ty::Map(_) => "; read an entry with x[\"name\"], which gives an Option".into(),
                    Ty::List(_) => {
                        "; take one item with x[0], or go through them with for item in x { }".into()
                    }
                    _ => self.advice(t),
                };
                let msg = format!("{what} needs a struct, found {}{own}", self.show(t));
                self.error(line, msg);
            }
        }
        None
    }

    fn field_type(&mut self, of: usize, name: &str, line: u32) -> Option<(usize, Id)> {
        let at = self.facts.fields.get(of).and_then(|f| f.get(name)).copied();
        let found = at.and_then(|at| Some((at, self.structs.get(of)?.get(at)?.1)));
        if found.is_none() {
            let owner = self.struct_name(of);
            let all = self.structs.get(of).into_iter().flatten().map(|f| f.0).collect::<Vec<_>>().join(", ");
            self.error(line, format!("'{owner}' has no field '{name}'; it has {all}"));
        }
        found
    }

    fn field(&mut self, e: &Expr, base: Id, name: &str) -> Id {
        if self.kind(base) == Ty::Answer {
            return self.answered(e, name);
        }
        let Some(of) = self.struct_of(base, &format!("'.{name}'"), e.line) else { return ERROR };
        let Some((at, t)) = self.field_type(of, name, e.line) else { return ERROR };
        self.facts.read.insert((self.module, e.id), (of, at));
        t
    }

    /// What a test may read of an answer. A handler has no use for it: it makes the answer last.
    fn answered(&mut self, e: &Expr, name: &str) -> Id {
        if !self.scope.modules.get(self.module).is_some_and(|m| m.name.ends_with("_test")) {
            let msg = "only a test can look into an Answer, in a file named *_test.doom; decide what to answer before \
                       you make it";
            return self.error(e.line, msg);
        }
        let body = match name {
            "status" => false,
            "body" => true,
            _ => {
                return self
                    .error(e.line, format!("'Answer' has no field '{name}'; a test reads status and body"))
            }
        };
        self.facts.answered.insert((self.module, e.id), body);
        if body {
            STR
        } else {
            INT
        }
    }

    /// Checks `name: value, ...` against the struct and returns the names given.
    fn values(&mut self, of: usize, fields: &'a [(String, Expr)], env: &mut Env<'a>) -> BTreeSet<&'a str> {
        let mut given = BTreeSet::new();
        for (name, value) in fields {
            let t = self.expr(value, env);
            if !given.insert(name.as_str()) {
                self.error(value.line, format!("field '{name}' is given twice"));
            }
            if let Some((_, wanted)) = self.field_type(of, name, value.line) {
                self.want(t, wanted, &format!("field '{name}'"), value.line);
            }
        }
        given
    }

    fn literal(&mut self, e: &'a Expr, name: &'a str, fields: &'a [(String, Expr)], env: &mut Env<'a>) -> Id {
        let of = match self.scope.structure(self.module, name) {
            Ok(of) => of,
            Err(why) => {
                fields.iter().for_each(|(_, value)| {
                    self.expr(value, env);
                });
                return self.error(e.line, why);
            }
        };
        let given = self.values(of, fields, env);
        let all = self.structs.get(of).into_iter().flatten();
        let missing: Vec<&str> = all.map(|f| f.0).filter(|f| !given.contains(f)).collect();
        if !missing.is_empty() {
            self.error(e.line, format!("'{name}' is missing {}", missing.join(", ")));
        }
        self.facts.built.insert((self.module, e.id), of);
        self.new_type(Ty::Struct(of))
    }

    fn with(&mut self, e: &'a Expr, base: &'a Expr, fields: &'a [(String, Expr)], env: &mut Env<'a>) -> Id {
        let t = self.expr(base, env);
        let Some(of) = self.struct_of(t, "'with'", e.line) else {
            fields.iter().for_each(|(_, value)| {
                self.expr(value, env);
            });
            return ERROR;
        };
        self.values(of, fields, env);
        self.facts.built.insert((self.module, e.id), of);
        t
    }

    /// Checks the value of a `match` and returns the type inside its Option.
    fn optional(&mut self, value: &'a Expr, env: &mut Env<'a>) -> Id {
        self.opened(value, "'match'", env)
    }

    /// Checks that `value` is an Option, which `what` opens, and returns the type inside.
    fn opened(&mut self, value: &'a Expr, what: &str, env: &mut Env<'a>) -> Id {
        let t = self.expr(value, env);
        if let Ty::Enum(of) = self.kind(t) {
            let msg = format!("{what} needs an Option, found the enum '{}'; its arms are its variants, as in 'match state {{ Open => ... }}'", self.enum_name(of));
            return self.error(value.line, msg);
        }
        let inner = self.unknown();
        let wanted = self.new_type(Ty::Option(inner));
        if self.unify(t, wanted) {
            return inner;
        }
        let own = match self.kind(t) {
            Ty::Int if what == "'match'" => {
                ": compare it with 'if', or read a text that may be no number with text.decimal(x, 0)"
            }
            _ => ", so use it as it is",
        };
        let msg = format!("{what} needs an Option, found {}; it is never missing{own}", self.show(t));
        self.error(value.line, msg)
    }

    fn match_value(
        &mut self,
        line: u32,
        value: &'a Expr,
        name: &'a str,
        some: &'a Expr,
        none: &'a Expr,
        env: &mut Env<'a>,
    ) -> Id {
        let (what, both) = if name == UNWRAPPED {
            ("'??'", "the value in this Option and the one after '??'")
        } else {
            ("'match'", "the arms of this match")
        };
        let inner = self.opened(value, what, env);
        let old = env.insert(name, Some(inner));
        let a = self.expr(some, env);
        restore(env, name, old);
        let b = self.expr(none, env);
        if name == UNWRAPPED && self.kind(b) == Ty::Bool && !matches!(self.kind(a), Ty::Bool | Ty::Unknown(_))
        {
            let msg = "what follows '??' is a Bool; put brackets around it, as in '(option ?? 0) > 5'";
            return self.error(line, msg);
        }
        self.same(&[a, b], both, line)
    }

    /// `all item in list: condition`, and `any`.
    // On its own, because every nested expression would need its room on the stack too.
    #[inline(never)]
    fn all_any(&mut self, each: &'a AllAny, line: u32, env: &mut Env<'a>) -> Id {
        let over = self.expr(&each.over, env);
        let item = self.unknown();
        let list = self.new_type(Ty::List(item));
        let form = if each.all { "'all item in'" } else { "'any item in'" };
        let item = if self.want(over, list, form, line) { item } else { ERROR };
        let old = env.insert(&each.item, Some(item));
        self.condition(&each.cond, env);
        restore(env, &each.item, old);
        BOOL
    }

    // ---- calls

    /// Unknown functions and wrong argument counts are reported with the labels.
    fn call(&mut self, name: &'a str, args: &'a [Expr], line: u32, env: &mut Env<'a>) -> Id {
        if let Some(b) = Builtin::from_source(name) {
            return self.builtin(b, args, line, env);
        }
        let types = self.all(args, env);
        let function = self.scope.known_function(self.module, name);
        let Some((params, result)) = function.and_then(|i| self.signatures.get(i)).cloned() else {
            return ERROR;
        };
        for (i, (t, wanted)) in types.into_iter().zip(params).enumerate() {
            if !self.unify(t, wanted) {
                let msg = format!(
                    "argument {} of '{name}' is {}, found {}{}",
                    i + 1,
                    self.show(wanted),
                    self.show(t),
                    self.convert(t, wanted)
                );
                self.error(line, msg);
            }
        }
        result
    }

    /// Checks the holes of a template. The labels pass reports an argument that is not one.
    fn template(&mut self, args: &'a [Expr], env: &mut Env<'a>, check: fn(Id) -> Later) -> Vec<Id> {
        match args {
            [Expr { kind: ExprKind::Str(t), .. }] => self.holes(t, env, check),
            _ => {
                self.all(args, env);
                Vec::new()
            }
        }
    }

    /// Checks each value of an HTML template by the place where it stands.
    fn page(&mut self, template: &'a Expr, env: &mut Env<'a>) {
        // The labels pass reports what is no template, and one that cannot be read.
        let ExprKind::Str(t) = &template.kind else {
            self.expr(template, env);
            return;
        };
        let Ok(found) = html::scan(&t.parts()) else {
            self.holes(t, env, |t| Later::Text("an interpolation", t));
            return;
        };
        if found.meta {
            self.facts.choices.insert((self.module, template.id));
        }
        // The values are numbered as they stand in the text, and so are both of these.
        let markup =
            found.pieces.iter().filter_map(|p| if let Piece::Markup(at) = p { Some(*at) } else { None });
        let (mut markup, mut whole) = (markup.peekable(), found.whole.iter().peekable());
        for (at, hole) in t.holes.iter().enumerate() {
            let t = self.expr(hole, env);
            let check = if let Some(w) = whole.next_if(|w| w.hole == at) {
                if w.flag {
                    Later::Flag(template.id, w.name.into(), t)
                } else {
                    Later::Optional(template.id, t)
                }
            } else {
                self.later.push((hole.line, Later::Text("an interpolation", t)));
                let between = markup.next_if(|m| *m == at).is_some();
                if between {
                    Later::Pieces(hole.id, t)
                } else {
                    Later::Plain(t)
                }
            };
            self.later.push((hole.line, check));
        }
    }

    /// Whether a column of this type answers yes or no.
    fn answers(&self, t: Id) -> bool {
        match self.kind(t) {
            Ty::Bool => true,
            Ty::Option(inner) => self.kind(inner) == Ty::Bool,
            _ => false,
        }
    }

    /// Checks the values of a SQL template and keeps what they are.
    fn statement(&mut self, args: &'a [Expr], env: &mut Env<'a>) {
        let types = self.template(args, env, Later::Parameter);
        if let [Expr { kind: ExprKind::Str(_), line, id, .. }] = args {
            self.later.push((*line, Later::Bound(*id, types)));
        }
    }

    fn query(&mut self, e: &'a Expr, row: &'a TypeExpr, args: &'a [Expr], env: &mut Env<'a>) -> Id {
        self.statement(args, env);
        let t = self.written(row);
        let Some(of) = self.struct_of(t, "db.query[...]", e.line) else { return ERROR };
        let fields = self.structs.get(of).cloned().unwrap_or_default();
        let mut columns = Vec::new();
        let shows = match args {
            [Expr { kind: ExprKind::Str(t), .. }] => {
                sql::bind(&t.parts()).map(|t| shown(&t)).unwrap_or_default()
            }
            _ => Vec::new(),
        };
        for (at, (name, t)) in fields.iter().enumerate() {
            // A calculation can hide the number of a record in a text.
            let hidden = matches!(shows.get(at), Some(Shown::Computed(_)));
            if shows.get(at).is_some_and(Shown::record) && (self.whole(*t) || (hidden && !self.answers(*t))) {
                self.numbers.insert((of, at));
            }
            let (cell, optional) = match self.kind(*t) {
                Ty::Option(inner) => (inner, "?"),
                _ => (*t, ""),
            };
            match self.kind(cell) {
                Ty::Int | Ty::Str | Ty::Id | Ty::Bool => {
                    columns.push(format!("{}{optional}", self.show(cell)))
                }
                Ty::Error => {}
                _ => {
                    let msg = format!(
                        "field '{name}' is {}, but a column is Int, Str, Id, Bool or an Option of these{}",
                        self.show(*t),
                        if let Ty::Enum(i) = self.kind(cell) {
                            format!(
                                "; read a Str, and turn it into {0} with {0}.parse(...)",
                                self.enum_name(i)
                            )
                        } else {
                            String::new()
                        }
                    );
                    self.error(e.line, msg);
                }
            }
        }
        if fields.is_empty() {
            self.error(e.line, "a row needs at least one field");
        }
        self.facts.columns.insert((self.module, e.id), columns);
        self.new_type(Ty::List(t))
    }

    fn builtin(&mut self, b: Builtin, args: &'a [Expr], line: u32, env: &mut Env<'a>) -> Id {
        match b {
            Builtin::Html => {
                match args {
                    [template] => self.page(template, env),
                    _ => drop(self.all(args, env)),
                }
                return HTML;
            }
            Builtin::DbQuery => {
                self.statement(args, env);
                let row = self.new_type(Ty::List(MIXED));
                return self.new_type(Ty::List(row));
            }
            Builtin::DbExec => {
                self.statement(args, env);
                return INT;
            }
            Builtin::Redirect | Builtin::TextUrl => {
                self.template(args, env, |t| Later::Text("an interpolation", t));
                return if b == Builtin::Redirect { ANSWER } else { STR };
            }
            Builtin::HttpGet | Builtin::HttpPost | Builtin::HttpTryGet | Builtin::HttpTryPost => {
                let (url, body) = args.split_at(args.len().min(1));
                self.template(url, env, |t| Later::Text("an interpolation", t));
                for t in self.all(body, env) {
                    self.later.push((line, Later::Body(t)));
                }
                let response = self.new_type(Ty::Struct(RESPONSE));
                return match b {
                    Builtin::HttpGet | Builtin::HttpPost => response,
                    _ => self.new_type(Ty::Option(response)),
                };
            }
            _ => {}
        }
        let types = self.all(args, env);
        if types.len() != b.source_arity() {
            return ERROR;
        }
        let arg = |i: usize| types.get(i).copied().unwrap_or(ERROR);
        let (x, y) = (arg(0), arg(1));
        let what = format!("{}()", b.name());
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
            | Builtin::Requires
            | Builtin::Ensures
            | Builtin::TextUrl
            | Builtin::Redirect => ERROR,
            Builtin::NotFound | Builtin::Page => {
                self.want(x, HTML, &what, line);
                ANSWER
            }
            Builtin::File => {
                self.want(x, STR, &what, line);
                ANSWER
            }
            Builtin::Input | Builtin::Secret | Builtin::FsRead => {
                self.want(x, STR, &what, line);
                STR
            }
            Builtin::Print | Builtin::Log | Builtin::Respond => {
                self.later.push((line, Later::Text(b.name(), x)));
                UNIT
            }
            Builtin::JsonParse => {
                self.error(line, "json.parse() needs the type of its result: declare a struct with the fields that you need, and write json.parse[Name](...)")
            }
            Builtin::JsonRead => {
                self.error(line, "json.read() needs the type of its result: declare a struct with the fields that you need, and write json.read[Name](...)")
            }
            Builtin::JsonSchema => {
                self.error(line, "json.schema() needs the type that it describes: write json.schema[Name]()")
            }
            Builtin::JsonBuild | Builtin::JsonAnswer => ERROR,
            // A whole question can be looked at once, so that no part of it is forgotten.
            Builtin::PersonalRefuse if self.kind(x) == Ty::Json => JSON,
            Builtin::PersonalShare | Builtin::PersonalRefuse => {
                self.want(x, STR, &what, line);
                STR
            }
            Builtin::TimeNow | Builtin::TimeMonotonic => INT,
            Builtin::Hmac => {
                self.want(x, STR, "the key of hmac()", line);
                self.later.push((line, Later::Text(b.name(), y)));
                STR
            }
            Builtin::RandomBytes => {
                self.want(x, INT, &what, line);
                STR
            }
            Builtin::IdNew => ID,
            Builtin::IdParse => {
                self.want(x, STR, &what, line);
                self.new_type(Ty::Option(ID))
            }
            Builtin::PasswordHash => {
                self.want(x, STR, &what, line);
                STR
            }
            Builtin::PasswordVerify => {
                self.want(x, STR, &what, line);
                let stored = self.new_type(Ty::Option(STR));
                self.want(y, stored, "the stored hash of password.verify()", line);
                BOOL
            }
            Builtin::SecretEquals => {
                self.want(x, STR, &what, line);
                self.want(y, STR, &what, line);
                BOOL
            }
            Builtin::Hash | Builtin::Str => {
                self.later.push((line, Later::Text(b.name(), x)));
                STR
            }
            Builtin::Expect => {
                self.want(x, STR, &what, line);
                self.want(y, STR, "the pattern of expect()", line);
                STR
            }
            Builtin::Len => {
                self.later.push((line, Later::Length(x)));
                INT
            }
            Builtin::Int => {
                self.later.push((line, Later::Number(x)));
                INT
            }
            Builtin::Push => {
                let wanted = self.new_type(Ty::List(y));
                if !matches!(self.kind(x), Ty::List(_) | Ty::Unknown(_) | Ty::Error) {
                    let msg = format!("push() needs a List, found {}", self.show(x));
                    return self.error(line, msg);
                }
                if !self.unify(x, wanted) {
                    let msg = format!("push() cannot add {} to {}", self.show(y), self.show(x));
                    return self.error(line, msg);
                }
                x
            }
            Builtin::FsWrite => {
                self.want(x, STR, "the path of fs.write()", line);
                self.later.push((line, Later::Text(b.name(), y)));
                UNIT
            }
            Builtin::Exec => {
                self.want(x, STR, "the program of exec()", line);
                let item = self.unknown();
                let list = self.new_type(Ty::List(item));
                self.want(y, list, "the arguments of exec()", line);
                self.later.push((line, Later::Text(b.name(), y)));
                STR
            }
            Builtin::NetSend => {
                self.want(x, STR, "the host of net.send()", line);
                self.later.push((line, Later::Text(b.name(), y)));
                STR
            }
            Builtin::Map => {
                let value = self.unknown();
                self.new_type(Ty::Map(value))
            }
            Builtin::Put => {
                let value = arg(2);
                let wanted = self.new_type(Ty::Map(value));
                self.want(y, STR, "the key of put()", line);
                if !matches!(self.kind(x), Ty::Map(_) | Ty::Unknown(_) | Ty::Error) {
                    let msg = format!("put() needs a Map, found {}", self.show(x));
                    return self.error(line, msg);
                }
                if !self.unify(x, wanted) {
                    let msg = format!("put() cannot add {} to {}", self.show(value), self.show(x));
                    return self.error(line, msg);
                }
                x
            }
            Builtin::Keys => {
                let value = self.unknown();
                let map = self.new_type(Ty::Map(value));
                self.want(x, map, &what, line);
                self.new_type(Ty::List(STR))
            }
            Builtin::MailSend
            | Builtin::AccountCreate
            | Builtin::AccountInvite
            | Builtin::AccountRemove
            | Builtin::TextRepeat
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
            | Builtin::TimeAddMonths
            | Builtin::FsExists
            | Builtin::FsList
            | Builtin::FsLines
            | Builtin::FsAppend
            | Builtin::UploadName
            | Builtin::UploadSize
            | Builtin::UploadKind
            | Builtin::UploadText
            | Builtin::UploadSave
            | Builtin::UploadSample => self.library(b, [x, y, arg(2)], line),
            Builtin::TextTrim | Builtin::TextLower | Builtin::TextUpper => {
                self.want(x, STR, &what, line);
                STR
            }
            Builtin::TextContains | Builtin::TextStartsWith | Builtin::TextEndsWith => {
                self.want(x, STR, &what, line);
                self.want(y, STR, &what, line);
                BOOL
            }
            Builtin::TextFind => {
                self.want(x, STR, &what, line);
                self.want(y, STR, &what, line);
                self.new_type(Ty::Option(INT))
            }
            Builtin::TextDecimal => {
                self.want(x, STR, &what, line);
                self.want(y, INT, "the number of places in text.decimal()", line);
                self.new_type(Ty::Option(INT))
            }
            Builtin::TextSplit => {
                self.want(x, STR, &what, line);
                self.want(y, STR, &what, line);
                self.new_type(Ty::List(STR))
            }
            Builtin::TextJoin => {
                let texts = self.new_type(Ty::List(STR));
                self.want(x, texts, &what, line);
                self.want(y, STR, &what, line);
                STR
            }
            Builtin::TextReplace => {
                for t in [x, y, arg(2)] {
                    self.want(t, STR, &what, line);
                }
                STR
            }
            Builtin::TextSlice => {
                self.want(x, STR, &what, line);
                for t in [y, arg(2)] {
                    self.want(t, INT, "a position in text.slice()", line);
                }
                STR
            }
            Builtin::ListRange => {
                for t in [x, y] {
                    self.want(t, INT, &what, line);
                }
                self.new_type(Ty::List(INT))
            }
            Builtin::ListSlice | Builtin::ListReverse | Builtin::ListSort | Builtin::ListContains => {
                let item = if b == Builtin::ListContains { y } else { self.unknown() };
                let list = self.new_type(Ty::List(item));
                if !self.want(x, list, &what, line) {
                    return if b == Builtin::ListContains { BOOL } else { ERROR };
                }
                match b {
                    Builtin::ListContains => {
                        self.later.push((line, Later::Single("list.contains() looks for", item)));
                        return BOOL;
                    }
                    Builtin::ListSort => self.later.push((line, Later::Ordered(item))),
                    Builtin::ListSlice => {
                        for t in [y, arg(2)] {
                            self.want(t, INT, "a position in list.slice()", line);
                        }
                    }
                    _ => {}
                }
                x
            }
        }
    }
}

fn restore<'a>(env: &mut Env<'a>, name: &'a str, old: Option<Option<Id>>) {
    match old {
        Some(t) => env.insert(name, t),
        None => env.remove(name),
    };
}
