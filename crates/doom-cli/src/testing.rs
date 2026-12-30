//! `doom test` (SPEC.md section 2.5): runs the tests in files named `*_test.doom`.
//!
//! Each test is a program of its own, which is built and judged like any other. It has no effect outside
//! of itself: files are in a new directory, the database is in memory, secrets are invented, and there is
//! no network and no other program. So testing code that nobody has looked at yet gives it nothing.
//!
//! A test with parameters runs many times, with values that stand for what comes from outside. So does every
//! function with a contract that the tests can reach and that only looks at values: the contract says what
//! is right, so nobody has to write a test for it.

use crate::doomfile::Doomfile;
use crate::finding::Finding;
use crate::package::{self, Package, Sources};
use crate::property::{smaller, typed, Dice, Wish, TRIES};
use crate::{compile, explain, temporary};
use doom_code::{canonical, limits, Cap, Const, Place};
use doom_judge::Judged;
use doom_syntax::{Function, Module};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

mod trials;

const ENDING: &str = "_test.doom";
/// How much of the output of a test is kept.
const SHOWN: usize = 16 * 1024;
/// More than the line that says a test passed.
const TAIL: usize = 100;
/// How many values are tried for each run that is wanted, if a contract does not allow all of them.
const TRIED: u32 = 10;

pub(crate) struct Tested {
    file: PathBuf,
    line: u32,
    name: String,
    /// Whether this is a function with a contract, and no test that somebody wrote.
    pub contract: bool,
    /// Why the test failed.
    pub failed: Option<String>,
    output: String,
    tried: Option<Tried>,
}

/// What happened to a test with parameters.
struct Tried {
    /// How often it ran with values that its `requires` allows.
    runs: u32,
    /// How many values were made for that.
    made: u32,
    seed: u32,
    /// The smallest values that were found with which it fails, by the name of the parameter.
    with: Vec<(String, Value)>,
}

/// How often tests with parameters run, and with which values.
#[derive(Clone, Copy)]
pub(crate) struct Plan {
    pub runs: u32,
    pub seed: u32,
}

/// What a test must do to pass.
enum Wanted {
    /// Answer `true`.
    True,
    /// Not be stopped.
    Kept,
    /// Be stopped with this code.
    Doomed(String),
}

/// The files with tests beside the entry of the package, or in this directory without a Doomfile.
pub(crate) fn files(rules: Option<&Doomfile>) -> Result<Vec<PathBuf>, Vec<Finding>> {
    let mut files = package::sources(rules.map_or(Path::new("main.doom"), |r| &r.entry))?;
    files.retain(|f| is_test(f));
    if files.is_empty() {
        let msg = format!("there are no tests here; they stand in files whose names end in {ENDING}");
        return Err(vec![Finding::error(msg)]);
    }
    Ok(files)
}

pub(crate) fn is_test(file: &Path) -> bool {
    file.file_name().is_some_and(|n| n.to_string_lossy().ends_with(ENDING))
}

/// Runs every test in these files. Nothing runs if one of the files cannot be built.
pub(crate) fn run(
    files: &[PathBuf],
    rules: Option<&Doomfile>,
    plan: Plan,
) -> Result<Vec<Tested>, Vec<Finding>> {
    let mut ready = Vec::new();
    let mut contracts = Vec::new();
    let mut seen = HashSet::new();
    let mut problems = Vec::new();
    for file in files {
        match prepare(file, rules, Sources::Disk) {
            Ok((tests, package)) => {
                ready.extend(tests);
                contracts.extend(trials::promised(&package, rules, &mut seen)?);
            }
            Err(found) => problems.extend(found),
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    ready.extend(contracts);
    let fuel = rules.and_then(|r| r.fuel).unwrap_or(limits::FUEL);
    ready
        .into_iter()
        .map(|t| t.run(fuel, plan).map_err(|e| vec![Finding::error(format!("cannot test: {e}"))]))
        .collect()
}

/// Compiles the tests in a file and runs none of them.
pub(crate) fn check(file: &Path, rules: Option<&Doomfile>, from: Sources) -> Result<(), Vec<Finding>> {
    prepare(file, rules, from).map(drop)
}

struct Ready {
    file: PathBuf,
    line: u32,
    name: String,
    wishes: Vec<Wish>,
    /// What stands in a function with a contract, for values near to it.
    near: Option<(Vec<i64>, Vec<String>)>,
    wanted: Wanted,
    program: Judged,
    /// What the program prints last if the test answered `true`. Nobody can know it before.
    passed: String,
    /// What it prints when the function begins, so after its `requires`, if it has parameters and one of
    /// these. A program that stops before had values that it is not made for.
    began: Option<String>,
}

fn secret_word(what: &str) -> Result<String, Vec<Finding>> {
    temporary(what).map_err(|e| vec![Finding::error(e.to_string())])
}

fn requires(f: &Function) -> bool {
    !f.params.is_empty() && f.contracts.iter().any(|c| !c.ensures)
}

/// The module with this `main` instead of its own, and with a function that says when it begins.
fn with_main(
    file: &Path,
    text: &str,
    body: &str,
    began: Option<(&str, &str)>,
) -> Result<Module, Vec<Finding>> {
    // The parser gives every expression a number of its own, so all of it is parsed as one text.
    let (name, word) = began.unwrap_or_default();
    let text = format!("{text}\nfn main() {{ {body} }}\nfn main() {{ print(\"{word}\") }}");
    let parsed = doom_syntax::parse(&text);
    let mut module = parsed.map_err(|e| vec![Finding::new(file, e.line, "B001", &e.msg)])?;
    let say = module.functions.pop();
    let main = module.functions.pop();
    module.functions.retain(|f| f.name != "main");
    if let Some(f) = module.functions.iter_mut().find(|f| f.name == name) {
        f.body.splice(0..0, say.into_iter().flat_map(|s| s.body));
    }
    module.functions.extend(main);
    Ok(module)
}

type Prepared = (Vec<Ready>, Package);

/// The tests in a file, and the file with every module that it imports.
fn prepare(file: &Path, rules: Option<&Doomfile>, from: Sources) -> Result<Prepared, Vec<Finding>> {
    if !is_test(file) {
        let msg = format!("{} holds no tests; the names of files with tests end in {ENDING}", file.display());
        return Err(vec![Finding::error(msg)]);
    }
    let mut package = package::load(file, rules, from)?;
    let whole = package.modules.clone();
    let Some(entry) = package.modules.first() else { return Ok((Vec::new(), package)) };
    let tests = tests(file, entry)?;
    // The routes of a program are for its server. Tests call the functions behind them.
    for m in package.modules.iter_mut().skip(1) {
        m.routes.clear();
        m.logins.clear();
        m.needs.retain(|n| Cap::from_name(&n.cap) != Some(Cap::HttpServe));
    }
    let text = package.files.first().map(|f| f.text.clone()).unwrap_or_default();
    let mut ready = Vec::new();
    for Test { line, name, wishes, wanted, requires } in tests {
        let passed = secret_word("passed")?;
        let began = if requires { Some(secret_word("began")?) } else { None };
        let args: Vec<String> = wishes.iter().enumerate().map(|(i, w)| w.read(i)).collect();
        let body = match wanted {
            Wanted::True => format!("if {name}({}) {{ print(\"{passed}\") }}", args.join(", ")),
            Wanted::Doomed(_) | Wanted::Kept => format!("{name}()"),
        };
        let main = with_main(file, &text, &body, began.as_deref().map(|word| (name.as_str(), word)))?;
        if let Some(entry) = package.modules.first_mut() {
            *entry = main;
        }
        let program = compile(&package, rules, false, None, &[])?.judged;
        let file = file.into();
        ready.push(Ready { file, line, name, wishes, near: None, wanted, program, passed, began });
    }
    package.modules = whole;
    Ok((ready, package))
}

struct Test {
    line: u32,
    name: String,
    wishes: Vec<Wish>,
    wanted: Wanted,
    requires: bool,
}

/// The tests of a module: `fn test_...() -> Bool`, also with parameters, and `fn r020_...()` for one that
/// must be stopped.
fn tests(file: &Path, module: &Module) -> Result<Vec<Test>, Vec<Finding>> {
    let mut found = Vec::new();
    let mut problems = Vec::new();
    let mut wrong = |line: u32, msg: &str| problems.push(Finding::new(file, line, "B004", msg));
    for f in &module.functions {
        let result = f.result.as_ref().map_or("Unit", |r| r.name.as_str());
        if f.name == "main" {
            wrong(f.line, "a file with tests has no 'main'; each of its tests runs by itself");
        } else if f.name.starts_with("test_") {
            if result != "Bool" {
                wrong(f.line, &format!("a test is written fn {}() -> Bool, and passes with true", f.name));
            }
            let mut wishes = Vec::new();
            for p in &f.params {
                match Wish::new(p) {
                    Some(wish) => wishes.push(wish),
                    None => {
                        let msg = format!(
                            "no values can be made for '{}'; a test takes Int, Bool, Str and lists of these",
                            p.name
                        );
                        wrong(p.ty.line, &msg);
                    }
                }
            }
            let (line, name, requires) = (f.line, f.name.clone(), requires(f));
            found.push(Test { line, name, wishes, wanted: Wanted::True, requires });
        } else if let Some(code) = stopped(f) {
            if !f.params.is_empty() || result != "Unit" {
                wrong(f.line, &format!("a test that must be stopped is written fn {}()", f.name));
            }
            if explain::find(&code).is_none() {
                wrong(f.line, &format!("nothing is stopped with {code}; doom explain lists all codes"));
            }
            let (line, name) = (f.line, f.name.clone());
            let wanted = Wanted::Doomed(code);
            found.push(Test { line, name, wishes: Vec::new(), wanted, requires: false });
        }
    }
    let served = module.routes.iter().map(|r| r.line).chain(module.logins.iter().map(|l| l.line));
    served.for_each(|line| {
        wrong(line, "a file with tests has no routes; its tests call the functions behind them")
    });
    if found.is_empty() {
        wrong(1, "there are no tests in this file; write fn test_something() -> Bool");
    }
    if problems.is_empty() {
        Ok(found)
    } else {
        Err(problems)
    }
}

/// `R020` for `r020_nobody_leaves_the_folder`.
fn stopped(f: &Function) -> Option<String> {
    let (code, _) = f.name.split_once('_')?;
    let digits = code.strip_prefix('r')?;
    (digits.len() == 3 && digits.bytes().all(|b| b.is_ascii_digit())).then(|| format!("R{digits}"))
}

/// The first part of what a program writes, and the last.
#[derive(Default)]
struct Captured {
    head: Vec<u8>,
    tail: Vec<u8>,
}

impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let room = SHOWN.saturating_sub(self.head.len()).min(bytes.len());
        self.head.extend(bytes.iter().take(room));
        self.tail.extend(bytes.iter().skip(bytes.len().saturating_sub(TAIL)));
        self.tail.drain(..self.tail.len().saturating_sub(TAIL));
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// How a run ended.
enum Outcome {
    Passed,
    /// The `requires` of the function does not allow the values.
    Refused,
    /// Why, and what the program wrote.
    Failed(String, String),
}

impl Ready {
    fn run(self, fuel: u64, plan: Plan) -> io::Result<Tested> {
        let (mut failed, mut output, mut tried) = (None, String::new(), None);
        if self.wishes.is_empty() {
            if let Outcome::Failed(why, said) = self.once(fuel, &[])? {
                (failed, output) = (Some(why), said);
            }
        } else {
            let mut dice = Dice::new(plan.seed, &self.name);
            let most = if self.began.is_some() { plan.runs.saturating_mul(TRIED) } else { plan.runs };
            let (mut runs, mut made) = (0, 0);
            let mut with = Vec::new();
            while runs < plan.runs && made < most && failed.is_none() {
                let mut values = dice.values(&self.wishes, made);
                if let Some((numbers, texts)) = self.near.as_ref().filter(|_| made % 2 == 1) {
                    values = values.into_iter().map(|v| dice.nearer(v, numbers, texts)).collect();
                }
                made += 1;
                match self.once(fuel, &values)? {
                    Outcome::Refused => continue,
                    Outcome::Passed => {}
                    Outcome::Failed(why, said) => {
                        let (values, said) = self.simplest(fuel, values, &why, said)?;
                        (failed, output) = (Some(why), said);
                        with = self.wishes.iter().map(|w| w.name.clone()).zip(values).collect();
                    }
                }
                runs += 1;
            }
            // A test that never ran shows nothing. A contract still holds for every call.
            if runs == 0 && !matches!(self.wanted, Wanted::Kept) {
                failed = Some(format!("its 'requires' allowed none of {made} values that were made for it"));
            }
            tried = Some(Tried { runs, made, seed: plan.seed, with });
        }
        let contract = matches!(self.wanted, Wanted::Kept);
        Ok(Tested { file: self.file, line: self.line, name: self.name, contract, failed, output, tried })
    }

    /// Looks for simpler values with which the test fails for the same reason.
    fn simplest(
        &self,
        fuel: u64,
        mut values: Vec<Value>,
        why: &str,
        mut output: String,
    ) -> io::Result<(Vec<Value>, String)> {
        let mut left = TRIES;
        'again: loop {
            for i in 0..values.len() {
                for less in values.get(i).map(smaller).unwrap_or_default() {
                    if left == 0 {
                        return Ok((values, output));
                    }
                    left -= 1;
                    let mut simpler = values.clone();
                    simpler.splice(i..=i, [less]);
                    match self.once(fuel, &simpler)? {
                        Outcome::Failed(now, said) if now == why => {
                            (values, output) = (simpler, said);
                            continue 'again;
                        }
                        _ => {}
                    }
                }
            }
            return Ok((values, output));
        }
    }

    fn once(&self, fuel: u64, values: &[Value]) -> io::Result<Outcome> {
        // It has no capability, so there is nothing that it could do with a directory.
        if matches!(self.wanted, Wanted::Kept) {
            return self.once_in(&std::env::temp_dir(), fuel, values);
        }
        let dir = std::env::temp_dir().join(temporary("doom-test")?);
        std::fs::create_dir(&dir)?;
        let done = self.once_in(&dir, fuel, values);
        // Only this run used it, and what it holds is of no use to anyone.
        let removed = std::fs::remove_dir_all(&dir);
        done.and_then(|outcome| removed.map(|()| outcome))
    }

    fn once_in(&self, dir: &Path, fuel: u64, values: &[Value]) -> io::Result<Outcome> {
        let program = self.program.program();
        let granted = |wanted: &[Cap]| -> Vec<&String> {
            let all = program.modules.iter().flat_map(|m| &m.manifest);
            all.filter(|(cap, _)| wanted.contains(cap)).flat_map(|(_, params)| params).collect()
        };
        for root in granted(&[Cap::FsRead, Cap::FsWrite]) {
            let last = root.rsplit(['/', '\\']).next().unwrap_or_default();
            // A grant with a dot in its name is taken for a file.
            if let Some(place) = Place::find(root, std::slice::from_ref(root)).filter(|_| !last.contains('.'))
            {
                std::fs::create_dir_all(dir.join(place.grant))?;
            }
        }
        let texts = program.consts.iter().filter_map(|c| match c {
            Const::Str(s) => Some(s),
            _ => None,
        });
        // What a visitor types is what the test writes as the name of the input.
        let mut inputs: HashMap<String, String> = texts.map(|s| (s.clone(), s.clone())).collect();
        let generated = self.wishes.iter().enumerate().zip(values);
        let name = |i: usize, w: &Wish| match self.wanted {
            Wanted::Kept => format!("generated {i}"),
            _ => w.input(i),
        };
        inputs.extend(generated.map(|((i, w), v)| (name(i, w), typed(v))));
        let config = doom_vm::Config {
            inputs,
            secrets: granted(&[Cap::Secrets])
                .into_iter()
                .map(|s| (s.clone(), format!("only for tests: {s}")))
                .collect(),
            root: dir.into(),
            fuel,
            isolated: true,
            ..Default::default()
        };
        let (mut out, mut log) = (Captured::default(), Captured::default());
        let doom = doom_vm::run(&self.program, config, &mut out, &mut log).doom;
        let last = format!("{}\n", self.passed);
        let first = self.began.as_ref().map(|word| format!("{word}\n"));
        if first.as_ref().is_some_and(|first| !out.head.starts_with(first.as_bytes())) {
            return Ok(Outcome::Refused);
        }
        let failed = match (&self.wanted, doom) {
            (Wanted::True | Wanted::Kept, None) if out.tail.ends_with(last.as_bytes()) => None,
            (Wanted::True | Wanted::Kept, None) => Some("it answered false".into()),
            (Wanted::True | Wanted::Kept, Some(d)) => {
                Some(format!("it was stopped: DOOMED[{}]: {}", d.code, d.msg))
            }
            (Wanted::Doomed(code), Some(d)) if d.code == code => None,
            (Wanted::Doomed(code), Some(d)) => {
                Some(format!("it was stopped, but not with {code}: DOOMED[{}]: {}", d.code, d.msg))
            }
            (Wanted::Doomed(code), None) => Some(format!("it was not stopped with {code}")),
        };
        let Some(why) = failed else { return Ok(Outcome::Passed) };
        let shown = |c: &Captured| {
            let text = String::from_utf8_lossy(&c.head).replace(&last, "");
            first.as_ref().map_or_else(|| text.clone(), |first| text.replace(first, ""))
        };
        Ok(Outcome::Failed(why, shown(&out) + &shown(&log)))
    }
}

impl Tested {
    /// How often it ran, if it has parameters.
    pub fn runs(&self) -> u32 {
        self.tried.as_ref().map_or(0, |t| t.runs)
    }

    pub fn json(&self) -> Value {
        let mut out = json!({
            "file": self.file.to_string_lossy(),
            "line": self.line,
            "name": self.name,
            "ok": self.failed.is_none(),
            "message": self.failed,
            "output": self.output,
        });
        if let Some(tried) = &self.tried {
            out["runs"] = json!(tried.runs);
            out["seed"] = json!(tried.seed);
            if self.failed.is_some() {
                out["with"] = tried.with.iter().cloned().collect();
            }
        }
        out
    }
}

/// One line, and what the test wrote if it failed.
impl fmt::Display for Tested {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Some(why) = &self.failed else {
            if let Some(Tried { runs: 0, made, .. }) = self.tried {
                return write!(f, "untried {}  (its 'requires' allowed none of {made} values)", self.name);
            }
            write!(f, "ok      {}", self.name)?;
            return self.tried.iter().try_for_each(|t| write!(f, "  ({} runs)", t.runs));
        };
        write!(f, "FAILED  {}\n{}:{}: {why}", self.name, self.file.display(), self.line)?;
        if let Some(tried) = self.tried.as_ref().filter(|t| !t.with.is_empty()) {
            // As JSON in ASCII, so that a character that shows nothing can be seen.
            let one = |(name, v): &(String, Value)| format!("{name} = {}", canonical(v).unwrap_or_default());
            let with: Vec<String> = tried.with.iter().map(one).collect();
            write!(f, "\n    with {}", with.join(", "))?;
            write!(f, "\n    found in run {}; repeat it with --seed {}", tried.runs, tried.seed)?;
        }
        self.output.lines().try_for_each(|line| write!(f, "\n    | {line}"))
    }
}
