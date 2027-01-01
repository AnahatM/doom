//! Tokens (SPEC.md section 3).

use crate::{slips, SyntaxError};
use std::ops::Range;

/// Longest text one string literal may hold, in Unicode scalar values. Same as the runtime limit.
pub const MAX_STRING: usize = 1_000_000;

const KEYWORDS: [&str; 19] = [
    "module", "needs", "fn", "let", "if", "else", "while", "return", "true", "false", "struct", "match",
    "for", "in", "with", "some", "none", "import", "pub",
];
const PUNCT2: [&str; 9] = ["==", "!=", "<=", ">=", "&&", "||", "->", "=>", "??"];
const PUNCT1: [&str; 19] =
    ["(", ")", "{", "}", "[", "]", ",", ".", "=", "<", ">", "+", "-", "*", "/", "%", "!", ";", ":"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Tok {
    Ident(String),
    Kw(&'static str),
    Int(i64),
    Str(Box<Text>),
    P(&'static str),
    Eof,
}

/// A string: `lits[0] {holes[0]} lits[1] ... lits[n]`. Lines are counted from the one with the opening
/// quotes, so that a string that moved to another place in the file is still the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Text {
    pub lits: Vec<String>,
    pub holes: Vec<Hole>,
    /// The line of the first character.
    pub down: u32,
    /// Where each line after the first begins: the part, and the byte in it.
    pub starts: Vec<(usize, usize)>,
}

/// `{name}` or `{name.field.field}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hole {
    pub names: Vec<String>,
    pub down: u32,
}

impl Text {
    fn new(down: u32) -> Text {
        Text { lits: vec![String::new()], holes: Vec::new(), down, starts: Vec::new() }
    }

    /// The text of a plain literal, or `None` if the string has holes.
    pub fn plain(&self) -> Option<&str> {
        match (self.lits.as_slice(), self.holes.is_empty()) {
            ([only], true) => Some(only),
            _ => None,
        }
    }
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
        let advice = slips::character(self.rest).map_or(String::new(), |advice| format!("; {advice}"));
        self.err(format!("unexpected character {c:?}{advice}"))
    }

    /// The rest of a string literal, after its opening quote.
    fn string(&mut self) -> Result<Tok, SyntaxError> {
        if self.rest.starts_with("\"\"") {
            self.take(2);
            return self.long_string();
        }
        let mut text = Text::new(0);
        let mut len = 0;
        loop {
            self.plain(&mut text, &mut len)?;
            match self.rest.chars().next() {
                None | Some('\n' | '\r') => return self.err("unterminated string"),
                Some('"') => {
                    self.take(1);
                    return Ok(Tok::Str(Box::new(text)));
                }
                Some(c) => self.character(c, &mut text, 0, &mut len)?,
            }
        }
    }

    /// The rest of a long string, after its opening quotes. The line that ends it says how far the text is
    /// indented.
    fn long_string(&mut self) -> Result<Tok, SyntaxError> {
        let Some((after, below)) = self.rest.split_once('\n').filter(|(after, _)| after.trim().is_empty())
        else {
            return self.err(
                "a long string begins with \"\"\" at the end of a line, and its text stands on the lines below",
            );
        };
        let mut lines = below.split_inclusive('\n');
        let mut text_lines = Vec::new();
        let indent = loop {
            let Some(line) = lines.next() else {
                return self.err("this long string has no end; a line that begins with \"\"\" ends it");
            };
            let text = line.trim_start_matches([' ', '\t']);
            if text.starts_with("\"\"\"") {
                break line.get(..line.len() - text.len()).unwrap_or_default();
            }
            text_lines.push(line);
        };
        self.take(after.len() + 1);
        self.line += 1;
        let mut text = Text::new(1);
        let mut len = 0;
        for (n, line) in text_lines.into_iter().enumerate() {
            if n > 0 {
                self.add('\n', &mut text, &mut len)?;
                let part = text.lits.len() - 1;
                text.starts.push((part, text.lits.last().map_or(0, String::len)));
            }
            let blank = line.trim().is_empty();
            let shown = line.trim_end_matches('\n').trim_end_matches('\r');
            let shown = match shown.strip_prefix(indent) {
                Some(shown) => shown,
                None if blank => "",
                None => {
                    return self
                        .err("this line of a long string stands further left than the \"\"\" that ends it")
                }
            };
            // The rest of the file is not part of this line.
            let mut inside = Lexer { rest: shown, line: self.line };
            loop {
                inside.plain(&mut text, &mut len)?;
                let Some(c) = inside.rest.chars().next() else { break };
                if inside.rest.starts_with("\"\"\"") {
                    return inside
                        .err("the \"\"\" that ends a long string stands at the beginning of a line");
                }
                inside.character(c, &mut text, n as u32 + 1, &mut len)?;
            }
            self.take(line.len());
            self.line += 1;
        }
        self.take(indent.len() + 3);
        Ok(Tok::Str(Box::new(text)))
    }

    /// Everything up to the next character that means something in a string.
    fn plain(&mut self, text: &mut Text, len: &mut usize) -> Result<(), SyntaxError> {
        let end = self.rest.bytes().position(|b| matches!(b, b'"' | b'\\' | b'{' | b'}' | b'\n' | b'\r'));
        let plain = self.take(end.unwrap_or(self.rest.len()));
        self.counted(plain.chars().count(), len)?;
        text.lits.last_mut().into_iter().for_each(|lit| lit.push_str(plain));
        Ok(())
    }

    fn add(&self, c: char, text: &mut Text, len: &mut usize) -> Result<(), SyntaxError> {
        self.counted(1, len)?;
        text.lits.last_mut().into_iter().for_each(|lit| lit.push(c));
        Ok(())
    }

    fn counted(&self, more: usize, len: &mut usize) -> Result<(), SyntaxError> {
        *len += more;
        if *len > MAX_STRING {
            return self.err("string literal is too long");
        }
        Ok(())
    }

    /// The next character of a string, which is `c`, with what an escape or a hole needs after it.
    fn character(&mut self, c: char, text: &mut Text, down: u32, len: &mut usize) -> Result<(), SyntaxError> {
        self.take(c.len_utf8());
        let next = self.rest.chars().next();
        let c = match c {
            '\\' => match next {
                Some('n') => '\n',
                Some('t') => '\t',
                Some('"') => '"',
                Some('\\') => '\\',
                _ => return self.err("unknown escape in string; use \\n \\t \\\" or \\\\"),
            },
            '{' if next != Some('{') => {
                text.holes.push(Hole { names: self.hole()?, down });
                text.lits.push(String::new());
                return Ok(());
            }
            '}' if next != Some('}') => {
                return self.err("single '}' in string; write }} for a literal brace");
            }
            '{' | '}' => c,
            _ => return self.add(c, text, len),
        };
        self.take(1);
        self.add(c, text, len)
    }

    /// `name}` or `name.field}`, after the opening brace.
    fn hole(&mut self) -> Result<Vec<String>, SyntaxError> {
        let mut names = Vec::new();
        loop {
            let n = ident_len(self.rest);
            let after = self.rest.get(n..).and_then(|rest| rest.chars().next());
            if n == 0 || !matches!(after, Some('.' | '}')) {
                return self.err(
                    "a hole holds a variable or a field of one, as in {user} or {user.name}; give anything else a \
                     name with 'let' first, and write {{ for a literal brace",
                );
            }
            names.push(self.take(n).to_string());
            self.take(1);
            if after == Some('}') {
                return Ok(names);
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
        let Tok::Str(s) = &toks(r#""a{x}{y.z}{{b}}\n""#)[0] else { panic!() };
        assert_eq!(s.lits, ["a", "", "{b}\n"]);
        assert_eq!(s.holes.iter().map(|h| h.names.join(".")).collect::<Vec<_>>(), ["x", "y.z"]);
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
            r#""{a.}""#,
            r#""{.a}""#,
            r#""{a..b}""#,
            r#""{a.1}""#,
            r#""{a[0]}""#,
            r#""{f(a)}""#,
            r#""}""#,
            r#""{a""#,
            "\"a\\",
        ] {
            error(src);
        }
    }

    #[test]
    fn long_strings_lose_their_indentation() {
        let one = |src: &str| match &toks(src)[0] {
            Tok::Str(s) => s.clone(),
            other => panic!("{other:?}"),
        };
        let s = one("\"\"\"\r\n    <a href=\"/\">\r\n\r\n      {x.y}\\n\r\n    \t{{\n   \n    \"\"\") b");
        assert_eq!(s.lits, ["<a href=\"/\">\n\n  ", "\n\n\t{\n"]);
        assert_eq!((s.holes[0].down, s.down), (3, 1));
        assert_eq!(s.starts, [(0, 13), (0, 14), (1, 2), (1, 5)]);
        assert_eq!(one("\"\"\"\n\"\"\"").plain(), Some(""));
        assert_eq!(one("\"\"\"  \n\n  \"\"\"").plain(), Some(""));
        assert_eq!(one("\"\"\"\n a\n\"\"\"").plain(), Some(" a"));
        assert_eq!(one("\"\"\"\na \"\" \\\"\\\"\\\" \"\n\"\"\"").plain(), Some("a \"\" \"\"\" \""));
        let lines: Vec<u32> = lex("a \"\"\"\n b\n \"\"\" c\nd").unwrap().toks.iter().map(|t| t.1).collect();
        assert_eq!(lines, [1, 1, 3, 4, 4]);
        for (src, line) in [
            ("\"\"\"a\n\"\"\"", 1),
            ("\"\"\"", 1),
            ("\n\"\"\"\na\n", 2),
            ("\"\"\"\n  a\n b\n  \"\"\"", 3),
            ("\"\"\"\n\ta\n  \"\"\"", 2),
            ("\"\"\"\na\"\"\"\n\"\"\"", 2),
            ("\"\"\"\na\n{b c}\n\"\"\"", 3),
            ("\"\"\"\na\n}\n\"\"\"", 3),
            ("\"\"\"\na\\\nb\n\"\"\"", 2),
        ] {
            assert_eq!(error(src).line, line, "{src}");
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
