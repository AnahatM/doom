//! The statements for the database in a program. The compiler for the web site has no database, so whoever has
//! one looks at them (SPEC.md section 6.10).

use crate::sql;
use doom_syntax::StrLit;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    /// Position of the module it is in.
    pub module: usize,
    /// The function or migration that it stands in.
    pub function: String,
    /// With `?` for each value.
    pub sql: String,
    /// The text in the source.
    pub text: StrLit,
    /// Whether it stands in `db.query`, which only reads.
    pub reads: bool,
    /// The name and type of each field that a row must fill, if the query is typed. The type is `Int`, `Str`,
    /// `Id` or `Bool`, with a `?` behind it if the field is an Option.
    pub fields: Option<Vec<(String, String)>>,
    /// The position of the migration it belongs to.
    pub migration: Option<usize>,
}

impl Statement {
    pub fn line(&self) -> u32 {
        self.text.line
    }

    /// The values that the program gives.
    pub fn values(&self) -> usize {
        self.text.holes.len()
    }

    /// The line of the source on which the byte `at` of the statement stands.
    pub fn line_of(&self, at: usize) -> u32 {
        self.text.line_of(&true, |parts| Some(sql::bind(parts)?.len() > at))
    }
}
