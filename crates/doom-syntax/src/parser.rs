//! Recursive-descent parser (SPEC.md section 4).

use crate::lexer::{lex, Lexed, Tok};
use crate::*;
use std::collections::{BTreeMap, HashSet};

/// Deepest nesting of blocks, brackets and prefix operators. Keeps the parser's own recursion small.
const MAX_NESTING: u32 = 200;
/// Tallest expression tree, which also counts long chains such as `a + b + c + ...`.
const MAX_HEIGHT: u32 = 1_000;

/// Binary operators with their binding strength, loosest first. All are left-associative.
const OPERATORS: [(&str, u8, BinOp); 13] = [
    ("||", 1, BinOp::Or),
    ("&&", 2, BinOp::And),
    ("==", 3, BinOp::Eq),
    ("!=", 3, BinOp::Ne),
    ("<", 4, BinOp::Lt),
    ("<=", 4, BinOp::Le),
    (">", 4, BinOp::Gt),
    (">=", 4, BinOp::Ge),
    ("+", 5, BinOp::Add),
    ("-", 5, BinOp::Sub),
    ("*", 6, BinOp::Mul),
    ("/", 6, BinOp::Div),
    ("%", 6, BinOp::Mod),
];

type Res<T> = Result<T, SyntaxError>;

/// Parses one module.
pub fn parse(src: &str) -> Res<Module> {
    let lexed = lex(src)?;
    let module = Parser::new(&lexed.toks).module()?;
    let mut texts = BTreeMap::new();
    let mut keep = |text, line| {
        texts.entry(text).or_insert(line);
    };
    for (token, line) in lexed.toks {
        match token {
            Tok::Ident(name) => keep(name, line),
            Tok::Str(s) => s.lits.into_iter().chain(s.holes).for_each(|text| keep(text, line)),
            Tok::Kw(_) | Tok::Int(_) | Tok::P(_) | Tok::Eof => {}
        }
    }
    lexed.comments.into_iter().for_each(|c| keep(c.text, c.line));
    Ok(Module { texts, ..module })
}

/// Which tokens begin something, as positions in the list of tokens.
#[derive(Default)]
pub(crate) struct Layout {
    /// Everything after the `module` line.
    pub items: Vec<usize>,
    /// Items, statements and the arms of `match`.
    pub starts: HashSet<usize>,
    /// Inner blocks come before the ones around them.
    pub blocks: Vec<Block>,
    /// Tokens that stand on the line of the one before.
    pub joined: Vec<usize>,
    /// Each `requires` and `ensures`.
    pub contracts: Vec<usize>,
    /// The braces that open a body after them, which stand on a line of their own.
    pub apart: Vec<usize>,
}

/// `{ ... }` with statements, or with the arms of a `match`.
pub(crate) struct Block {
    pub open: usize,
    pub close: usize,
    pub parts: Vec<usize>,
    /// Whether it holds statements.
    pub body: bool,
}

pub(crate) fn layout(lexed: &Lexed) -> Res<Layout> {
    let mut parser = Parser::new(&lexed.toks);
    parser.module()?;
    Ok(parser.layout)
}

struct Parser<'a> {
    toks: &'a [(Tok, u32)],
    at: usize,
    nesting: u32,
    ids: u32,
    /// Off in `if`, `while`, `for` and `match` headers, where `Name {` starts the block instead.
    struct_literals: bool,
    layout: Layout,
}

impl<'a> Parser<'a> {
    fn new(toks: &'a [(Tok, u32)]) -> Self {
        Parser { toks, at: 0, nesting: 0, ids: 0, struct_literals: true, layout: Layout::default() }
    }

    /// Notes that an item, a statement or an arm begins here.
    fn start(&mut self) -> usize {
        self.layout.starts.insert(self.at);
        self.at
    }

    /// Notes the end of a block whose closing brace was just read.
    fn close(&mut self, open: usize, parts: Vec<usize>, body: bool) {
        self.layout.blocks.push(Block { open, close: self.at - 1, parts, body });
    }

    fn peek(&self) -> &Tok {
        self.toks.get(self.at).map_or(&Tok::Eof, |t| &t.0)
    }

    fn line(&self) -> u32 {
        self.toks.get(self.at).or(self.toks.last()).map_or(0, |t| t.1)
    }

    fn next(&mut self) -> Tok {
        let tok = self.peek().clone();
        self.at += 1;
        tok
    }

    fn is(&self, p: &str) -> bool {
        matches!(self.peek(), Tok::P(q) | Tok::Kw(q) if *q == p)
    }

    /// Consumes the punctuation or keyword `p` if it is next.
    fn accept(&mut self, p: &str) -> bool {
        let yes = self.is(p);
        if yes {
            self.at += 1;
        }
        yes
    }

    fn expected<T>(&self, what: &str) -> Res<T> {
        let msg = format!("expected {what}, found {}", self.peek().describe());
        Err(SyntaxError::new(self.line(), msg))
    }

    fn eat(&mut self, p: &str) -> Res<()> {
        if self.accept(p) {
            Ok(())
        } else {
            self.expected(&format!("'{p}'"))
        }
    }

    fn ident(&mut self) -> Res<String> {
        match self.peek() {
            Tok::Ident(_) => match self.next() {
                Tok::Ident(s) => Ok(s),
                _ => self.expected("a name"),
            },
            _ => self.expected("a name"),
        }
    }

    /// Runs `f` one nesting level down.
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        if self.nesting >= MAX_NESTING {
            return Err(SyntaxError::new(self.line(), "code is nested too deeply"));
        }
        self.nesting += 1;
        let r = f(self);
        self.nesting -= 1;
        r
    }

    /// Runs `f` with struct literals allowed or not.
    fn literals<T>(&mut self, allowed: bool, f: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        let before = std::mem::replace(&mut self.struct_literals, allowed);
        let r = f(self);
        self.struct_literals = before;
        r
    }

    /// `item {"," item} [","] close`, or just `close`.
    fn sequence<T>(&mut self, close: &str, mut item: impl FnMut(&mut Self) -> Res<T>) -> Res<Vec<T>> {
        let mut out = Vec::new();
        while !self.accept(close) {
            out.push(item(self)?);
            if !self.is(close) {
                self.eat(",")?;
            }
        }
        Ok(out)
    }

    fn module(&mut self) -> Res<Module> {
        self.start();
        self.eat("module")?;
        let name = self.ident()?;
        let (mut imports, mut needs) = (Vec::new(), Vec::new());
        let (mut structs, mut functions) = (Vec::new(), Vec::new());
        let (mut routes, mut logins) = (Vec::new(), Vec::new());
        loop {
            let line = self.line();
            if self.is("import") || self.is("needs") {
                let at = self.start();
                self.layout.items.push(at);
            }
            if self.accept("import") {
                imports.push(Import { name: self.ident()?, line });
            } else if self.accept("needs") {
                needs.push(self.need()?);
                while self.accept(",") {
                    needs.push(self.need()?);
                }
            } else {
                break;
            }
        }
        while *self.peek() != Tok::Eof {
            if self.is("import") || self.is("needs") {
                let msg = "'import' and 'needs' come before the first function or struct";
                return Err(SyntaxError::new(self.line(), msg));
            }
            let at = self.start();
            self.layout.items.push(at);
            if self.word("route") {
                routes.push(self.route()?);
                continue;
            }
            if self.word("login") {
                logins.push(self.login()?);
                continue;
            }
            let public = self.accept("pub");
            if self.is("struct") {
                structs.push(self.structure(public)?);
            } else {
                functions.push(self.function(public)?);
            }
        }
        Ok(Module { name, imports, needs, structs, functions, routes, logins, texts: BTreeMap::new() })
    }

    /// Whether a word with a meaning only in this place is next. It stays free as a name elsewhere.
    fn word(&self, word: &str) -> bool {
        matches!(self.peek(), Tok::Ident(name) if name == word)
    }

    fn route(&mut self) -> Res<Route> {
        let line = self.line();
        self.at += 1;
        let method = self.ident()?;
        let path = self.path("the path of the route, such as \"/users/{name}\"")?;
        let access = if self.word("public") {
            self.at += 1;
            Access::Public
        } else if self.word("login") {
            self.at += 1;
            Access::Login
        } else if self.word("guard") {
            self.at += 1;
            self.eat("(")?;
            let by = self.dotted_name()?;
            self.eat(")")?;
            Access::Guard(by)
        } else {
            return self.expected("who may use the route: 'public', 'login' or 'guard(function)'");
        };
        let shared = access != Access::Public && self.word("shared");
        self.at += usize::from(shared);
        self.eat("=>")?;
        Ok(Route { method, path, access, shared, handler: self.dotted_name()?, line })
    }

    fn login(&mut self) -> Res<Login> {
        let line = self.line();
        self.at += 1;
        let path = self.path("the path of the log-in page, such as \"/login\"")?;
        self.eat("=>")?;
        let account = self.dotted_name()?;
        self.eat(",")?;
        Ok(Login { path, account, page: self.dotted_name()?, line })
    }

    fn path(&mut self, what: &str) -> Res<StrLit> {
        let Tok::Str(path) = self.peek() else {
            return self.expected(what);
        };
        let path = path.clone();
        self.at += 1;
        Ok(path)
    }

    fn structure(&mut self, public: bool) -> Res<Struct> {
        let line = self.line();
        self.eat("struct")?;
        let name = self.ident()?;
        self.eat("{")?;
        let fields = self.sequence("}", Self::param)?;
        Ok(Struct { name, public, fields, line })
    }

    fn param(&mut self) -> Res<Param> {
        let name = self.ident()?;
        if !self.accept(":") {
            return self.expected(&format!("a type for '{name}', written '{name}: Type'"));
        }
        Ok(Param { name, ty: self.type_expr()? })
    }

    fn type_expr(&mut self) -> Res<TypeExpr> {
        self.nested(|p| {
            let line = p.line();
            let name = p.dotted_name()?;
            let mut arg = None;
            if p.accept("[") {
                arg = Some(Box::new(p.type_expr()?));
                p.eat("]")?;
            }
            Ok(TypeExpr { name, arg, line })
        })
    }

    fn need(&mut self) -> Res<Need> {
        let line = self.line();
        let cap = self.dotted_name()?;
        let mut params = Vec::new();
        if self.accept("(") {
            params.push(self.plain()?);
            while self.accept(",") {
                params.push(self.plain()?);
            }
            self.eat(")")?;
        }
        Ok(Need { cap, params, line })
    }

    fn plain(&mut self) -> Res<String> {
        match self.peek() {
            Tok::Str(s) => match s.plain().map(String::from) {
                Some(text) => {
                    self.at += 1;
                    Ok(text)
                }
                None => self.expected("a plain string without interpolation"),
            },
            _ => self.expected("a string"),
        }
    }

    fn dotted_name(&mut self) -> Res<String> {
        let mut name = self.ident()?;
        if self.accept(".") {
            name.push('.');
            name.push_str(&self.ident()?);
        }
        Ok(name)
    }

    fn function(&mut self, public: bool) -> Res<Function> {
        let line = self.line();
        self.eat("fn")?;
        let name = self.ident()?;
        self.eat("(")?;
        let params = self.sequence(")", Self::param)?;
        let result = if self.accept("->") { Some(self.type_expr()?) } else { None };
        let mut contracts = Vec::new();
        while self.word("requires") || self.word("ensures") {
            let at = self.start();
            self.layout.contracts.push(at);
            let (ensures, line) = (self.word("ensures"), self.line());
            self.at += 1;
            contracts.push(Contract { ensures, cond: self.header()?, line });
        }
        if !contracts.is_empty() {
            self.layout.apart.push(self.at);
        }
        let body = self.block()?;
        Ok(Function { name, public, params, result, contracts, body, line })
    }

    fn block(&mut self) -> Res<Vec<Stmt>> {
        self.nested(|p| {
            let open = p.at;
            p.eat("{")?;
            p.literals(true, |p| {
                let (mut out, mut starts) = (Vec::new(), Vec::new());
                while !p.accept("}") {
                    starts.push(p.start());
                    out.push(p.stmt()?);
                }
                p.close(open, starts, true);
                Ok(out)
            })
        })
    }

    /// The expression in the header of `if`, `while`, `for` and `match`.
    fn header(&mut self) -> Res<Expr> {
        self.literals(false, Self::expr)
    }

    /// An expression inside brackets of its own.
    fn inner(&mut self) -> Res<Expr> {
        self.literals(true, Self::expr)
    }

    /// `{ some(name) => arm, none => arm }`, in either order. `arm` also says whether a comma must
    /// follow it when another arm comes next.
    fn arms<T>(&mut self, mut arm: impl FnMut(&mut Self) -> Res<(T, bool)>) -> Res<((String, T), T)> {
        let line = self.line();
        let (open, mut starts) = (self.at, Vec::new());
        self.eat("{")?;
        let (mut some, mut none) = (None, None);
        while !self.accept("}") {
            starts.push(self.start());
            let again = if self.accept("some") {
                self.eat("(")?;
                let name = self.ident()?;
                self.eat(")")?;
                self.eat("=>")?;
                let (body, comma) = self.literals(true, &mut arm)?;
                (some.replace((name, body)).is_some(), comma)
            } else if self.accept("none") {
                self.eat("=>")?;
                let (body, comma) = self.literals(true, &mut arm)?;
                (none.replace(body).is_some(), comma)
            } else {
                return self.expected("'some(name)' or 'none'");
            };
            if again.0 {
                return Err(SyntaxError::new(line, "a match has one 'some' arm and one 'none' arm"));
            }
            if !self.accept(",") && again.1 && !self.is("}") {
                return self.expected("','");
            }
        }
        self.close(open, starts, false);
        match (some, none) {
            (Some(some), Some(none)) => Ok((some, none)),
            _ => Err(SyntaxError::new(line, "a match needs both a 'some(name)' arm and a 'none' arm")),
        }
    }

    fn match_stmt(&mut self, line: u32) -> Res<Stmt> {
        self.nested(|p| {
            p.eat("match")?;
            let value = p.header()?;
            let (some, none) = p.arms(|p| {
                if p.is("{") {
                    return Ok((p.block()?, false));
                }
                let line = p.line();
                Ok((vec![Stmt { kind: StmtKind::Expr(p.expr()?), line }], true))
            })?;
            Ok(Stmt { kind: StmtKind::Match(value, some, none), line })
        })
    }

    fn for_stmt(&mut self, line: u32) -> Res<Stmt> {
        self.eat("for")?;
        let mut item = self.ident()?;
        let mut key = None;
        if self.accept(",") {
            key = Some(std::mem::replace(&mut item, self.ident()?));
        }
        self.eat("in")?;
        let over = self.header()?;
        let body = self.block()?;
        Ok(Stmt { kind: StmtKind::For(For { key, item, over, body }), line })
    }

    fn stmt(&mut self) -> Res<Stmt> {
        let line = self.line();
        let assigns = matches!(self.toks.get(self.at + 1), Some((Tok::P("="), _)));
        let kind = if self.accept("let") {
            let name = self.ident()?;
            self.eat("=")?;
            StmtKind::Let(name, self.expr()?)
        } else if self.is("if") {
            return self.if_stmt();
        } else if self.is("match") {
            return self.match_stmt(line);
        } else if self.is("for") {
            return self.for_stmt(line);
        } else if self.accept("while") {
            let cond = self.header()?;
            return Ok(Stmt { kind: StmtKind::While(cond, self.block()?), line });
        } else if self.accept("return") {
            let bare = self.is("}") || self.is(";");
            StmtKind::Return(if bare { None } else { Some(self.expr()?) })
        } else if assigns && matches!(self.peek(), Tok::Ident(_)) {
            let name = self.ident()?;
            self.eat("=")?;
            StmtKind::Assign(name, self.expr()?)
        } else {
            let e = self.expr()?;
            if self.is("=") {
                let msg = "only a variable can be assigned; lists and structs never change (see 'with')";
                return Err(SyntaxError::new(self.line(), msg));
            }
            StmtKind::Expr(e)
        };
        self.accept(";");
        Ok(Stmt { kind, line })
    }

    fn if_stmt(&mut self) -> Res<Stmt> {
        self.nested(|p| {
            let line = p.line();
            p.eat("if")?;
            let cond = p.header()?;
            let then = p.block()?;
            if p.is("else") {
                p.layout.joined.push(p.at);
            }
            let other = if !p.accept("else") {
                Vec::new()
            } else if p.is("if") {
                vec![p.if_stmt()?]
            } else {
                p.block()?
            };
            Ok(Stmt { kind: StmtKind::If(cond, then, other), line })
        })
    }

    fn node(&mut self, kind: ExprKind, line: u32, below: u32) -> Res<Expr> {
        if below >= MAX_HEIGHT {
            return Err(SyntaxError::new(line, "expression is too large; split it with 'let'"));
        }
        self.ids += 1;
        Ok(Expr { kind, line, id: self.ids, height: below + 1 })
    }

    fn expr(&mut self) -> Res<Expr> {
        self.nested(|p| p.binary(0))
    }

    /// Operators at least as strong as `min`, by precedence climbing.
    fn binary(&mut self, min: u8) -> Res<Expr> {
        let mut left = self.unary()?;
        loop {
            let line = self.line();
            let found = OPERATORS.iter().find(|(p, strength, _)| *strength >= min && self.is(p));
            let Some((_, strength, op)) = found else {
                return Ok(left);
            };
            self.at += 1;
            let right = self.binary(strength + 1)?;
            let below = left.height.max(right.height);
            left = self.node(ExprKind::Binary(*op, Box::new(left), Box::new(right)), line, below)?;
        }
    }

    fn unary(&mut self) -> Res<Expr> {
        let line = self.line();
        let op = if self.accept("-") {
            UnOp::Neg
        } else if self.accept("!") {
            UnOp::Not
        } else {
            return self.postfix();
        };
        let e = self.nested(Self::unary)?;
        let below = e.height;
        self.node(ExprKind::Unary(op, Box::new(e)), line, below)
    }

    fn postfix(&mut self) -> Res<Expr> {
        let mut e = self.primary()?;
        loop {
            let line = self.line();
            e = if self.accept("[") {
                self.index(e, line)?
            } else if self.accept(".") {
                self.field(e, line)?
            } else if self.accept("with") {
                self.with(e, line)?
            } else {
                return Ok(e);
            }
        }
    }

    fn index(&mut self, base: Expr, line: u32) -> Res<Expr> {
        let i = self.inner()?;
        self.eat("]")?;
        let below = base.height.max(i.height);
        self.node(ExprKind::Index(Box::new(base), Box::new(i)), line, below)
    }

    fn field(&mut self, base: Expr, line: u32) -> Res<Expr> {
        let name = self.ident()?;
        if self.is("(") {
            let msg = format!("'{name}' cannot be called here; only functions and built-ins can be called");
            return Err(SyntaxError::new(line, msg));
        }
        let below = base.height;
        self.node(ExprKind::Field(Box::new(base), name), line, below)
    }

    fn with(&mut self, base: Expr, line: u32) -> Res<Expr> {
        self.eat("{")?;
        let fields = self.field_values()?;
        if fields.is_empty() {
            return Err(SyntaxError::new(line, "'with' needs at least one field"));
        }
        let below = tallest(fields.iter().map(|f| &f.1)).max(base.height);
        self.node(ExprKind::With(Box::new(base), fields), line, below)
    }

    /// `name: value, ...}`, after the opening brace.
    fn field_values(&mut self) -> Res<Vec<(String, Expr)>> {
        self.sequence("}", |p| {
            let name = p.ident()?;
            p.eat(":")?;
            Ok((name, p.inner()?))
        })
    }

    /// Whether the tokens from the current one on are `p`; `""` stands for any name.
    fn ahead(&self, p: &[&str]) -> bool {
        p.iter().enumerate().all(|(i, want)| match self.toks.get(self.at + i) {
            Some((Tok::Ident(name), _)) => want.is_empty() || name == want,
            Some((Tok::P(q), _)) => q == want,
            _ => false,
        })
    }

    // One small function per form keeps the stack used by each level of nesting small.
    fn primary(&mut self) -> Res<Expr> {
        let line = self.line();
        if self.ahead(&["db", ".", "query", "["]) {
            return self.typed(ExprKind::Query, line);
        }
        if self.ahead(&["json", ".", "parse", "["]) {
            return self.typed(ExprKind::Parse, line);
        }
        if self.ahead(&["json", ".", "read", "["]) {
            return self.typed(ExprKind::Read, line);
        }
        if self.ahead(&["", "("]) || self.ahead(&["", ".", "", "("]) {
            return self.call(line);
        }
        if self.struct_literals && (self.ahead(&["", "{"]) || self.ahead(&["", ".", "", "{"])) {
            return self.struct_literal(line);
        }
        if self.accept("(") {
            let e = self.inner()?;
            self.eat(")")?;
            return Ok(e);
        }
        if self.accept("[") {
            return self.list(line);
        }
        if self.accept("some") {
            return self.some(line);
        }
        if self.accept("match") {
            return self.nested(|p| p.match_expr(line));
        }
        self.atom(line)
    }

    /// A call that names a type in brackets.
    fn typed(&mut self, kind: fn(TypeExpr, Vec<Expr>) -> ExprKind, line: u32) -> Res<Expr> {
        self.at += 4;
        let ty = self.type_expr()?;
        self.eat("]")?;
        self.eat("(")?;
        let args = self.sequence(")", Self::inner)?;
        let below = tallest(&args);
        self.node(kind(ty, args), line, below)
    }

    fn call(&mut self, line: u32) -> Res<Expr> {
        let name = self.dotted_name()?;
        self.eat("(")?;
        let args = self.sequence(")", Self::inner)?;
        let below = tallest(&args);
        self.node(ExprKind::Call(name, args), line, below)
    }

    fn struct_literal(&mut self, line: u32) -> Res<Expr> {
        let name = self.dotted_name()?;
        self.eat("{")?;
        let fields = self.field_values()?;
        let below = tallest(fields.iter().map(|f| &f.1));
        self.node(ExprKind::Struct(name, fields), line, below)
    }

    fn list(&mut self, line: u32) -> Res<Expr> {
        let items = self.sequence("]", Self::inner)?;
        let below = tallest(&items);
        self.node(ExprKind::List(items), line, below)
    }

    fn some(&mut self, line: u32) -> Res<Expr> {
        self.eat("(")?;
        let e = self.inner()?;
        self.eat(")")?;
        let below = e.height;
        self.node(ExprKind::Some(Box::new(e)), line, below)
    }

    fn match_expr(&mut self, line: u32) -> Res<Expr> {
        let value = self.header()?;
        let ((name, some), none) = self.arms(|p| {
            if p.is("{") {
                return p.expected("a value, because this match is used as one");
            }
            Ok((p.expr()?, true))
        })?;
        let below = tallest([&value, &some, &none]);
        self.node(ExprKind::Match(Box::new(value), name, Box::new(some), Box::new(none)), line, below)
    }

    fn atom(&mut self, line: u32) -> Res<Expr> {
        let kind = match self.peek() {
            Tok::Ident(name) => ExprKind::Var(name.clone()),
            Tok::Int(v) => ExprKind::Int(*v),
            Tok::Str(s) => ExprKind::Str(s.clone()),
            Tok::Kw("true") => ExprKind::Bool(true),
            Tok::Kw("false") => ExprKind::Bool(false),
            Tok::Kw("none") => ExprKind::None,
            _ => return self.expected("an expression"),
        };
        self.at += 1;
        self.node(kind, line, 0)
    }
}

fn tallest<'a>(items: impl IntoIterator<Item = &'a Expr>) -> u32 {
    items.into_iter().map(|e| e.height).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(src: &str) -> Vec<Stmt> {
        parse(&format!("module t fn main() {{ {src} }}")).unwrap().functions.remove(0).body
    }

    /// A fully bracketed rendering, to check precedence and associativity.
    fn show(e: &Expr) -> String {
        match &e.kind {
            ExprKind::Int(n) => n.to_string(),
            ExprKind::Var(v) => v.clone(),
            ExprKind::Unary(op, e) => format!("({op:?} {})", show(e)),
            ExprKind::Binary(op, l, r) => format!("({} {op:?} {})", show(l), show(r)),
            ExprKind::Index(l, i) => format!("{}[{}]", show(l), show(i)),
            ExprKind::Field(..) => "Field(".into(),
            other => format!("{other:?}"),
        }
    }

    fn shown(src: &str) -> String {
        match &body(src)[0].kind {
            StmtKind::Expr(e) => show(e),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn precedence_and_associativity() {
        assert_eq!(shown("a - b - c * 2"), "((a Sub b) Sub (c Mul 2))");
        assert_eq!(shown("a || b && c == d < 1"), "(a Or (b And (c Eq (d Lt 1))))");
        assert_eq!(shown("-a[0][1]"), "(Neg a[0][1])");
        assert_eq!(shown("!-a % (b + 1)"), "((Not (Neg a)) Mod (b Add 1))");
    }

    #[test]
    fn statements_continue_across_newlines_unless_separated() {
        assert_eq!(body("let x = a\n[0]").len(), 1);
        assert_eq!(body("let x = a;\n[0]").len(), 2);
        assert_eq!(body("return; return").len(), 2);
        assert_eq!(body("x = 1 y == 2").len(), 2);
    }

    #[test]
    fn else_if_chains_nest() {
        let StmtKind::If(_, _, other) = &body("if a { } else if b { } else { x = 1 }")[0].kind else {
            panic!()
        };
        assert!(matches!(other[0].kind, StmtKind::If(..)));
    }

    #[test]
    fn types_and_structs() {
        let m = parse("module t struct User { id: Int, tags: List[Option[Str]], } fn f(u: User) -> Map[Int] { } fn main() { }").unwrap();
        assert_eq!(m.structs[0].fields.len(), 2);
        let tags = &m.structs[0].fields[1].ty;
        assert_eq!(
            (tags.name.as_str(), tags.arg.as_ref().unwrap().arg.as_ref().unwrap().name.as_str()),
            ("List", "Str")
        );
        assert_eq!(m.functions[0].result.as_ref().unwrap().name, "Map");
        assert!(m.functions[1].result.is_none());
    }

    #[test]
    fn imports_and_public_names() {
        let src = "module t import a needs db import b pub struct S { x: a.T } pub fn f() -> List[a.T] { } fn main() { }";
        let m = parse(src).unwrap();
        assert_eq!(m.imports.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!((m.needs.len(), m.structs[0].public), (1, true));
        assert_eq!(m.structs[0].fields[0].ty.name, "a.T");
        assert_eq!(m.functions.iter().map(|f| f.public).collect::<Vec<_>>(), [true, false]);
        assert!(shown("a.T { x: 1 }").starts_with("Struct(\"a.T\""));
        assert!(matches!(&body("if a.t { }")[0].kind, StmtKind::If(..)));
        for bad in
            ["import a.b", "import \"a\"", "fn f() { } import a", "pub import a", "pub needs db", "pub pub"]
        {
            assert!(parse(&format!("module t {bad} fn main() {{ }}")).is_err(), "{bad}");
        }
    }

    #[test]
    fn dots_are_calls_or_fields() {
        assert!(shown("fs.read(p)").starts_with("Call(\"fs.read\""));
        assert!(shown("db.query[User](\"x\")").starts_with("Query("));
        assert!(shown("json.parse[List[User]](x)").starts_with("Parse("));
        assert!(shown("json.read[List[User]](x)").starts_with("Read("));
        assert!(shown("f(x).name").starts_with("Field(") && shown("a.b.c").starts_with("Field("));
        assert_eq!(shown("a.b[0] + 1"), "(Field([0] Add 1)");
        assert!(shown("u with { a: 1 } with { b: 2 }").starts_with("With("));
    }

    #[test]
    fn struct_literals_do_not_swallow_blocks() {
        assert!(matches!(&body("if x == y { }")[0].kind, StmtKind::If(..)));
        assert!(matches!(&body("while a { }")[0].kind, StmtKind::While(..)));
        assert!(matches!(&body("for x in xs { }")[0].kind, StmtKind::For(..)));
        assert!(matches!(&body("if x == (P { a: 1 }) { let q = P { a: 1 } }")[0].kind, StmtKind::If(..)));
        assert!(matches!(&body("let p = P { }")[0].kind, StmtKind::Let(..)));
    }

    #[test]
    fn matches_are_statements_or_values() {
        let StmtKind::Match(_, (name, some), none) =
            &body("match v { none => f(), some(x) => { g() h() } }")[0].kind
        else {
            panic!()
        };
        assert_eq!((name.as_str(), some.len(), none.len()), ("x", 2, 1));
        assert!(matches!(
            &body("let a = 1 + match v { some(x) => x, none => 0 }")[0].kind,
            StmtKind::Let(..)
        ));
        for bad in [
            "match v { some(x) => 1 }",
            "match v { none => 1, none => 2 }",
            "match v { some(x) => 1 none => 2 }",
            "match v { some(x) => 1, none => 2, some(y) => 3 }",
            "match v { 1 => 1 }",
            "let a = match v { some(x) => { } none => 1 }",
        ] {
            assert!(parse(&format!("module t fn main() {{ {bad} }}")).is_err(), "{bad}");
        }
    }

    #[test]
    fn nothing_but_a_variable_is_assigned() {
        for bad in ["u.name = 1", "a[0] = 1", "u with { }", "let some = 1", "for in in x { }"] {
            assert!(parse(&format!("module t fn main() {{ {bad} }}")).is_err(), "{bad}");
        }
    }

    #[test]
    fn syntax_errors_carry_the_line() {
        for (src, line) in [
            ("module t\nfn main() { x.y.z() }", 2),
            ("module t\nfn main() { }\nfn f(x) { }", 3),
            ("module t\nfn main() {\n let = 1 }", 3),
            ("module t fn main() {", 1),
            ("module t needs net(\"{x}\") fn main() { }", 1),
            ("module t needs net() fn main() { }", 1),
            ("fn main() { }", 1),
            ("", 1),
        ] {
            assert_eq!(parse(src).unwrap_err().line, line, "{src}");
        }
    }

    #[test]
    fn hostile_nesting_is_an_error_not_a_crash() {
        for (open, close) in [
            ("(", ")"),
            ("[", "]"),
            ("-", ""),
            ("!", ""),
            ("f(", ")"),
            ("a[", "]"),
            ("some(", ")"),
            ("S { a: ", "}"),
            ("match a { none => 1, some(x) => ", "}"),
        ] {
            let src =
                format!("module t fn main() {{ x = {}1{} }}", open.repeat(100_000), close.repeat(100_000));
            assert!(parse(&src).is_err(), "{open}");
        }
        let src = format!("module t fn main() {{ x = 1{} }}", " + 1".repeat(100_000));
        assert!(parse(&src).is_err());
        let src = format!("module t fn main() {{ x = a{} }}", "[0]".repeat(100_000));
        assert!(parse(&src).is_err());
        for step in [".a", " with { a: 1 }"] {
            let src = format!("module t fn main() {{ x = a{} }}", step.repeat(100_000));
            assert!(parse(&src).is_err());
        }
        let src = format!("module t fn f(x: {}Int) {{ }}", "List[".repeat(100_000));
        assert!(parse(&src).is_err());
        let src = format!("module t fn main() {}", "{ if a ".repeat(100_000));
        assert!(parse(&src).is_err());
        let src = format!("module t fn main() {{ if a {{ }} {} }}", "else if a { } ".repeat(100_000));
        assert!(parse(&src).is_err());
    }
}
