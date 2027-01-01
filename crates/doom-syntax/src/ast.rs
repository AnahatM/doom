//! The syntax tree. Every node that can be reported on carries its source line.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    pub name: String,
    pub imports: Vec<Import>,
    pub needs: Vec<Need>,
    pub consts: Vec<Const>,
    pub structs: Vec<Struct>,
    pub enums: Vec<Enum>,
    pub functions: Vec<Function>,
    pub routes: Vec<Route>,
    pub logins: Vec<Login>,
    pub jobs: Vec<Job>,
    pub migrations: Vec<Migration>,
    pub toolboxes: Vec<Toolbox>,
    pub tools: Vec<Tool>,
    /// What `///` says above the first line.
    pub doc: String,
    /// Every name, piece of literal text and comment once, with the line where it first stands: a key can
    /// leak in any of them.
    pub texts: BTreeMap<String, u32>,
}

/// `import name`: another module of the same package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub name: String,
    /// `pub import`: whoever imports this module gets the public names of that one as well.
    pub public: bool,
    pub line: u32,
}

/// One entry of a `needs` clause, for example `fs.read("data/")`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub cap: String,
    pub params: Vec<String>,
    pub line: u32,
}

/// `const LIMIT = 100`: a name for a number, a yes or no, a plain text, or a list of these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Const {
    pub name: String,
    /// Whether other modules may use it.
    pub public: bool,
    /// A literal, or a list of literals.
    pub value: Expr,
    pub line: u32,
}

/// `enum State { Open, Paid(Int) }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enum {
    pub name: String,
    /// Whether other modules may use it.
    pub public: bool,
    pub variants: Vec<Variant>,
    pub line: u32,
}

/// One kind of value of an enum, and the types of what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    pub name: String,
    pub values: Vec<TypeExpr>,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Struct {
    pub name: String,
    /// Whether other modules may use it.
    pub public: bool,
    pub fields: Vec<Param>,
    /// `keeps from <= to`: what holds for every value of this type.
    pub keeps: Vec<Claim>,
    /// What `///` says above it, and nothing if there is none. The same for all that has such a text.
    pub doc: String,
    pub line: u32,
}

/// A condition that somebody promises, and where it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    pub cond: Expr,
    pub line: u32,
}

/// `name: Type`, as a struct field or a function parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    pub name: String,
    pub ty: TypeExpr,
    pub doc: String,
}

/// A written type: a name such as `Int`, `User` or `util.User`, with an argument for `List[T]`,
/// `Map[T]` and `Option[T]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeExpr {
    pub name: String,
    pub arg: Option<Box<TypeExpr>>,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    pub name: String,
    /// Whether other modules may call it.
    pub public: bool,
    pub params: Vec<Param>,
    /// `None` means `Unit`.
    pub result: Option<TypeExpr>,
    pub contracts: Vec<Contract>,
    pub body: Vec<Stmt>,
    pub doc: String,
    pub line: u32,
}

/// `requires amount > 0` or `ensures result >= 0`, between the head of a function and its body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contract {
    /// Whether it must hold when the function returns, and not when it is called.
    pub ensures: bool,
    pub cond: Expr,
    pub line: u32,
}

/// `route GET "/users/{name}" public => show`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub method: String,
    pub path: StrLit,
    pub access: Access,
    /// Whether everyone who is signed in may see and change the same data.
    pub shared: bool,
    /// Whether it takes a form with files.
    pub upload: bool,
    /// How long ago the visitor may have given the password, such as `5m`.
    pub fresh: Option<String>,
    /// Whether it takes JSON, of the type of the last parameter of its handler.
    pub json: bool,
    pub live: Live,
    /// Whether it asks other servers beside the changes, and changes nothing here.
    pub aside: bool,
    /// The function that answers, `name` or `module.name`.
    pub handler: String,
    pub doc: String,
    pub line: u32,
}

/// `tools "/mcp"`: where the server answers agents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toolbox {
    pub path: StrLit,
    pub line: u32,
}

/// `tool add_order guard(client) => add`: a function that agents may call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    pub name: String,
    pub access: Access,
    /// Whether everyone who is let in may see and change the same data.
    pub shared: bool,
    /// Whether it changes nothing.
    pub reads: bool,
    /// Whether it asks other servers beside the changes, and changes nothing here.
    pub aside: bool,
    /// The function that does it, `name` or `module.name`.
    pub handler: String,
    pub doc: String,
    pub line: u32,
}

/// Whether the page of a route changes without a reload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Live {
    No,
    /// `live`: after a link or a form.
    Asked,
    /// `live "10s"`: also by itself, after this time.
    Every(String),
}

/// Who may use a route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Access {
    Public,
    /// Everyone to whom this function gives a name.
    Guard(String),
    /// Everyone who signed in on the page that [`Login`] declares.
    Login,
}

/// `login "/login" => account, page` or `login "/login" accounts => page`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Login {
    pub path: StrLit,
    pub keeper: Keeper,
    /// The function that makes the page around the form.
    pub page: String,
    pub line: u32,
}

/// Who keeps the accounts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Keeper {
    /// The function that finds the stored password hash of a person.
    Program(String),
    Runtime(Accounts),
}

/// `accounts second_factor required mail "https://notes.example.com" open`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accounts {
    pub second_factor: Option<SecondFactor>,
    /// The address of the site, for links in mails.
    pub mail: Option<String>,
    /// Whether everyone who asks for a link gets an account.
    pub open: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecondFactor {
    Allowed,
    Required,
}

/// `every "10m" => clean` or `daily "03:00" => report`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub daily: bool,
    pub time: String,
    /// The function that runs, `name` or `module.name`.
    pub handler: String,
    pub line: u32,
}

/// `migrate "001 customers" { db.exec("...") }`: runs once for each database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Migration {
    pub name: String,
    pub body: Vec<Stmt>,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StmtKind {
    Let(String, Expr),
    /// `let name = option else { ... }`. The block leaves, so after it the variable has a value.
    LetElse(String, Expr, Vec<Stmt>),
    Assign(String, Expr),
    Return(Option<Expr>),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    While(Box<While>),
    For(Box<For>),
    /// The value, `some(name) => ...` and `none => ...`.
    Match(Expr, (String, Vec<Stmt>), Vec<Stmt>),
    /// The value of an enum, and an arm for each variant.
    Choose(Expr, Vec<Arm<Vec<Stmt>>>),
    Break,
    Continue,
    /// `check total >= 0`.
    Check(Expr),
    Expr(Expr),
}

/// `Closed(who, day) => ...`, one arm of a `match` on an enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arm<T> {
    pub variant: String,
    /// `_` is a value that gets no name.
    pub names: Vec<String>,
    pub body: T,
    pub line: u32,
}

impl<T> Arm<T> {
    /// The names that the arm gives, each with the position of its value.
    pub fn bound(&self) -> impl Iterator<Item = (usize, &String)> {
        self.names.iter().enumerate().filter(|(_, name)| *name != "_")
    }
}

/// `while cond`, what holds whenever the loop asks whether to go on, and a number that shrinks with each round.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct While {
    pub cond: Expr,
    pub invariants: Vec<Claim>,
    pub decreases: Option<Claim>,
    pub body: Vec<Stmt>,
}

/// `for item in list` or `for key, item in map`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct For {
    pub key: Option<String>,
    pub item: String,
    pub over: Expr,
    /// They can speak of `done`, the number of rounds that are over.
    pub invariants: Vec<Claim>,
    pub body: Vec<Stmt>,
}

/// `all item in list: condition`, or `any`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllAny {
    /// Whether the condition has to hold for every item, and not for one of them.
    pub all: bool,
    pub item: String,
    pub over: Expr,
    pub cond: Expr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expr {
    pub kind: ExprKind,
    pub line: u32,
    /// Unique within the module, so that later passes can attach facts to an expression.
    pub id: u32,
    /// The name that stood here, if the checker put what it means in its place: a constant or a variant.
    pub written: Option<Box<str>>,
    /// Height of this node's tree. The parser bounds it so that later passes can recurse safely.
    pub(crate) height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprKind {
    Int(i64),
    Bool(bool),
    Str(Box<StrLit>),
    Var(String),
    List(Vec<Expr>),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Index(Box<Expr>, Box<Expr>),
    /// `name(...)`, or `module.name(...)` with the dot in the name.
    Call(String, Vec<Expr>),
    /// `db.query[Row](...)`.
    Query(Box<TypeExpr>, Vec<Expr>),
    /// `json.parse[T](...)`.
    Parse(Box<TypeExpr>, Vec<Expr>),
    /// `json.read[T](...)`.
    Read(Box<TypeExpr>, Vec<Expr>),
    /// `json.schema[T]()`.
    Schema(Box<TypeExpr>, Vec<Expr>),
    None,
    Some(Box<Expr>),
    Struct(String, Vec<(String, Expr)>),
    Field(Box<Expr>, String),
    With(Box<Expr>, Vec<(String, Expr)>),
    /// The value, `some(name) => a` and `none => b`. For `option ?? b` the name is [`UNWRAPPED`], and it is
    /// also the first arm.
    Match(Box<Expr>, String, Box<Expr>, Box<Expr>),
    /// `if condition { a } else { b }`.
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    /// The value of an enum, and an arm for each variant.
    Choose(Box<Expr>, Vec<Arm<Expr>>),
    /// `[value for item in list if condition]`.
    Each(Box<Each>),
    AllAny(Box<AllAny>),
    /// What a name such as `State.Open` or `State.Paid(5)` stands for. The checker puts these three in the
    /// place of fields and calls when it knows the names of a package. The numbers are the positions of the
    /// enum in the package and of the variant in it.
    Variant(usize, usize, Vec<Expr>),
    /// `State.name(value)`.
    VariantName(usize, Box<Expr>),
    /// `State.parse(text)`.
    VariantParse(usize, Box<Expr>),
}

/// The name of the value in an Option that is opened with `??`. No program can write it.
pub const UNWRAPPED: &str = "?";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Each {
    pub key: Option<String>,
    pub item: String,
    pub over: Expr,
    pub cond: Option<Expr>,
    pub value: Expr,
}

impl Each {
    /// The names that it gives, in the order in which they are written.
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.key.iter().chain([&self.item])
    }
}

/// A string literal: `lits[0] {holes[0]} lits[1] {holes[1]} ... lits[n]`.
/// There is always exactly one more literal part than there are holes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrLit {
    pub lits: Vec<String>,
    /// Variables and fields of variables. The checker puts a literal in the place of a constant.
    pub holes: Vec<Expr>,
    /// The source line of the first character.
    pub line: u32,
    /// Where each source line after the first begins: the part, and the byte in it.
    pub starts: Vec<(usize, usize)>,
}

impl StrLit {
    /// Whether something else stands on the line of this hole.
    pub fn beside(&self, hole: usize) -> bool {
        let blank = |s: &str| s.trim_matches([' ', '\t', '\r']).is_empty();
        let [before, behind] = [hole, hole + 1].map(|at| self.lits.get(at).map_or("", String::as_str));
        // Without a line break, the next hole stands on this line too.
        let left = before.rsplit_once('\n').map_or(hole == 0 && blank(before), |(_, own)| blank(own));
        let last = hole + 1 == self.holes.len();
        !left || !behind.split_once('\n').map_or(last && blank(behind), |(own, _)| blank(own))
    }

    /// The text of a plain literal, or `None` if the string has holes.
    pub fn plain(&self) -> Option<&str> {
        match (self.lits.as_slice(), self.holes.is_empty()) {
            ([only], true) => Some(only),
            _ => None,
        }
    }

    /// The text with `{name}` for each hole, as in the path of a route.
    pub fn written(&self) -> String {
        let first = self.lits.first().cloned().unwrap_or_default();
        self.holes
            .iter()
            .zip(self.lits.iter().skip(1))
            .fold(first, |text, (hole, lit)| format!("{text}{{{}}}{lit}", hole.path().unwrap_or_default()))
    }

    /// The text around the holes.
    pub fn parts(&self) -> Vec<&str> {
        self.lits.iter().map(String::as_str).collect()
    }

    /// The source line on which `found` was found. `read` looks for it in the text before each line: from
    /// that line on it always finds the same. A very large template gives the first line.
    pub fn line_of<T: PartialEq>(&self, found: &T, read: impl Fn(&[&str]) -> Option<T>) -> u32 {
        /// Bytes that are read again to find the line.
        const MOST: usize = 50_000_000;
        let size: usize = self.lits.iter().map(String::len).sum();
        if self.starts.len().saturating_mul(size) > MOST {
            return self.line;
        }
        let parts = self.parts();
        for (n, (part, byte)) in self.starts.iter().enumerate().rev() {
            let mut before = parts.get(..*part).unwrap_or_default().to_vec();
            before.extend(parts.get(*part).and_then(|t| t.get(..*byte)));
            if read(&before).as_ref() != Some(found) {
                return self.line + n as u32 + 1;
            }
        }
        self.line
    }
}

impl Expr {
    pub fn plain(&self) -> Option<&str> {
        match &self.kind {
            ExprKind::Str(s) => s.plain(),
            _ => None,
        }
    }

    /// `name` or `name.field` as it is written, or `None` for anything else.
    pub fn path(&self) -> Option<String> {
        if let Some(name) = &self.written {
            return Some(name.to_string());
        }
        match &self.kind {
            ExprKind::Var(name) => Some(name.clone()),
            ExprKind::Field(base, name) => Some(format!("{}.{name}", base.path()?)),
            _ => None,
        }
    }

    /// Calls `f` with each expression directly inside of this one, in the order in which they are evaluated.
    pub fn children<'a>(&'a self, f: &mut dyn FnMut(&'a Expr)) {
        match &self.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Var(_) | ExprKind::None => {}
            ExprKind::Str(t) => t.holes.iter().for_each(f),
            ExprKind::List(items)
            | ExprKind::Call(_, items)
            | ExprKind::Query(_, items)
            | ExprKind::Parse(_, items)
            | ExprKind::Read(_, items)
            | ExprKind::Schema(_, items)
            | ExprKind::Variant(_, _, items) => items.iter().for_each(f),
            ExprKind::Unary(_, a)
            | ExprKind::Some(a)
            | ExprKind::Field(a, _)
            | ExprKind::VariantName(_, a)
            | ExprKind::VariantParse(_, a) => f(a),
            ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => [a, b].into_iter().for_each(|e| f(e)),
            ExprKind::Match(a, _, b, c) | ExprKind::If(a, b, c) => {
                [a, b, c].into_iter().for_each(|e| f(e));
            }
            ExprKind::Struct(_, fields) => fields.iter().for_each(|(_, v)| f(v)),
            ExprKind::With(a, fields) => {
                f(a);
                fields.iter().for_each(|(_, v)| f(v));
            }
            ExprKind::Choose(value, arms) => {
                f(value);
                arms.iter().for_each(|arm| f(&arm.body));
            }
            ExprKind::AllAny(each) => [&each.over, &each.cond].into_iter().for_each(f),
            ExprKind::Each(each) => {
                [&each.over].into_iter().chain(&each.cond).chain([&each.value]).for_each(f)
            }
        }
    }

    /// Like [`Expr::children`], to change them.
    pub fn children_mut(&mut self, f: &mut dyn FnMut(&mut Expr)) {
        match &mut self.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Var(_) | ExprKind::None => {}
            ExprKind::Str(t) => t.holes.iter_mut().for_each(f),
            ExprKind::List(items)
            | ExprKind::Call(_, items)
            | ExprKind::Query(_, items)
            | ExprKind::Parse(_, items)
            | ExprKind::Read(_, items)
            | ExprKind::Schema(_, items)
            | ExprKind::Variant(_, _, items) => items.iter_mut().for_each(f),
            ExprKind::Unary(_, a)
            | ExprKind::Some(a)
            | ExprKind::Field(a, _)
            | ExprKind::VariantName(_, a)
            | ExprKind::VariantParse(_, a) => f(a),
            ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => [a, b].into_iter().for_each(|e| f(e)),
            ExprKind::Match(a, _, b, c) | ExprKind::If(a, b, c) => {
                [a, b, c].into_iter().for_each(|e| f(e));
            }
            ExprKind::Struct(_, fields) => fields.iter_mut().for_each(|(_, v)| f(v)),
            ExprKind::With(a, fields) => {
                f(a);
                fields.iter_mut().for_each(|(_, v)| f(v));
            }
            ExprKind::Choose(value, arms) => {
                f(value);
                arms.iter_mut().for_each(|arm| f(&mut arm.body));
            }
            ExprKind::AllAny(each) => [&mut each.over, &mut each.cond].into_iter().for_each(f),
            ExprKind::Each(each) => {
                let each = &mut **each;
                [&mut each.over].into_iter().chain(&mut each.cond).chain([&mut each.value]).for_each(f);
            }
        }
    }
}

impl Stmt {
    /// The expression that stands in the statement itself, and not in a block of it. Contracts are not among
    /// them: [`Stmt::claims`] has those.
    pub fn expr(&self) -> Option<&Expr> {
        match &self.kind {
            StmtKind::Let(_, e)
            | StmtKind::LetElse(_, e, _)
            | StmtKind::Assign(_, e)
            | StmtKind::Return(Some(e))
            | StmtKind::If(e, ..)
            | StmtKind::Match(e, ..)
            | StmtKind::Choose(e, _)
            | StmtKind::Expr(e) => Some(e),
            StmtKind::While(l) => Some(&l.cond),
            StmtKind::For(l) => Some(&l.over),
            StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue | StmtKind::Check(_) => None,
        }
    }

    pub fn expr_mut(&mut self) -> Option<&mut Expr> {
        match &mut self.kind {
            StmtKind::Let(_, e)
            | StmtKind::LetElse(_, e, _)
            | StmtKind::Assign(_, e)
            | StmtKind::Return(Some(e))
            | StmtKind::If(e, ..)
            | StmtKind::Match(e, ..)
            | StmtKind::Choose(e, _)
            | StmtKind::Expr(e) => Some(e),
            StmtKind::While(l) => Some(&mut l.cond),
            StmtKind::For(l) => Some(&mut l.over),
            StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue | StmtKind::Check(_) => None,
        }
    }

    /// The conditions that the statement promises, and what a loop decreases.
    pub fn claims(&self) -> impl Iterator<Item = &Expr> {
        let (invariants, decreases, check) = match &self.kind {
            StmtKind::While(l) => (l.invariants.as_slice(), l.decreases.as_ref(), None),
            StmtKind::For(l) => (l.invariants.as_slice(), None, None),
            StmtKind::Check(e) => (&[][..], None, Some(e)),
            _ => (&[][..], None, None),
        };
        invariants.iter().chain(decreases).map(|c| &c.cond).chain(check)
    }

    pub fn claims_mut(&mut self) -> Vec<&mut Expr> {
        match &mut self.kind {
            StmtKind::While(l) => {
                l.invariants.iter_mut().chain(&mut l.decreases).map(|c| &mut c.cond).collect()
            }
            StmtKind::For(l) => l.invariants.iter_mut().map(|c| &mut c.cond).collect(),
            StmtKind::Check(e) => vec![e],
            _ => Vec::new(),
        }
    }

    /// The blocks of the statement, in the order in which they are written.
    pub fn blocks(&self) -> impl Iterator<Item = &[Stmt]> {
        let none: &[Arm<Vec<Stmt>>] = &[];
        let (first, second, arms) = match &self.kind {
            StmtKind::If(_, a, b) | StmtKind::Match(_, (_, a), b) => (Some(a), Some(b), none),
            StmtKind::LetElse(_, _, body) => (Some(body), None, none),
            StmtKind::While(l) => (Some(&l.body), None, none),
            StmtKind::For(l) => (Some(&l.body), None, none),
            StmtKind::Choose(_, arms) => (None, None, arms.as_slice()),
            StmtKind::Let(..)
            | StmtKind::Assign(..)
            | StmtKind::Return(_)
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Check(_)
            | StmtKind::Expr(_) => (None, None, none),
        };
        let blocks = first.into_iter().chain(second).chain(arms.iter().map(|arm| &arm.body));
        blocks.map(Vec::as_slice)
    }

    pub fn blocks_mut(&mut self) -> Vec<&mut Vec<Stmt>> {
        match &mut self.kind {
            StmtKind::If(_, a, b) | StmtKind::Match(_, (_, a), b) => vec![a, b],
            StmtKind::LetElse(_, _, body) => vec![body],
            StmtKind::While(l) => vec![&mut l.body],
            StmtKind::For(l) => vec![&mut l.body],
            StmtKind::Choose(_, arms) => arms.iter_mut().map(|arm| &mut arm.body).collect(),
            StmtKind::Let(..)
            | StmtKind::Assign(..)
            | StmtKind::Return(_)
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Check(_)
            | StmtKind::Expr(_) => Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}
