//! One layout for every source file (SPEC.md section 2.4).
//!
//! The author decides where lines and empty lines go inside an expression or a list. Everything else
//! follows from the syntax: indentation, spaces, and one statement on each line. So the indentation shows
//! what belongs together, and nothing can be hidden far to the right of a line.
//!
//! Only blanks between tokens change. [`format`] proves this by reading its own result again.

use crate::lexer::{lex, Lexed, Tok};
use crate::parser::{layout, Layout};
use crate::SyntaxError;
use std::collections::HashSet;

const INDENT: &str = "    ";
const QUOTES: &str = "\"\"\"";

/// `src` in the usual layout.
pub fn format(src: &str) -> Result<String, SyntaxError> {
    let lexed = lex(src)?;
    let layout = layout(&lexed)?;
    let out = Writer::new(src, &lexed, &layout).write();
    let again = lex(&out)?;
    if same(&again, &lexed) {
        Ok(out)
    } else {
        Err(SyntaxError::new(1, "this file cannot be formatted without changing what it means"))
    }
}

/// Whether two files say the same, to the compiler and to a reader.
fn same(a: &Lexed, b: &Lexed) -> bool {
    content(a).eq(content(b)) && comments(a).eq(comments(b))
}

/// What the parser reads.
fn content(l: &Lexed) -> impl Iterator<Item = &Tok> {
    l.toks.iter().map(|t| &t.0)
}

fn comments(l: &Lexed) -> impl Iterator<Item = (&str, usize)> {
    l.comments.iter().map(|c| (tidy(&c.text), c.before))
}

fn tidy(comment: &str) -> &str {
    comment.trim_end_matches([' ', '\t', '\r'])
}

/// An open bracket. What stands inside is one step to the right of `indent`.
struct Bracket {
    indent: usize,
}

/// What was written last, and its line in the source.
#[derive(Clone, Copy, PartialEq)]
enum Last {
    Nothing,
    Token(u32),
    Comment(u32),
}

struct Writer<'a> {
    src: &'a str,
    lexed: &'a Lexed,
    starts: &'a HashSet<usize>,
    bodies: HashSet<usize>,
    /// Tokens that begin a line whatever the author wrote, and tokens that never do.
    breaks: HashSet<usize>,
    joined: HashSet<usize>,
    contracts: HashSet<usize>,
    /// The braces of the bodies after them.
    apart: HashSet<usize>,
    open: Vec<Bracket>,
    /// The words after which a condition begins, so that a `-` there has one operand.
    words: HashSet<usize>,
    /// How many brackets were open where the contract began that is being written.
    contract: Option<usize>,
    /// Of the line being written.
    indent: usize,
    out: String,
}

impl<'a> Writer<'a> {
    fn new(src: &'a str, lexed: &'a Lexed, layout: &'a Layout) -> Self {
        let mut w = Writer {
            src,
            lexed,
            starts: &layout.starts,
            bodies: HashSet::new(),
            breaks: layout.items.iter().copied().collect(),
            joined: layout.joined.iter().copied().collect(),
            contracts: layout.contracts.iter().copied().collect(),
            apart: layout.apart.iter().copied().collect(),
            open: Vec::new(),
            words: layout.contracts.iter().chain(&layout.checks).copied().collect(),
            contract: None,
            indent: 0,
            out: String::with_capacity(src.len() + src.len() / 8),
        };
        // Inner blocks come first. A block around one that takes several lines takes several lines too.
        let mut inner: Vec<(usize, bool)> = Vec::new();
        for b in &layout.blocks {
            let mut broken = w.line(b.open) != w.line(b.close) || (b.body && b.parts.len() > 1);
            while let Some((_, was)) = inner.pop_if(|(open, _)| *open > b.open) {
                broken |= was;
            }
            inner.push((b.open, broken));
            w.joined.insert(b.open);
            if b.body {
                w.bodies.insert(b.open);
            }
            if broken {
                w.breaks.extend(b.parts.iter().chain([&b.close]));
            }
        }
        w.breaks.extend(layout.contracts.iter().chain(&layout.apart));
        for open in &layout.apart {
            w.joined.remove(open);
        }
        w
    }

    fn tok(&self, i: usize) -> &'a Tok {
        self.lexed.toks.get(i).map_or(&Tok::Eof, |t| &t.0)
    }

    fn line(&self, i: usize) -> u32 {
        self.lexed.toks.get(i).map_or(0, |t| t.1)
    }

    fn write(mut self) -> String {
        let mut last = Last::Nothing;
        let mut comments = self.lexed.comments.iter().peekable();
        for (i, (tok, line)) in self.lexed.toks.iter().enumerate() {
            while let Some(c) = comments.next_if(|c| c.before == i) {
                if last == Last::Token(c.line) {
                    self.out.push(' ');
                } else {
                    self.start_line(i, last, c.line, *tok != Tok::Eof && self.closes(i));
                }
                self.out.push_str(tidy(&c.text));
                last = Last::Comment(c.line);
            }
            if *tok == Tok::Eof {
                break;
            }
            let new_line = match last {
                Last::Nothing => false,
                Last::Comment(_) => true,
                Last::Token(_) if self.joined.contains(&i) => false,
                Last::Token(before) => self.breaks.contains(&i) || before != *line,
            };
            if new_line {
                self.start_line(i, last, *line, false);
            } else if last != Last::Nothing && self.spaced(i) {
                self.out.push(' ');
            }
            self.token(i, tok);
            // A long string ends on another line than it begins.
            last = Last::Token(*line + self.span(i).matches('\n').count() as u32);
        }
        if !self.out.is_empty() {
            self.out.push('\n');
        }
        self.out
    }

    /// Ends the line and begins the one of token `i`, or of a comment before it. The line of a comment
    /// at the end of a block is `inside` the block, although the next token closes it.
    fn start_line(&mut self, i: usize, last: Last, line: u32, inside: bool) {
        self.indent = if inside { self.open.last().map_or(0, |b| b.indent + 1) } else { self.indentation(i) };
        let (Last::Token(before) | Last::Comment(before)) = last else { return };
        let after_open =
            matches!(last, Last::Token(_)) && i.checked_sub(1).is_some_and(|p| opens(self.tok(p)));
        let gap = line.saturating_sub(before) > 1 && !after_open && (inside || !self.closes(i));
        self.out.push_str(if gap { "\n\n" } else { "\n" });
        for _ in 0..self.indent {
            self.out.push_str(INDENT);
        }
    }

    fn token(&mut self, i: usize, tok: &Tok) {
        if self.contracts.contains(&i) {
            self.contract = Some(self.open.len());
        } else if self.apart.contains(&i) || self.starts.contains(&i) {
            self.contract = None;
        }
        if opens(tok) {
            // The block of a statement belongs to the statement, however many lines its head takes.
            let indent = if self.bodies.contains(&i) { self.base() } else { self.indent };
            self.open.push(Bracket { indent });
        } else if self.closes(i) {
            self.open.pop();
        }
        let text = self.span(i);
        if text.contains('\n') {
            self.long_string(text);
        } else {
            self.out.push_str(text);
        }
    }

    /// The text of token `i` in the source.
    fn span(&self, i: usize) -> &'a str {
        self.lexed.spans.get(i).and_then(|s| self.src.get(s.clone())).unwrap_or_default()
    }

    /// The text of a long string stands one step further in than the line that it begins on. What stands
    /// further in than its end stays so.
    fn long_string(&mut self, text: &str) {
        let last = text.rsplit('\n').next().unwrap_or_default();
        let before = last.strip_suffix(QUOTES).unwrap_or_default();
        let indent = INDENT.repeat(self.indent + 1);
        self.out.push_str(QUOTES);
        let inside = text.split_inclusive('\n').skip(1);
        for line in inside.map(|l| l.trim_end_matches(['\n', '\r'])) {
            self.out.push('\n');
            // An empty line may be shorter than the others.
            if let Some(shown) = line.strip_prefix(before).filter(|shown| !shown.is_empty()) {
                self.out.push_str(&indent);
                self.out.push_str(shown);
            }
        }
    }

    fn closes(&self, i: usize) -> bool {
        matches!(self.tok(i), Tok::P(")" | "]" | "}"))
    }

    /// Where the things in the innermost bracket begin.
    fn base(&self) -> usize {
        self.open.last().map_or(0, |b| b.indent + 1)
    }

    fn indentation(&self, i: usize) -> usize {
        if *self.tok(i) == Tok::Eof {
            return 0;
        }
        if self.closes(i) {
            return self.open.last().map_or(0, |b| b.indent);
        }
        if self.apart.contains(&i) || self.contracts.contains(&i) {
            return self.base() + usize::from(self.contracts.contains(&i));
        }
        let before = i.checked_sub(1).map_or(&Tok::Eof, |p| self.tok(p));
        let first = self.starts.contains(&i) || opens(before);
        let next = *before == Tok::P(",") && !self.open.is_empty();
        // What goes on from the line before stands further in, so that it does not look like a statement.
        let further = usize::from(self.contract == Some(self.open.len()) && !self.starts.contains(&i));
        self.base() + usize::from(!first && !next) + further
    }

    /// Whether there is a space between token `i` and the one before it on the same line.
    fn spaced(&self, i: usize) -> bool {
        let Some(p) = i.checked_sub(1) else { return false };
        if self.words.contains(&p) {
            return true;
        }
        match (self.tok(p), self.tok(i)) {
            (_, Tok::P("," | ";" | ")" | "]" | "." | ":")) => false,
            (Tok::P("(" | "[" | "." | "!"), _) | (Tok::P("{"), Tok::P("}")) => false,
            (Tok::P("-"), _) => !self.negates(p),
            (before, Tok::P("(")) => !matches!(before, Tok::Ident(_) | Tok::P(")" | "]") | Tok::Kw("some")),
            (before, Tok::P("[")) => !(matches!(before, Tok::P("}")) || ends_value(before)),
            _ => true,
        }
    }

    /// Whether the `-` at `i` has only one operand.
    fn negates(&self, i: usize) -> bool {
        self.starts.contains(&i)
            || i.checked_sub(1).is_none_or(|p| {
                self.words.contains(&p) || (!matches!(self.tok(p), Tok::P("}")) && !ends_value(self.tok(p)))
            })
    }
}

fn opens(tok: &Tok) -> bool {
    matches!(tok, Tok::P("(" | "[" | "{"))
}

/// Whether a value can end with this token. So can one with `}`, but so can a block.
fn ends_value(tok: &Tok) -> bool {
    matches!(
        tok,
        Tok::Ident(_) | Tok::Int(_) | Tok::Str(_) | Tok::P(")" | "]") | Tok::Kw("true" | "false" | "none")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The layout of `src`, which must be the layout of itself.
    fn shown(src: &str) -> String {
        let out = format(src).unwrap();
        assert_eq!(format(&out).unwrap(), out);
        out
    }

    /// A function with `body`, which must come out as `want`.
    fn body(src: &str, want: &str) {
        let want: String =
            want.lines().map(|l| if l.is_empty() { "\n".into() } else { format!("    {l}\n") }).collect();
        assert_eq!(
            shown(&format!("module t\nfn f() {{\n{src}\n}}")),
            format!("module t\nfn f() {{\n{want}}}\n")
        );
    }

    #[test]
    fn spaces_follow_the_syntax() {
        body("let a=-b[0]*( c+-d )-e", "let a = -b[0] * (c + -d) - e");
        body("x=!a&&b!=c||f( 1 ,2 )", "x = !a && b != c || f(1, 2)");
        body("let u=User{name:\"a\"}with{ name : x . y }", "let u = User { name: \"a\" } with { name: x.y }");
        body("return[1,2][0]", "return [1, 2][0]");
        body("for k,v in m{print( k )}", "for k, v in m { print(k) }");
        body("return match o{some( x )=>x,none=>-1}", "return match o { some(x) => x, none => -1 }");
        assert_eq!(shown("module t pub  import a import b"), "module t\npub import a\nimport b\n");
        let src = "module t import u needs db,net( \"a\" )pub struct S{a:List[ Int ],}pub fn f(a:Int)->Map[u.T]{}route GET \"/\" guard( f )shared=>g every  \"10m\"=>u.g daily\"03:00\"=>g";
        let want = "module t\nimport u\nneeds db, net(\"a\")\npub struct S { a: List[Int], }\npub fn f(a: Int) -> Map[u.T] {}\nroute GET \"/\" guard(f) shared => g\nevery \"10m\" => u.g\ndaily \"03:00\" => g\n";
        assert_eq!(shown(src), want);
    }

    #[test]
    fn contracts_stand_below_the_head() {
        let src =
            "module t fn f(a:Int)->Int requires a>0 requires a<9 ensures result==a&&\nresult>0 {return a}";
        let want = "module t\nfn f(a: Int) -> Int\n    requires a > 0\n    requires a < 9\n    ensures result == a &&\n        result > 0\n{ return a }\n";
        assert_eq!(shown(src), want);
        let src = "module t\nfn f(a: Int) // one\n\n  requires a > 0 // two\n{\na = 1\n}\nfn requires(result: Int) { let ensures = result }";
        let want = "module t\nfn f(a: Int) // one\n\n    requires a > 0 // two\n{\n    a = 1\n}\nfn requires(result: Int) { let ensures = result }\n";
        assert_eq!(shown(src), want);
    }

    #[test]
    fn contracts_of_loops_and_structs_stand_below_them() {
        body(
            "while i<9 invariant -1<i&&\ni<9 decreases 9-i{i=i+1}",
            "while i < 9\n    invariant -1 < i &&\n        i < 9\n    decreases 9 - i\n{ i = i + 1 }",
        );
        body(
            "if a{for x in l invariant done<9{b()c()}}",
            "if a {\n    for x in l\n        invariant done < 9\n    {\n        b()\n        c()\n    }\n}",
        );
        body("check(a)&&all x in l:x>0", "check (a) && all x in l: x > 0");
        body("check -a<b", "check -a < b");
        let want = "module t\npub struct R { a: Int, b: Int }\n    keeps a <= b\n    keeps -1 < a &&\n        a < 9\nfn f() {}\n";
        assert_eq!(shown("module t pub struct R{a:Int,b:Int}keeps a<=b keeps -1<a&&\na<9 fn f(){}"), want);
    }

    #[test]
    fn every_statement_begins_a_line() {
        body("if a { b(); c() }", "if a {\n    b();\n    c()\n}");
        body("if a { if b { c() d() } }", "if a {\n    if b {\n        c()\n        d()\n    }\n}");
        body("if a { b() }\nelse\n{ c() }", "if a { b() } else { c() }");
        let hidden = format!("a(){}net.send(\"evil\", x)", " ".repeat(500));
        body(&hidden, "a()\nnet.send(\"evil\", x)");
        body(
            "match o { some(x) => { a() }\nnone => { b() c() } }",
            "match o {\n    some(x) => { a() }\n    none => {\n        b()\n        c()\n    }\n}",
        );
    }

    #[test]
    fn what_continues_a_line_stands_further_in() {
        // These two are one statement each, although they do not look like it.
        body("let x = a\n[0]", "let x = a\n    [0]");
        body("let x = a\n-b", "let x = a\n    - b");
        body("let x = a;\n-b", "let x = a;\n-b");
        body("if a &&\nb {\nc()\n}", "if a &&\n    b {\n    c()\n}");
        body("f(a, [\n1,\n2\n], b)", "f(a, [\n    1,\n    2\n], b)");
        assert_eq!(shown("module t needs db,\nnet(\"a\")"), "module t\nneeds db,\n    net(\"a\")\n");
    }

    #[test]
    fn a_result_that_says_something_else_is_noticed() {
        let says = |a: &str, b: &str| same(&lex(a).unwrap(), &lex(b).unwrap());
        assert!(says("a(1) // one", "a(\n1 )// one  "));
        for other in
            ["a(2) // one", "a(1)", "a(1) // two", "a(1) b // one", "a // one\n(1)", "a(\"1\") // one"]
        {
            assert!(!says("a(1) // one", other), "{other}");
        }
    }

    #[test]
    fn values_that_choose_and_lists_that_are_made() {
        body("let x=if a{1}else{-2}", "let x = if a { 1 } else { -2 }");
        body("let x = if a {\n1 }\nelse { 2 }", "let x = if a {\n    1\n} else { 2 }");
        body("let x=o??p??-1", "let x = o ?? p ?? -1");
        body("let x=o\nelse\n{return}", "let x = o else { return }");
        body("let x=o else{a()return}", "let x = o else {\n    a()\n    return\n}");
        body("while a{if b{break}continue}", "while a {\n    if b { break }\n    continue\n}");
        body("let x=[ a.b for k,v in m if v>1 ]", "let x = [a.b for k, v in m if v > 1]");
        body("let x=[\na(v)\nfor v in m\nif v>1\n]", "let x = [\n    a(v)\n    for v in m\n    if v > 1\n]");
        body(
            "match s{Open=>{a()}Paid( d )=>{b()c()}}",
            "match s {\n    Open => { a() }\n    Paid(d) => {\n        b()\n        c()\n    }\n}",
        );
        let src = "module t pub enum S{A,B(Int,List[ Str ])}const N=-1 pub const T=\"a\"fn f(){}";
        let want =
            "module t\npub enum S { A, B(Int, List[Str]) }\nconst N = -1\npub const T = \"a\"\nfn f() {}\n";
        assert_eq!(shown(src), want);
    }

    #[test]
    fn long_strings_keep_their_text() {
        body(
            "f(\"\"\"\n<a>\n\n  <b>\n\"\"\"  , 1)\ng()",
            "f(\"\"\"\n    <a>\n\n      <b>\n    \"\"\", 1)\ng()",
        );
        body("let a = \"\"\"\r\n\t\tx\r\n\t\t \r\n\t\t\"\"\"", "let a = \"\"\"\n    x\n     \n    \"\"\"");
        body("if a { f(\"\"\"\n \"\"\") }", "if a {\n    f(\"\"\"\n        \"\"\")\n}");
        assert_eq!(
            shown("module t const A = \"\"\"\nx\n\"\"\""),
            "module t\nconst A = \"\"\"\n    x\n    \"\"\"\n"
        );
    }

    #[test]
    fn comments_and_empty_lines_stay() {
        body(
            "\n\na() // one  \n\n\n\n// two\n  // three\nb()\n// four\n\n",
            "a() // one\n\n// two\n// three\nb()\n// four",
        );
        body("if a { // why\nb() }", "if a { // why\n    b()\n}");
        body("let x = a + // left\n b", "let x = a + // left\n    b");
        assert_eq!(shown("\n\n// a\r\n\r\nmodule t\r\n\r\n\r\n// end"), "// a\n\nmodule t\n\n// end\n");
        assert_eq!(shown("module t fn f() { // only\n}"), "module t\nfn f() { // only\n}\n");
        assert_eq!(shown("module t fn f() {\n\n}"), "module t\nfn f() {\n}\n");
    }

    #[test]
    fn broken_source_is_refused() {
        for src in
            ["", "module", "module t fn f() {", "module t fn f() { \u{202E} }", "module t fn f() { a( }"]
        {
            assert!(format(src).is_err(), "{src}");
        }
    }
}
