//! Where the words of a program stand, for tools that change its text.

use crate::lexer::lex;
use crate::parser::layout;
use std::collections::HashSet;
use std::ops::Range;

/// A word, a sign, a number or a text of the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// Its place in the source, in bytes.
    pub at: Range<usize>,
    pub line: u32,
    /// Whether a comment stands between the token before and this one.
    pub commented: bool,
}

/// All tokens of a source, or nothing if it has an error that no token can have.
pub fn tokens(src: &str) -> Vec<Token> {
    let Ok(lexed) = lex(src) else { return Vec::new() };
    let after: std::collections::BTreeSet<usize> = lexed.comments.iter().map(|c| c.before).collect();
    let all = lexed.toks.iter().zip(lexed.spans).enumerate();
    all.filter(|(_, (_, at))| !at.is_empty())
        .map(|(i, ((_, line), at))| Token { at, line: *line, commented: after.contains(&i) })
        .collect()
}

/// The bytes at which the statements of all blocks begin, or nothing if the source has a syntax error.
pub fn statements(src: &str) -> HashSet<usize> {
    let Ok(lexed) = lex(src) else { return HashSet::new() };
    let Ok(layout) = layout(&lexed) else { return HashSet::new() };
    let blocks = layout.blocks.iter().filter(|b| b.body);
    blocks.flat_map(|b| &b.parts).filter_map(|i| lexed.spans.get(*i)).map(|at| at.start).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_say_where_they_stand() {
        let src = "a // x\n = \"b{c}\"";
        let shown: Vec<_> = tokens(src).into_iter().map(|t| (&src[t.at], t.line, t.commented)).collect();
        assert_eq!(shown, [("a", 1, false), ("=", 2, true), ("\"b{c}\"", 2, false)]);
        assert!(tokens("a \"").is_empty());
    }
    #[test]
    fn statements_begin_in_blocks() {
        let src = "module a\nfn f() { if x { y = 1 } else if z { g() } match o { some(v) => h(), none => { i() } } }";
        let mut found: Vec<_> = statements(src).into_iter().map(|at| &src[at..at + 3]).collect();
        found.sort();
        assert_eq!(found, ["g()", "i()", "if ", "mat", "y ="]);
        assert!(statements("fn f() {").is_empty());
    }
}
