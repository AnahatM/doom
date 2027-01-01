//! Short cuts must not change anything. Random programs run with them and without them, with every amount
//! of fuel, and everything that can be seen has to be the same.

use super::Step;
use crate::machine::{machine, Config, Machine};
use crate::value::{Data, Label};
use doom_code::seal_artifact;
use doom_judge::{judge, Judged, Trust};
use serde_json::{json, Value};

/// How many variables the programs have.
const LOCALS: u64 = 4;

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % sides
    }

    fn pick(&mut self, from: &[&str]) -> String {
        from[self.roll(from.len() as u64) as usize].into()
    }
}

/// Numbers at the ends of their range, texts, and things that are no numbers at all.
fn consts() -> Value {
    json!([
        null,
        0,
        1,
        2,
        -1,
        3_000_000_000_i64,
        i64::MAX,
        i64::MIN,
        true,
        "",
        "ab<",
        "q",
        "password",
        ["<p>", "</p>"],
        ["", "<b title=\"", "\"></b>"]
    ])
}

fn load(d: &mut Dice) -> Value {
    match d.roll(8) {
        0..5 => json!(["LOAD", d.roll(LOCALS), 0]),
        // Mostly numbers, now and then something else.
        5..7 => json!(["CONST", 1 + d.roll(7), 0]),
        _ => json!(["CONST", d.roll(11), 0]),
    }
}

/// One statement, which leaves nothing on the stack. `at` is where it begins and `len` how long all is.
fn statement(d: &mut Dice) -> Vec<Value> {
    let to = json!(["STORE", d.roll(LOCALS), 0]);
    let same = json!(["LOAD", to[1], 0]);
    let call = |name: &str, argc: usize| json!(["CALLB", name, argc]);
    let arith = |d: &mut Dice| json!([d.pick(&["ADD", "ADD", "SUB", "MUL", "DIV", "MOD"]), 0, 0]);
    let compare = |d: &mut Dice| json!([d.pick(&["EQ", "NE", "LT", "LE", "GT", "GE"]), 0, 0]);
    match d.roll(18) {
        // More calculations than one short cut makes, some of them with what is on the stack already.
        4 if d.roll(2) == 0 => {
            let mut code = vec![load(d)];
            let mut waiting = 0;
            for _ in 0..2 + d.roll(5) {
                code.push(load(d));
                if d.roll(3) == 0 {
                    waiting += 1;
                } else {
                    code.push(arith(d));
                }
            }
            code.extend((0..waiting).map(|_| arith(d)));
            code.push(to);
            code
        }
        // The end of a loop or of one side of a condition.
        3 if d.roll(6) == 0 => vec![load(d), load(d), arith(d), to, json!(["JMP", -1, 0])],
        0..4 => vec![load(d), load(d), arith(d), to],
        4 => vec![load(d), load(d), arith(d), load(d), arith(d), to],
        5 => vec![load(d), load(d), load(d), arith(d), arith(d), to],
        // A condition, whose jump gets its place later.
        6..9 => vec![load(d), load(d), compare(d), json!(["JMPF", -1, 0])],
        9 => vec![
            load(d),
            json!(["CONST", 3, 0]),
            json!(["MOD", 0, 0]),
            json!(["CONST", 1, 0]),
            compare(d),
            json!(["JMPF", -1, 0]),
        ],
        10 => vec![same, load(d), json!(["ADD", 0, 0]), to],
        11 => vec![json!(["CONST", 14, 0]), same, load(d), json!(["MKLIST", 2, 0]), call("html", 2), to],
        12 => {
            let list = [json!(["MKLIST", 0, 0]), json!(["CONST", 11 + d.roll(2), 0])];
            let [list, name] = list;
            if d.roll(2) == 0 {
                vec![list, load(d), call("push", 2), to]
            } else {
                vec![name, call("input", 1), to]
            }
        }
        13 => vec![same, load(d), call("push", 2), to],
        // Lists, and what a loop does with one.
        14 => {
            let items = 1 + d.roll(3);
            let mut code: Vec<Value> = (0..items).map(|_| load(d)).collect();
            code.extend([json!(["MKLIST", items, 0]), to]);
            code
        }
        15 => vec![load(d), load(d), call("len", 1), json!(["LT", 0, 0]), json!(["JMPF", -1, 0])],
        16 => vec![load(d), load(d), json!(["INDEX", 0, 0]), to],
        _ => vec![same, json!(["CONST", 1 + d.roll(3), 0]), json!(["INDEX", 0, 0]), load(d), arith(d), to],
    }
}

/// With `given`, the function `f` gets every variable as an argument and gives all of them back.
fn program(d: &mut Dice, given: bool) -> Judged {
    let mut code = Vec::new();
    for local in 0..if given { 0 } else { LOCALS - d.roll(2) } {
        code.extend([json!(["CONST", 1 + d.roll(4), 0]), json!(["STORE", local, 0])]);
    }
    let mut begins = Vec::new();
    for _ in 0..4 + d.roll(8) {
        begins.push(code.len());
        code.extend(statement(d));
    }
    begins.push(code.len());
    if given {
        code.extend((0..LOCALS).map(|local| json!(["LOAD", local, 0])));
        code.extend([json!(["MKLIST", LOCALS, 0]), json!(["RET", 0, 0])]);
    } else {
        // The end shows every variable that was set for certain.
        code.extend([json!(["LOAD", 0, 0]), json!(["CALLB", "str", 1]), json!(["CALLB", "len", 1])]);
        code.extend([json!(["CALLB", "print", 1]), json!(["RET", 0, 0])]);
    }
    for i in &mut code {
        if i[1] == json!(-1) {
            i[1] = json!(begins[d.roll(begins.len() as u64) as usize]);
        }
    }
    let all =
        json!({ "params": if given { LOCALS } else { 0 }, "nlocals": LOCALS, "public": false, "code": code });
    let idle =
        json!({ "params": 0, "nlocals": 0, "public": false, "code": [["CONST", 0, 0], ["RET", 0, 0]] });
    let functions = if given { json!({ "main": idle, "f": all }) } else { json!({ "main": all }) };
    let modules = json!({ "t": { "manifest": {}, "functions": functions } });
    let body = json!({ "magic": "DOOMED", "version": 4, "module": "t", "verdict": {}, "consts": consts(), "modules": modules });
    let artifact = seal_artifact(body, None).unwrap();
    judge(artifact.as_bytes(), Trust::default()).expect("the judge accepts it")
}

/// The labels that values get at random. Few are secret, because those stop most programs.
const LABELS: [Label; 9] = [
    Label::U,
    Label::PERSONAL,
    Label::WHO,
    Label::NUMBER,
    Label::PRIVATE,
    Label::OWN,
    Label::PARTED,
    Label::UNSURE,
    Label::CONVERTED,
];

/// A number, a text, or a list of them, each with labels of its own.
fn labelled(d: &mut Dice, m: &Machine, deep: bool) -> crate::value::Value {
    let mut v = match d.roll(if deep { 7 } else { 3 }) {
        0 => m.heap.str("ann".into(), Label::NONE).unwrap(),
        1 | 2 => crate::value::Value::int(d.roll(4) as i64, Label::NONE),
        _ => {
            let items = (0..1 + d.roll(4)).map(|_| labelled(d, m, false)).collect();
            m.heap.list(items, Label::NONE).unwrap()
        }
    };
    let secret = if d.roll(40) == 0 { Label::S } else { Label::NONE };
    v.label = LABELS.into_iter().filter(|_| d.roll(3) == 0).fold(secret, Label::join);
    v
}

/// A value with the label of each item.
fn shown(v: &crate::value::Value) -> String {
    let what = match &v.data {
        Data::List(l) => l.items().iter().map(shown).collect::<Vec<_>>().join(", "),
        _ => v.text_form(false).unwrap(),
    };
    format!("<{what}> {:?}", v.label)
}

/// Its output, why it stopped, and the fuel that is left. The arguments, if there are any, come from `given`.
fn seen(judged: &Judged, fuel: u64, short: bool, given: Option<u64>) -> (Vec<u8>, String, u64) {
    let inputs = [("q".into(), "a".into()), ("password".into(), "7".into())].into();
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let mut m = machine(judged, Config { fuel, inputs, ..Config::default() }, &mut out, &mut log);
    m.prepare().unwrap();
    if !short {
        let alone = |f: &doom_code::Function| f.code.iter().map(|i| Step::One(*i)).collect();
        m.steps = judged.program().functions.iter().map(alone).collect();
    }
    let mut args = Vec::new();
    let mut at = judged.program().main().unwrap();
    if let Some(seed) = given {
        let mut d = Dice(seed);
        args.extend((0..LOCALS).map(|_| labelled(&mut d, &m, true)));
        at = judged.program().functions.iter().position(|f| f.name == "f").unwrap();
    }
    let end = m.call(at, args);
    let end = match end {
        Ok(v) => shown(&v),
        Err(d) => format!("{} {}", d.code, d.msg),
    };
    let left = m.fuel;
    drop(m);
    (out, end, left)
}

#[test]
fn short_cuts_change_nothing() {
    let mut ends = std::collections::BTreeMap::new();
    for seed in 0..500 {
        let judged = program(&mut Dice(seed), false);
        for fuel in (0..90).chain([1_000]) {
            let (plain, short) = (seen(&judged, fuel, false, None), seen(&judged, fuel, true, None));
            assert_eq!(plain, short, "seed {seed}, fuel {fuel}, {:?}", judged.program().functions);
            *ends.entry(plain.1.get(..4).unwrap_or("ok").to_string()).or_insert(0) += 1;
        }
    }
    // Otherwise the programs would not reach what the short cuts have to get right.
    for code in ["R001", "R003", "R004", "R005", "R010", "R038"] {
        assert!(ends.contains_key(code), "{ends:?}");
    }
}

/// Whose data a value is must come out the same too, in every variable and every item.
#[test]
fn short_cuts_change_no_label() {
    let (mut ended, mut named) = (0, 0);
    for seed in 0..20_000 {
        let judged = program(&mut Dice(seed), true);
        let run = |short| seen(&judged, 400, short, Some(seed + 1_000_000));
        let (plain, short) = (run(false), run(true));
        assert_eq!(plain, short, "seed {seed}, {:?}", judged.program().functions);
        ended += u32::from(plain.1.starts_with('<'));
        named += u32::from(plain.1.contains("> Label(8)"));
    }
    assert!(ended > 300 && named > 30, "{ended} ended, {named} with a name");
}
