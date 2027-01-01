//! A decoded program body.

use crate::job::Job;
use crate::lines::Lines;
use crate::migration::Migration;
use crate::route::{Login, Route};
use crate::tool::Toolbox;
use crate::{Cap, Instr};
use std::collections::BTreeMap;

/// Declared capabilities with their parameters, sorted and without duplicates.
pub type Manifest = BTreeMap<Cap, Vec<String>>;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Const {
    None,
    Bool(bool),
    Int(i64),
    Str(String),
    List(Vec<String>),
}

/// A module as the runtime sees it: a name, and what its code may do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    pub name: String,
    pub manifest: Manifest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    /// Position of its module. The manifest of that module covers its effects.
    pub module: usize,
    pub name: String,
    /// Whether other modules may call it.
    pub public: bool,
    pub params: usize,
    pub nlocals: usize,
    pub code: Vec<Instr>,
}

/// Modules are sorted by name, functions by module and then name, and `Instr::Call` refers to
/// functions by position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub modules: Vec<Module>,
    /// The module whose `main` runs.
    pub entry: usize,
    pub consts: Vec<Const>,
    pub functions: Vec<Function>,
    /// No two of them could answer the same request.
    pub routes: Vec<Route>,
    pub login: Option<Login>,
    /// Only beside routes.
    pub jobs: Vec<Job>,
    /// What runs once for each database, before `main`.
    pub migrations: Vec<Migration>,
    /// For messages only.
    pub lines: Lines,
    /// What agents may call.
    pub toolbox: Option<Toolbox>,
}

impl Program {
    /// The position of the function that runs first.
    pub fn main(&self) -> Option<usize> {
        let key = (self.entry, "main");
        self.functions.binary_search_by(|f| (f.module, f.name.as_str()).cmp(&key)).ok()
    }

    /// How a function is written in a CALL and in messages: with its module if there are several.
    pub fn shown(&self, f: &Function) -> String {
        match (self.modules.as_slice(), self.modules.get(f.module)) {
            ([_, _, ..], Some(m)) => format!("{}.{}", m.name, f.name),
            _ => f.name.clone(),
        }
    }
}
