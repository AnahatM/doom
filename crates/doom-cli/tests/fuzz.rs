//! Random attacks on the compiler, for as long as `conformance/fuzz.py` says. It writes the programs to
//! start from; without it the test here does nothing.
//!
//! Source files are changed at random and go all the way through the compiler, the judge and the runtime.
//! Whatever they contain:
//!
//! - nothing panics, and no program is stopped with R099, which stands for a fault of Doom itself;
//! - the judge accepts what the compiler makes, unless it is over a limit of the machine;
//! - formatting is stable, and changes neither the program nor what the compiler says about it;
//! - types hold: only data from a database or JSON, and items of a mixed list in `int` or `len` (SPEC.md
//!   section 11.2), can still be of a wrong type at run time;
//! - no secret is written or logged.

use doom_judge::{judge, Judged, Trust};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{Seek, SeekFrom, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{env, fs};

/// In every secret, and nowhere else.
const SECRET: &str = "cANARYs3cret";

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

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

/// Words, numbers, strings, signs and the space between them.
fn pieces(source: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        let mut piece = String::from(c);
        let word = |c: char| c.is_alphanumeric() || c == '_';
        if c == '"' {
            while let Some(c) = chars.next() {
                piece.push(c);
                match c {
                    '\\' => piece.extend(chars.next()),
                    '"' => break,
                    _ => {}
                }
            }
        } else if word(c) {
            piece.extend(std::iter::from_fn(|| chars.next_if(|c| word(*c))));
        } else if c == ' ' {
            piece.extend(std::iter::from_fn(|| chars.next_if_eq(&' ')));
        }
        found.push(piece);
    }
    found
}

/// What a piece can stand in for.
fn kind(piece: &str) -> u8 {
    match piece.chars().next() {
        Some('"') => 0,
        Some(c) if c.is_ascii_digit() => 1,
        Some(c) if c.is_alphabetic() || c == '_' => 2,
        Some(' ' | '\n' | '\r') | None => 3,
        Some(_) => 4,
    }
}

struct Pool {
    programs: Vec<Vec<String>>,
    /// By what they can stand in for.
    pieces: [Vec<String>; 5],
    lines: Vec<String>,
}

impl Pool {
    fn read(dir: &Path) -> Pool {
        let text = fs::read_to_string(dir.join("sources.json")).unwrap();
        let programs: Vec<Vec<String>> = serde_json::from_str::<Value>(&text)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_array().unwrap().iter().map(|s| s.as_str().unwrap().into()).collect())
            .collect();
        let all = || programs.iter().flatten();
        let mut kinds: [BTreeSet<String>; 5] = Default::default();
        for piece in all().flat_map(|s| pieces(s)) {
            kinds[usize::from(kind(&piece))].insert(piece);
        }
        for odd in
            ["é", "\u{202e}", "\u{0}", "\t", "\r", "@", "#", "//", "/*", "\"", "\"\"\"\n", "\\", "{{", "}}"]
        {
            kinds[4].insert(odd.into());
        }
        let lines: BTreeSet<String> = all().flat_map(|s| s.lines()).map(String::from).collect();
        let pieces = kinds.map(|k| k.into_iter().collect());
        Pool { lines: lines.into_iter().collect(), pieces, programs }
    }
}

fn mutate(rng: &mut Rng, source: &str, pool: &Pool) -> String {
    let mut text = pieces(source);
    for _ in 0..1 + rng.below(3) * rng.below(3) {
        if text.is_empty() {
            break;
        }
        let at = rng.below(text.len());
        let same = kind(&text[at]);
        match rng.below(20) {
            // Another one of the same kind, mostly from this program, so that it often still compiles.
            0..=8 => {
                let own: Vec<_> = text.iter().filter(|p| kind(p) == same).cloned().collect();
                text[at] = rng.pick(&own).clone();
            }
            9..=11 => text[at] = rng.pick(&pool.pieces[usize::from(same)]).clone(),
            12 => drop(text.remove(at)),
            13 => {
                let any = rng.below(5);
                text.insert(at, rng.pick(&pool.pieces[any]).clone());
            }
            // A part of the program again, at another place.
            14 | 15 => {
                let to = (at + 1 + rng.below(12)).min(text.len());
                let part = text[at..to].to_vec();
                let place = rng.below(text.len() + 1);
                text.splice(place..place, part);
            }
            16 | 17 => {
                let line = format!("\n{}\n", rng.pick(&pool.lines));
                let ends: Vec<_> = (0..text.len()).filter(|i| text[*i] == "\n").collect();
                let place = if ends.is_empty() { text.len() } else { *rng.pick(&ends) };
                text.insert(place, line);
            }
            18 => {
                let to = (at + 1 + rng.below(8)).min(text.len());
                text.drain(at..to);
            }
            _ => {
                // Deep nesting.
                let n = if rng.one_in(200) { 200_000 } else { *rng.pick(&[3, 40, 90, 300]) };
                let (open, close) = *rng.pick(&[
                    ("(", ")"),
                    ("[", "]"),
                    ("!", ""),
                    ("-", ""),
                    ("if true {", "}"),
                    ("none ?? ", ""),
                    ("if true { ", " } else { 1 }"),
                    ("[", " for q in [1]]"),
                    ("while true {", " break }"),
                ]);
                let piece = text[at].clone();
                text[at] = format!("{}{piece}{}", open.repeat(n), close.repeat(n));
            }
        }
    }
    text.concat()
}

/// What the compiler makes of the sources: the program, or what is wrong.
fn compile(sources: &[String]) -> Result<doom_code::Program, BTreeSet<(usize, String)>> {
    let mut modules = Vec::new();
    for source in sources {
        match doom_syntax::parse(source) {
            Ok(m) => modules.push(m),
            Err(e) => return Err([(modules.len(), format!("B001 {}", e.msg))].into()),
        }
    }
    match doom_check::check(&modules) {
        Ok(checked) => doom_code::generate(&checked.package).map_err(|e| [(0, format!("B003 {e}"))].into()),
        Err(found) => Err(found.into_iter().map(|f| (f.module, f.code.to_string())).collect()),
    }
}

/// Whether formatting keeps what the compiler said `before`.
fn formatted(
    sources: &[String],
    before: &Result<doom_code::Program, BTreeSet<(usize, String)>>,
) -> Result<(), String> {
    let mut neat = Vec::new();
    for source in sources {
        match doom_syntax::format(source) {
            Ok(text) => neat.push(text),
            Err(_) if doom_syntax::parse(source).is_err() => return Ok(()),
            Err(e) => return Err(format!("it compiles and cannot be formatted: {}", e.msg)),
        }
    }
    for text in &neat {
        if doom_syntax::format(text).as_ref() != Ok(text) {
            return Err("formatting twice gives another text".into());
        }
    }
    // The lines are other ones, and nothing else.
    let same = compile(&neat).map(|p| doom_code::Program { lines: Default::default(), ..p });
    let before = before.clone().map(|p| doom_code::Program { lines: Default::default(), ..p });
    if same != before {
        return Err("formatting changed the program".into());
    }
    Ok(())
}

fn attack(rng: &mut Rng, sources: &[String], root: &Path) -> Result<String, String> {
    // The command never puts two modules of one name together.
    let names: Vec<_> = sources.iter().filter_map(|s| Some(doom_syntax::parse(s).ok()?.name)).collect();
    if names.iter().collect::<HashSet<_>>().len() < names.len() {
        return Ok("two modules of one name".into());
    }
    let program = compile(sources);
    if program.is_ok() || rng.one_in(8) {
        formatted(sources, &program)?;
    }
    let program = match program {
        Ok(program) => program,
        Err(found) => {
            let first = found.first().map_or("", |f| f.1.as_str());
            return Ok(first.get(..4).unwrap_or("").to_string());
        }
    };
    let body = doom_code::body_of(&program, json!({}));
    let artifact = doom_code::seal_artifact(body, None).ok_or("it cannot be sealed")?;
    let judged = match judge(artifact.as_bytes(), Trust::default()) {
        Ok(judged) => judged,
        Err(r) if r.msg.contains("too large") || r.msg.contains("limit") => return Ok("over a limit".into()),
        Err(r) => return Err(format!("the judge refuses what the compiler made: {} {}", r.code, r.msg)),
    };
    if artifact.contains("\"password.") && !rng.one_in(30) {
        return Ok("not run".into());
    }
    let (doom, out) = run(rng, &judged, root);
    if out.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()) {
        return Err("a secret was written".into());
    }
    let data = ["\"db.", "\"json.parse", "\"json.read"].iter().any(|b| artifact.contains(b));
    match doom {
        Some(d) if d.code == "R099" => Err("R099".into()),
        Some(d)
            if d.code == "R004" && !data && !d.msg.starts_with("int()") && !d.msg.starts_with("len()") =>
        {
            Err(format!("a value has another type than the compiler found: {}", d.msg))
        }
        doom => Ok(doom.map_or("ran", |d| d.code).into()),
    }
}

fn run(rng: &mut Rng, judged: &Judged, root: &Path) -> (Option<doom_vm::Doom>, Vec<u8>) {
    let strings = judged.program().consts.iter().filter_map(|c| match c {
        doom_code::Const::Str(s) => Some(s.clone()),
        _ => None,
    });
    let mut config = doom_vm::Config {
        root: root.into(),
        fuel: 20_000,
        audit: true,
        isolated: true,
        ..Default::default()
    };
    for s in strings {
        let texts = ["1", "", "<b>'\"&", "x' OR '1'='1", "../a", "é", "javascript:alert(1)", s.as_str()];
        config.inputs.insert(s.clone(), (*rng.pick(&texts)).into());
        config.secrets.insert(s, format!("{SECRET}-0123456789"));
    }
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let outcome = doom_vm::run(judged, config, &mut out, &mut log);
    out.extend(log);
    out.extend(outcome.audit.iter().flat_map(|e| e.bytes()));
    (outcome.doom, out)
}

fn setting(name: &str) -> Option<u64> {
    env::var(name).ok()?.parse().ok()
}

struct Worker<'a> {
    pool: &'a Pool,
    dir: &'a Path,
    rng: Rng,
    n: u64,
    /// The input that is being tried, for the case that the process does not survive it.
    current: fs::File,
    /// Programs that ended in a way that was new.
    found: Vec<Vec<String>>,
    ways: HashSet<String>,
    ended: BTreeMap<String, u64>,
}

impl Worker<'_> {
    fn step(&mut self, root: &Path) {
        let mut sources = if !self.found.is_empty() && self.rng.one_in(2) {
            self.rng.pick(&self.found).clone()
        } else {
            self.rng.pick(&self.pool.programs).clone()
        };
        let at = self.rng.below(sources.len());
        sources[at] = mutate(&mut self.rng, &sources[at], self.pool);
        let text = json!(sources).to_string();
        self.current.seek(SeekFrom::Start(0)).unwrap();
        self.current.write_all(text.as_bytes()).unwrap();
        self.current.set_len(text.len() as u64).unwrap();
        self.n += 1;
        let wrong = match catch_unwind(AssertUnwindSafe(|| attack(&mut self.rng, &sources, root))) {
            Ok(Ok(end)) => {
                // Programs that compile lead to more that do.
                let ops = if end.starts_with('B') { String::new() } else { builtins(&sources) };
                if self.ways.insert(format!("{end}{ops}"))
                    && self.found.len() < 5_000
                    && !end.starts_with('B')
                {
                    self.found.push(sources);
                }
                *self.ended.entry(format!("source {end}")).or_default() += 1;
                return;
            }
            Ok(Err(wrong)) => wrong,
            Err(_) => "a panic".into(),
        };
        let name = format!("source-{}.json", doom_code::sha256_hex(text.as_bytes()).get(..12).unwrap_or(""));
        fs::write(self.dir.join("failures").join(&name), text).unwrap();
        println!("FAILED {name}: {wrong}");
        *self.ended.entry(format!("FAILED {wrong}")).or_default() += 1;
    }
}

/// Which built-ins are named, as a sign that a program does something new.
fn builtins(sources: &[String]) -> String {
    let has = |b: &&doom_code::Builtin| sources.iter().any(|s| s.contains(b.name()));
    doom_code::Builtin::ALL.iter().filter(has).map(|b| b.name()).collect::<Vec<_>>().join(",")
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
    let root = dir.join(format!("files-{part}"));
    fs::create_dir_all(root.join("data")).unwrap();
    while Instant::now() < until {
        w.step(&root);
    }
    let ended = w.ended;
    println!("RESULT {}", json!({ "tried": w.n, "ended": ended }));
    assert!(!ended.keys().any(|e| e.starts_with("FAILED")));
}
