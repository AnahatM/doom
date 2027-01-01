//! The text of a module as words, for tools that show or change it.

use doom_code::Builtin;
use doom_syntax::{statements, tokens, Token};
use std::cell::OnceCell;
use std::collections::HashSet;
use std::ops::Range;

/// One module: its text, and where its words stand.
pub(crate) struct Source<'a> {
    pub text: &'a str,
    all: Vec<Token>,
    /// Where the statements begin. Only few tools want to know.
    statements: OnceCell<HashSet<usize>>,
}

impl<'a> Source<'a> {
    pub fn new(text: &'a str) -> Self {
        Source { text, all: tokens(text), statements: OnceCell::new() }
    }

    /// Whether a statement of a block begins with this token. An arm of a `match` is none, and neither is the
    /// `if` after an `else`.
    pub fn begins_statement(&self, i: usize) -> bool {
        self.statements.get_or_init(|| statements(self.text)).contains(&self.start(i))
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    /// A token as it is written, or nothing beyond the end.
    pub fn word(&self, i: usize) -> &'a str {
        self.all.get(i).and_then(|t| self.text.get(t.at.clone())).unwrap_or_default()
    }

    pub fn line(&self, i: usize) -> u32 {
        self.all.get(i).map_or(0, |t| t.line)
    }

    pub fn start(&self, i: usize) -> usize {
        self.all.get(i).map_or(self.text.len(), |t| t.at.start)
    }

    pub fn end(&self, i: usize) -> usize {
        self.all.get(i).map_or(self.text.len(), |t| t.at.end)
    }

    /// Whether a comment stands between these tokens. It would be lost.
    pub fn commented(&self, tokens: Range<usize>) -> bool {
        self.all.get(tokens.start.saturating_add(1)..tokens.end).is_none_or(|t| t.iter().any(|t| t.commented))
    }

    /// The position after the bracket that closes the one at `open`.
    pub fn closed(&self, open: usize) -> Option<usize> {
        let mut depth = 0usize;
        for i in open..self.all.len() {
            match self.word(i) {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(i + 1);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// The arguments of a call whose bracket is at `open`.
    pub fn arguments(&self, open: usize) -> Option<Vec<Range<usize>>> {
        let end = self.closed(open)?.checked_sub(1)?;
        let (mut found, mut from, mut i) = (Vec::new(), open + 1, open + 1);
        while i < end {
            match self.word(i) {
                "(" | "[" | "{" => {
                    i = self.closed(i)?;
                    continue;
                }
                "," => {
                    found.push(from..i);
                    from = i + 1;
                }
                _ => {}
            }
            i += 1;
        }
        if from < end {
            found.push(from..end);
        }
        Some(found)
    }

    /// The built-in that is called from this token on, and the position of its bracket.
    pub fn call(&self, i: usize) -> Option<(Builtin, usize)> {
        if i > 0 && matches!(self.word(i - 1), "." | "fn") {
            return None;
        }
        let (name, mut next) = if self.word(i + 1) == "." {
            (format!("{}.{}", self.word(i), self.word(i + 2)), i + 3)
        } else {
            (self.word(i).to_string(), i + 1)
        };
        // Most words are followed by something else.
        if !matches!(self.word(next), "(" | "[") {
            return None;
        }
        let b = Builtin::from_source(&name)?;
        if self.word(next) == "[" {
            next = self.closed(next)?;
        }
        (self.word(next) == "(").then_some((b, next))
    }

    /// Calls of built-ins that begin in this line, or whose long text goes on in it: the first token, the
    /// built-in and its bracket.
    pub fn calls(&self, line: u32) -> Vec<(usize, Builtin, usize)> {
        let first = self.all.partition_point(|t| t.line < line);
        let here = (first..self.all.len()).take_while(|i| self.line(*i) == line);
        self.reaching(first, line).into_iter().chain(here.filter_map(|i| self.found(i))).collect()
    }

    fn found(&self, i: usize) -> Option<(usize, Builtin, usize)> {
        self.call(i).map(|(b, open)| (i, b, open))
    }

    /// The call whose text stands before the token at `first` and still goes on in this line.
    fn reaching(&self, first: usize, line: u32) -> Option<(usize, Builtin, usize)> {
        /// Tokens from the name of a call to its text, as in `db.query[Option[Row]](`.
        const MOST: usize = 16;
        let text = first.checked_sub(1)?;
        let last = self.line(text) + u32::try_from(self.word(text).matches('\n').count()).ok()?;
        if last < line {
            return None;
        }
        let open = text.checked_sub(1)?;
        (open.saturating_sub(MOST)..open).filter_map(|i| self.found(i)).find(|(.., bracket)| *bracket == open)
    }

    /// Takes these tokens out, and the line if nothing else stands there.
    pub fn without(&self, tokens: Range<usize>) -> Option<Range<usize>> {
        if tokens.is_empty() || self.commented(tokens.clone()) {
            return None;
        }
        let (mut from, mut to) = (self.start(tokens.start), self.end(tokens.end - 1));
        let before = self.text.get(..from)?.rsplit('\n').next()?;
        let after = self.text.get(to..)?;
        let rest = after.split('\n').next()?;
        if before.trim().is_empty() && rest.trim().is_empty() {
            from -= before.len();
            to = (to + rest.len() + 1).min(self.text.len());
        } else if before.trim().is_empty() {
            // A comment after it begins where it stood.
            to += rest.len() - rest.trim_start().len();
        }
        Some(from..to)
    }

    /// Takes one part out of a list with commas.
    pub fn unlisted(&self, parts: &[Range<usize>], nth: usize) -> Option<Range<usize>> {
        let part = parts.get(nth)?;
        let (range, tokens) = match (parts.get(nth + 1), nth.checked_sub(1).and_then(|n| parts.get(n))) {
            (Some(next), _) => (self.start(part.start)..self.start(next.start), part.start..next.start + 1),
            (None, Some(last)) => (self.end(last.end - 1)..self.end(part.end - 1), last.end - 1..part.end),
            (None, None) => return None,
        };
        (!self.commented(tokens)).then_some(range)
    }
}

pub(crate) fn identifier(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !matches!(word, "true" | "false" | "none")
}

/// What stands between the quotes of a text on one line, as it is written.
pub(crate) fn inner(word: &str) -> Option<&str> {
    let inner = word.strip_prefix('"')?.strip_suffix('"')?;
    (!inner.starts_with('"')).then_some(inner)
}

/// The same for every text, also one of several lines, and where it begins in the word.
pub(crate) fn body(word: &str) -> Option<(usize, &str)> {
    const LONG: &str = "\"\"\"";
    if let Some(text) = inner(word) {
        return Some((1, text));
    }
    let text = word.strip_prefix(LONG)?.strip_suffix(LONG)?;
    Some((LONG.len(), text))
}

/// A call of a built-in as it stands in the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Called {
    pub builtin: Builtin,
    pub line: u32,
    /// The function that it stands in.
    pub function: String,
}

/// Every call of a built-in in the text of a module. What stands before the first function, such as
/// `needs exec("git")`, is no call.
pub fn called(text: &str) -> Vec<Called> {
    let source = Source::new(text);
    let (mut found, mut function) = (Vec::new(), "");
    for i in 0..source.len() {
        if source.word(i) == "fn" {
            function = source.word(i + 1);
        } else if source.word(i) == "migrate" && inner(source.word(i + 1)).is_some() {
            // Its name takes the place of a function.
            function = source.word(i + 1);
        } else if let Some((builtin, _)) = source.call(i).filter(|_| !function.is_empty()) {
            found.push(Called { builtin, line: source.line(i), function: function.into() });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_belongs_to_its_call() {
        let text = "module a\nfn f() {\n    db.query[Option[Row]](\"\"\"\n        x\n        y\n        \"\"\")\n    log(1)\n}";
        let source = Source::new(text);
        let at = |line| source.calls(line).into_iter().map(|(_, b, _)| b.name()).collect::<Vec<_>>();
        assert_eq!([at(3), at(5), at(6), at(7)], [["db.query"], ["db.query"], ["db.query"], ["log"]]);
        assert_eq!(body("\"\"\"\nx\n\"\"\""), Some((3, "\nx\n")));
        assert_eq!((body("\"x\""), body("\"\""), body("x")), (Some((1, "x")), Some((1, "")), None));
    }

    #[test]
    fn calls_are_found_where_they_stand() {
        let text =
            "module a needs exec(\"git\")\nfn f() { db.query[Row](\"x\") }\nfn log2() { log(str(x.len)) }";
        let shown: Vec<_> =
            called(text).into_iter().map(|c| (c.builtin.name(), c.line, c.function)).collect();
        let at = |name, line, function: &str| (name, line, function.to_string());
        assert_eq!(shown, [at("db.query", 2, "f"), at("log", 3, "log2"), at("str", 3, "log2")]);
    }
}
