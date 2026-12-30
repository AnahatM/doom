//! What the prover says about programs, and that it never says too much.

use crate::{check, prove, Found, Kind, Proof};
use doom_syntax::{BinOp, Expr, ExprKind, Function, Module, Stmt, StmtKind, UnOp};
use std::collections::{BTreeMap, BTreeSet};

fn parsed(src: &str) -> Module {
    doom_syntax::parse(src).unwrap_or_else(|e| panic!("{}: {}\n{src}", e.line, e.msg))
}

fn proofs(src: &str) -> Vec<Proof> {
    let module = parsed(&format!("module t\n{src}\n"));
    prove(&[module]).unwrap_or_else(|e| panic!("{e:?}\n{src}"))
}

/// What was found out about each `kind` in the program, in order.
fn found(src: &str, kind: Kind) -> Vec<Found> {
    proofs(src).into_iter().filter(|p| p.kind == kind).map(|p| p.found).collect()
}

fn codes(src: &str) -> Vec<&'static str> {
    match check(&[parsed(&format!("module t\n{src}\n"))]) {
        Ok(_) => Vec::new(),
        Err(f) => f.into_iter().map(|f| f.code).collect(),
    }
}

use Found::{Broken, Checked, Proved};

#[test]
fn contracts_of_an_account() {
    let src = |body: &str| {
        format!(
            "fn take(balance: Int, amount: Int) -> Int
                 requires amount > 0
                 requires amount <= balance
                 ensures result >= 0
                 ensures result < balance
             {{ {body} }}
             fn main() {{ let b = 100 let n = int(input(\"n\")) if n > 0 && n <= b {{ print(take(b, n)) }} }}"
        )
    };
    let good = src("return balance - amount");
    assert_eq!(found(&good, Kind::Requires), [Proved, Proved]);
    assert_eq!(found(&good, Kind::Ensures), [Proved, Proved]);
    assert_eq!(found(&good, Kind::Overflow), [Proved]);
    assert_eq!(found(&src("return amount - balance"), Kind::Ensures), [Checked, Proved]);
    assert_eq!(found(&src("balance = 0 amount = 1 return amount"), Kind::Ensures), [Proved, Checked]);
    assert_eq!(codes(&src("return 0 - amount")), ["B043"]);
    assert_eq!(codes(&good.replace("take(b, n)", "take(5, 6)")), ["B043"]);
    assert_eq!(codes(&good.replace("take(b, n)", "take(5, n)")), [""; 0]);
    // What a program never does is no error.
    assert_eq!(codes(&good.replace("take(b, n)", "0) if n > n { print(take(5, 6)) } print(0")), [""; 0]);
}

#[test]
fn calculations_that_cannot_stop_the_program() {
    for (body, kind, want) in [
        ("print(a + 1)", Kind::Overflow, Checked),
        ("if a < 10 { print(a + 1) }", Kind::Overflow, Proved),
        ("if a < 10 || a > 20 { print(a + 1) }", Kind::Overflow, Checked),
        ("if a > 5 && a < 10 { print(a * 1000) }", Kind::Overflow, Proved),
        ("if a > 0 && a < 1000 && b > 0 && b < 1000 { print(a * b) }", Kind::Overflow, Proved),
        ("print(-a)", Kind::Overflow, Checked),
        ("print(a / b)", Kind::Division, Checked),
        ("print(a / 2)", Kind::Division, Proved),
        ("print(a / 0)", Kind::Division, Broken),
        ("if b != 0 { print(a % b) }", Kind::Division, Proved),
        ("if b != 0 { print(a / b) }", Kind::Division, Checked),
        ("if b > 0 { print(a / b) }", Kind::Division, Proved),
        ("let l = [1, 2, 3] print(l[a % 3])", Kind::Index, Proved),
        ("let l = [1, 2, 3] print(l[a % 4])", Kind::Index, Checked),
        ("let l = [1, 2, 3] print(l[3])", Kind::Index, Broken),
        ("let l = push([], a) print(l[0])", Kind::Index, Proved),
        (
            "let l = list.range(0, 9) let i = 0 while i < len(l) { print(l[i]) i = i + 1 }",
            Kind::Index,
            Checked,
        ),
        ("let l = list.range(0, 9) for i in list.range(0, len(l)) { print(l[i]) }", Kind::Index, Proved),
        ("if a >= 0 { if a < len(s) { print(text.slice(s, 0, a)) } }", Kind::Index, Proved),
        ("print(text.slice(s, 0, a))", Kind::Index, Checked),
        ("let x = 0 while x < 10 { x = x + 1 }", Kind::Overflow, Proved),
        ("let x = 0 while x != 10 { x = x + 1 }", Kind::Overflow, Checked),
    ] {
        let src = format!(
            "fn f(a: Int, b: Int, s: Str) {{ {body} }} fn main() {{ f(int(input(\"a\")), 1, \"\") }}"
        );
        assert_eq!(found(&src, kind).first(), Some(&want), "{body}: {:?}", proofs(&src));
    }
}

#[test]
fn structs_options_and_helpers() {
    let src = "struct Account { owner: Str, balance: Int }
        fn valid(a: Account) -> Bool { return a.balance >= 0 && a.owner != \"\" }
        fn least(a: Int, b: Int) -> Int
            ensures result <= a && result <= b
            ensures result == a || result == b
        { if a < b { return a } return b }
        fn paid(a: Account, amount: Int) -> Account
            requires valid(a) && amount > 0 && amount < 1000
            requires a.balance < 1000000
            ensures valid(result) && result.balance == a.balance + amount
        { return a with { balance: a.balance + amount } }
        fn first(l: List[Int]) -> Option[Int]
            ensures match result { some(x) => len(l) > 0 && x == l[0], none => len(l) == 0 }
        { if len(l) == 0 { return none } return some(l[0]) }
        fn main() {
            let a = Account { owner: \"ann\", balance: least(5, int(input(\"n\"))) }
            if a.balance >= 0 { print(paid(a, 7).balance) }
            print(match first([1]) { some(x) => x, none => 0 })
        }";
    let all = proofs(src);
    assert!(all.iter().filter(|p| p.kind.contract()).all(|p| p.found == Proved), "{all:#?}");
}

#[test]
fn a_recursive_function_keeps_its_own_promise() {
    let src = "fn sum(n: Int) -> Int requires n >= 0 && n <= 1000 ensures result >= n
        { if n == 0 { return 0 } return n + sum(n - 1) } fn main() { print(sum(9)) }";
    assert_eq!(found(src, Kind::Requires), [Proved]);
    assert_eq!(found(src, Kind::Ensures), [Proved]);
    // The sum could be any number that is large enough.
    assert_eq!(found(src, Kind::Overflow), [Proved, Checked]);
}

#[test]
fn contracts_only_look() {
    for (contract, code) in [
        ("requires print(a) == print(a)", "B044"),
        ("requires db.exec(\"DELETE FROM t\") == 0", "B044"),
        ("requires input(\"x\") == \"\"", "B044"),
        ("requires says(a)", "B044"),
        ("requires f(a) == 1", "B044"),
        ("requires around(a) == 1", "B044"),
        ("requires a", "B040"),
        ("requires result == 1", "B002"),
        ("ensures local == 1", "B002"),
        ("ensures a == 1 && nope(a)", "B003"),
    ] {
        let src = format!(
            "needs db fn says(a: Int) -> Bool {{ print(a) return true }} fn around(a: Int) -> Int {{ return f(a) }}
             fn f(a: Int) -> Int {contract} {{ let local = 1 return local }} fn main() {{ db.exec(\"\") print(f(1)) }}"
        );
        let found = codes(&src);
        assert!(
            found.contains(&code) && found.iter().all(|c| *c == code || *c == "B040"),
            "{contract}: {found:?}"
        );
    }
    let secret =
        "needs secrets(\"K\") fn f(k: Str) requires len(k) > 3 { print(k) } fn main() { f(secret(\"K\")) }";
    assert_eq!(codes(secret), ["B036"]);
    let secret = "needs secrets(\"K\") fn f() -> Str ensures result == \"a\" { return secret(\"K\") } fn main() { f() }";
    assert_eq!(codes(secret), ["B036"]);
    assert_eq!(codes("fn f(result: Int) ensures result > 0 { } fn main() { f(1) }"), ["B005"]);
    // The words stay free everywhere else.
    let free = "fn requires(ensures: Int) -> Int { let result = ensures return result } fn main() { let requires = 1 print(requires(requires)) }";
    assert_eq!(codes(free), [""; 0]);
}

// ---- random programs, followed by a machine that is easy to trust

struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }

    fn pick<'t>(&mut self, from: &[&'t str]) -> &'t str {
        from.get(self.roll(from.len() as u64) as usize).copied().unwrap_or_default()
    }

    fn int(&mut self, deep: u64, vars: &[&str], calls: bool) -> String {
        match self.roll(if deep == 0 { 5 } else { 13 }) {
            0 | 1 => self.pick(vars).into(),
            2 | 3 => self.roll(6).to_string(),
            4 => self.pick(&["9223372036854775807", "4611686018427387904", "100", "3"]).into(),
            5 | 6 => format!("({} + {})", self.int(deep - 1, vars, calls), self.int(deep - 1, vars, calls)),
            7 => format!("({} - {})", self.int(deep - 1, vars, calls), self.int(deep - 1, vars, calls)),
            8 => format!("({} * {})", self.int(deep - 1, vars, calls), self.int(deep - 1, vars, calls)),
            9 => format!("({} / {})", self.int(deep - 1, vars, calls), self.int(deep - 1, vars, calls)),
            10 => format!("({} % {})", self.int(deep - 1, vars, calls), self.int(deep - 1, vars, calls)),
            11 if calls => {
                format!("g({}, {})", self.int(deep - 1, vars, true), self.int(deep - 1, vars, true))
            }
            11 => format!("(-{})", self.pick(vars)),
            _ => {
                format!("[{}, 2, {}][{}]", self.pick(vars), self.pick(vars), self.int(deep - 1, vars, calls))
            }
        }
    }

    fn test(&mut self, deep: u64, vars: &[&str], calls: bool) -> String {
        if deep > 0 && self.roll(3) == 0 {
            let op = self.pick(&["&&", "||"]);
            return format!(
                "({} {op} {})",
                self.test(deep - 1, vars, calls),
                self.test(deep - 1, vars, calls)
            );
        }
        let op = self.pick(&["<", "<=", ">", ">=", "==", "!="]);
        let not = self.pick(&["", "", "", "!"]);
        format!("{not}({} {op} {})", self.int(deep.min(1), vars, calls), self.int(deep.min(1), vars, calls))
    }

    fn block(&mut self, deep: u64, vars: &[&str], calls: bool) -> String {
        let mut out = String::new();
        for _ in 0..=self.roll(3) {
            let changed = self.pick(vars);
            out += &match self.roll(if deep == 0 { 3 } else { 6 }) {
                0..=2 => format!("{changed} = {}\n", self.int(2, vars, calls)),
                3 | 4 => format!(
                    "if {} {{\n{}}} else {{\n{}}}\n",
                    self.test(1, vars, calls),
                    self.block(deep - 1, vars, calls),
                    self.block(deep - 1, vars, calls)
                ),
                _ => format!(
                    "while {} {{\n{}}}\n",
                    self.test(1, vars, calls),
                    self.block(deep - 1, vars, calls)
                ),
            };
            if self.roll(8) == 0 {
                out += &format!(
                    "if {} {{\nreturn {}\n}}\n",
                    self.test(1, vars, calls),
                    self.int(1, vars, calls)
                );
            }
        }
        out
    }

    fn function(&mut self, name: &str, calls: bool) -> String {
        let vars = ["a", "b"];
        let mut out = format!("fn {name}(a: Int, b: Int) -> Int\n");
        for _ in 0..self.roll(3) {
            out += &format!("requires {}\n", self.test(1, &vars, false));
        }
        for _ in 0..self.roll(3) {
            out += &format!("ensures {}\n", self.test(1, &["a", "b", "result", "result"], false));
        }
        let all = ["a", "b", "c"];
        out + &format!(
            "{{\nlet c = {}\n{}return {}\n}}\n",
            self.int(1, &vars, calls),
            self.block(2, &all, calls),
            self.int(2, &all, calls)
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
enum V {
    I(i64),
    B(bool),
    L(Vec<V>),
}

/// The machine: what went wrong, by line and kind.
struct Machine<'a> {
    module: &'a Module,
    wrong: BTreeSet<(u32, Kind)>,
    /// What went well at least once. A `requires` counts only if another function calls.
    right: BTreeSet<(u32, Kind)>,
    depth: u32,
    fuel: u32,
}

/// The program was stopped, or used up its steps.
struct Stop;

type Env<'a> = BTreeMap<&'a str, V>;

impl<'a> Machine<'a> {
    fn function(&self, name: &str) -> &'a Function {
        self.module.functions.iter().find(|f| f.name == name).unwrap()
    }

    fn call(&mut self, f: &'a Function, args: &[V]) -> Result<V, Stop> {
        let mut env: Env = f.params.iter().map(|p| p.name.as_str()).zip(args.iter().cloned()).collect();
        let entry = env.clone();
        self.contracts(f, false, &entry)?;
        self.depth += 1;
        let result = self.block(&f.body, &mut env)?.unwrap();
        self.depth -= 1;
        let mut after = entry;
        after.insert("result", result.clone());
        self.contracts(f, true, &after)?;
        Ok(result)
    }

    fn contracts(&mut self, f: &'a Function, ensures: bool, env: &Env<'a>) -> Result<(), Stop> {
        for c in f.contracts.iter().filter(|c| c.ensures == ensures) {
            if self.expr(&c.cond, env)? != V::B(true) {
                self.wrong.insert((c.line, if ensures { Kind::Ensures } else { Kind::Requires }));
                return Err(Stop);
            }
            if ensures || self.depth > 0 {
                self.right.insert((c.line, if ensures { Kind::Ensures } else { Kind::Requires }));
            }
        }
        Ok(())
    }

    fn block(&mut self, stmts: &'a [Stmt], env: &mut Env<'a>) -> Result<Option<V>, Stop> {
        for s in stmts {
            match &s.kind {
                StmtKind::Let(name, e) | StmtKind::Assign(name, e) => {
                    let v = self.expr(e, env)?;
                    env.insert(name, v);
                }
                StmtKind::Return(e) => return self.expr(e.as_ref().unwrap(), env).map(Some),
                StmtKind::If(c, a, b) => {
                    let body = if self.expr(c, env)? == V::B(true) { a } else { b };
                    if let Some(v) = self.block(body, env)? {
                        return Ok(Some(v));
                    }
                }
                StmtKind::While(c, body) => {
                    while self.expr(c, env)? == V::B(true) {
                        if let Some(v) = self.block(body, env)? {
                            return Ok(Some(v));
                        }
                    }
                }
                other => panic!("{other:?}"),
            }
        }
        Ok(None)
    }

    fn fail(&mut self, e: &Expr, kind: Kind) -> Stop {
        self.wrong.insert((e.line, kind));
        Stop
    }

    fn expr(&mut self, e: &'a Expr, env: &Env<'a>) -> Result<V, Stop> {
        self.fuel = self.fuel.checked_sub(1).ok_or(Stop)?;
        Ok(match &e.kind {
            ExprKind::Int(n) => V::I(*n),
            ExprKind::Var(name) => env.get(name.as_str()).unwrap().clone(),
            ExprKind::List(items) => V::L(items.iter().map(|i| self.expr(i, env)).collect::<Result<_, _>>()?),
            ExprKind::Unary(op, a) => match (op, self.expr(a, env)?) {
                (UnOp::Neg, V::I(n)) => V::I(n.checked_neg().ok_or_else(|| self.fail(e, Kind::Overflow))?),
                (UnOp::Not, V::B(b)) => V::B(!b),
                other => panic!("{other:?}"),
            },
            ExprKind::Index(l, i) => {
                let (V::L(l), V::I(i)) = (self.expr(l, env)?, self.expr(i, env)?) else { panic!() };
                let found = usize::try_from(i).ok().and_then(|i| l.get(i)).cloned();
                let found = found.ok_or_else(|| self.fail(e, Kind::Index))?;
                self.right.insert((e.line, Kind::Index));
                found
            }
            ExprKind::Call(name, args) => {
                let args = args.iter().map(|a| self.expr(a, env)).collect::<Result<Vec<_>, _>>()?;
                self.call(self.function(name), &args)?
            }
            ExprKind::Binary(op @ (BinOp::And | BinOp::Or), a, b) => {
                let first = self.expr(a, env)?;
                if first == V::B(*op == BinOp::Or) {
                    first
                } else {
                    self.expr(b, env)?
                }
            }
            ExprKind::Binary(op, a, b) => {
                let (V::I(x), V::I(y)) = (self.expr(a, env)?, self.expr(b, env)?) else { panic!() };
                let (p, q) = (i128::from(x), i128::from(y));
                let floor = |p: i128, q: i128| p.div_euclid(q) - i128::from(q < 0 && p.rem_euclid(q) != 0);
                let (n, kind) = match op {
                    BinOp::Add => (p + q, Kind::Overflow),
                    BinOp::Sub => (p - q, Kind::Overflow),
                    BinOp::Mul => (p * q, Kind::Overflow),
                    BinOp::Div | BinOp::Mod if q == 0 => return Err(self.fail(e, Kind::Division)),
                    BinOp::Div => (floor(p, q), Kind::Division),
                    BinOp::Mod => (p - q * floor(p, q), Kind::Division),
                    BinOp::Lt => return Ok(V::B(x < y)),
                    BinOp::Le => return Ok(V::B(x <= y)),
                    BinOp::Gt => return Ok(V::B(x > y)),
                    BinOp::Ge => return Ok(V::B(x >= y)),
                    BinOp::Eq => return Ok(V::B(x == y)),
                    BinOp::Ne => return Ok(V::B(x != y)),
                    BinOp::And | BinOp::Or => unreachable!(),
                };
                let n = i64::try_from(n).map_err(|_| self.fail(e, kind))?;
                self.right.insert((e.line, kind));
                V::I(n)
            }
            other => panic!("{other:?}"),
        })
    }
}

/// Runs every function with small and extreme numbers. Nothing that is proved may go wrong, and what is
/// always broken may never go well.
#[test]
fn nothing_that_is_proved_goes_wrong() {
    let numbers = [i64::MIN, -100, -3, -2, -1, 0, 1, 2, 3, 7, 100, i64::MAX - 1, i64::MAX];
    let rounds = std::env::var("DOOM_PROVE_ROUNDS").ok().and_then(|n| n.parse().ok()).unwrap_or(400);
    let start = std::env::var("DOOM_PROVE_SEED").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    let mut count: BTreeMap<(Kind, String), u32> = BTreeMap::new();
    for seed in start..start + rounds {
        let mut dice = Dice(seed);
        let src =
            format!("module t\n{}{}fn main() {{}}\n", dice.function("g", false), dice.function("f", true));
        let module = parsed(&src);
        let said = prove(std::slice::from_ref(&module)).unwrap_or_else(|e| panic!("{e:?}\n{src}"));
        let mut machine =
            Machine { module: &module, wrong: BTreeSet::new(), right: BTreeSet::new(), depth: 0, fuel: 0 };
        // Of g only what f does with it is known, so f has to call it. Its own body has to be right for all.
        for name in ["g", "f"] {
            let f = machine.function(name);
            for a in numbers {
                for b in numbers {
                    let args = [V::I(a), V::I(b)];
                    let before = machine.wrong.clone();
                    (machine.fuel, machine.depth) = (400, 0);
                    let env = f.params.iter().map(|p| p.name.as_str()).zip(args.iter().cloned()).collect();
                    if machine.contracts(f, false, &env).is_err() {
                        // Nobody may call it like this.
                        machine.wrong = before;
                        continue;
                    }
                    let _ = machine.call(f, &args);
                }
            }
        }
        for p in &said {
            *count.entry((p.kind, format!("{:?}", p.found))).or_default() += 1;
            // Several on one line are told apart by nothing, so all of them have to be proved.
            let all = said.iter().filter(|q| (q.line, q.kind) == (p.line, p.kind));
            let proved = all.clone().all(|q| q.found == Proved);
            let broken = all.clone().all(|q| q.found == Broken);
            assert!(
                !(broken && machine.right.contains(&(p.line, p.kind))),
                "seed {seed}, line {}: {} {} went well\n{src}",
                p.line,
                p.kind.name(),
                p.what
            );
            assert!(
                !(proved && machine.wrong.contains(&(p.line, p.kind))),
                "seed {seed}, line {}: {} {} went wrong\n{src}",
                p.line,
                p.kind.name(),
                p.what
            );
        }
    }
    let n = |kind, found: &str| count.get(&(kind, found.to_string())).copied().unwrap_or(0);
    for kind in [Kind::Ensures, Kind::Overflow, Kind::Division, Kind::Index] {
        assert!(n(kind, "Proved") > 30, "{kind:?}: {count:?}");
    }
}
