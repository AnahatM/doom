//! Recursive-descent parser (SPEC.md section 4).

#[path = "parser_forms.rs"]
mod forms;
#[path = "parser_tools.rs"]
mod tools;

use crate::lexer::{lex, Lexed, Tok};
use crate::*;
use forms::capital;
use std::collections::{BTreeMap, HashMap, HashSet};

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
    let docs = tools::docs(&lexed);
    let module = Parser { docs, ..Parser::new(&lexed.toks) }.module()?;
    let mut texts = BTreeMap::new();
    let mut keep = |text, line| {
        texts.entry(text).or_insert(line);
    };
    for (token, line) in lexed.toks {
        match token {
            Tok::Ident(name) => keep(name, line),
            Tok::Str(s) => {
                let names = s.holes.into_iter().flat_map(|h| h.names);
                s.lits.into_iter().chain(names).for_each(|text| keep(text, line));
            }
            Tok::Kw(_) | Tok::Int(_) | Tok::P(_) | Tok::Eof => {}
        }
    }
    lexed.comments.into_iter().for_each(|c| keep(c.text, c.line));
    Ok(Module { texts, ..module })
}

/// Parses an expression that stands in no source. Its nodes have the numbers from `first` on, so that they are
/// not mistaken for others, and all of them stand in `line`.
pub fn expression(text: &str, first: u32, line: u32) -> Res<Expr> {
    let mut toks = lex(text)?.toks;
    toks.iter_mut().for_each(|t| t.1 = line);
    let mut parser = Parser::new(&toks);
    parser.ids = first;
    let e = parser.expr()?;
    if *parser.peek() == Tok::Eof {
        Ok(e)
    } else {
        parser.expected("the end of the expression")
    }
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
    /// Each word that begins a line with a contract, such as `requires`, `invariant` and `keeps`.
    pub contracts: Vec<usize>,
    /// The braces that open a body after them, which stand on a line of their own.
    pub apart: Vec<usize>,
    /// Each `check` that begins a claim.
    pub checks: Vec<usize>,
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
    /// How many loops are around this place in the function.
    loops: u32,
    /// Where this statement begins, and the one before it.
    begun: [usize; 2],
    /// What `check` names in this module, once somebody asks.
    check: Option<Named>,
    layout: Layout,
    /// What `///` says about the token at each position.
    docs: HashMap<usize, String>,
}

/// The arms of a `match`.
enum Arms<T> {
    Option((String, T), T),
    Enum(Vec<Arm<T>>),
}

/// Where a word with a meaning of its own is the name of something.
#[derive(Clone, Copy, Default)]
struct Named {
    function: bool,
    variable: bool,
}

impl Named {
    fn find(toks: &[(Tok, u32)], word: &str) -> Named {
        let mut found = Named::default();
        for (i, _) in
            toks.iter().enumerate().filter(|(_, t)| matches!(&t.0, Tok::Ident(name) if name == word))
        {
            let before = i.checked_sub(1).and_then(|i| toks.get(i)).map(|t| &t.0);
            let bound = i.checked_sub(2).and_then(|i| toks.get(i)).map(|t| &t.0) == Some(&Tok::Kw("some"));
            found.function |= before == Some(&Tok::Kw("fn"));
            let after = toks.get(i + 1).map(|t| &t.0);
            // Among others in brackets, it can be the name that an arm gives to what a variant holds.
            let listed =
                matches!(before, Some(Tok::P("(" | ","))) && matches!(after, Some(Tok::P(")" | ",")));
            found.variable |= bound
                || listed
                || matches!(before, Some(Tok::Kw("let" | "for")))
                || after == Some(&Tok::P(":"));
        }
        found
    }
}

impl<'a> Parser<'a> {
    fn new(toks: &'a [(Tok, u32)]) -> Self {
        let (check, layout, docs) = (None, Layout::default(), HashMap::new());
        let (struct_literals, loops, begun) = (true, 0, [0; 2]);
        Parser { toks, at: 0, nesting: 0, ids: 0, struct_literals, loops, begun, check, layout, docs }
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

    fn tok(&self, at: usize) -> Option<&'a Tok> {
        self.toks.get(at).map(|t| &t.0)
    }

    fn wrong<T>(&self, msg: impl Into<String>) -> Res<T> {
        Err(SyntaxError::new(self.line(), msg))
    }

    fn expected<T>(&self, what: &str) -> Res<T> {
        let [now, last] = self.begun;
        let begun = self.tok(if now == self.at { last } else { now });
        let near = |by: isize| self.at.checked_add_signed(by).and_then(|at| self.tok(at));
        let advice = slips::unexpected(near, begun).map_or(String::new(), |advice| format!("; {advice}"));
        self.wrong(format!("expected {what}, found {}{advice}", self.peek().describe()))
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

    /// Whether `pub import` is next.
    fn passes_on(&self) -> bool {
        self.is("pub") && matches!(self.tok(self.at + 1), Some(Tok::Kw("import")))
    }

    fn module(&mut self) -> Res<Module> {
        self.start();
        let doc = self.doc();
        self.eat("module")?;
        let name = self.ident()?;
        let (mut imports, mut needs) = (Vec::new(), Vec::new());
        let (mut structs, mut functions) = (Vec::new(), Vec::new());
        let (mut consts, mut enums) = (Vec::new(), Vec::new());
        let (mut routes, mut logins, mut jobs) = (Vec::new(), Vec::new(), Vec::new());
        let mut migrations = Vec::new();
        let (mut toolboxes, mut tools) = (Vec::new(), Vec::new());
        loop {
            let line = self.line();
            let public = self.passes_on();
            if public || self.is("import") || self.is("needs") {
                let at = self.start();
                self.layout.items.push(at);
            }
            self.at += usize::from(public);
            if self.accept("import") {
                imports.push(Import { name: self.ident()?, public, line });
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
            if self.passes_on() || self.is("import") || self.is("needs") {
                let msg = "'import' and 'needs' come before the first function or struct";
                return Err(SyntaxError::new(self.line(), msg));
            }
            let at = self.start();
            self.layout.items.push(at);
            let doc = self.doc();
            if self.word("route") {
                routes.push(self.route(doc)?);
                continue;
            }
            if self.word("tools") {
                toolboxes.push(self.toolbox()?);
                continue;
            }
            if self.word("tool") {
                tools.push(self.tool(doc)?);
                continue;
            }
            if self.word("login") {
                logins.push(self.login()?);
                continue;
            }
            if self.word("every") || self.word("daily") {
                jobs.push(self.job()?);
                continue;
            }
            if self.word("migrate") {
                migrations.push(self.migration()?);
                continue;
            }
            let public = self.accept("pub");
            if self.is("struct") {
                structs.push(self.structure(public, doc)?);
            } else if self.word("enum") {
                enums.push(self.enumeration(public)?);
            } else if self.word("const") {
                consts.push(self.constant(public)?);
            } else {
                functions.push(self.function(public, doc)?);
            }
        }
        let texts = BTreeMap::new();
        Ok(Module {
            name,
            imports,
            needs,
            consts,
            structs,
            enums,
            functions,
            routes,
            logins,
            jobs,
            migrations,
            toolboxes,
            tools,
            doc,
            texts,
        })
    }

    /// Whether a word with a meaning only in this place is next. It stays free as a name elsewhere.
    fn word(&self, word: &str) -> bool {
        matches!(self.peek(), Tok::Ident(name) if name == word)
    }

    /// Whether such a word was next. It is taken then.
    fn taken(&mut self, word: &str) -> bool {
        let found = self.word(word);
        self.at += usize::from(found);
        found
    }

    fn route(&mut self, doc: String) -> Res<Route> {
        let line = self.line();
        self.at += 1;
        let method = self.ident()?;
        let path = self.path("the path of the route, such as \"/users/{name}\"")?;
        let (access, shared) =
            self.access("who may use the route: 'public', 'login' or 'guard(function)'")?;
        let fresh = if self.taken("fresh") { Some(self.plain()?) } else { None };
        if fresh.is_some() && access != Access::Login {
            return Err(SyntaxError::new(
                line,
                "'fresh' stands only behind 'login', where Doom knows the password",
            ));
        }
        let aside = self.taken("aside");
        let upload = self.taken("upload");
        let json = !upload && self.taken("json");
        let live = self.live()?;
        self.eat("=>")?;
        let handler = self.dotted_name()?;
        Ok(Route { method, path, access, shared, upload, json, live, aside, fresh, handler, doc, line })
    }

    /// `live` or `live "10s"` at the end of a route.
    fn live(&mut self) -> Res<Live> {
        if !self.word("live") {
            return Ok(Live::No);
        }
        self.at += 1;
        Ok(if matches!(self.tok(self.at), Some(Tok::Str(_))) {
            Live::Every(self.plain()?)
        } else {
            Live::Asked
        })
    }

    fn login(&mut self) -> Res<Login> {
        let line = self.line();
        self.at += 1;
        let path = self.path("the path of the log-in page, such as \"/login\"")?;
        let keeper = if self.taken("accounts") {
            let accounts = self.accounts()?;
            self.eat("=>")?;
            Keeper::Runtime(accounts)
        } else {
            self.eat("=>")?;
            let account = self.dotted_name()?;
            self.eat(",")?;
            Keeper::Program(account)
        };
        Ok(Login { path, keeper, page: self.dotted_name()?, line })
    }

    /// What follows the word `accounts`, always in this order.
    fn accounts(&mut self) -> Res<Accounts> {
        let second_factor = self.taken("second_factor").then(|| {
            let required = self.taken("required");
            if required {
                SecondFactor::Required
            } else {
                SecondFactor::Allowed
            }
        });
        let mail = if self.taken("mail") { Some(self.plain()?) } else { None };
        let open = self.taken("open");
        if open && mail.is_none() {
            let msg = "'open' lets everyone make an account with a link by e-mail, so it stands after mail \"https://...\"";
            return Err(SyntaxError::new(self.line(), msg));
        }
        if !self.is("=>") {
            return self.expected("'second_factor', 'mail \"https://...\"', 'open' or '=>', in this order");
        }
        Ok(Accounts { second_factor, mail, open })
    }

    fn job(&mut self) -> Res<Job> {
        let (line, daily) = (self.line(), self.word("daily"));
        self.at += 1;
        let time = self.plain()?;
        self.eat("=>")?;
        Ok(Job { daily, time, handler: self.dotted_name()?, line })
    }

    fn migration(&mut self) -> Res<Migration> {
        let line = self.line();
        self.at += 1;
        if !matches!(self.peek(), Tok::Str(_)) {
            return self.expected("the name of the migration, such as \"001 customers\"");
        }
        let name = self.plain()?;
        self.loops = 0;
        Ok(Migration { name, body: self.block()?, line })
    }

    fn path(&mut self, what: &str) -> Res<StrLit> {
        let line = self.line();
        let Some(Tok::Str(path)) = self.tok(self.at) else {
            return self.expected(what);
        };
        self.at += 1;
        self.text(path, line)
    }

    fn structure(&mut self, public: bool, doc: String) -> Res<Struct> {
        let line = self.line();
        self.eat("struct")?;
        let name = self.ident()?;
        self.eat("{")?;
        let fields = self.sequence("}", Self::param)?;
        Ok(Struct { name, public, fields, keeps: self.claims("keeps")?, doc, line })
    }

    /// Lines such as `invariant total >= 0`, as many as there are.
    fn claims(&mut self, word: &str) -> Res<Vec<Claim>> {
        let mut claims = Vec::new();
        while self.word(word) {
            claims.push(self.claim()?);
        }
        Ok(claims)
    }

    /// A word that begins a line with a contract, and what comes after it.
    fn claim(&mut self) -> Res<Claim> {
        let at = self.start();
        self.layout.contracts.push(at);
        let line = self.line();
        self.at += 1;
        Ok(Claim { cond: self.header()?, line })
    }

    /// The body after lines with contracts, which begins a line then.
    fn body(&mut self, contracts: bool) -> Res<Vec<Stmt>> {
        if contracts {
            self.layout.apart.push(self.at);
        }
        self.block()
    }

    fn param(&mut self) -> Res<Param> {
        let doc = self.doc();
        let name = self.ident()?;
        if !self.accept(":") {
            return self.expected(&format!("a type for '{name}', written '{name}: Type'"));
        }
        Ok(Param { name, ty: self.type_expr()?, doc })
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

    fn function(&mut self, public: bool, doc: String) -> Res<Function> {
        let line = self.line();
        self.eat("fn")?;
        let name = self.ident()?;
        self.eat("(")?;
        let params = self.sequence(")", Self::param)?;
        let result = if self.accept("->") { Some(self.type_expr()?) } else { None };
        let mut contracts = Vec::new();
        while self.word("requires") || self.word("ensures") {
            let ensures = self.word("ensures");
            let Claim { cond, line } = self.claim()?;
            contracts.push(Contract { ensures, cond, line });
        }
        self.loops = 0;
        let body = self.body(!contracts.is_empty())?;
        Ok(Function { name, public, params, result, contracts, body, doc, line })
    }

    fn block(&mut self) -> Res<Vec<Stmt>> {
        self.nested(|p| {
            let open = p.at;
            p.eat("{")?;
            p.literals(true, |p| {
                let (mut out, mut starts) = (Vec::new(), Vec::new());
                while !p.accept("}") {
                    starts.push(p.start());
                    p.begun = [p.at, p.begun[0]];
                    let s = p.stmt()?;
                    if matches!(s.kind, StmtKind::Break | StmtKind::Continue) && !p.is("}") {
                        let msg = "'break' and 'continue' leave the block at once, so nothing can follow them in it";
                        return p.wrong(msg);
                    }
                    out.push(s);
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

    /// `{ some(name) => arm, none => arm }` or `{ Variant(name) => arm, ... }`, in any order. `arm` also says
    /// whether a comma must follow it when another arm comes next.
    fn arms<T>(&mut self, mut arm: impl FnMut(&mut Self) -> Res<(T, bool)>) -> Res<Arms<T>> {
        let line = self.line();
        let (open, mut starts) = (self.at, Vec::new());
        self.eat("{")?;
        let (mut some, mut none, mut variants) = (None, None, Vec::new());
        while !self.accept("}") {
            let at = self.line();
            starts.push(self.start());
            let mut names = Vec::new();
            let (option, variant) = if self.accept("some") {
                self.eat("(")?;
                names.push(self.ident()?);
                self.eat(")")?;
                (true, String::new())
            } else if self.accept("none") {
                (true, String::new())
            } else {
                (false, self.variant(&mut names)?)
            };
            if !self.accept("=>") {
                return self.expected("'=>' between a pattern and what happens then, as in 'none => 0'");
            }
            let (body, comma) = self.literals(true, &mut arm)?;
            let again = match (option, names.pop()) {
                (true, Some(name)) => some.replace((name, body)).is_some(),
                (true, None) => none.replace(body).is_some(),
                (false, last) => {
                    names.extend(last);
                    variants.push(Arm { variant, names, body, line: at });
                    false
                }
            };
            if again {
                return Err(SyntaxError::new(line, "a match has one 'some' arm and one 'none' arm"));
            }
            if !self.accept(",") && comma && !self.is("}") {
                return self.expected("','");
            }
        }
        self.close(open, starts, false);
        match (some, none) {
            (None, None) if !variants.is_empty() => Ok(Arms::Enum(variants)),
            (Some(some), Some(none)) if variants.is_empty() => Ok(Arms::Option(some, none)),
            _ => Err(SyntaxError::new(
                line,
                "a match on an Option needs a 'some(name)' arm and a 'none' arm and no other, and a match on an \
                 enum needs an arm for each variant",
            )),
        }
    }

    fn match_stmt(&mut self, line: u32) -> Res<Stmt> {
        self.nested(|p| {
            p.eat("match")?;
            let value = p.header()?;
            let arms = p.arms(|p| {
                if p.is("{") {
                    return Ok((p.block()?, false));
                }
                p.no_statement("an arm that does more than give a value has braces: '=> { return x }'")?;
                let line = p.line();
                Ok((vec![Stmt { kind: StmtKind::Expr(p.expr()?), line }], true))
            })?;
            let kind = match arms {
                Arms::Option(some, none) => StmtKind::Match(value, some, none),
                Arms::Enum(arms) => StmtKind::Choose(value, arms),
            };
            Ok(Stmt { kind, line })
        })
    }

    fn for_stmt(&mut self, line: u32) -> Res<Stmt> {
        self.eat("for")?;
        let (key, item) = self.visited()?;
        let over = self.header()?;
        let invariants = self.claims("invariant")?;
        if self.word("decreases") {
            return self.wrong("a 'for' always ends, so it needs no 'decreases'");
        }
        let body = self.repeated(!invariants.is_empty())?;
        Ok(Stmt { kind: StmtKind::For(Box::new(For { key, item, over, invariants, body })), line })
    }

    /// `item in` or `key, item in`, after a `for`.
    fn visited(&mut self) -> Res<(Option<String>, String)> {
        let mut item = self.ident()?;
        let mut key = None;
        if self.accept(",") {
            key = Some(std::mem::replace(&mut item, self.ident()?));
        }
        self.eat("in")?;
        Ok((key, item))
    }

    /// The body of a loop, after lines with contracts if there are any.
    fn repeated(&mut self, contracts: bool) -> Res<Vec<Stmt>> {
        self.loops += 1;
        let body = self.body(contracts);
        self.loops -= 1;
        body
    }

    fn while_stmt(&mut self, line: u32) -> Res<Stmt> {
        self.eat("while")?;
        let cond = self.header()?;
        let invariants = self.claims("invariant")?;
        let decreases = if self.word("decreases") { Some(self.claim()?) } else { None };
        if self.word("invariant") || self.word("decreases") {
            return self.expected("the body of the loop; one 'decreases' stands last");
        }
        let body = self.repeated(!invariants.is_empty() || decreases.is_some())?;
        Ok(Stmt { kind: StmtKind::While(Box::new(While { cond, invariants, decreases, body })), line })
    }

    /// Whether `check` begins a claim here. It stays free as a name, so a module that has something of this
    /// name keeps every form that could mean it.
    fn checks(&mut self) -> bool {
        const WORD: &str = "check";
        if !self.word(WORD) {
            return false;
        }
        let toks = self.toks;
        let after = |n: usize| toks.get(self.at + n).map(|t| &t.0);
        let next = after(1);
        match next {
            Some(Tok::Ident(_)) => after(2) != Some(&Tok::P("=")),
            Some(Tok::Int(_) | Tok::Str(_) | Tok::P("!")) => true,
            Some(Tok::Kw(word)) => matches!(*word, "true" | "false" | "none" | "some" | "match" | "if"),
            Some(Tok::P(sign @ ("(" | "-" | "["))) => {
                let named = *self.check.get_or_insert_with(|| Named::find(toks, WORD));
                !(if *sign == "(" { named.function } else { named.variable })
            }
            _ => false,
        }
    }

    fn stmt(&mut self) -> Res<Stmt> {
        let line = self.line();
        let next = self.tok(self.at + 1);
        let assigns = next == Some(&Tok::P("="));
        // These words are free as names, and a name alone would do nothing.
        let alone = matches!(
            next,
            None | Some(Tok::Eof | Tok::P("}" | ";") | Tok::Ident(_) | Tok::Kw(_) | Tok::Int(_))
        );
        let same_line = |by: usize| self.toks.get(self.at + by).filter(|t| t.1 == line).map(|t| &t.0);
        if let Some(advice) = slips::statement(same_line) {
            return self.wrong(advice);
        }
        let kind = if self.accept("let") {
            self.let_stmt()?
        } else if self.is("if") {
            return self.if_stmt();
        } else if self.is("match") {
            return self.match_stmt(line);
        } else if self.is("for") {
            return self.for_stmt(line);
        } else if self.is("while") {
            return self.while_stmt(line);
        } else if self.checks() {
            self.layout.checks.push(self.at);
            self.at += 1;
            StmtKind::Check(self.expr()?)
        } else if alone && (self.word("break") || self.word("continue")) {
            let kind = if self.word("break") { StmtKind::Break } else { StmtKind::Continue };
            if self.loops == 0 {
                return self.wrong("'break' and 'continue' only mean something inside of a loop");
            }
            self.at += 1;
            kind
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
        Ok(Expr { kind, line, id: self.ids, written: None, height: below + 1 })
    }

    fn expr(&mut self) -> Res<Expr> {
        self.nested(|p| {
            let value = p.binary(0)?;
            if p.is("??") {
                return p.unwrapped(value);
            }
            Ok(value)
        })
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
            let msg = format!(
                "'{name}' cannot be called here: values have no methods; write a function with the value in its \
                 brackets, as in text.trim(x)"
            );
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
        // Nothing else has a name after a name, so this is quickly seen.
        if let Some([_, (Tok::Ident(_), _), (Tok::Kw("in"), _)]) = self.toks.get(self.at..self.at + 3) {
            if self.word("all") || self.word("any") {
                return self.nested(|p| p.all_any(line));
            }
        }
        if self.ahead(&["json", ".", "schema", "["]) {
            return self.typed(ExprKind::Schema, line);
        }
        // The last one is a variant of an enum in another module.
        if self.ahead(&["", "("])
            || self.ahead(&["", ".", "", "("])
            || (self.ahead(&["", ".", "", ".", "", "("]) && self.tok(self.at + 2).is_some_and(capital))
        {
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
        if self.accept("if") {
            return self.nested(|p| p.if_expr(line));
        }
        self.atom(line)
    }

    /// `all item in list: condition`. The condition goes on as far as it can.
    fn all_any(&mut self, line: u32) -> Res<Expr> {
        let all = self.word("all");
        self.at += 1;
        let item = self.ident()?;
        self.eat("in")?;
        let over = self.expr()?;
        self.eat(":")?;
        let cond = self.expr()?;
        let below = tallest([&over, &cond]);
        self.node(ExprKind::AllAny(Box::new(AllAny { all, item, over, cond })), line, below)
    }

    /// A call that names a type in brackets.
    fn typed(&mut self, kind: fn(Box<TypeExpr>, Vec<Expr>) -> ExprKind, line: u32) -> Res<Expr> {
        self.at += 4;
        let ty = self.type_expr()?;
        self.eat("]")?;
        self.eat("(")?;
        let args = self.sequence(")", Self::inner)?;
        let below = tallest(&args);
        self.node(kind(Box::new(ty), args), line, below)
    }

    fn call(&mut self, line: u32) -> Res<Expr> {
        let mut name = self.dotted_name()?;
        if self.accept(".") {
            // A variant of an enum of another module.
            name = format!("{name}.{}", self.ident()?);
        }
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
        let mut items = Vec::new();
        while !self.accept("]") {
            items.push(self.inner()?);
            if self.is("]") {
                continue;
            }
            if self.is("for") && items.len() == 1 {
                return self.nested(|p| p.literals(true, |p| p.each(items, line)));
            }
            if self.is("if") {
                return self.wrong("the condition stands at the end: [value for item in list if condition]");
            }
            self.eat(",")?;
        }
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
        let arms = self.arms(|p| {
            if p.is("{") {
                return p.expected("a value, because this match is used as one");
            }
            p.no_statement(
                "each arm of a match that is used as a value gives one; to leave the function, write 'let name = \
                 option else { return }' or a match that stands alone",
            )?;
            Ok((p.expr()?, true))
        })?;
        match arms {
            Arms::Option((name, some), none) => {
                let below = tallest([&value, &some, &none]);
                self.node(ExprKind::Match(Box::new(value), name, Box::new(some), Box::new(none)), line, below)
            }
            Arms::Enum(arms) => {
                let below = tallest(arms.iter().map(|a| &a.body)).max(value.height);
                self.node(ExprKind::Choose(Box::new(value), arms), line, below)
            }
        }
    }

    fn atom(&mut self, line: u32) -> Res<Expr> {
        let kind = match self.tok(self.at) {
            Some(Tok::Ident(name)) => {
                let text = matches!(self.toks.get(self.at + 1), Some((Tok::Str(_), next)) if *next == line);
                if let Some(advice) = slips::prefix(name).filter(|_| text) {
                    return self.wrong(advice);
                }
                ExprKind::Var(name.clone())
            }
            Some(Tok::Int(v)) => ExprKind::Int(*v),
            Some(Tok::Str(s)) => ExprKind::Str(Box::new(self.text(s, line)?)),
            Some(Tok::Kw("true")) => ExprKind::Bool(true),
            Some(Tok::Kw("false")) => ExprKind::Bool(false),
            Some(Tok::Kw("none")) => ExprKind::None,
            _ => return self.expected("an expression"),
        };
        self.at += 1;
        let below = if let ExprKind::Str(s) = &kind { tallest(&s.holes) } else { 0 };
        self.node(kind, line, below)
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

    fn expr(src: &str) -> Expr {
        match body(src).remove(0).kind {
            StmtKind::Expr(e) => e,
            StmtKind::Assign(_, e) => e,
            other => panic!("{other:?}"),
        }
    }

    fn shown(src: &str) -> String {
        show(&expr(src))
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
        assert_eq!(
            m.imports.iter().map(|i| (&*i.name, i.public)).collect::<Vec<_>>(),
            [("a", false), ("b", false)]
        );
        let passing =
            parse("module t import a pub import b needs db pub import c pub fn main() { }").unwrap();
        assert_eq!(passing.imports.iter().map(|i| i.public).collect::<Vec<_>>(), [false, true, true]);
        assert_eq!((m.needs.len(), m.structs[0].public), (1, true));
        assert_eq!(m.structs[0].fields[0].ty.name, "a.T");
        assert_eq!(m.functions.iter().map(|f| f.public).collect::<Vec<_>>(), [true, false]);
        assert!(shown("a.T { x: 1 }").starts_with("Struct(\"a.T\""));
        assert!(matches!(&body("if a.t { }")[0].kind, StmtKind::If(..)));
        for bad in [
            "import a.b",
            "import \"a\"",
            "fn f() { } import a",
            "fn f() { } pub import a",
            "pub import",
            "pub import a.b",
            "pub pub import a",
            "pub needs db",
            "pub pub",
        ] {
            assert!(parse(&format!("module t {bad} fn main() {{ }}")).is_err(), "{bad}");
        }
    }

    #[test]
    fn dots_are_calls_or_fields() {
        assert!(shown("fs.read(p)").starts_with("Call(\"fs.read\""));
        assert!(shown("db.query[User](\"x\")").starts_with("Query("));
        assert!(shown("json.parse[List[User]](x)").starts_with("Parse("));
        assert!(shown("json.read[List[User]](x)").starts_with("Read("));
        assert!(shown("json.schema[List[User]]()").starts_with("Schema("));
        assert!(shown("f(x).name").starts_with("Field(") && shown("a.b.c").starts_with("Field("));
        assert_eq!(shown("a.b[0] + 1"), "(Field([0] Add 1)");
        assert!(shown("u with { a: 1 } with { b: 2 }").starts_with("With("));
    }

    #[test]
    fn struct_literals_do_not_swallow_blocks() {
        assert!(matches!(&body("if x == y { }")[0].kind, StmtKind::If(..)));
        assert!(matches!(&body("while a { }")[0].kind, StmtKind::While(_)));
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
    fn loops_carry_their_contracts() {
        let src = "while i < 9 invariant i >= 0 invariant i < 10 decreases 9 - i { i = i + 1 }";
        let StmtKind::While(w) = &body(src)[0].kind else { panic!() };
        assert_eq!((w.invariants.len(), w.decreases.is_some(), w.body.len()), (2, true, 1));
        let StmtKind::For(f) = &body("for x in l invariant done >= 0 { }")[0].kind else { panic!() };
        assert_eq!(f.invariants.len(), 1);
        let m = parse("module t struct R { a: Int } keeps a > 0 keeps a < 9 fn f() { }").unwrap();
        assert_eq!((m.structs[0].keeps.len(), m.functions.len()), (2, 1));
        for bad in [
            "for x in l decreases 1 { }",
            "while a decreases 1 decreases 2 { }",
            "while a decreases 1 invariant b { }",
            "while a invariant { }",
            "if a invariant b { }",
            "all x in l",
            "all x in l: ",
        ] {
            assert!(parse(&format!("module t fn main() {{ let y = {bad} }}")).is_err(), "{bad}");
        }
        assert!(parse("module t fn main() { while a decreases 1 invariant b { } }").is_err());
        assert!(parse("module t fn main() { for x in l decreases 1 { } }").is_err());
    }

    #[test]
    fn what_holds_for_each_item_goes_as_far_as_it_can() {
        assert!(shown("a && all x in l: x > 0 && b").starts_with("(a And AllAny("));
        assert!(shown("(all x in l: x > 0) && b").ends_with(" And b)"));
        assert!(shown("any x in f(l): all y in x: y == 1").starts_with("AllAny("));
    }

    /// The words of contracts mean something in their place only.
    #[test]
    fn words_of_contracts_stay_names() {
        for (src, claim) in [
            ("check a > 0", true),
            ("check !a", true),
            ("check (a > 0) && b", true),
            ("check [1] == a", true),
            ("check all x in l: x > 0", true),
            ("check match a { some(x) => x, none => true }", true),
            ("check = 1", false),
            ("check.a", false),
            ("check == 1", false),
            ("check a = 1", false),
            ("check", false),
        ] {
            assert_eq!(matches!(body(src)[0].kind, StmtKind::Check(_)), claim, "{src}");
        }
        let own = parse("module t fn check(a: Int) { } fn main() { check(1) }").unwrap();
        assert!(matches!(own.functions[1].body[0].kind, StmtKind::Expr(_)));
        assert!(matches!(body("let check = [1] check[0] - 1")[1].kind, StmtKind::Expr(_)));
        let names = "let all = 1 let any = all let keeps = any let invariant = keeps let done = invariant \
                     let decreases = done all = 2 any = all";
        assert_eq!(body(names).len(), 8);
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
    fn short_forms() {
        assert_eq!(shown("a || b ?? c && d").matches("Match(").count(), 1);
        let ExprKind::Match(a, name, _, b) = &expr("a ?? b ?? c || d").kind else { panic!() };
        assert_eq!((show(a), name.as_str()), ("a".into(), UNWRAPPED));
        assert!(matches!(&b.kind, ExprKind::Match(b, ..) if show(b) == "b"));
        assert!(matches!(&expr("x = if a { 1 } else { S { b: 2 } }").kind, ExprKind::If(..)));
        let StmtKind::LetElse(name, _, other) = &body("let x = a ?? b else { return }")[0].kind else {
            panic!()
        };
        assert_eq!((name.as_str(), other.len()), ("x", 1));
        let ExprKind::Each(each) = &expr("[k for k, v in m if v > 1]").kind else { panic!() };
        assert_eq!((each.key.as_deref(), each.item.as_str(), each.cond.is_some()), (Some("k"), "v", true));
        let ExprKind::Choose(_, arms) = &expr("x = match s { One(a, _) => a, Two => 1 }").kind else {
            panic!()
        };
        assert_eq!(arms[0].bound().map(|(i, n)| (i, n.as_str())).collect::<Vec<_>>(), [(0, "a")]);
        assert!(matches!(&body("while a { if b { continue } break }")[0].kind, StmtKind::While(..)));
        // `break` is a name wherever it does something else.
        assert!(matches!(&body("break = 1")[0].kind, StmtKind::Assign(..)));
        assert!(matches!(&body("break(1)")[0].kind, StmtKind::Expr(..)));
        let m = parse("module t const A = -9223372036854775807 pub const B = \"b\" pub enum E { X, Y(Int, List[E]), } fn main() { m.E.Y(1) a.b.c }").unwrap();
        assert_eq!(m.consts[0].value.kind, ExprKind::Int(-i64::MAX));
        assert!(m.consts[1].public && m.enums[0].public && m.enums[0].variants[1].values.len() == 2);
        assert!(
            matches!(&m.functions[0].body[0].kind, StmtKind::Expr(e) if show(e).starts_with("Call(\"m.E.Y\""))
        );
    }

    #[test]
    fn a_template_knows_its_lines() {
        let e = expr("f(\"\"\"\n    a {x.y}\n    b\n      {z}\n    \"\"\")");
        let ExprKind::Call(_, args) = &e.kind else { panic!() };
        let ExprKind::Str(t) = &args[0].kind else { panic!() };
        assert_eq!((t.line, t.holes[0].line, t.holes[1].line), (2, 2, 4));
        assert_eq!(t.holes[0].path().as_deref(), Some("x.y"));
        let has = |part: &'static str| move |lits: &[&str]| lits.concat().contains(part).then_some(());
        assert_eq!(
            [t.line_of(&(), has("a")), t.line_of(&(), has("b")), t.line_of(&(), has("  "))],
            [2, 3, 4]
        );
    }

    #[test]
    fn mistakes_of_other_languages_get_advice() {
        for (src, says) in [
            ("x += 1", "n = n + 1"),
            ("x ??= 1", "n = n + 1"),
            ("x++", "n = n + 1"),
            ("x--", "n = n + 1"),
            ("switch x { }", "match"),
            ("switch (x) { }", "match"),
            ("if a { } elif b { }", "else if"),
            ("for (let i = 0; i < 3; i++) { }", "list.range(0, n)"),
            ("for i in 0..3 { }", "list.range(0, n)"),
            ("let mut x = 1", "leave 'mut' out"),
            ("let x: Int = 1", "found by the compiler"),
            ("const x = 1", "outside of the functions"),
            ("print(f\"{x}\")", "needs no letter"),
            ("print('x')", "between \" and \""),
            ("x = a ? 1 : 2", "'if a { b } else { c }'"),
            ("x = a?.b", "open it first"),
            ("match a { some(x) { } none => 1 }", "'=>'"),
            ("match a { some(x) => return x, none => 1 }", "has braces"),
            ("match a { One => 1, _ => 2 }", "name every variant"),
            ("match a { S.One => 1 }", "only the variant"),
            ("match a { 1 => 1 }", "with 'if'"),
            ("let x = if a { 1 }", "'else'"),
            ("let x = if a { 1 } else if b { 2 } else { 3 }", "two cases"),
            ("let x = if a { 1 } else { 2 } else { return }", "could belong"),
            ("if a = 1 { }", "'=='"),
            ("if a and b { }", "'&&'"),
            ("if not a { }", "'!'"),
            ("break", "inside of a loop"),
            ("while a { break x = 1 }", "nothing can follow"),
            ("try { }", "no exceptions"),
            ("x = [a if b for a in c]", "at the end"),
        ] {
            let e = parse(&format!("module t fn main() {{\n{src}\n}}")).unwrap_err();
            assert!(e.msg.contains(says), "{src}: {}", e.msg);
        }
        // A minus of its own is no mistake.
        assert_eq!(body("x - -1").len(), 1);
        assert_eq!(body("x = y -\n-1").len(), 1);
    }

    #[test]
    fn hostile_nesting_is_an_error_not_a_crash() {
        for (open, close) in [
            ("a ?? ", ""),
            ("if a { ", "} else { 1 }"),
            ("[a for b in ", "]"),
            ("[", " for a in b]"),
            ("match a { One => ", "}"),
            ("(", ")"),
            ("[", "]"),
            ("-", ""),
            ("!", ""),
            ("f(", ")"),
            ("a[", "]"),
            ("some(", ")"),
            ("S { a: ", "}"),
            ("match a { none => 1, some(x) => ", "}"),
            ("all x in l: ", ""),
            ("any x in (all y in ", ": y)"),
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
