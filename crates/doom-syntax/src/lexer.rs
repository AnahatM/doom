//! Tokens (SPEC.md section 3).

use crate::{StrLit, SyntaxError};
use std::ops::Range;

/// Longest text one string literal may hold, in Unicode scalar values. Same as the runtime limit.
pub const MAX_STRING: usize = 1_000_000;

const KEYWORDS: [&str; 19] = [
    "module", "needs", "fn", "let", "if", "else", "while", "return", "true", "false", "struct", "match",
    "for", "in", "with", "some", "none", "import", "pub",
];
const PUNCT2: [&str; 8] = ["==", "!=", "<=", ">=", "&&", "||", "->", "=>"];
const PUNCT1: [&str; 19] =
    ["(", ")", "{", "}", "[", "]", ",", ".", "=", "<", ">", "+", "-", "*", "/", "%", "!", ";", ":"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Tok {
    Ident(String),
    Kw(&'static str),
    Int(i64),
    Str(StrLit),
    P(&'static str),
    Eof,
}

impl Tok {
    /// How the token is named in an error message. Never echoes string contents.
    pub(crate) fn describe(&self) -> String {
        match self {
            Tok::Ident(s) => format!("'{s}'"),
            Tok::Kw(s) | Tok::P(s) => format!("'{s}'"),
            Tok::Int(n) => format!("'{n}'"),
            Tok::Str(_) => "a string".into(),
            Tok::Eof => "end of file".into(),
        }
    }
}

struct Lexer<'a> {
    rest: &'a str,
    line: u32,
}

/// A comment, and the position of the token after it.
pub(crate) struct Comment {
    pub text: String,
    pub line: u32,
    pub before: usize,
}

pub(crate) struct Lexed {
    /// Each with its line. The last one is [`Tok::Eof`].
    pub toks: Vec<(Tok, u32)>,
    /// Where each token stands in the source.
    pub spans: Vec<Range<usize>>,
    pub comments: Vec<Comment>,
}

pub(crate) fn lex(src: &str) -> Result<Lexed, SyntaxError> {
    reject_deceptive_characters(src)?;
    let mut lx = Lexer { rest: src, line: 1 };
    let mut out = Lexed { toks: Vec::new(), spans: Vec::new(), comments: Vec::new() };
    loop {
        lx.skip_blank(&mut out);
        let line = lx.line;
        let start = src.len() - lx.rest.len();
        let tok = lx.token()?;
        let done = tok == Tok::Eof;
        out.toks.push((tok, line));
        out.spans.push(start..src.len() - lx.rest.len());
        if done {
            return Ok(out);
        }
    }
}

/// Source that displays differently from how it is compiled is refused: bidirectional controls
/// can reorder what a reviewer sees, and other control characters can hide text in a terminal.
fn reject_deceptive_characters(src: &str) -> Result<(), SyntaxError> {
    let mut line = 1;
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        let bidi = matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}'
            | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
        if c == '\n' {
            line += 1;
        } else if c == '\r' && chars.peek() != Some(&'\n') {
            // Some programs show a new line here, but a comment would go on.
            return Err(SyntaxError::new(line, "a carriage return is only allowed at the end of a line"));
        } else if bidi || (c.is_control() && c != '\t' && c != '\r') {
            let msg = format!("control character U+{:04X} is not allowed in source", c as u32);
            return Err(SyntaxError::new(line, msg));
        }
    }
    Ok(())
}

fn ident_len(s: &str) -> usize {
    let starts = s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    if !starts {
        return 0;
    }
    s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(s.len())
}

impl<'a> Lexer<'a> {
    fn take(&mut self, n: usize) -> &'a str {
        let (head, tail) = self.rest.split_at(n);
        self.rest = tail;
        head
    }

    fn err<T>(&self, msg: impl Into<String>) -> Result<T, SyntaxError> {
        Err(SyntaxError::new(self.line, msg))
    }

    fn skip_blank(&mut self, out: &mut Lexed) {
        loop {
            if self.rest.starts_with("//") {
                let text = self.take(self.rest.find('\n').unwrap_or(self.rest.len()));
                let comment = Comment { text: text.into(), line: self.line, before: out.toks.len() };
                out.comments.push(comment);
            } else if self.rest.starts_with('\n') {
                self.line += 1;
                self.take(1);
            } else if self.rest.starts_with([' ', '\t', '\r']) {
                self.take(1);
            } else {
                return;
            }
        }
    }

    fn token(&mut self) -> Result<Tok, SyntaxError> {
        let Some(c) = self.rest.chars().next() else {
            return Ok(Tok::Eof);
        };
        if c.is_ascii_digit() {
            let n = self.rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(self.rest.len());
            return match self.take(n).parse::<i64>() {
                Ok(v) => Ok(Tok::Int(v)),
                Err(_) => self.err("integer literal out of range"),
            };
        }
        let n = ident_len(self.rest);
        if n > 0 {
            let word = self.take(n);
            return Ok(match KEYWORDS.iter().find(|k| **k == word) {
                Some(k) => Tok::Kw(k),
                None => Tok::Ident(word.into()),
            });
        }
        if c == '"' {
            self.take(1);
            return self.string();
        }
        for p in PUNCT2.iter().chain(PUNCT1.iter()) {
            if self.rest.starts_with(p) {
                self.take(p.len());
                return Ok(Tok::P(p));
            }
        }
        self.err(format!("unexpected character {c:?}"))
    }

    /// The rest of a string literal, after its opening quote.
    fn string(&mut self) -> Result<Tok, SyntaxError> {
        let (mut lits, mut holes, mut buf) = (Vec::new(), Vec::new(), String::new());
        let mut len = 0usize;
        loop {
            let Some(c) = self.rest.chars().next().filter(|c| !matches!(c, '\n' | '\r')) else {
                return self.err("unterminated string");
            };
            self.take(c.len_utf8());
            let next = self.rest.chars().next();
            match c {
                '"' => {
                    lits.push(buf);
                    return Ok(Tok::Str(StrLit { lits, holes }));
                }
                '\\' => {
                    buf.push(match next {
                        Some('n') => '\n',
                        Some('t') => '\t',
                        Some('"') => '"',
                        Some('\\') => '\\',
                        _ => return self.err("unknown escape in string; use \\n \\t \\\" or \\\\"),
                    });
                    self.take(1);
                }
                '{' if next == Some('{') => {
                    buf.push('{');
                    self.take(1);
                }
                '{' => {
                    let n = ident_len(self.rest);
                    if n == 0 || !self.rest[n..].starts_with('}') {
                        return self.err("interpolation must be {identifier}; write {{ for a literal brace");
                    }
                    holes.push(self.take(n).to_string());
                    self.take(1);
                    lits.push(std::mem::take(&mut buf));
                }
                '}' if next == Some('}') => {
                    buf.push('}');
                    self.take(1);
                }
                '}' => return self.err("single '}' in string; write }} for a literal brace"),
                _ => buf.push(c),
            }
            len += 1;
            if len > MAX_STRING {
                return self.err("string literal is too long");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(src: &str) -> Vec<Tok> {
        lex(src).unwrap().toks.into_iter().map(|t| t.0).collect()
    }

    fn error(src: &str) -> SyntaxError {
        lex(src).err().unwrap()
    }

    #[test]
    fn strings_split_into_parts_and_holes() {
        let Tok::Str(s) = &toks(r#""a{x}{y}{{b}}\n""#)[0] else { panic!() };
        assert_eq!(s.lits, ["a", "", "{b}\n"]);
        assert_eq!(s.holes, ["x", "y"]);
        assert_eq!(s.plain(), None);
        let Tok::Str(s) = &toks(r#""""#)[0] else { panic!() };
        assert_eq!(s.plain(), Some(""));
    }

    #[test]
    fn bad_strings_are_refused() {
        for src in [
            r#""a"#,
            "\"a\nb\"",
            r#""\d""#,
            r#""{}""#,
            r#""{1a}""#,
            r#""{a b}""#,
            r#""}""#,
            r#""{a""#,
            "\"a\\",
        ] {
            error(src);
        }
    }

    #[test]
    fn integers_stop_at_the_signed_maximum() {
        assert_eq!(toks("9223372036854775807")[0], Tok::Int(i64::MAX));
        error("9223372036854775808");
        error("99999999999999999999999999");
    }

    #[test]
    fn lines_are_counted_and_comments_skipped() {
        let Lexed { toks: t, spans, comments } = lex("a // x \"\n\r\n  b").unwrap();
        let [c] = comments.as_slice() else { panic!() };
        assert_eq!((c.text.as_str(), c.line, c.before), ("// x \"", 1, 1));
        assert_eq!(spans, [0..1, 13..14, 14..14]);
        assert_eq!(t[0], (Tok::Ident("a".into()), 1));
        assert_eq!(t[1], (Tok::Ident("b".into()), 3));
        assert_eq!(error("\n\n@").line, 3);
    }

    #[test]
    fn deceptive_and_non_ascii_source_is_refused() {
        assert_eq!(error("a\n// \u{202E} hidden").line, 2);
        assert_eq!(error("a\n// b \r net").line, 2);
        error("a\r");
        error("\"\u{0}\"");
        error("\"\u{1b}[2J\"");
        error("caf\u{e9}");
        error("\u{feff}module t");
        assert_eq!(toks("\"h\u{e9}llo\"").len(), 2);
    }
}
