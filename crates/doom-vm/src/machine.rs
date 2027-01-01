//! The bytecode interpreter (SPEC.md section 7).

use crate::accounts::Asked;
use crate::builtins::undecided;
use crate::connected;
use crate::db::Db;
use crate::doom::{doom, Doom, Res, FAULT, FUEL, TEXT_LIMIT};
use crate::files::Files;
use crate::http::Client;
use crate::joined;
use crate::letter::Letter;
use crate::number::Number;
use crate::operations::Operator;
use crate::post::Roots;
use crate::records::Id;
use crate::request::Gate;
use crate::serve::{gate, Site};
use crate::sessions::SessionFile;
use crate::shared::Shared;
use crate::steps::{self, Step};
use crate::trace::{self, Trace};
use crate::value::{equal, Charge, Data, Heap, Label, TextBuf, Value};
use doom_code::html::{self, Template};
use doom_code::lines::{told, Place};
use doom_code::{
    limits, narrowed, Arith, Builtin, Cap, Cmp, Const, Function, Instr, Manifest, Pattern, Program,
};
use doom_judge::Judged;
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// What the operator provides to one run.
#[derive(Debug, Clone)]
pub struct Config {
    pub inputs: HashMap<String, String>,
    pub secrets: HashMap<String, String>,
    /// Base directory for file capabilities.
    pub root: PathBuf,
    /// Database file; `None` for a private database in memory.
    pub db: Option<PathBuf>,
    /// For the whole of `main`, and again for each request.
    pub fuel: u64,
    pub audit: bool,
    /// What the program may do here at most, whatever its manifest says.
    pub ceiling: Option<Manifest>,
    /// Whether the database may have tables that number their records. Otherwise nothing starts.
    pub numbered: bool,
    /// For tests: starts no program and uses no network, after every check was made.
    pub isolated: bool,
    pub site: Site,
    /// Writes each mail into this folder instead of sending it. Only for a server that nobody else can reach.
    pub mail_folder: Option<PathBuf>,
    /// Whom to believe who the mail server is, instead of the usual authorities.
    pub mail_roots: Option<Roots>,
    /// Where the state of the log-in survives a restart; `None` to keep it only in memory.
    pub sessions: Option<SessionFile>,
    /// Where every step is written, for whoever runs the program on their own computer.
    pub trace: Option<Trace>,
    /// Shared by all machines, and not beside what they need for every step.
    pub operator: Arc<Operator>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            inputs: HashMap::new(),
            secrets: HashMap::new(),
            root: PathBuf::from("."),
            db: None,
            fuel: limits::FUEL,
            audit: false,
            ceiling: None,
            numbered: true,
            isolated: false,
            site: Site::default(),
            mail_folder: None,
            mail_roots: None,
            sessions: None,
            trace: None,
            operator: Arc::default(),
        }
    }
}

#[derive(Debug)]
pub struct Outcome {
    /// Why the program was stopped, or `None` if it finished.
    pub doom: Option<Doom>,
    /// One JSON object per audited event, if the audit was on.
    pub audit: Vec<String>,
    /// Where it was stopped, and before that the calls that led there.
    pub calls: Vec<Place>,
    /// What it was stopped at, if that was not one of its functions.
    pub about: Option<String>,
}

impl Outcome {
    /// Why and where the program was stopped, in lines for the operator.
    pub fn told(&self) -> Vec<String> {
        let first =
            self.doom.map(|d| format!("DOOMED[{}]: {} (execution stopped, fail-closed)", d.code, d.msg));
        let about = self.about.iter().map(|about| format!("    at {about}"));
        first.into_iter().chain(about).chain(told(&self.calls)).collect()
    }
}

/// Runs `main` to its end or until it is doomed, and then serves if the program has routes. Output
/// goes to `out` and the records of `log()` to `log` as they are produced. A server writes its audit
/// events to `log` too, because it has no end at which to return them.
pub fn run(
    judged: &Judged,
    config: Config,
    out: &mut (dyn Write + Send),
    log: &mut (dyn Write + Send),
) -> Outcome {
    let mut m = machine(judged, config, out, log);
    let doom = m.main().err();
    if let Some(d) = doom {
        m.stopped(d);
    }
    Outcome { doom, audit: m.events, calls: m.calls, about: m.about }
}

pub(crate) fn machine<'a>(
    judged: &'a Judged,
    mut config: Config,
    out: &'a mut (dyn Write + Send),
    log: &'a mut (dyn Write + Send),
) -> Machine<'a> {
    config.site.shorten();
    let gate = Arc::new(gate(judged.program(), &config.site, &config.operator.proxies));
    let operator = config.operator.clone();
    let allowed = config.ceiling.as_ref().is_none_or(|c| c.contains_key(&Cap::Db));
    let used = allowed && judged.program().modules.iter().any(|m| m.manifest.contains_key(&Cap::Db));
    let shared = Shared::new(judged.program(), operator, config.db.clone().filter(|_| used), out, log);
    Machine::new(judged.program(), config, gate, Arc::new(shared))
}

/// What a machine needs to run beside another one, on a thread of its own.
#[derive(Clone)]
pub(crate) struct Double<'a> {
    program: &'a Program,
    config: Config,
    gate: Arc<Gate>,
    pub shared: Arc<Shared<'a>>,
}

impl<'a> Double<'a> {
    /// Says that a machine broke down, which must not happen. Its request is answered with an error.
    pub fn broke_down(&self, id: Option<Id>) -> Res<()> {
        let mut m = Machine::new(self.program, self.config.clone(), self.gate.clone(), self.shared.clone());
        m.turn.id = id;
        m.doomed(FAULT)?;
        m.report()
    }

    /// A machine that can only read, with files and a connection to the database of its own.
    pub fn machine(&self) -> Res<Machine<'a>> {
        let mut m = Machine::new(self.program, self.config.clone(), self.gate.clone(), self.shared.clone());
        m.reader = true;
        m.config.sessions.iter().for_each(|s| m.files.keep_away_from(&s.file));
        m.prepare()?;
        if m.may_use_db() {
            m.db()?;
        }
        Ok(m)
    }
}

impl<'a> Machine<'a> {
    fn new(program: &'a Program, config: Config, gate: Arc<Gate>, shared: Arc<Shared<'a>>) -> Self {
        let grants = program.modules.iter().map(|m| match &config.ceiling {
            Some(ceiling) => narrowed(&m.manifest, ceiling),
            None => m.manifest.clone(),
        });
        let files = Files::with(shared.marks.clone());
        Machine {
            grants: grants.collect(),
            gate,
            shared,
            program,
            saved: Vec::new(),
            outbox: Vec::new(),
            asked: None,
            module: program.entry,
            heap: Heap::new(),
            fuel: config.fuel,
            config,
            reader: false,
            db: None,
            files,
            client: None,
            patterns: HashMap::new(),
            events: Vec::new(),
            event_memory: Vec::new(),
            calls: Vec::new(),
            about: None,
            may: May::Change,
            one_step: false,
            gathers: false,
            turn: Box::default(),
            consts: Vec::new(),
            steps: Rc::default(),
            templates: Rc::default(),
            args: Vec::new(),
        }
    }

    pub fn double(&self) -> Double<'a> {
        let (config, gate) = (self.config.clone(), self.gate.clone());
        Double { program: self.program, config, gate, shared: self.shared.clone() }
    }

    /// Whether any module may use the database here.
    pub fn may_use_db(&self) -> bool {
        self.grants.iter().any(|g| g.contains_key(&Cap::Db))
    }

    /// The connection to the database, which is opened when it is needed first.
    pub fn db(&mut self) -> Res<&mut Db> {
        let db = match (self.db.take(), self.config.db.as_deref()) {
            (Some(db), _) => db,
            (None, Some(path)) if self.reader => Db::reader(path)?,
            // A private database in memory belongs to one machine.
            (None, None) if self.reader => return Err(FAULT),
            (None, path) => Db::open(path)?,
        };
        Ok(self.db.insert(db))
    }
}

/// The request or job that a machine works on.
#[derive(Default)]
pub(crate) struct Turn {
    pub id: Option<Id>,
    /// The fuel that it has used so far.
    pub used: u64,
}

/// What the program may do at the moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum May {
    Change,
    /// Ask other servers, and change nothing here.
    Ask,
    Look,
}

impl From<bool> for May {
    /// Whether it only looks.
    fn from(only_reads: bool) -> May {
        if only_reads {
            May::Look
        } else {
            May::Change
        }
    }
}

pub(crate) struct Machine<'a> {
    pub program: &'a Program,
    /// The module whose built-in call is being executed.
    pub module: usize,
    /// What each module may do: its manifest, or less.
    pub grants: Vec<Manifest>,
    pub config: Config,
    pub heap: Heap,
    pub fuel: u64,
    pub shared: Arc<Shared<'a>>,
    /// Whether this machine answers requests that only read, beside the one that ran `main`.
    pub reader: bool,
    pub db: Option<Db>,
    pub files: Files,
    pub client: Option<Client>,
    pub gate: Arc<Gate>,
    /// The files that the current request stored.
    pub saved: Vec<doom_code::Place>,
    /// The mail that it wrote. Nobody gets it before the request is answered.
    pub outbox: Vec<Letter>,
    /// Who asked for a link in it.
    pub asked: Option<Asked>,
    pub patterns: HashMap<String, Pattern>,
    events: Vec<String>,
    event_memory: Vec<Charge>,
    /// Where the last call of a function was stopped, and the calls that led there.
    calls: Vec<Place>,
    /// What the program was stopped at, if that was not one of its functions.
    pub about: Option<String>,
    /// Whether a GET request is being answered, which must change nothing.
    pub may: May,
    /// Whether the changes to the database are kept all together or not at all.
    pub one_step: bool,
    /// Whether `main` runs on a database file, so that its changes are kept some at a time.
    pub gathers: bool,
    /// Not beside what every step needs.
    pub turn: Box<Turn>,
    consts: Vec<Value>,
    /// The short cuts of each function.
    pub steps: Rc<[Vec<Step>]>,
    /// Each constant as a template of HTML, if it could be one.
    pub templates: Rc<[Option<Template<'a>>]>,
    /// Room for the arguments of a built-in function. It is empty between two calls.
    pub args: Vec<Value>,
}

/// Reads a constant as a template of HTML. Most are none, and those that are used as one are looked at then.
fn template(c: &Const) -> Option<Template<'_>> {
    match c {
        Const::List(parts) => html::scan(&parts.iter().map(String::as_str).collect::<Vec<_>>()).ok(),
        _ => None,
    }
}

/// Where one running function is on the stack that all calls share. First come its variables, of which the
/// arguments are already there because its caller left them as operands, and then its own operands. So a
/// call copies and allocates nothing.
#[derive(Clone, Copy)]
pub(crate) struct Frame {
    /// Its position in the program.
    function: usize,
    pub pc: usize,
    /// Its first variable.
    pub locals: usize,
    /// Its first operand. What is below is a variable or belongs to its callers.
    pub operands: usize,
}

/// The calls that are running.
struct Frames {
    callers: Vec<Frame>,
    f: Frame,
}

impl Frame {
    /// The instruction that is being carried out, or the call that waits for its result.
    fn before(&self) -> (usize, usize) {
        (self.function, self.pc.saturating_sub(1))
    }
}

/// `None` is a variable that was never set. An operand always has a value.
#[derive(Default)]
pub(crate) struct Stack(pub Vec<Option<Value>>);

impl Stack {
    /// Where the last `n` operands of `f` begin.
    fn last(&self, f: &Frame, n: usize) -> Res<usize> {
        self.0.len().checked_sub(n).filter(|at| *at >= f.operands).ok_or(FAULT)
    }

    /// Starts the function at this position. The last `argc` operands of `caller` become its first variables.
    fn enter(&mut self, at: usize, function: &Function, caller: &Frame, argc: usize) -> Res<Frame> {
        let locals = self.last(caller, argc)?;
        let operands = locals.checked_add(function.nlocals).ok_or(FAULT)?;
        while self.0.len() < operands {
            self.0.push(None);
        }
        Ok(Frame { function: at, pc: 0, locals, operands })
    }

    fn push(&mut self, v: Value) {
        self.0.push(Some(v));
    }

    fn pop(&mut self, f: &Frame) -> Res<Value> {
        self.last(f, 1)?;
        self.0.pop().flatten().ok_or(FAULT)
    }

    fn pop_into(&mut self, f: &Frame, n: usize, values: &mut Vec<Value>) -> Res<()> {
        let at = self.last(f, n)?;
        for v in self.0.drain(at..) {
            values.push(v.ok_or(FAULT)?);
        }
        Ok(())
    }

    /// Forgets everything from this place on.
    #[inline]
    pub fn cut(&mut self, at: usize) {
        while self.0.len() > at {
            match self.0.pop() {
                // Most of them are numbers, which hold nothing.
                Some(Some(v)) if matches!(v.data, Data::Int(_)) => std::mem::forget(v),
                other => drop(other),
            }
        }
    }

    fn local(&mut self, f: &Frame, i: usize) -> Res<&mut Option<Value>> {
        let at = f.locals.saturating_add(i);
        self.0.get_mut(at).filter(|_| at < f.operands).ok_or(FAULT)
    }
}

impl<'a> Machine<'a> {
    /// Records an effect of the program, which has a share of its memory for this.
    pub fn audit(&mut self, event: serde_json::Value) -> Res<()> {
        if let Some(line) = self.event(event)? {
            self.event_memory.push(self.heap.charge(line.len())?);
            self.events.push(line);
        }
        Ok(())
    }

    /// Records what the runtime did itself. It has no limit, because the program may have used up all
    /// of its memory by then.
    pub fn note(&mut self, event: serde_json::Value) -> Res<()> {
        let line = self.event(event)?;
        self.events.extend(line);
        Ok(())
    }

    fn event(&self, mut event: serde_json::Value) -> Res<Option<String>> {
        if !self.config.audit {
            return Ok(None);
        }
        // In a package, the log says which module acted.
        if let [_, _, ..] = self.program.modules.as_slice() {
            let module = self.program.modules.get(self.module).ok_or(FAULT)?;
            event.as_object_mut().ok_or(FAULT)?.insert("module".into(), module.name.as_str().into());
        }
        self.shared.format().event(event, self.turn.id).ok_or(FAULT).map(Some)
    }

    /// Records why something was stopped. The log may be what is full, so this has no limit.
    fn stopped(&mut self, d: Doom) {
        if self.config.audit {
            let event = serde_json::json!({ "event": "doomed", "code": d.code, "reason": d.msg });
            self.events.extend(self.shared.format().event(event, self.turn.id));
        }
    }

    /// Records a request that was stopped, and tells the operator.
    pub fn doomed(&mut self, d: Doom) -> Res<()> {
        self.stopped(d);
        self.tell_stop(d, "request")
    }

    /// Tells the operator why and where something was stopped. In one piece, because other machines write too.
    pub fn tell_stop(&mut self, d: Doom, what: &str) -> Res<()> {
        self.shared.operations.numbers.stopped(d);
        let calls = std::mem::take(&mut self.calls);
        self.shared.log(&self.shared.format().stopped(d, what, self.turn.id, &calls))
    }

    /// Writes a line for the operator. It must hold no value of the program.
    pub fn tell(&self, line: &str) -> Res<()> {
        self.shared.log(&self.shared.format().said(line))
    }

    /// Writes the audit events so far, one after the other. This also comes before every effect that nothing can
    /// undo, so that a process that is killed meanwhile leaves the record of it.
    pub fn report(&mut self) -> Res<()> {
        self.event_memory.clear();
        if self.events.is_empty() {
            return Ok(());
        }
        let mut lines = String::new();
        for event in self.events.drain(..) {
            lines.push_str(&self.shared.format().audited(&event));
        }
        self.shared.log(&lines)
    }

    /// The audit events that were not written yet.
    #[cfg(test)]
    pub fn recorded(&self) -> &[String] {
        &self.events
    }

    fn constant(&self, number: usize, c: &Const) -> Res<Value> {
        Ok(match c {
            Const::None => Value::none(),
            Const::Bool(b) => Value::bool(*b, Label::NONE),
            Const::Int(n) => Value::int(*n, Label::NONE),
            Const::Str(s) => self.heap.str(s.clone(), Label::NONE)?,
            Const::List(l) => self.heap.constant(number, l)?,
        })
    }

    fn main(&mut self) -> Res<()> {
        let shared = self.shared.clone();
        let work = shared.operations.work(0, false);
        self.open_sessions()?;
        let serves = !self.program.routes.is_empty() || self.program.toolbox.is_some();
        // Nobody else may serve with the same database, or else two changes could happen at once.
        let _database = if serves { self.take_database()? } else { None };
        self.prepare()?;
        self.unnumbered()?;
        // The secrets for mail are looked for before anything changes.
        let courier = if self.mails() { Some(self.courier()?) } else { None };
        // A second server on the same port must not have done anything by then.
        let port = if serves { Some(self.listen()?) } else { None };
        self.migrate()?;
        self.open_accounts()?;
        self.gathers = self.config.db.is_some();
        let done = self.call(self.program.main().ok_or(FAULT)?, Vec::new());
        self.gathers = false;
        // What it changed before it was stopped stays, too.
        let kept = self.keep();
        done.and(kept)?;
        self.post_mail()?;
        // The program may have made its tables just now.
        self.unnumbered()?;
        drop(work);
        match (port, courier) {
            (Some(port), courier) => self.serve(port, courier),
            (None, Some(courier)) => self.finish_mail(&courier),
            (None, None) => Ok(()),
        }
    }

    /// Keeps for good what `main` has changed so far.
    pub fn keep(&mut self) -> Res<()> {
        self.db.as_ref().map_or(Ok(()), Db::keep)
    }

    /// Refuses a database whose tables number their records, if the operator does not allow them.
    fn unnumbered(&mut self) -> Res<()> {
        if self.config.numbered || (self.db.is_none() && !self.config.db.as_ref().is_some_and(|p| p.exists()))
        {
            return Ok(());
        }
        if self.db()?.numbered_tables()?.is_empty() {
            Ok(())
        } else {
            Err(doom("R041", "the database has a table that numbers its records"))
        }
    }

    pub fn prepare(&mut self) -> Res<()> {
        self.consts =
            self.program.consts.iter().enumerate().map(|(i, c)| self.constant(i, c)).collect::<Res<_>>()?;
        self.templates = self.program.consts.iter().map(template).collect();
        self.steps = self.program.functions.iter().map(|f| steps::of(f, &self.program.consts)).collect();
        Ok(())
    }

    /// Runs a function to its end.
    pub fn call(&mut self, at: usize, args: Vec<Value>) -> Res<Value> {
        let mut frames =
            Frames { callers: Vec::new(), f: Frame { function: at, pc: 0, locals: 0, operands: 0 } };
        self.calls.clear();
        // Without a trace, the machine does not even ask whether there is one.
        let done = if self.config.trace.is_some() {
            self.go::<true>(at, args, &mut frames)
        } else {
            self.go::<false>(at, args, &mut frames)
        };
        if done.is_err() {
            let calls = [&frames.f].into_iter().chain(frames.callers.iter().rev());
            // The table of lines is part of the artifact, and the judge has looked at every text in it.
            self.calls = self.program.places(calls.map(Frame::before));
        }
        if let (Err(d), Some(trace)) = (&done, &self.config.trace) {
            trace.step(self.calls.first().cloned(), frames.callers.len(), trace::Step::Stopped(*d));
        }
        self.config.trace.iter().for_each(Trace::end);
        done
    }

    /// Writes a step of the function that is running. What the compiler made for a part of a function takes no
    /// steps of its own.
    #[cold]
    fn traced(&self, callers: &[Frame], f: &Frame, step: trace::Step) {
        let own = |f: &Frame| !self.program.lines.functions.get(f.function).is_some_and(|l| l.inner);
        let Some(trace) = &self.config.trace else { return };
        if matches!(step, trace::Step::Call(_) | trace::Step::Result(_)) && !own(f) {
            return;
        }
        let place = self.program.place([f].into_iter().chain(callers.iter().rev()).map(Frame::before));
        trace.step(place, callers.iter().filter(|f| own(f)).count(), step);
    }

    fn go<const TRACED: bool>(&mut self, at: usize, args: Vec<Value>, frames: &mut Frames) -> Res<Value> {
        let program = self.program;
        let argc = args.len();
        let mut s = Stack(args.into_iter().map(Some).collect());
        let all = self.steps.clone();
        let function = |at: usize| program.functions.get(at).ok_or(FAULT);
        let short = |at: usize| all.get(at).map(Vec::as_slice).ok_or(FAULT);
        let Frames { callers, f } = frames;
        let mut steps = short(at)?;
        *f = s.enter(at, function(at)?, f, argc)?;
        if TRACED {
            self.traced(callers, f, trace::Step::Call(s.0.iter().take(argc).flatten().collect()));
        }
        loop {
            let instr = match steps.get(f.pc).ok_or(FAULT)? {
                _ if TRACED => function(f.function)?.code.get(f.pc).ok_or(FAULT)?,
                Step::One(instr) => instr,
                step => {
                    let fuel = &mut self.fuel;
                    let done = match *step {
                        Step::Last(i) => steps::last(&mut s, f, i, fuel),
                        Step::Item { list, at } => steps::read_item(&mut s, f, list, at, fuel),
                        Step::Given { from, times, plus, len } => {
                            steps::given(&mut s, f, (from, times, plus), len, fuel)
                        }
                        Step::Numbers { x, y, what, len } if what.takes_operands(x, y) => {
                            steps::numbers_only(&mut s, f, (x, y), what, len, fuel)
                        }
                        Step::Test { x, rest: 0, op, y, or, len } => {
                            let short = Step::Test { x, rest: 0, op, y, or, len };
                            steps::test(&mut s, f, &short, fuel)
                        }
                        _ => steps::changes(&mut s, f, steps, fuel),
                    };
                    if done {
                        continue;
                    }
                    function(f.function)?.code.get(f.pc).ok_or(FAULT)?
                }
            };
            // Wherever it stops, the instruction before `pc` is the one that did it.
            f.pc += 1;
            self.fuel = self.fuel.checked_sub(1).ok_or(FUEL)?;
            match *instr {
                Instr::Const(i) => s.push(self.consts.get(i).ok_or(FAULT)?.copy()),
                Instr::Load(i) => match s.local(f, i)? {
                    Some(v) => {
                        let v = v.copy();
                        s.push(v);
                    }
                    None => return Err(doom("R005", "read of a variable that was never set")),
                },
                Instr::Store(i) => {
                    let v = s.pop(f)?;
                    *s.local(f, i)? = Some(v);
                }
                Instr::Pop => {
                    s.pop(f)?;
                }
                Instr::Jmp(to) => f.pc = to,
                Instr::JmpF(to) => {
                    let v = s.pop(f)?;
                    undecided(&v)?;
                    if let (true, Data::Bool(yes)) = (TRACED, &v.data) {
                        self.traced(callers, f, trace::Step::Way(*yes));
                    }
                    match v.data {
                        Data::Bool(true) => {}
                        Data::Bool(false) => f.pc = to,
                        _ => return Err(doom("R004", "condition is not a boolean")),
                    }
                }
                Instr::Call { func, argc } => {
                    if callers.len() >= limits::DEPTH {
                        return Err(doom("R011", "call depth limit exceeded"));
                    }
                    steps = short(func)?;
                    let callee = s.enter(func, function(func)?, f, argc)?;
                    callers.push(std::mem::replace(f, callee));
                    if TRACED {
                        let args = s.0.iter().skip(f.locals).take(argc).flatten().collect();
                        self.traced(callers, f, trace::Step::Call(args));
                    }
                }
                Instr::Ret => {
                    let v = s.pop(f)?;
                    if TRACED {
                        self.traced(callers, f, trace::Step::Result(&v));
                    }
                    s.cut(f.locals);
                    match callers.pop() {
                        Some(caller) => *f = caller,
                        None => return Ok(v),
                    }
                    steps = short(f.function)?;
                    s.push(v);
                }
                instr => {
                    self.module = function(f.function)?.module;
                    let effect = match instr {
                        Instr::CallB(b) if TRACED && trace::shown(b) => {
                            let args = s.0.iter().skip(s.last(f, b.runtime_arity())?).flatten();
                            self.config.trace.as_ref().map(|t| (b, t.given(b, args)))
                        }
                        _ => None,
                    };
                    let v = self.value(instr, &mut s, f);
                    if let Some((b, args)) = effect {
                        self.traced(callers, f, trace::Step::Effect(b, args, v.as_ref().ok()));
                    }
                    let v = v?;
                    s.push(v);
                }
            }
        }
    }

    /// Carries out an instruction that needs nothing but these operands.
    #[cfg(test)]
    pub fn apply(&mut self, instr: Instr, operands: Vec<Value>) -> Res<Value> {
        let mut s = Stack(operands.into_iter().map(Some).collect());
        self.value(instr, &mut s, &Frame { function: 0, pc: 0, locals: 0, operands: 0 })
    }

    /// Carries out an instruction that makes one value from the last operands. It stands on its own because
    /// the loop above is faster if it is small.
    #[inline(never)]
    fn value(&mut self, instr: Instr, s: &mut Stack, f: &Frame) -> Res<Value> {
        match instr {
            Instr::Arith(op) => {
                let (y, x) = (s.pop(f)?, s.pop(f)?);
                self.arith(op, x, y)
            }
            Instr::Cmp(op) => {
                let (y, x) = (s.pop(f)?, s.pop(f)?);
                compare(op, &x, &y)
            }
            Instr::Not => match s.pop(f)? {
                Value { data: Data::Bool(b), label } => Ok(Value::bool(!b, label)),
                _ => Err(doom("R004", "'!' needs a boolean")),
            },
            Instr::Neg => {
                let v = s.pop(f)?;
                undecided(&v)?;
                let n = Number::read(&v).ok_or(doom("R004", "'-' needs an integer"))?;
                let zero = Number::constant(0);
                zero.calculate(Arith::Sub, n).map(Number::value).ok_or_else(|| n.stops(Arith::Sub))
            }
            Instr::CallB(b @ (Builtin::Html | Builtin::HtmlChoice)) => {
                let (values, parts) = (s.pop(f)?, s.pop(f)?);
                self.html(b, &parts, values)
            }
            Instr::CallB(b) => {
                let mut args = std::mem::take(&mut self.args);
                s.pop_into(f, b.runtime_arity(), &mut args)?;
                let about = connected::about(b, &args);
                let mut v = self.builtin(b, args)?;
                v.label = v.label.join(about);
                Ok(v)
            }
            Instr::MkList(n) => {
                let mut items = Vec::with_capacity(n);
                s.pop_into(f, n, &mut items)?;
                self.heap.list(items, Label::NONE)
            }
            Instr::Index => {
                let (i, l) = (s.pop(f)?, s.pop(f)?);
                self.index(&l, &i)
            }
            Instr::Concat(n) => {
                let at = s.last(f, n)?;
                let parts = s.0.get(at..).ok_or(FAULT)?;
                // A number has at most 20 characters.
                let size =
                    |p: &Option<Value>| p.as_ref().and_then(Value::as_text).map_or(20, |t| t.as_str().len());
                let mut buf = TextBuf::with_room(parts.iter().map(size).sum());
                for p in parts {
                    buf.value(p.as_ref().ok_or(FAULT)?, false)?;
                }
                let label = joined::label(parts.iter().flatten());
                if label.names() {
                    self.spend(buf.len())?;
                }
                s.cut(at);
                self.heap.joined(buf, None, label)
            }
            _ => Err(FAULT),
        }
    }

    fn index(&self, of: &Value, i: &Value) -> Res<Value> {
        undecided(i)?;
        match (&of.data, Number::read(i)) {
            (Data::List(l), Some(at)) => at.item(l, of.label).ok_or(doom("R002", "index out of bounds")),
            (Data::Map(m), _) => self.heap.get(m, of.label, i),
            _ => Err(doom("R004", "indexing needs a list and an integer, or a map and a string")),
        }
    }

    fn arith(&mut self, op: Arith, x: Value, y: Value) -> Res<Value> {
        if let (Arith::Add, Some(a), Some(b)) = (op, x.as_text(), y.as_text()) {
            if a.chars() + b.chars() > limits::TEXT {
                return Err(TEXT_LIMIT);
            }
            let bytes = a.as_str().len() + b.as_str().len();
            let label = joined::label([&x, &y].into_iter());
            if label.names() {
                self.spend(bytes)?;
            }
            let of = x.label;
            let (mut buf, before) = TextBuf::after(x.into_text().ok_or(FAULT)?, bytes, of);
            buf.value(&y, false)?;
            return self.heap.joined(buf, before, label);
        }
        let (Some(a), Some(b)) = (Number::read(&x), Number::read(&y)) else {
            return Err(doom("R004", "arithmetic needs integers, or '+' two strings"));
        };
        // Where a calculation stops would show how large the number is.
        undecided(&x)?;
        undecided(&y)?;
        a.calculate(op, b).map(Number::value).ok_or_else(|| b.stops(op))
    }
}

fn compare(op: Cmp, x: &Value, y: &Value) -> Res<Value> {
    if let (Some(a), Some(b)) = (Number::read(x), Number::read(y)) {
        return Ok(a.compare(op, b));
    }
    let r = match op {
        Cmp::Eq => equal(x, y)?,
        Cmp::Ne => !equal(x, y)?,
        Cmp::Lt | Cmp::Le | Cmp::Gt | Cmp::Ge => return Err(doom("R004", "ordering needs integers")),
    };
    let label = x.deep().join(y.deep()).nameless().without(Label::NUMBER);
    let empty = |v: &Value| matches!(&v.data, Data::Str(t) if t.chars() == 0) && v.label == Label::NONE;
    Ok(Value::bool(r, if empty(x) || empty(y) { label.without(Label::S) } else { label }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::steps::{last, numbers_only, From, What};

    /// The judge has looked at the operands of each function, and the machine does so again: none reaches those of the
    /// function that called it.
    #[test]
    fn a_function_reaches_no_operand_of_another() {
        let int = |n| Some(Value::int(n, Label::NONE));
        let frame = || Frame { function: 0, pc: 0, locals: 1, operands: 2 };
        let stack = || Stack(vec![int(7), int(8)]);
        let add_in = |mut stack: Stack, x| {
            let what = What::Calculate { op: Arith::Add, to: None };
            numbers_only(&mut stack, &mut frame(), (x, From::Const(1)), what, 3, &mut 10)
        };
        // An operand is no variable either.
        assert!(!add_in(Stack(vec![int(7), int(8), int(9)]), From::Local(1)));
        assert!(add_in(Stack(vec![int(7), int(8), int(9)]), From::Operand));
        let (mut s, mut f) = (stack(), frame());
        assert!(s.pop(&f).is_err() && s.last(&f, 1).is_err() && s.pop_into(&f, 1, &mut Vec::new()).is_err());
        assert!(!last(&mut s, &mut f, 1, &mut 10));
        assert!(add_in(stack(), From::Local(0)) && !add_in(stack(), From::Local(1)));
        assert!(!add_in(stack(), From::Operand));
        s.push(int(9).unwrap());
        assert!(s.local(&f, 0).is_ok() && s.local(&f, 1).is_err());
        assert!(!last(&mut s, &mut f, 1, &mut 10) && s.pop(&f).is_ok());
    }
}
