//! The syntax tree. Every node that can be reported on carries its source line.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    pub name: String,
    pub imports: Vec<Import>,
    pub needs: Vec<Need>,
    pub structs: Vec<Struct>,
    pub functions: Vec<Function>,
    pub routes: Vec<Route>,
    pub logins: Vec<Login>,
    /// Every name, piece of literal text and comment once, with the line where it first stands: a key can
    /// leak in any of them.
    pub texts: BTreeMap<String, u32>,
}

/// `import name`: another module of the same package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub name: String,
    pub line: u32,
}

/// One entry of a `needs` clause, for example `fs.read("data/")`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub cap: String,
    pub params: Vec<String>,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Struct {
    pub name: String,
    /// Whether other modules may use it.
    pub public: bool,
    pub fields: Vec<Param>,
    pub line: u32,
}

/// `name: Type`, as a struct field or a function parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    pub name: String,
    pub ty: TypeExpr,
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
    /// The function that answers, `name` or `module.name`.
    pub handler: String,
    pub line: u32,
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

/// `login "/login" => account, page`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Login {
    pub path: StrLit,
    /// The function that finds the stored password hash of a person.
    pub account: String,
    /// The function that makes the page around the form.
    pub page: String,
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
    Assign(String, Expr),
    Return(Option<Expr>),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
    For(For),
    /// The value, `some(name) => ...` and `none => ...`.
    Match(Expr, (String, Vec<Stmt>), Vec<Stmt>),
    Expr(Expr),
}

/// `for item in list` or `for key, item in map`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct For {
    pub key: Option<String>,
    pub item: String,
    pub over: Expr,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expr {
    pub kind: ExprKind,
    pub line: u32,
    /// Unique within the module, so that later passes can attach facts to an expression.
    pub id: u32,
    /// Height of this node's tree. The parser bounds it so that later passes can recurse safely.
    pub(crate) height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprKind {
    Int(i64),
    Bool(bool),
    Str(StrLit),
    Var(String),
    List(Vec<Expr>),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Index(Box<Expr>, Box<Expr>),
    /// `name(...)`, or `module.name(...)` with the dot in the name.
    Call(String, Vec<Expr>),
    /// `db.query[Row](...)`.
    Query(TypeExpr, Vec<Expr>),
    /// `json.parse[T](...)`.
    Parse(TypeExpr, Vec<Expr>),
    /// `json.read[T](...)`.
    Read(TypeExpr, Vec<Expr>),
    None,
    Some(Box<Expr>),
    Struct(String, Vec<(String, Expr)>),
    Field(Box<Expr>, String),
    With(Box<Expr>, Vec<(String, Expr)>),
    /// The value, `some(name) => a` and `none => b`.
    Match(Box<Expr>, String, Box<Expr>, Box<Expr>),
}

/// A string literal: `lits[0] {holes[0]} lits[1] {holes[1]} ... lits[n]`.
/// There is always exactly one more literal part than there are holes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrLit {
    pub lits: Vec<String>,
    pub holes: Vec<String>,
}

impl StrLit {
    /// The text of a plain literal, or `None` if the string has holes.
    pub fn plain(&self) -> Option<&str> {
        match (self.lits.as_slice(), self.holes.is_empty()) {
            ([only], true) => Some(only),
            _ => None,
        }
    }
}

impl Expr {
    pub fn plain(&self) -> Option<&str> {
        match &self.kind {
            ExprKind::Str(s) => s.plain(),
            _ => None,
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
