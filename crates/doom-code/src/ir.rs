//! The checked form of a package: names resolved to local slots and templates already split into
//! literal text and values. The checker produces it; [`crate::generate`] turns it into bytecode.

use crate::job::Job;
use crate::migration::Migration;
use crate::route::{Login, Route};
use crate::tool::Toolbox;
use crate::{Arith, Builtin, Cmp, Const, Module};

#[derive(Debug, Clone)]
pub struct Package {
    pub modules: Vec<Module>,
    /// Position of the module whose `main` runs.
    pub entry: usize,
    pub functions: Vec<Function>,
    pub routes: Vec<Route>,
    pub login: Option<Login>,
    pub jobs: Vec<Job>,
    pub migrations: Vec<Migration>,
    pub toolbox: Option<Toolbox>,
}

#[derive(Debug, Clone)]
pub struct Function {
    /// Position of its module.
    pub module: usize,
    pub name: String,
    pub public: bool,
    pub params: usize,
    pub nlocals: usize,
    pub body: Vec<Stmt>,
    /// Where it begins, or 0 if it stands nowhere in the source.
    pub line: u32,
    /// Whether the compiler made it for a part of the function that calls it.
    pub inner: bool,
}

#[derive(Debug, Clone)]
pub enum Stmt {
    Store(usize, Expr),
    Return(Option<Expr>),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
    Expr(Expr),
    /// What follows in this block stands on this line.
    Line(u32),
}

#[derive(Debug, Clone)]
pub enum Expr {
    Const(Const),
    Load(usize),
    List(Vec<Expr>),
    /// Joins the text forms of its parts.
    Concat(Vec<Expr>),
    Not(Box<Expr>),
    Neg(Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Arith(Arith, Box<Expr>, Box<Expr>),
    Cmp(Cmp, Box<Expr>, Box<Expr>),
    Index(Box<Expr>, Box<Expr>),
    /// Stores each value in its slot, in order, then evaluates the last expression.
    Let(Vec<(usize, Expr)>, Box<Expr>),
    /// Runs the statements, none of which returns, and then evaluates the expression.
    Block(Vec<Stmt>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    /// The position of the function in the package.
    Call(usize, Vec<Expr>),
    Builtin(Builtin, Vec<Expr>),
    /// An expression that stands on another line than what is around it.
    At(u32, Box<Expr>),
}
