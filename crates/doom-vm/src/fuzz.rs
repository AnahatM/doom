//! Random attacks on the judge and the runtime. `conformance/fuzz.py` collects the programs to start
//! from and runs the ignored tests here; without it they do nothing.
//!
//! Programs are changed at random, sealed again as an attacker without a key could, and judged. What the
//! judge accepts runs, and answers random requests if it is a server. Whatever it is:
//!
//! - nothing panics, and no program is stopped with R099, which stands for a fault of Doom itself;
//! - no secret is written, logged, recorded or sent, not even in a message;
//! - no page contains markup that came from outside, or a `<meta>` that does what such a text says;
//! - a redirect stays on this server, and no file outside the granted directories is touched.
//!
//! Another test runs programs twice, with other secrets, and compares everything that can be seen.

#[path = "fuzz_connected.rs"]
mod connected;
#[path = "fuzz_forms.rs"]
mod forms;
#[path = "fuzz_live.rs"]
mod live;

use crate::http::{self, Reply};
use crate::machine::{machine, Config};
use crate::operations::Operator;
use crate::records::LogFormat;
use crate::serve::{Answer, Next};
use crate::tests::{try_link_dir, Dir};
use crate::trace::Trace;
use doom_code::accounts::Page;
use doom_code::origin::Origin;
use doom_code::{limits, Builtin, Cap};
use doom_judge::{judge, Judged, Trust};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{self, BufRead, Read, Seek, SeekFrom, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{env, fs};

/// In every secret, and nowhere else.
const SECRET: &str = "cANARYs3cret";
/// In what comes from outside. Escaping changes it.
const MARKUP: &str = "<zq9 x='\"&>";

/// Files in the granted directories, and others that a link there leads to.
const PATHS: [&str; 4] = ["data/a.txt", "data/link/canary.txt", "data/link/new.txt", "out/x.txt"];

/// Small and fast, and the same numbers for the same seed (SplitMix64).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Below `n`, or 0 if `n` is 0.
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> Option<&'a T> {
        from.get(self.below(from.len()))
    }
}

/// A program to start from: a line of the file that `fuzz.py` writes.
struct Start {
    body: Value,
    /// Requests to a server, and what one says to a client.
    requests: Vec<String>,
    replies: Vec<String>,
}

impl Start {
    fn read(line: &str) -> Start {
        let mut line: Value = serde_json::from_str(line).unwrap();
        let texts = |v: &Value| v.as_array().unwrap().iter().map(|t| t.as_str().unwrap().into()).collect();
        Start {
            requests: texts(&line["requests"]),
            replies: texts(&line["replies"]),
            body: line["body"].take(),
        }
    }
}

/// What mutations draw from: everything that occurs in the programs to start from.
struct Pool {
    starts: Vec<Start>,
    consts: Vec<Value>,
    grants: BTreeMap<String, Vec<Value>>,
    requests: Vec<Vec<u8>>,
    replies: Vec<Vec<u8>>,
}

impl Pool {
    fn read(dir: &Path) -> Pool {
        let text = fs::read_to_string(dir.join("programs.jsonl")).unwrap();
        let starts: Vec<Start> = text.lines().map(Start::read).collect();
        let mut consts: Vec<Value> =
            starts.iter().flat_map(|s| s.body["consts"].as_array().unwrap().clone()).collect();
        consts.extend([
            json!(i64::MAX),
            json!(i64::MIN),
            json!(""),
            json!([]),
            json!("\u{0}"),
            json!("../x"),
        ]);
        consts.extend(PATHS.map(Value::from));
        consts.push(json!(MARKUP));
        let mut seen = HashSet::new();
        consts.retain(|c| seen.insert(c.to_string()));
        let mut grants: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for s in &starts {
            for m in manifests(&s.body) {
                for (cap, params) in m {
                    grants.entry(cap.clone()).or_default().push(params.clone());
                }
            }
        }
        let bytes = |t: &String| t.clone().into_bytes();
        let requests = starts.iter().flat_map(|s| s.requests.iter().map(bytes)).collect();
        let replies = starts.iter().flat_map(|s| s.replies.iter().map(bytes)).collect();
        Pool { starts, consts, grants, requests, replies }
    }
}

fn manifests(body: &Value) -> Vec<&Map<String, Value>> {
    match body.get("modules") {
        Some(m) => {
            m.as_object().into_iter().flatten().filter_map(|(_, m)| m["manifest"].as_object()).collect()
        }
        None => body["manifest"].as_object().into_iter().collect(),
    }
}

/// The modules, each with a `manifest` and `functions`. Before version 3, the body is the only one.
fn modules(body: &mut Value) -> Vec<&mut Value> {
    if body.get("modules").is_some() {
        body["modules"].as_object_mut().into_iter().flatten().map(|(_, m)| m).collect()
    } else {
        vec![body]
    }
}

fn op(name: &str, a: impl Into<Value>, b: usize) -> Value {
    json!([name, a.into(), b])
}

/// Something that leaves one value on the stack.
fn push(rng: &mut Rng, locals: usize, consts: usize) -> Value {
    if locals > 0 && rng.one_in(2) {
        op("LOAD", rng.below(locals), 0)
    } else {
        op("CONST", rng.below(consts), 0)
    }
}

/// Puts `new` at `at`, and keeps jumps where they were.
fn insert(code: &mut Vec<Value>, at: usize, new: Vec<Value>) {
    for i in code.iter_mut().filter(|i| i[0] == "JMP" || i[0] == "JMPF") {
        if let Some(to) = i[1].as_u64().filter(|to| *to > at as u64) {
            i[1] = json!(to + new.len() as u64);
        }
    }
    code.splice(at..at, new);
}

/// Changes one function, mostly so that the stack still fits.
fn edit(rng: &mut Rng, f: &mut Value, consts: usize) {
    if rng.one_in(60) {
        let key = if rng.one_in(2) { "nlocals" } else { "params" };
        f[key] = json!(rng.below(6));
    }
    let locals = f["nlocals"].as_u64().unwrap_or(0) as usize;
    let Some(code) = f["code"].as_array_mut().filter(|c| !c.is_empty()) else { return };
    let at = rng.below(code.len());
    let name = code[at][0].as_str().unwrap_or("").to_string();
    match rng.below(10) {
        // Another operand.
        0..=2 => {
            let len = code.len();
            match name.as_str() {
                "CONST" | "LOAD" => code[at] = push(rng, locals, consts),
                "STORE" => code[at][1] = json!(rng.below(locals)),
                "JMP" | "JMPF" => code[at][1] = json!(rng.below(len)),
                "CALLB" => {
                    let same =
                        |b: &&&Builtin| b.runtime_arity() == code[at][2].as_u64().unwrap_or(0) as usize;
                    let all: Vec<_> = Builtin::ALL.iter().collect();
                    let fits: Vec<_> = all.iter().filter(same).collect();
                    if let Some(b) = rng.pick(&fits) {
                        code[at][1] = json!(b.name());
                    }
                }
                _ => {}
            }
        }
        // Another operation with as many operands.
        3 => {
            const TWO: [&str; 12] =
                ["ADD", "SUB", "MUL", "DIV", "MOD", "EQ", "NE", "LT", "LE", "GT", "GE", "INDEX"];
            if TWO.contains(&name.as_str()) {
                code[at][0] = json!(rng.pick(&TWO));
            } else if name == "NOT" || name == "NEG" {
                code.remove(at);
                insert(code, at, vec![]);
            }
        }
        // A call to a built-in, whose result is dropped, kept, or used in place of another value.
        4..=6 => {
            let Some(b) = rng.pick(Builtin::ALL) else { return };
            let mut new: Vec<Value> = (0..b.runtime_arity()).map(|_| push(rng, locals, consts)).collect();
            if rng.one_in(4) && !new.is_empty() {
                // Its last argument is a list, as in a template.
                let last = new.len() - 1;
                let items = rng.below(3);
                new.splice(last.., (0..items).map(|_| push(rng, locals, consts)).collect::<Vec<_>>());
                new.push(op("MKLIST", items, 0));
            }
            new.push(op("CALLB", b.name(), b.runtime_arity()));
            let instead = name == "CONST" || name == "LOAD";
            if instead && rng.one_in(2) {
                code.remove(at);
                code.insert(at, new.pop().unwrap());
                insert(code, at, new);
            } else {
                new.push(if locals > 0 && rng.one_in(2) {
                    op("STORE", rng.below(locals), 0)
                } else {
                    op("POP", 0, 0)
                });
                insert(code, at, new);
            }
        }
        // One more step on the value that is there.
        7 => {
            let one: Vec<_> = Builtin::ALL.iter().filter(|b| b.runtime_arity() == 1).collect();
            let two: Vec<_> = Builtin::ALL.iter().filter(|b| b.runtime_arity() == 2).collect();
            if name == "CONST" || name == "LOAD" {
                let new = match rng.below(4) {
                    0 => vec![push(rng, locals, consts), op("ADD", 0, 0)],
                    1 => vec![op("MKLIST", 1, 0)],
                    2 => vec![op("CALLB", rng.pick(&one).unwrap().name(), 1)],
                    _ => vec![push(rng, locals, consts), op("CALLB", rng.pick(&two).unwrap().name(), 2)],
                };
                insert(code, at + 1, new);
            }
        }
        8 => code.swap(at, (at + 1).min(at.max(1))),
        _ => {
            let other = rng.below(code.len());
            code[at] = code[other].clone();
        }
    }
}

/// Grants each module what its code uses, and nothing else.
fn grant(rng: &mut Rng, module: &mut Value, pool: &Pool, served: bool, moves: bool) {
    let mut wanted = BTreeSet::new();
    wanted.extend(moves.then_some(Cap::Db.name()));
    for (_, f) in module["functions"].as_object().into_iter().flatten() {
        for i in f["code"].as_array().into_iter().flatten().filter(|i| i[0] == "CALLB") {
            let b = i[1].as_str().and_then(Builtin::from_name);
            wanted.extend(Cap::ALL.iter().filter(|c| b.is_some_and(|b| b.uses(**c))).map(|c| c.name()));
        }
    }
    let Some(manifest) = module["manifest"].as_object_mut() else { return };
    // A key for a server may be left out, and `http.serve` belongs to the routes.
    manifest.retain(|cap, _| wanted.contains(cap.as_str()) || (served && cap == Cap::HttpServe.name()));
    for cap in wanted.into_iter().filter(|c| *c != Cap::NetKey.name()) {
        if let Some(params) = pool.grants.get(cap).and_then(|all| rng.pick(all)) {
            manifest.entry(cap).or_insert(params.clone());
        }
    }
}

/// Changes any part of the body, without regard to what fits.
fn scramble(rng: &mut Rng, v: &mut Value, pool: &Pool) {
    if rng.one_in(4) {
        *v = match rng.below(6) {
            0 => Value::Null,
            1 => json!(-1),
            2 => json!({}),
            3 => json!(u64::MAX),
            4 => json!(true),
            _ => rng.pick(&pool.consts).cloned().unwrap_or_default(),
        };
        return;
    }
    match v {
        Value::Array(a) if !a.is_empty() => {
            let at = rng.below(a.len());
            match rng.below(6) {
                0 => drop(a.remove(at)),
                1 => a.push(a[at].clone()),
                _ => scramble(rng, &mut a[at], pool),
            }
        }
        Value::Object(o) if !o.is_empty() => {
            let key = o.keys().nth(rng.below(o.len())).unwrap().clone();
            match rng.below(12) {
                0 => drop(o.remove(&key)),
                1 => drop(o.insert(format!("{key}2"), o[&key].clone())),
                _ => scramble(rng, &mut o[&key], pool),
            }
        }
        _ => *v = rng.pick(&pool.consts).cloned().unwrap_or_default(),
    }
}

/// The position of a constant, which is added if it is new.
fn constant(body: &mut Value, new: Value) -> Option<usize> {
    let consts = body["consts"].as_array_mut()?;
    consts.iter().position(|c| *c == new).or_else(|| {
        consts.push(new);
        Some(consts.len() - 1)
    })
}

/// Lets a function return what only `redirect`, `page` and `not_found` should make: a list of a status and
/// a path or a text.
fn answer(rng: &mut Rng, body: &mut Value) -> Option<()> {
    const TO: [&str; 6] =
        ["/", "//evil.example/", "/\\evil.example", "https://evil.example/", "/a\r\nX: 1", MARKUP];
    let status = constant(body, json!(*rng.pick(&[200, 303, 404, 500, -1])?))?;
    let what = constant(body, json!(*rng.pick(&TO)?))?;
    let mut all = modules(body);
    let at = rng.below(all.len());
    let functions = all.get_mut(at)?["functions"].as_object_mut()?;
    let at = rng.below(functions.len());
    let code = functions.iter_mut().nth(at)?.1["code"].as_array_mut()?;
    let returns: Vec<usize> = (0..code.len()).filter(|i| code[*i][0] == "RET").collect();
    let at = *rng.pick(&returns)?;
    let last = if rng.one_in(2) { op("CONST", what, 0) } else { op("LOAD", 0, 0) };
    insert(code, at, vec![op("POP", 0, 0), op("CONST", status, 0), last, op("MKLIST", 2, 0)]);
    Some(())
}

/// Writes a table of lines that fits the code as it is now, with lines and files that nobody wrote.
fn lines(rng: &mut Rng, body: &mut Value) {
    if body["verdict"].get("lines").is_none() {
        return;
    }
    let lens: Vec<Vec<usize>> = modules(body)
        .iter()
        .map(|m| {
            let functions = m["functions"].as_object().into_iter().flatten();
            functions.map(|(_, f)| f["code"].as_array().map_or(0, Vec::len)).collect()
        })
        .collect();
    let mut one = |len: usize| {
        let mut out = if rng.one_in(8) { vec![0] } else { Vec::new() };
        let first = if len > 1 && rng.one_in(2) { 1 + rng.below(len - 1) } else { len };
        out.extend([first as i64, 1 + rng.below(9) as i64]);
        if first < len {
            out.extend([(len - first) as i64, 1 + rng.below(1 << 30) as i64]);
        }
        json!(out)
    };
    let functions: Vec<Value> = lens.iter().flatten().map(|len| one(*len)).collect();
    let files: Vec<String> = lens.iter().map(|_| format!("src/{}.doom", rng.below(100))).collect();
    body["verdict"]["lines"] = json!({ "files": files, "functions": functions });
}

fn mutate(rng: &mut Rng, body: &mut Value, pool: &Pool) {
    let steps = 1 + rng.below(3) * rng.below(5);
    for _ in 0..steps {
        let len = body["consts"].as_array().map_or(0, Vec::len);
        match rng.below(40) {
            0..=5 => {
                let new = rng.pick(&pool.consts).cloned().unwrap_or_default();
                let consts = body["consts"].as_array_mut().filter(|c| !c.is_empty());
                match consts {
                    // Each constant occurs once.
                    Some(consts) if consts.contains(&new) => {}
                    Some(consts) if rng.one_in(2) => consts.push(new),
                    Some(consts) => {
                        let at = rng.below(consts.len());
                        consts[at] = new;
                    }
                    None => {}
                }
            }
            6 => {
                if let Some(route) = body.get_mut("routes").and_then(Value::as_array_mut).and_then(|r| {
                    let at = rng.below(r.len());
                    r.get_mut(at)
                }) {
                    let public = route.get("public").is_some();
                    let route = route.as_object_mut().unwrap();
                    if public || rng.one_in(2) {
                        route.insert("method".into(), json!(if rng.one_in(2) { "GET" } else { "POST" }));
                    } else if route.remove("shared").is_none() {
                        route.insert("shared".into(), json!(true));
                    }
                }
            }
            7 => drop(answer(rng, body)),
            8 => drop(forms::take_files(rng, body)),
            9 => drop(forms::other_login(rng, body)),
            10 => drop(connected::take_json(rng, body)),
            11 => drop(connected::offer(rng, body)),
            12 | 13 => drop(live::make(rng, body)),
            _ => {
                let mut all = modules(body);
                let at = rng.below(all.len());
                let Some(functions) = all.get_mut(at).and_then(|m| m["functions"].as_object_mut()) else {
                    continue;
                };
                let at = rng.below(functions.len());
                if let Some((_, f)) = functions.iter_mut().nth(at) {
                    edit(rng, f, len);
                }
            }
        }
    }
    if !rng.one_in(20) {
        let entry = body["module"].as_str().unwrap_or("").to_string();
        let served = body.get("routes").is_some() || body.get("tools").is_some();
        let moves = body.get("migrations").is_some();
        if let Some(all) = body.get_mut("modules").and_then(Value::as_object_mut) {
            for (name, m) in all {
                grant(rng, m, pool, served && *name == entry, moves && *name == entry);
            }
        } else {
            grant(rng, body, pool, false, false);
        }
        if body["version"].as_u64().is_some_and(|v| v >= doom_code::VERSION_LIBRARY) {
            // The version says which built-ins there are.
            let text = body.to_string();
            let named = |b: &&Builtin| text.contains(&format!("\"{}\"", b.name()));
            let newest = Builtin::ALL.iter().filter(named).map(|b| b.since()).max().unwrap_or(0);
            let newest = if text.contains("\"upload\":true") { doom_code::VERSION_LIBRARY_2 } else { newest };
            let newer = ["\"accounts\":true", "\"fresh\":", "\"live\":", "\"json\":[", "\"net.header\""];
            let connected = ["tools", "jobs"].iter().any(|key| body.get(*key).is_some())
                || newer.iter().any(|part| text.contains(part));
            let newest = if connected { doom_code::VERSION_CONNECTED } else { newest };
            let least =
                if text.contains("\"Id\"") { doom_code::VERSION_ID } else { doom_code::VERSION_LIBRARY };
            let least = if moves { doom_code::VERSION_DATA } else { least };
            body["version"] = json!(newest.max(least));
        }
    }
    lines(rng, body);
    // Last, because everything above expects a whole program.
    if rng.one_in(25) {
        scramble(rng, body, pool);
    }
}

/// Changes a few bytes, mostly to ones that mean something in HTTP.
fn garble(rng: &mut Rng, bytes: &mut Vec<u8>) {
    const PIECES: [&[u8]; 22] = [
        b"\r\n",
        b"\n",
        b"\r",
        b"\0",
        b" ",
        b":",
        b"%",
        b"%00",
        b"%2e%2e",
        b"/",
        b"//",
        b"?",
        b"&",
        b"=",
        b"\xff",
        b"0",
        b"99999999999999999999",
        b"Content-Length: 5\r\n",
        b"Transfer-Encoding: chunked\r\n",
        b"HTTP/1.1",
        b"\xc3\xa9",
        b"<zq9 x='\"&>",
    ];
    for _ in 0..rng.below(4) {
        let at = rng.below(bytes.len() + 1);
        match rng.below(4) {
            0 if at < bytes.len() => bytes[at] = rng.next() as u8,
            1 if at < bytes.len() => drop(bytes.drain(at..(at + 1 + rng.below(6)).min(bytes.len()))),
            2 => bytes.truncate(at),
            _ => drop(bytes.splice(at..at, rng.pick(&PIECES).unwrap().iter().copied())),
        }
    }
}

/// Looks for a secret in everything that is written, without keeping it.
#[derive(Clone, Default)]
struct Watch(Arc<Mutex<(Vec<u8>, bool)>>);

impl Write for Watch {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut inner = self.0.lock().unwrap();
        let (tail, seen) = &mut *inner;
        tail.extend_from_slice(bytes);
        *seen |= holds(tail, SECRET);
        let keep = tail.len().min(SECRET.len());
        tail.drain(..tail.len() - keep);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Watch {
    fn seen(&self) -> bool {
        self.0.lock().unwrap().1
    }
}

/// A log in JSON, and whether it had something that is not one object on each line.
#[derive(Clone)]
struct Lines(Watch, Arc<Mutex<bool>>);

impl Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let object = |line: &[u8]| {
            let line: Option<Value> = serde_json::from_slice(line).ok();
            line.is_some_and(|l| ["kind", "level", "time"].iter().all(|field| l.get(field).is_some()))
        };
        let whole = bytes.strip_suffix(b"\n").is_some_and(|all| all.split(|b| *b == b'\n').all(object));
        *self.1.lock().unwrap() |= !whole;
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn holds(bytes: &[u8], text: &str) -> bool {
    bytes.windows(text.len()).any(|w| w == text.as_bytes())
}

/// The value of an input or a field of a request.
fn outside(rng: &mut Rng, name: &str) -> String {
    match rng.below(10) {
        0 => name.into(),
        8 => rng.pick(&PATHS).map_or("", |p| p).into(),
        1 => "1".into(),
        2 => "0190aaaa-0000-4000-8000-0123456789ab".into(),
        3 => "x' OR '1'='1".into(),
        4 => "../../outside/canary.txt".into(),
        5 => "javascript:alert(1)".into(),
        6 => r#"{"id":1,"name":"<zq9 x=","tags":[]}"#.into(),
        7 => String::new(),
        _ => MARKUP.into(),
    }
}

fn config(rng: &mut Rng, judged: &Judged, root: &Path) -> Config {
    let program = judged.program();
    let strings = program.consts.iter().filter_map(|c| match c {
        doom_code::Const::Str(s) => Some(s),
        _ => None,
    });
    let mut config = Config {
        root: root.into(),
        fuel: if rng.one_in(20) { 300_000 } else { 20_000 },
        audit: true,
        isolated: true,
        ..Config::default()
    };
    for s in strings.clone() {
        let hidden = doom_code::flaws::names_secret(s);
        config
            .inputs
            .insert(s.clone(), if hidden { format!("{SECRET} of a person") } else { outside(rng, s) });
    }
    let keys = program
        .modules
        .iter()
        .flat_map(|m| m.manifest.iter())
        .filter(|(c, _)| **c == Cap::Secrets || **c == Cap::NetKey);
    let keys = keys.flat_map(|(_, p)| p).filter_map(|p| p.split([' ', '=']).next()).map(String::from);
    for name in strings.cloned().chain(keys) {
        config.secrets.insert(name, format!("{SECRET}-0123456789"));
    }
    config
}

/// Judges the artifact and, if it is accepted, runs it. Says how it ended, or what must not happen.
fn attack(
    rng: &mut Rng,
    artifact: &[u8],
    requests: &[Vec<u8>],
    root: &Path,
) -> Result<Vec<&'static str>, String> {
    let judged = match judge(artifact, Trust::default()) {
        Ok(judged) => judged,
        Err(refused) => return Ok(vec![refused.code]),
    };
    let mut config = config(rng, &judged, root);
    if rng.one_in(4) {
        // A server that grants only some of what the program asks for.
        let all = judged.program().modules.iter().flat_map(|m| m.manifest.clone());
        config.ceiling = Some(all.filter(|_| !rng.one_in(3)).collect());
    }
    let ceiling = config.ceiling.clone();
    let (mut out, mut log, trace) = (Watch::default(), Watch::default(), Watch::default());
    let watches = [out.clone(), log.clone(), trace.clone()];
    config.trace = rng.one_in(2).then(|| Trace::new(Box::new(trace), rng.one_in(2)));
    let as_json = rng.one_in(3);
    if as_json {
        let slow = Some(Duration::ZERO);
        config.operator = Operator { log: LogFormat::Json, slow, ..Operator::default() }.into();
    }
    let mut lines = Lines(log.clone(), Arc::default());
    let broken = lines.1.clone();
    let log: &mut (dyn Write + Send) = if as_json { &mut lines } else { &mut log };
    let mut m = machine(&judged, config, &mut out, log);
    let mut ends = vec![];
    let main = judged.program().main().ok_or("no main")?;
    let done = m
        .prepare()
        .and_then(|()| m.migrate())
        .and_then(|()| m.open_accounts())
        .and_then(|()| m.call(main, Vec::new()));
    ends.push(done.map_or_else(|d| d.code, |_| "ok"));
    if ends == ["ok"] && (!judged.program().routes.is_empty() || judged.program().toolbox.is_some()) {
        let gate = m.gate.clone();
        let entry = judged.program().modules.get(judged.program().entry).ok_or("no entry")?;
        let port = entry.manifest.get(&Cap::HttpServe).and_then(|p| p.first()).cloned().unwrap_or_default();
        let mut session = String::new();
        for _ in 0..1 + rng.below(8) {
            let Some(raw) = rng.pick(requests) else { break };
            let raw = String::from_utf8_lossy(raw).replace("$PORT", &port).replace("$SESSION", &session);
            let mut raw = raw.into_bytes();
            if rng.one_in(2) {
                raw = forms::request(rng, &judged.program().routes, &port).unwrap_or(raw);
            }
            if rng.one_in(2) {
                raw = connected::request(rng, judged.program(), &port).unwrap_or(raw);
            }
            if !rng.one_in(3) && !session.is_empty() && !holds(&raw, "Cookie:") {
                if let Some(at) = raw.windows(2).position(|w| w == b"\r\n") {
                    let cookie = format!("\r\nCookie: {}={session}", crate::login::SESSION);
                    raw.splice(at..at, cookie.into_bytes());
                }
            }
            if rng.one_in(3) {
                live::ask(rng, &mut raw);
            }
            if rng.one_in(3) {
                garble(rng, &mut raw);
            }
            let request = match gate.read(&mut raw.as_slice()) {
                Ok(request) => request,
                Err(refused) => {
                    if !(400..500).contains(&refused.0) {
                        return Err(format!("a request was refused with {}", refused.0));
                    }
                    continue;
                }
            };
            forms::one_meaning(&request)?;
            connected::one_meaning(&request, judged.program())?;
            let next = m.answer(&request).map_err(|d| format!("the server ended: {} {}", d.code, d.msg))?;
            let answer = match next {
                Next::Answer(answer) => answer,
                Next::Check(guess) => {
                    // A new password is hashed with the check of the old one. Any other check would only take time.
                    let right = match guess.page() {
                        Some(Page::Password | Page::New) => guess.check(),
                        _ => Ok(guess.stored.is_some() && !rng.one_in(4)),
                    };
                    let answer = m
                        .stage(true, |m| m.checked(&guess, right, Instant::now()))
                        .map_err(|d| format!("the server ended: {} {}", d.code, d.msg))?
                        .unwrap_or_else(|stopped| stopped);
                    if let Some((_, rest)) = answer.cookies.first().and_then(|c| c.split_once('=')) {
                        session = rest.split(';').next().unwrap_or("").into();
                    }
                    answer
                }
            };
            sound(&answer)?;
            live::sound(&answer, &request, &judged.program().routes)?;
            m.after_answer().map_err(|d| format!("the server ended: {} {}", d.code, d.msg))?;
            connected::readable(&answer)?;
            ends.push(match answer.status {
                200 => "200",
                303 => "303",
                403 => "403",
                404 => "404",
                500 => "500",
                _ => "other",
            });
        }
        for job in 0..judged.program().jobs.len() {
            m.job(job).map_err(|d| format!("a job ended the server: {} {}", d.code, d.msg))?;
            ends.push("job");
        }
    }
    let told = m.recorded().iter().any(|e| holds(e.as_bytes(), SECRET));
    if m.recorded().iter().any(|e| e.contains("R099")) || ends.contains(&"R099") {
        return Err("R099".into());
    }
    if let Some(ceiling) = ceiling {
        let beyond = |e: &&String| needs(e).is_some_and(|cap| !ceiling.contains_key(&cap));
        if let Some(event) = m.recorded().iter().find(beyond) {
            return Err(format!("the server does not grant this: {event}"));
        }
    }
    if told || watches.iter().any(Watch::seen) {
        return Err("a secret was written".into());
    }
    if *broken.lock().unwrap() {
        return Err("a line of the log is no object".into());
    }
    Ok(ends)
}

/// What an event on record needed.
fn needs(event: &str) -> Option<Cap> {
    let event: Value = serde_json::from_str(event).ok()?;
    match event["event"].as_str()? {
        "db.query" | "db.exec" | "account.create" | "account.remove" => Some(Cap::Db),
        "mail.send" | "mail.refused" => Some(Cap::Mail),
        "fs.read" => Some(Cap::FsRead),
        "fs.write" => Some(Cap::FsWrite),
        "net.send" | "http.send" | "http.reply" => Some(Cap::Net),
        "secret.read" => Some(Cap::Secrets),
        "exec" => Some(Cap::Exec),
        "log" => Some(Cap::Log),
        _ => None,
    }
}

fn sound(answer: &Answer) -> Result<(), String> {
    let bytes = answer.bytes(false, false);
    if holds(&bytes, SECRET) || answer.file.as_ref().is_some_and(|f| holds(f, SECRET)) {
        return Err("a secret was sent".into());
    }
    if answer.kind.starts_with("text/html") {
        if holds(answer.body.as_bytes(), "<zq9") {
            return Err("markup from outside is part of a page".into());
        }
        let page = answer.body.to_ascii_lowercase();
        let mut tags = page.split("<meta").skip(1).filter_map(|rest| rest.split('>').next());
        if tags.any(|tag| tag.contains("http-equiv") && tag.contains("zq9")) {
            return Err("a text from outside tells the browser what to do with a page".into());
        }
    }
    if let Some(to) = &answer.location {
        if !to.starts_with('/') || to.starts_with("//") || to.contains(['\\', '\r', '\n']) {
            return Err(format!("a redirect leads to {to:?}"));
        }
    }
    Ok(())
}

/// A server that has sent these bytes.
struct Said(io::Cursor<Vec<u8>>);

impl Read for Said {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Write for Said {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn reply(bytes: &[u8]) -> Result<&'static str, String> {
    let origin = Origin::parse("https://a.example").ok_or("no origin")?;
    let request = http::Request { origin: &origin, method: "GET", target: "/", headers: &[], body: None };
    match http::talk(Said(io::Cursor::new(bytes.to_vec())), &request) {
        Ok(Reply { status, body, .. })
            if (200..600).contains(&status) && body.chars().count() <= limits::TEXT =>
        {
            Ok("read")
        }
        Ok(r) => Err(format!("a reply with status {} and {} bytes", r.status, r.body.len())),
        Err(d) if d.code == "R099" => Err("R099".into()),
        Err(d) => Ok(d.code),
    }
}

/// A directory for files, with a link in it that leads out, and a secret outside.
fn directory(name: &str) -> Dir {
    // On a busy computer the folder of the last round can still be there, and then no link can be made in it.
    for n in 0..10 {
        let dir = Dir::new(&format!("{name}-{n}"));
        if furnished(&dir) {
            return dir;
        }
        println!("{} is still in use; another folder is taken", dir.0.display());
    }
    panic!("no folder for files could be made");
}

fn furnished(dir: &Dir) -> bool {
    for d in ["root/data", "root/out", "outside"] {
        fs::create_dir_all(dir.0.join(d)).unwrap();
    }
    fs::write(dir.0.join("outside/canary.txt"), SECRET).unwrap();
    fs::write(dir.0.join("root/data/a.txt"), "a").unwrap();
    try_link_dir(&dir.0.join("outside"), &dir.0.join("root/data/link"))
}

/// Whether only the granted directories were touched.
fn untouched(dir: &Dir) -> bool {
    let names = |d: &str| fs::read_dir(dir.0.join(d)).unwrap().count();
    (names("."), names("outside")) == (4, 1)
        && fs::read_to_string(dir.0.join("outside/canary.txt")).unwrap() == SECRET
}

struct Worker<'a> {
    pool: &'a Pool,
    dir: &'a Path,
    rng: Rng,
    n: usize,
    /// The input that is being tried, for the case that the process does not survive it.
    current: fs::File,
    /// Programs that ended in a way that was new.
    found: Vec<(Value, Vec<Vec<u8>>)>,
    ways: HashSet<String>,
    ended: BTreeMap<String, u64>,
}

impl Worker<'_> {
    fn note(&mut self, bytes: &[u8]) {
        self.current.seek(SeekFrom::Start(0)).unwrap();
        self.current.write_all(bytes).unwrap();
        self.current.set_len(bytes.len() as u64).unwrap();
    }

    fn step(&mut self, root: &Path) {
        let kind = self.rng.below(40);
        let (kind, input, result) = if kind == 0 {
            let mut bytes = self.rng.pick(&self.pool.replies).cloned().unwrap_or_default();
            garble(&mut self.rng, &mut bytes);
            self.note(&bytes);
            let result = catch_unwind(AssertUnwindSafe(|| reply(&bytes).map(|end| vec![end])));
            ("reply", bytes, result)
        } else {
            let old = !self.found.is_empty() && self.rng.one_in(2);
            let (mut body, requests) = if old {
                let at = self.rng.below(self.found.len());
                self.found[at].clone()
            } else {
                let start = self.rng.pick(&self.pool.starts).unwrap();
                (start.body.clone(), start.requests.iter().map(|r| r.clone().into_bytes()).collect())
            };
            mutate(&mut self.rng, &mut body, self.pool);
            let slow = body.to_string().contains("\"password.");
            if slow && !self.rng.one_in(30) {
                return;
            }
            let mut bytes = doom_code::seal_artifact(body.clone(), None).unwrap_or_default().into_bytes();
            if kind == 1 {
                garble(&mut self.rng, &mut bytes);
            }
            self.note(&bytes);
            let more = if self.rng.one_in(4) { &self.pool.requests } else { &requests };
            let result = catch_unwind(AssertUnwindSafe(|| attack(&mut self.rng, &bytes, more, root)));
            if let Ok(Ok(ends)) = &result {
                let caps =
                    manifests(&body).iter().flat_map(|m| m.keys().cloned()).collect::<Vec<_>>().join(",");
                if !ends[0].starts_with('J')
                    && self.ways.insert(format!("{ends:?}{caps}"))
                    && self.found.len() < 5_000
                {
                    self.found.push((body, requests));
                }
            }
            ("artifact", bytes, result)
        };
        self.n += 1;
        let wrong = match result {
            Ok(Ok(ends)) => {
                for end in ends {
                    *self.ended.entry(format!("{kind} {end}")).or_default() += 1;
                }
                return;
            }
            Ok(Err(wrong)) => wrong,
            Err(_) => "a panic".into(),
        };
        let name = format!("{kind}-{}.txt", doom_code::sha256_hex(&input).get(..12).unwrap_or(""));
        fs::write(self.dir.join("failures").join(&name), &input).unwrap();
        println!("FAILED {name}: {wrong}");
        *self.ended.entry(format!("FAILED {wrong}")).or_default() += 1;
    }
}

fn setting(name: &str) -> Option<u64> {
    env::var(name).ok()?.parse().ok()
}

#[test]
#[ignore = "runs for as long as conformance/fuzz.py says"]
fn attacks() {
    let Some(dir) = env::var_os("DOOM_FUZZ_DIR").map(PathBuf::from) else { return };
    // As much stack as the command gives the program.
    std::thread::Builder::new().stack_size(64 << 20).spawn(move || work(&dir)).unwrap().join().unwrap();
}

fn work(dir: &Path) {
    let until = Instant::now() + Duration::from_secs(setting("DOOM_FUZZ_SECONDS").unwrap_or(10));
    let part = setting("DOOM_FUZZ_PART").unwrap_or(0);
    let pool = Pool::read(dir);
    std::panic::set_hook(Box::new(|p| println!("panic: {p}")));
    let mut w = Worker {
        pool: &pool,
        dir,
        rng: Rng(setting("DOOM_FUZZ_SEED").unwrap_or(1).wrapping_mul(1_000_003).wrapping_add(part)),
        n: 0,
        current: fs::File::create(dir.join(format!("current-{part}.txt"))).unwrap(),
        found: Vec::new(),
        ways: HashSet::new(),
        ended: BTreeMap::new(),
    };
    while Instant::now() < until {
        let files = directory("fuzz");
        let root = files.0.join("root");
        for _ in 0..3_000 {
            w.step(&root);
            if Instant::now() >= until {
                break;
            }
        }
        if !untouched(&files) {
            println!("FAILED a file outside was touched");
            *w.ended.entry("FAILED files".into()).or_default() += 1;
        }
    }
    let ended = w.ended;
    println!("RESULT {}", json!({ "tried": w.n, "ended": ended }));
    assert!(!ended.keys().any(|e| e.starts_with("FAILED")));
}

/// Runs what the reference compiled, and compares what comes out.
#[test]
#[ignore = "needs the programs that conformance/fuzz.py makes"]
fn agrees_with_the_reference() {
    let Some(dir) = env::var_os("DOOM_FUZZ_DIR").map(PathBuf::from) else { return };
    let (mut same, mut stopped, mut refused, mut different) = (0, 0, 0, 0);
    let part = setting("DOOM_FUZZ_PART").unwrap_or(0);
    let file = fs::File::open(dir.join(format!("known-{part}.jsonl"))).unwrap();
    for line in io::BufReader::new(file).lines() {
        let known: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let text = |v: &Value| v.as_str().unwrap().to_string();
        let pairs = |v: &Value| v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), text(v))).collect();
        let artifact = text(&known["artifact"]);
        // Some rules are newer than the reference, such as the one about permissions that nothing uses.
        let Ok(judged) = judge(artifact.as_bytes(), Trust::default()) else {
            refused += 1;
            continue;
        };
        let config = Config {
            inputs: pairs(&known["inputs"]),
            secrets: pairs(&known["secrets"]),
            fuel: known["fuel"].as_u64().unwrap(),
            isolated: true,
            ..Config::default()
        };
        let (mut out, mut log) = (Vec::new(), Vec::new());
        let doom = crate::run(&judged, config, &mut out, &mut log).doom;
        let out = String::from_utf8(out).unwrap();
        // The reference has no rule that `hash` is no protection for a password or that a secret decides
        // nothing, and no limit on how deep lists are nested. Up to there both do the same.
        let newer = doom
            .as_ref()
            .is_some_and(|d| matches!(d.code, "R036" | "R038") || d.msg == "values are nested too deeply");
        if newer && known["stdout"].as_str().unwrap().starts_with(&out) {
            refused += 1;
            continue;
        }
        if json!(doom.is_some()) != known["stopped"]
            || json!(out) != known["stdout"]
            || doom.is_some_and(|d| d.code == "R099")
        {
            different += 1;
            println!(
                "DIFFERENT {doom:?} {out:?} instead of {} {}\n{artifact}",
                known["stopped"], known["stdout"]
            );
        } else if doom.is_some() {
            stopped += 1;
        } else {
            same += 1;
        }
    }
    let ended = json!({ "ran": same, "stopped": stopped, "refused": refused, "different": different });
    println!("RESULT {}", json!({ "tried": same + stopped + refused + different, "ended": ended }));
    assert_eq!(different, 0);
}

/// Everything a run lets out.
#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Vec<u8>>>);

impl Write for Seen {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Runs the program and answers a few requests. Returns all that can be seen from outside: what it
/// wrote and answered, its record of effects, and how it ended. The seed decides everything else.
fn observed(seed: u64, judged: &Judged, requests: &[Vec<u8>], root: &Path, secret: &str) -> String {
    let mut rng = Rng(seed);
    let mut config = config(&mut rng, judged, root);
    config.secrets.values_mut().for_each(|v| *v = secret.into());
    // A password that a person types is one, too.
    config.inputs.values_mut().filter(|v| v.contains(SECRET)).for_each(|v| *v = secret.into());
    let (mut out, mut log, steps) = (Seen::default(), Seen::default(), Seen::default());
    let written = out.clone();
    // Every step of the program is for somebody who does not know its secrets.
    config.trace = Some(Trace::new(Box::new(steps.clone()), rng.one_in(2)));
    let mut m = machine(judged, config, &mut out, &mut log);
    let mut seen = Vec::new();
    let done = m.prepare().and_then(|()| m.migrate()).and_then(|()| m.open_accounts());
    let done = done.and_then(|()| m.call(judged.program().main().unwrap(), Vec::new()));
    seen.push(done.as_ref().map_or_else(|d| d.code, |_| "ok").to_string());
    if done.is_ok() && (!judged.program().routes.is_empty() || judged.program().toolbox.is_some()) {
        let gate = m.gate.clone();
        let entry = judged.program().modules.get(judged.program().entry).unwrap();
        let port = entry.manifest.get(&Cap::HttpServe).and_then(|p| p.first()).cloned().unwrap_or_default();
        for _ in 0..4 {
            let Some(raw) = rng.pick(requests) else { break };
            let raw = String::from_utf8_lossy(raw).replace("$PORT", &port);
            let Ok(request) = gate.read(&mut raw.as_bytes()) else { continue };
            let Ok(Next::Answer(answer)) = m.answer(&request) else { break };
            seen.push(String::from_utf8_lossy(&answer.bytes(false, false)).into_owned());
            seen.extend(answer.file.iter().map(|f| String::from_utf8_lossy(f).into_owned()));
        }
        for job in 0..judged.program().jobs.len() {
            seen.push(m.job(job).err().map_or("job", |d| d.code).into());
        }
    }
    seen.extend(m.recorded().iter().cloned());
    drop(m);
    seen.push(String::from_utf8_lossy(&written.0.lock().unwrap()).into_owned());
    seen.push(String::from_utf8_lossy(&steps.0.lock().unwrap()).into_owned());
    seen.join("\n")
}

/// What a program may tell about a secret on purpose, and what differs from run to run anyway.
const TELLING: [&str; 13] = [
    "\"hash\"",
    "\"hmac\"",
    "\"password.",
    "\"secret.equals\"",
    "\"random.",
    "\"time.",
    "\"id.new\"",
    "\"fs.write\"",
    "\"fs.append\"",
    "\"upload.save\"",
    "\"login\"",
    "\"account.",
    "\"log\"",
];

/// Whether the program holds a secret and has none of the above.
fn comparable(body: &Value) -> bool {
    let mut body = body.clone();
    if let Some(b) = body.as_object_mut() {
        b.remove("verdict");
    }
    let text = body.to_string();
    !TELLING.iter().any(|t| text.contains(t))
        && ["\"secret\"", "password", "token"].iter().any(|t| text.contains(t))
}

/// SPEC.md section 6.7. Runs each program twice, with other secrets and everything else the same.
#[test]
#[ignore = "runs for as long as conformance/fuzz.py says"]
fn a_secret_makes_no_difference() {
    let Some(dir) = env::var_os("DOOM_FUZZ_DIR").map(PathBuf::from) else { return };
    let run = std::thread::Builder::new().stack_size(64 << 20).spawn(move || twice(&dir));
    run.unwrap().join().unwrap();
}

fn twice(dir: &Path) {
    /// Of the same length and not, numbers and texts, and larger and smaller than most constants.
    const PAIRS: [(&str, &str); 5] =
        [("cANARYs3cret", "Zq-other7"), ("12345", "999999"), ("a", "b"), ("7", "700"), ("\"x\"", "[1]")];
    let until = Instant::now() + Duration::from_secs(setting("DOOM_FUZZ_SECONDS").unwrap_or(10));
    let part = setting("DOOM_FUZZ_PART").unwrap_or(0);
    let threads = 64;
    let pool = Pool::read(dir);
    let starts: Vec<&Start> = pool.starts.iter().filter(|s| comparable(&s.body)).collect();
    let mut rng = Rng(setting("DOOM_FUZZ_SEED").unwrap_or(1).wrapping_mul(1_000_003).wrapping_add(part));
    let mut ended: BTreeMap<&str, u64> = BTreeMap::new();
    let files = directory("twice");
    let root = files.0.join("root");
    std::panic::set_hook(Box::new(|p| println!("panic: {p}")));
    // Each program is tried unchanged first, by one of the processes.
    let mut first = starts.iter().skip(part as usize % threads).step_by(threads);
    let mut tried = 0;
    while Instant::now() < until {
        let (start, unchanged) = match first.next() {
            Some(start) => (*start, true),
            None => (*rng.pick(&starts).unwrap(), false),
        };
        let mut body = start.body.clone();
        if !unchanged {
            mutate(&mut rng, &mut body, &pool);
        }
        if !comparable(&body) {
            continue;
        }
        tried += 1;
        let artifact = doom_code::seal_artifact(body, None).unwrap_or_default();
        let Ok(judged) = judge(artifact.as_bytes(), Trust::default()) else {
            *ended.entry("refused").or_default() += 1;
            continue;
        };
        let requests: Vec<Vec<u8>> = start.requests.iter().map(|r| r.clone().into_bytes()).collect();
        let (a, b) = *rng.pick(&PAIRS).unwrap();
        let seed = rng.next();
        let run = |secret| observed(seed, &judged, &requests, &root, secret);
        let Ok((x, y)) = catch_unwind(AssertUnwindSafe(|| (run(a), run(b)))) else {
            *ended.entry("FAILED panic").or_default() += 1;
            continue;
        };
        // How long a secret is can decide whether a text or the memory is full, or the budget is used up.
        let full = |seen: &str| seen.contains("R010") || seen.contains("R012");
        let how = if x == y {
            "same"
        } else if full(&x) || full(&y) {
            "limit"
        } else {
            "FAILED different"
        };
        *ended.entry(how).or_default() += 1;
        if how.starts_with("FAILED") && ended[how] < 6 {
            fs::write(dir.join("failures").join(format!("secret-{part}-{tried}.doomed")), &artifact).unwrap();
            let short = |s: &str| s.chars().take(600).collect::<String>().escape_debug().to_string();
            println!("FAILED {a} gives {}\nFAILED {b} gives {}", short(&x), short(&y));
        }
    }
    println!("RESULT {}", json!({ "tried": tried, "ended": ended }));
    assert!(!ended.keys().any(|e| e.starts_with("FAILED")));
}
