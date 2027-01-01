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
use crate::finding::{self, Finding};
use crate::package::{self, Package, Sources};
use crate::property::{smaller, typed, Dice, Wish, TRIES};
use crate::shown::Shown;
use crate::{compile, explain, temporary, Extent};
use doom_check::called;
use doom_code::lines::{told, Place};
use doom_code::{canonical, limits, Cap, Const};
use doom_judge::Judged;
use doom_syntax::{Function, Module, Need};
use doom_vm::Trace;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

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
    /// Where it was stopped, and the calls that led there.
    calls: Vec<Place>,
    tried: Option<Tried>,
    /// Every step of the run that is shown, if somebody asked for it.
    pub trace: Vec<String>,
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

/// One test whose steps somebody wants to see.
#[derive(Clone, Copy)]
pub(crate) struct Watched<'a> {
    pub name: &'a str,
    /// Whether each step is a JSON object.
    pub json: bool,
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
    watched: Option<Watched>,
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
    if let Some(watched) = watched {
        ready.retain(|t| t.name == watched.name);
        if ready.is_empty() {
            return Err(vec![Finding::error(format!("there is no test {:?}", watched.name))]);
        }
    }
    let fuel = rules.and_then(|r| r.fuel).unwrap_or(limits::FUEL);
    ready
        .into_iter()
        .map(|t| t.run(fuel, plan, watched).map_err(|e| vec![Finding::error(format!("cannot test: {e}"))]))
        .collect()
}

/// The one document of `doom test --json`.
pub(crate) fn document(done: &Result<Vec<Tested>, Vec<Finding>>) -> Value {
    match done {
        Ok(tests) => {
            let (contracts, own): (Vec<_>, Vec<_>) = tests.iter().partition(|t| t.contract);
            let all = |tests: Vec<&Tested>| tests.into_iter().map(Tested::json).collect::<Vec<_>>();
            let failed = tests.iter().filter(|t| t.failed.is_some()).count();
            let passed = own.iter().filter(|t| t.failed.is_none()).count();
            json!({
                "ok": failed == 0, "passed": passed, "failed": failed,
                "tests": all(own), "contracts": all(contracts), "findings": [],
            })
        }
        Err(findings) => finding::refusal(findings),
    }
}

/// A plan with other values each time, unless a seed is given.
pub(crate) fn plan(runs: u32, seed: Option<u32>) -> Result<Plan, Vec<Finding>> {
    let mut random = [0; 4];
    getrandom::fill(&mut random).map_err(|e| vec![Finding::error(e.to_string())])?;
    Ok(Plan { runs, seed: seed.unwrap_or(u32::from_le_bytes(random)) })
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
    /// Where the steps of a run go.
    trace: Option<Trace>,
}

/// Keeps what is written into it.
#[derive(Clone, Default)]
struct Kept(Arc<Mutex<Vec<u8>>>);

impl Write for Kept {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().map_err(|_| io::Error::other("broken"))?.extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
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
        let msg = format!("{} holds no tests; the names of files with tests end in {ENDING}", file.shown());
        return Err(vec![Finding::error(msg)]);
    }
    let mut package = package::load(file, rules, from)?;
    let whole = package.modules.clone();
    let Some(entry) = package.modules.first() else { return Ok((Vec::new(), package)) };
    let tests = tests(file, entry)?;
    // The routes of a program are for its server. Tests call the functions behind them.
    // Its migrations run for every test, because each has a new database.
    let mut migrations = Vec::new();
    for (m, file) in package.modules.iter_mut().zip(&package.files).skip(1) {
        if !m.migrations.is_empty() {
            migrations.append(&mut m.migrations);
            // The name of a migration stands in quotes, so what is left is what the functions do.
            let used =
                called(&file.text).iter().any(|c| c.builtin.uses(Cap::Db) && !c.function.starts_with('"'));
            m.needs.retain(|n| used || n.cap != Cap::Db.name());
        }
        m.routes.clear();
        m.logins.clear();
        m.jobs.clear();
        m.toolboxes.clear();
        m.tools.clear();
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
        let mut main = with_main(file, &text, &body, began.as_deref().map(|word| (name.as_str(), word)))?;
        main.migrations.clone_from(&migrations);
        if !migrations.is_empty() && !main.needs.iter().any(|n| n.cap == Cap::Db.name()) {
            main.needs.push(Need { cap: Cap::Db.name().into(), params: Vec::new(), line: 1 });
        }
        if let Some(entry) = package.modules.first_mut() {
            *entry = main;
        }
        let program = compile(&package, rules, Extent::Part, None, &[])?.judged;
        let file = file.into();
        ready.push(Ready {
            file,
            line,
            name,
            wishes,
            near: None,
            wanted,
            program,
            passed,
            began,
            trace: None,
        });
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
    let jobs = module.jobs.iter().map(|j| j.line);
    let tools = module.toolboxes.iter().map(|t| t.line).chain(module.tools.iter().map(|t| t.line));
    served.chain(jobs).chain(tools).for_each(|line| {
        wrong(
            line,
            "a file with tests has no routes, jobs and tools; its tests call the functions behind them",
        )
    });
    module.migrations.iter().for_each(|m| {
        wrong(
            m.line,
            "a file with tests has no migrations; its tests find the tables of the program that they import",
        )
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
    Failed(Failure),
}

struct Failure {
    why: String,
    /// What the program wrote.
    output: String,
    calls: Vec<Place>,
}

impl Ready {
    fn run(mut self, fuel: u64, plan: Plan, watched: Option<Watched>) -> io::Result<Tested> {
        let (mut failed, mut tried) = (None, None);
        // Those of the run that is shown if all of them passed.
        let mut last = Vec::new();
        if self.wishes.is_empty() {
            if let Outcome::Failed(f) = self.once(fuel, &[])? {
                failed = Some(f);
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
                    Outcome::Passed => last = values,
                    Outcome::Failed(f) => {
                        let (values, f) = self.simplest(fuel, values, f)?;
                        failed = Some(f);
                        last.clone_from(&values);
                        with = self.wishes.iter().map(|w| w.name.clone()).zip(values).collect();
                    }
                }
                runs += 1;
            }
            // A test that never ran shows nothing. A contract still holds for every call.
            if runs == 0 && !matches!(self.wanted, Wanted::Kept) {
                let why = format!("its 'requires' allowed none of {made} values that were made for it");
                failed = Some(Failure { why, output: String::new(), calls: Vec::new() });
            }
            tried = Some(Tried { runs, made, seed: plan.seed, with });
        }
        let trace = watched.map(|w| self.steps(fuel, &last, w.json)).transpose()?.unwrap_or_default();
        let contract = matches!(self.wanted, Wanted::Kept);
        let (failed, output, calls) =
            failed.map_or_else(Default::default, |f| (Some(f.why), f.output, f.calls));
        let Ready { file, line, name, .. } = self;
        Ok(Tested { file, line, name, contract, failed, output, calls, tried, trace })
    }

    /// Runs the test once more and writes down what it does, without the parts that nobody wrote.
    fn steps(&mut self, fuel: u64, values: &[Value], json: bool) -> io::Result<Vec<String>> {
        let kept = Kept::default();
        self.trace = Some(Trace::new(Box::new(kept.clone()), json));
        self.once(fuel, values)?;
        let all = kept.0.lock().map_err(|_| io::Error::other("the trace is broken"))?;
        let all = String::from_utf8_lossy(&all);
        // The 'main' that calls the test stands below the text of its file.
        let program = self.program.program();
        let main = program.main().and_then(|at| program.lines.functions.get(at));
        let lines = main.map(|f| f.runs.as_slice()).unwrap_or_default();
        let file = program.lines.files.get(program.entry).cloned().unwrap_or_default();
        let mains: Vec<String> = lines.iter().map(|(_, line)| format!("trace  {file}:{line} ")).collect();
        let made = |line: &str| {
            let word = |word: &String| line.contains(word.as_str());
            word(&self.passed)
                || self.began.as_ref().is_some_and(word)
                || mains.iter().any(|m| line.starts_with(m.as_str()))
                || (json && line.contains("\"function\":\"main\""))
        };
        Ok(all.lines().filter(|line| !made(line)).map(String::from).collect())
    }

    /// Looks for simpler values with which the test fails for the same reason.
    fn simplest(
        &self,
        fuel: u64,
        mut values: Vec<Value>,
        mut failure: Failure,
    ) -> io::Result<(Vec<Value>, Failure)> {
        let mut left = TRIES;
        'again: loop {
            for i in 0..values.len() {
                for less in values.get(i).map(smaller).unwrap_or_default() {
                    if left == 0 {
                        return Ok((values, failure));
                    }
                    left -= 1;
                    let mut simpler = values.clone();
                    simpler.splice(i..=i, [less]);
                    match self.once(fuel, &simpler)? {
                        Outcome::Failed(f) if f.why == failure.why => {
                            (values, failure) = (simpler, f);
                            continue 'again;
                        }
                        _ => {}
                    }
                }
            }
            return Ok((values, failure));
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
            if let Some(place) =
                doom_code::Place::find(root, std::slice::from_ref(root)).filter(|_| !last.contains('.'))
            {
                std::fs::create_dir_all(dir.join(place.grant))?;
            }
        }
        let texts = program.consts.iter().flat_map(|c| match c {
            Const::Str(s) => std::slice::from_ref(s),
            Const::List(all) => all,
            _ => &[],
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
            trace: self.trace.clone(),
            ..Default::default()
        };
        let (mut out, mut log) = (Captured::default(), Captured::default());
        let doom_vm::Outcome { doom, mut calls, .. } =
            doom_vm::run(&self.program, config, &mut out, &mut log);
        // The last one is the 'main' that calls the test, which nobody wrote.
        calls.pop();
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
        Ok(Outcome::Failed(Failure { why, output: shown(&out) + &shown(&log), calls }))
    }
}

impl Tested {
    /// How often it ran, if it has parameters.
    pub fn runs(&self) -> u32 {
        self.tried.as_ref().map_or(0, |t| t.runs)
    }

    pub fn json(&self) -> Value {
        let mut out = json!({
            "file": self.file.shown(),
            "line": self.line,
            "name": self.name,
            "ok": self.failed.is_none(),
            "message": self.failed,
            "output": self.output,
        });
        if !self.calls.is_empty() {
            let call = |c: &Place| json!({ "file": c.file, "line": c.line, "function": c.function });
            out["calls"] = self.calls.iter().map(call).collect();
        }
        if !self.trace.is_empty() {
            let step = |line: &String| serde_json::from_str(line).unwrap_or(Value::Null);
            out["trace"] = self.trace.iter().map(step).collect();
        }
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
        write!(f, "FAILED  {}\n{}:{}: {why}", self.name, self.file.shown(), self.line)?;
        if let Some(tried) = self.tried.as_ref().filter(|t| !t.with.is_empty()) {
            // As JSON in ASCII, so that a character that shows nothing can be seen.
            let one = |(name, v): &(String, Value)| format!("{name} = {}", canonical(v).unwrap_or_default());
            let with: Vec<String> = tried.with.iter().map(one).collect();
            write!(f, "\n    with {}", with.join(", "))?;
            write!(f, "\n    found in run {}; repeat it with --seed {}", tried.runs, tried.seed)?;
        }
        told(&self.calls).iter().try_for_each(|line| write!(f, "\n{line}"))?;
        self.output.lines().try_for_each(|line| write!(f, "\n    | {line}"))
    }
}
