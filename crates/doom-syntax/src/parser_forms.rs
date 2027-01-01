//! How [`super::Parser`] reads constants, enums, strings with values in them, and the short ways to choose a
//! value or to make a list.

use super::{tallest, Parser, Res};
use crate::lexer::{Text, Tok};
use crate::*;

/// Most variants of one enum.
const MAX_VARIANTS: usize = 1_000;

/// Whether it is a name such as `State`. All enums and their variants have one, so that nobody takes a
/// variant in a `match` for a new variable.
pub(super) fn capital(tok: &Tok) -> bool {
    matches!(tok, Tok::Ident(name) if name.starts_with(|c: char| c.is_ascii_uppercase()))
}

impl Parser<'_> {
    /// `enum Name { One, Two(Type, Type) }`.
    pub(super) fn enumeration(&mut self, public: bool) -> Res<Enum> {
        let line = self.line();
        self.at += 1;
        let name = self.capital("an enum")?;
        self.eat("{")?;
        let variants = self.sequence("}", |p| {
            let line = p.line();
            let name = p.capital("a variant")?;
            let brackets = p.accept("(");
            let values = if brackets { p.sequence(")", Self::type_expr)? } else { Vec::new() };
            if brackets && values.is_empty() {
                return p.wrong(format!("a variant that holds nothing is written '{name}' without brackets"));
            }
            Ok(Variant { name, values, line })
        })?;
        if variants.is_empty() {
            return Err(SyntaxError::new(line, format!("the enum '{name}' needs at least one variant")));
        }
        if variants.len() > MAX_VARIANTS {
            let msg = format!("the enum '{name}' has more than {MAX_VARIANTS} variants");
            return Err(SyntaxError::new(line, msg));
        }
        Ok(Enum { name, public, variants, line })
    }

    pub(super) fn capital(&mut self, what: &str) -> Res<String> {
        if matches!(self.peek(), Tok::Ident(_)) && !capital(self.peek()) {
            return self.wrong(format!("the name of {what} begins with a capital letter"));
        }
        self.ident()
    }

    /// `const NAME = literal`, or a list of literals.
    pub(super) fn constant(&mut self, public: bool) -> Res<Const> {
        let line = self.line();
        self.at += 1;
        let name = self.ident()?;
        if self.is(":") {
            return self.wrong("a constant has no written type; write 'const NAME = value'");
        }
        self.eat("=")?;
        let from = self.line();
        let value = if self.accept("[") {
            let items = self.sequence("]", |p| {
                let line = p.line();
                p.literal(line)
            })?;
            if items.is_empty() {
                return self.wrong("a list that is a constant has at least one item");
            }
            self.node(ExprKind::List(items), from, 1)?
        } else {
            self.literal(from)?
        };
        if matches!(self.peek(), Tok::P(sign) if *sign != ";") {
            return self.wrong("a constant is one value and no calculation");
        }
        self.accept(";");
        Ok(Const { name, public, value, line })
    }

    /// What a constant can be, or an item of one that is a list.
    fn literal(&mut self, line: u32) -> Res<Expr> {
        let minus = self.accept("-");
        let mut value =
            match self.tok(self.at) {
                Some(Tok::Int(_)) => self.atom(line)?,
                Some(Tok::Str(t)) if !minus && t.plain().is_some() => self.atom(line)?,
                Some(Tok::Kw("true" | "false")) if !minus => self.atom(line)?,
                _ => return self.wrong(
                    "a constant is a number, true, false or a text without holes, or a list of these in [ ]",
                ),
            };
        if let (true, ExprKind::Int(n)) = (minus, &mut value.kind) {
            *n = -*n;
        }
        Ok(value)
    }

    /// A string that begins on `line`, with an expression for each hole.
    pub(super) fn text(&mut self, t: &Text, line: u32) -> Res<StrLit> {
        let mut holes = Vec::with_capacity(t.holes.len());
        for hole in &t.holes {
            let line = line + hole.down;
            let mut names = hole.names.iter().cloned();
            let mut value = self.node(ExprKind::Var(names.next().unwrap_or_default()), line, 0)?;
            for name in names {
                let below = value.height;
                value = self.node(ExprKind::Field(Box::new(value), name), line, below)?;
            }
            holes.push(value);
        }
        Ok(StrLit { lits: t.lits.clone(), holes, line: line + t.down, starts: t.starts.clone() })
    }

    /// `Closed(who, day)`, the beginning of an arm for a variant of an enum.
    pub(super) fn variant(&mut self, names: &mut Vec<String>) -> Res<String> {
        if self.word("_") || self.word("default") || self.is("else") {
            return self.wrong(
                "a match has no arm for everything else; name every variant, so that a new one shows all places \
                 to change",
            );
        }
        if self.word("case") {
            return self.wrong("an arm needs no 'case'; write 'Variant => value'");
        }
        if matches!(self.peek(), Tok::Str(_) | Tok::Int(_) | Tok::Kw("true" | "false") | Tok::P("-")) {
            return self
                .wrong("a match opens an Option or an enum; compare numbers, texts and Bools with 'if'");
        }
        let Tok::Ident(_) = self.peek() else {
            return self.expected("'some(name)', 'none' or a variant of an enum");
        };
        if self.tok(self.at + 1) == Some(&Tok::P(".")) {
            return self.wrong("an arm names only the variant, without its enum: 'Open => ...'");
        }
        let name = self.capital("a variant")?;
        if self.accept("(") {
            *names = self.sequence(")", |p| match p.peek() {
                Tok::Ident(_) => p.ident(),
                _ => p.expected("a name for each value, or '_'"),
            })?;
        }
        Ok(name)
    }

    /// Refuses a statement where a value has to stand.
    pub(super) fn no_statement(&self, advice: &str) -> Res<()> {
        let leaves = |word: &str| self.word(word) && !self.ahead(&[word, "("]);
        let assigns = matches!(self.peek(), Tok::Ident(_)) && self.tok(self.at + 1) == Some(&Tok::P("="));
        if self.is("return") || self.is("let") || leaves("break") || leaves("continue") || assigns {
            return self.wrong(advice);
        }
        Ok(())
    }

    /// `let name = value` or `let name = option else { ... }`.
    pub(super) fn let_stmt(&mut self) -> Res<StmtKind> {
        let name = self.ident()?;
        self.eat("=")?;
        let value = self.expr()?;
        if !self.is("else") {
            return Ok(StmtKind::Let(name, value));
        }
        if self.at.checked_sub(1).and_then(|at| self.tok(at)) == Some(&Tok::P("}")) {
            return self.wrong(
                "this 'else' could belong to the braces before it; put that value into a variable of its own, \
                 and then write 'let name = option else { ... }'",
            );
        }
        self.layout.joined.push(self.at);
        self.at += 1;
        if self.is("if") {
            return self
                .wrong("after 'let name = option else' stands a block that leaves, such as '{ return }'");
        }
        Ok(StmtKind::LetElse(name, value, self.block()?))
    }

    /// `value ?? other` is `match value { some(x) => x, none => other }`.
    pub(super) fn unwrapped(&mut self, value: Expr) -> Res<Expr> {
        let line = self.line();
        self.at += 1;
        let other = self.expr()?;
        let inner = self.node(ExprKind::Var(UNWRAPPED.into()), line, 0)?;
        let below = tallest([&value, &inner, &other]);
        let (value, inner, other) = (Box::new(value), Box::new(inner), Box::new(other));
        self.node(ExprKind::Match(value, UNWRAPPED.into(), inner, other), line, below)
    }

    /// `for item in list if condition]`, after `[value`. There is one value.
    pub(super) fn each(&mut self, mut value: Vec<Expr>, line: u32) -> Res<Expr> {
        self.start();
        self.at += 1;
        let (key, item) = self.visited()?;
        let over = self.expr()?;
        let mut cond = None;
        if self.is("if") {
            self.start();
            self.at += 1;
            cond = Some(self.expr()?);
        }
        if self.is("for") || self.is("if") {
            return self.wrong(
                "a list is made with one 'for' and at most one 'if' after it; use '&&' or a loop for more",
            );
        }
        self.eat("]")?;
        let value = value.remove(0);
        let below = tallest([&over, &value].into_iter().chain(&cond));
        self.node(ExprKind::Each(Box::new(Each { key, item, over, cond, value })), line, below)
    }

    /// `condition { a } else { b }`, after an `if` that is used as a value.
    pub(super) fn if_expr(&mut self, line: u32) -> Res<Expr> {
        let cond = self.header()?;
        let then = self.branch()?;
        if !self.is("else") {
            return self.expected("'else', because an 'if' that is used as a value needs one for each case");
        }
        self.layout.joined.push(self.at);
        self.at += 1;
        if self.is("if") {
            return self.wrong(
                "an 'if' that is used as a value has two cases; write 'else { if ... { a } else { b } }' for three",
            );
        }
        let other = self.branch()?;
        let below = tallest([&cond, &then, &other]);
        self.node(ExprKind::If(Box::new(cond), Box::new(then), Box::new(other)), line, below)
    }

    /// `{ value }`.
    pub(super) fn branch(&mut self) -> Res<Expr> {
        const ONE: &str =
            "each case of an 'if' that is used as a value holds one value; use an 'if' that stands alone \
                           to do more";
        let open = self.at;
        self.eat("{")?;
        self.no_statement(ONE)?;
        if self.is("}") {
            return self.wrong(ONE);
        }
        let start = self.start();
        let value = self.inner()?;
        self.accept(";");
        if !self.accept("}") {
            return self.wrong(ONE);
        }
        self.close(open, vec![start], false);
        Ok(value)
    }
}
