//! The compiler and the machine have to agree on what says who is signed in (SPEC.md section 6.5). Random programs with
//! all forms of the language make a text of the name of a person and of a request, and ask the database with it. What
//! the compiler lets through, the machine does not stop, and whatever gets through holds the name and leads back to one
//! person. Only for a text that is joined from several the machine has more to say, because it knows the texts.

mod common;

use common::server::Server;
use common::Bench;
use std::collections::HashMap;

/// Those who are signed in, as texts and as numbers. No calculation of these programs gives the first one by chance, and
/// none has one of the literals in it.
const NAMES: [&str; 3] = ["7301", "730", "301"];
/// How many programs are made. `DOOM_WHO_PROGRAMS` asks for more.
const PROGRAMS: usize = 3_000;

struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % n as u64).unwrap()
    }
}

/// Makes the expressions of one function. No name may hide another, so each gets a number.
struct Maker<'d> {
    dice: &'d mut Dice,
    /// The number of the function. Its struct and enum are its own.
    at: usize,
    names: usize,
    /// How many texts are joined.
    joined: usize,
    /// Variables that hold a text here.
    texts: Vec<String>,
}

impl Maker<'_> {
    fn name(&mut self) -> String {
        self.names += 1;
        format!("v{}", self.names)
    }

    fn cond(&mut self) -> String {
        ["of == \"\"", "len(of) > 1", "of == user", "true", "false"][self.dice.below(5)].into()
    }

    /// `make` with one more variable that can be used.
    fn knowing(&mut self, name: &str, depth: usize) -> String {
        self.texts.push(name.into());
        let made = self.text(depth);
        self.texts.pop();
        made
    }

    fn text(&mut self, depth: usize) -> String {
        let at = self.at;
        if depth == 0 {
            // Mostly the name, because one thing beside it is enough for the compiler to refuse all of it.
            return match self.dice.below(20) {
                0..=13 => "user".into(),
                14 | 15 => "of".into(),
                16 => "\"8\"".into(),
                _ => self.texts[self.dice.below(self.texts.len())].clone(),
            };
        }
        let d = depth - 1;
        match self.dice.below(36) {
            30 => "text.url(\"/{user}/{of}\")".into(),
            31 => {
                self.joined += 1;
                "str(html(\"<p>{user}</p>{of}\"))".into()
            }
            32..=35 => {
                let (a, b) = (self.text(d), self.text(d));
                let between = [":", "-", "/", "x", ""][self.dice.below(5)];
                self.joined += 1;
                let (x, y) = (self.name(), self.name());
                format!("(match some({a}) {{ some({x}) => (match some({b}) {{ some({y}) => \"{{{x}}}{between}{{{y}}}\", none => user }}), none => user }})")
            }
            0 => {
                let (a, b) = (self.text(d), self.text(d));
                self.joined += 1;
                format!("({a} + {b})")
            }
            1 | 2 => {
                let (c, a, b) = (self.cond(), self.text(d), self.text(d));
                format!("(if {c} {{ {a} }} else {{ {b} }})")
            }
            3 | 4 => format!("({} ?? {})", self.option(d), self.text(d)),
            5 | 6 => {
                let (o, x) = (self.option(d), self.name());
                let (a, b) = (self.knowing(&x, d), self.text(d));
                format!("(match {o} {{ some({x}) => {a}, none => {b} }})")
            }
            7..=9 => {
                let (e, x, y, z) = (self.choice(d), self.name(), self.name(), self.name());
                let (one, two, none) =
                    (self.knowing(&x, d), [y.clone(), z.clone()][self.dice.below(2)].clone(), self.text(d));
                format!("(match {e} {{ One({x}) => {one}, Two({y}, {z}) => {two}, Nobody => {none} }})")
            }
            10..=12 => format!("({})[{}]", self.list(d), self.dice.below(3)),
            13 | 14 => {
                let field = ["a", "b"][self.dice.below(2)];
                format!("({}).{field}", self.pair(d))
            }
            15 => {
                let (p, x) = (self.pair(d), self.name());
                format!("([\"{{{x}.b}}\" for {x} in [{p}]])[0]")
            }
            16 => format!("json.parse[List[Str]](str(json({})))[{}]", self.list(d), self.dice.below(3)),
            17 => format!("json.parse[P{at}](str(json({}))).a", self.pair(d)),
            18 => format!("(json.read[List[Str]](str(json({}))) ?? [user])[0]", self.list(d)),
            19 | 20 => format!("({}[{}] ?? {})", self.map(d), self.text(d), self.text(d)),
            21 => format!("keys({})[0]", self.map(d)),
            22 => format!("text.trim({})", self.text(d)),
            23 => format!("text.pad({}, 5, \"0\")", self.text(d)),
            24 => format!("text.lines({})[0]", self.text(d)),
            25 => format!("list.unique({})[0]", self.list(d)),
            26 => format!("expect({}, \"[a-zA-Z0-9]*\")", self.text(d)),
            _ => format!("str({})", self.number(d)),
        }
    }

    fn number(&mut self, depth: usize) -> String {
        if depth == 0 {
            return ["1", "0", "len(of)"][self.dice.below(3)].into();
        }
        let d = depth - 1;
        match self.dice.below(10) {
            0..=3 => format!("int({})", self.text(d)),
            4 | 5 => {
                let op = ["+", "-", "*", "%", "/"][self.dice.below(5)];
                format!("({} {op} {})", self.number(d), self.number(d))
            }
            6 => format!("(-{})", self.number(d)),
            7 => format!("list.sum([{}, {}])", self.number(d), self.number(d)),
            8 => format!("(list.max([{}, {}]) ?? 0)", self.number(d), self.number(d)),
            _ => format!("time.parts({}).second", self.number(d)),
        }
    }

    fn option(&mut self, depth: usize) -> String {
        match self.dice.below(5) {
            0 | 1 => format!("some({})", self.text(depth)),
            2 => "req.query[\"of\"]".into(),
            3 => format!("req.query[{}]", self.text(depth)),
            _ => {
                let c = self.cond();
                format!("(if {c} {{ some({}) }} else {{ some({}) }})", self.text(depth), self.text(depth))
            }
        }
    }

    fn list(&mut self, depth: usize) -> String {
        match self.dice.below(5) {
            0 | 1 => format!("[{}, {}, {}]", self.text(depth), self.text(depth), self.text(depth)),
            2 => format!("push([{}], {})", self.text(depth), self.text(depth)),
            3 => {
                let (x, a, b) = (self.name(), self.text(depth), self.text(depth));
                let (value, c) = (self.knowing(&x, depth), self.cond());
                format!("[{value} for {x} in [{a}, {b}] if {c} || {x} != \"\"]")
            }
            _ => {
                let (k, v) = (self.name(), self.name());
                format!("[{} for {k}, {v} in {}]", [&k, &v][self.dice.below(2)], self.map(depth))
            }
        }
    }

    fn map(&mut self, depth: usize) -> String {
        let (k, v) = (self.text(depth), self.text(depth));
        let first = format!("put(map(), {k}, {v})");
        if self.dice.below(2) == 0 {
            first
        } else {
            format!("put({first}, {}, {})", self.text(depth), self.text(depth))
        }
    }

    /// A struct with two texts.
    fn pair(&mut self, depth: usize) -> String {
        let at = self.at;
        let made = format!("P{} {{ a: {}, b: {} }}", at, self.text(depth), self.text(depth));
        if self.dice.below(3) > 0 {
            made
        } else {
            format!("({made} with {{ b: {} }})", self.text(depth))
        }
    }

    /// An enum that holds texts.
    fn choice(&mut self, depth: usize) -> String {
        let at = self.at;
        let one = format!("E{}.One({})", at, self.text(depth));
        let two = format!("E{}.Two({}, {})", at, self.text(depth), self.text(depth));
        match self.dice.below(4) {
            0 => one,
            1 => two,
            2 => format!("(if {} {{ {one} }} else {{ {two} }})", self.cond()),
            _ => format!("(if {} {{ {one} }} else {{ E{}.Nobody }})", self.cond(), at),
        }
    }

    /// Statements after which `owner` is a text.
    fn body(&mut self) -> String {
        let first = self.text(2);
        let more = match self.dice.below(6) {
            0 => format!("    if {} {{ owner = {} }}\n", self.cond(), self.text(2)),
            1 => {
                let (x, l) = (self.name(), self.list(1));
                let set = self.knowing(&x, 1);
                format!(
                    "    for {x} in {l} {{\n        if {} {{ {} }}\n        owner = {set}\n    }}\n",
                    self.cond(),
                    ["break", "continue"][self.dice.below(2)]
                )
            }
            2 => {
                let (x, o) = (self.name(), self.option(1));
                format!(
                    "    let {x} = {o} else {{ return json(\"none\") }}\n    owner = {}\n",
                    self.knowing(&x, 1)
                )
            }
            3 => {
                let (x, y, z, e) = (self.name(), self.name(), self.name(), self.choice(1));
                let set = self.knowing(&x, 1);
                format!("    match {e} {{\n        One({x}) => {{ owner = {set} }}\n        Two({y}, {z}) => {{ owner = {z} }}\n        Nobody => {{}}\n    }}\n    print(1)\n")
            }
            _ => String::new(),
        };
        format!("    let owner = {first}\n{more}")
    }
}

const HEAD: &str = "module t\nneeds db, http.serve(\"$PORT\")\n";
const REST: &str =
    "struct Row { text: Str }\nfn who(req: Request) -> Option[Str] { return req.query[\"me\"] }\n\
    fn main() {}\n";

struct Made {
    at: usize,
    route: String,
    rest: String,
    joined: usize,
}

/// The route of a program, and its functions and types. The query always has something of the request in it, so it needs
/// the name.
fn program(dice: &mut Dice, at: usize) -> Made {
    let texts = vec!["user".into(), "of".into()];
    let mut maker = Maker { dice, at, names: 0, joined: 0, texts };
    let body = maker.body();
    let joined = maker.joined;
    let route = format!("route GET \"/n{at}\" guard(who) => n{at}\n");
    let rest = format!(
        "struct P{at} {{ a: Str, b: Str }}\nenum E{at} {{ One(Str), Two(Str, Str), Nobody }}\n\
         fn n{at}(req: Request, user: Str) -> Json {{\n    let of = req.query[\"of\"] ?? \"\"\n{body}    \
         return json(db.query[Row](\"SELECT {{owner}} WHERE {{of}} = {{of}}\")[0].text)\n}}\n"
    );
    Made { at, route, rest, joined }
}

/// The codes with which the compiler refuses a program.
fn refused(source: &str) -> Vec<&'static str> {
    let module = doom_syntax::parse(source).unwrap_or_else(|e| panic!("{}: {}\n{source}", e.line, e.msg));
    let Err(findings) = doom_check::check(&[module]) else { return Vec::new() };
    let mut codes: Vec<_> = findings.iter().map(|f| f.code).collect();
    codes.dedup();
    assert!(codes == ["B035"], "{findings:?}\n{source}");
    codes
}

#[test]
fn the_compiler_and_the_machine_agree_on_who_is_signed_in() {
    let wanted = std::env::var("DOOM_WHO_PROGRAMS").ok().and_then(|n| n.parse().ok()).unwrap_or(PROGRAMS);
    let mut dice =
        Dice(std::env::var("DOOM_WHO_SEED").ok().and_then(|n| n.parse().ok()).unwrap_or(0x2545_f491));
    let (mut taken, mut named, mut twice, mut stopped, mut left) = (Vec::new(), 0, 0, 0, 0);
    for at in 0..wanted {
        let made = program(&mut dice, at);
        let source = format!("{HEAD}{}{REST}{}", made.route, made.rest).replace("$PORT", "8080");
        if refused(&source).is_empty() {
            taken.push(made);
        } else {
            left += 1;
        }
    }
    for some in taken.chunks(150) {
        let b = Bench::new("who");
        let routes: String = some.iter().map(|made| made.route.as_str()).collect();
        let functions: String = some.iter().map(|made| made.rest.as_str()).collect();
        let server = Server::start(&b, &format!("{HEAD}{routes}{REST}{functions}"), &[]);
        for Made { at, rest, joined, .. } in some {
            let mut of: HashMap<String, &str> = HashMap::new();
            // One of the requests has a value under the name of the person.
            let queries = ["of=8", "of=", "", "of=ann&7301=ann", "of=7301", "of=1:7301", "of=:"];
            for (name, query) in NAMES.iter().flat_map(|name| queries.map(|query| (*name, query))) {
                let before = server.log().len();
                let answer = server.get(&format!("/n{at}?me={name}&{query}"));
                if answer.0 == 200 {
                    let body = answer.body();
                    let none = body == "\"none\"";
                    assert!(none || body.contains(name), "{query} gives {body}\n{rest}");
                    // Two forms of a text for one place can be the same for two people. One cannot.
                    if !none && *joined <= 1 {
                        let first = *of.entry(body.to_string()).or_insert(name);
                        assert_eq!(first, name, "{query} gives {body}\n{rest}");
                    }
                    named += 1;
                } else {
                    let log = server.log();
                    let refused = log[before..].contains("R037");
                    assert!(!refused || *joined > 0, "{query}: the machine stops this\n{rest}");
                    twice += usize::from(refused);
                    stopped += usize::from(!refused);
                }
            }
        }
    }
    println!(
        "{} taken, {left} refused, {named} answers, {twice} not sure, {stopped} stopped for another reason",
        taken.len()
    );
    assert!(taken.len() > wanted / 20 && left > wanted / 20 && named > wanted / 5, "{}", taken.len());
}
