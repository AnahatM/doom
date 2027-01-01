//! Lexer, parser and syntax tree for Doom source (SPEC.md sections 3 and 4).
//!
//! Every error here is `B001`. Names, capabilities and arities are the checker's job.
#![forbid(unsafe_code)]

mod ast;
mod format;
mod lexer;
mod parser;
mod slips;
mod tokens;

pub use ast::*;
pub use format::format;
pub use lexer::MAX_STRING;
pub use parser::{expression, parse};
pub use tokens::{statements, tokens, Token};

/// A syntax error. The diagnostic code is always `B001`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    pub line: u32,
    pub msg: String,
}

impl SyntaxError {
    pub(crate) fn new(line: u32, msg: impl Into<String>) -> Self {
        SyntaxError { line, msg: msg.into() }
    }
}
