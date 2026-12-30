//! Short cuts must not change anything. Random programs run with them and without them, with every amount
//! of fuel, and everything that can be seen has to be the same.

use super::Step;
use crate::machine::{machine, Config};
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
    match d.roll(14) {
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
        _ => vec![same, load(d), call("push", 2), to],
    }
}

fn program(d: &mut Dice) -> Judged {
    let mut code = Vec::new();
    for local in 0..LOCALS - d.roll(2) {
        code.extend([json!(["CONST", 1 + d.roll(4), 0]), json!(["STORE", local, 0])]);
    }
    let mut begins = Vec::new();
    for _ in 0..4 + d.roll(8) {
        begins.push(code.len());
        code.extend(statement(d));
    }
    begins.push(code.len());
    // The end shows every variable that was set for certain.
    code.extend([json!(["LOAD", 0, 0]), json!(["CALLB", "str", 1]), json!(["CALLB", "len", 1])]);
    code.extend([json!(["CALLB", "print", 1]), json!(["RET", 0, 0])]);
    for i in &mut code {
        if i[1] == json!(-1) {
            i[1] = json!(begins[d.roll(begins.len() as u64) as usize]);
        }
    }
    let main = json!({ "params": 0, "nlocals": LOCALS, "public": false, "code": code });
    let modules = json!({ "t": { "manifest": {}, "functions": { "main": main } } });
    let body = json!({ "magic": "DOOMED", "version": 4, "module": "t", "verdict": {}, "consts": consts(), "modules": modules });
    let artifact = seal_artifact(body, None).unwrap();
    judge(artifact.as_bytes(), Trust::default()).expect("the judge accepts it")
}

/// Its output, why it stopped, and the fuel that is left.
fn seen(judged: &Judged, fuel: u64, short: bool) -> (Vec<u8>, String, u64) {
    let inputs = [("q".into(), "a".into()), ("password".into(), "7".into())].into();
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let mut m = machine(judged, Config { fuel, inputs, ..Config::default() }, &mut out, &mut log);
    m.prepare().unwrap();
    if !short {
        let alone = |f: &doom_code::Function| f.code.iter().map(|i| Step::One(*i)).collect();
        m.steps = judged.program().functions.iter().map(alone).collect();
    }
    let end = m.call(judged.program().main().unwrap(), Vec::new());
    let end = match end {
        Ok(v) => format!("{v:?}"),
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
        let judged = program(&mut Dice(seed));
        for fuel in (0..90).chain([1_000]) {
            let (plain, short) = (seen(&judged, fuel, false), seen(&judged, fuel, true));
            assert_eq!(plain, short, "seed {seed}, fuel {fuel}, {:?}", judged.program().functions);
            *ends.entry(plain.1.get(..4).unwrap_or("ok").to_string()).or_insert(0) += 1;
        }
    }
    // Otherwise the programs would not reach what the short cuts have to get right.
    for code in ["R001", "R003", "R004", "R005", "R010", "R038"] {
        assert!(ends.contains_key(code), "{ends:?}");
    }
}
