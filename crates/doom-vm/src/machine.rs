//! The bytecode interpreter (SPEC.md section 7).

use crate::builtins::undecided;
use crate::db::Db;
use crate::doom::{doom, Doom, Res, FAULT, FUEL, OVERFLOW, TEXT_LIMIT};
use crate::files::Files;
use crate::http::Client;
use crate::login::Logins;
use crate::request::Gate;
use crate::serve::{gate, Site};
use crate::steps::{self, Step};
use crate::value::{equal, Charge, Data, Heap, Label, TextBuf, Value};
use doom_code::html::{self, Piece};
use doom_code::{
    canonical, limits, narrowed, Arith, Builtin, Cmp, Const, Function, Instr, Manifest, Pattern, Program,
};
use doom_judge::Judged;
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Weak};
use std::time::Instant;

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
        }
    }
}

#[derive(Debug)]
pub struct Outcome {
    /// Why the program was stopped, or `None` if it finished.
    pub doom: Option<Doom>,
    /// One JSON object per audited event, if the audit was on.
    pub audit: Vec<String>,
}

/// Runs `main` to its end or until it is doomed, and then serves if the program has routes. Output
/// goes to `out` and the records of `log()` to `log` as they are produced. A server writes its audit
/// events to `log` too, because it has no end at which to return them.
pub fn run(judged: &Judged, config: Config, out: &mut dyn Write, log: &mut dyn Write) -> Outcome {
    let mut m = machine(judged, config, out, log);
    let doom = m.main().err();
    if let Some(d) = doom {
        m.stopped(d);
    }
    Outcome { doom, audit: m.events }
}

pub(crate) fn machine<'a>(
    judged: &'a Judged,
    mut config: Config,
    out: &'a mut dyn Write,
    log: &'a mut dyn Write,
) -> Machine<'a> {
    config.site.shorten();
    let grants = judged.program().modules.iter().map(|m| match &config.ceiling {
        Some(ceiling) => narrowed(&m.manifest, ceiling),
        None => m.manifest.clone(),
    });
    Machine {
        grants: grants.collect(),
        gate: Arc::new(gate(judged.program(), &config.site)),
        logins: Logins::default(),
        sending: Vec::new(),
        program: judged.program(),
        module: judged.program().entry,
        heap: Heap::new(),
        fuel: config.fuel,
        config,
        out,
        log,
        db: None,
        files: Files::default(),
        client: None,
        patterns: HashMap::new(),
        events: Vec::new(),
        event_memory: Vec::new(),
        started: Instant::now(),
        only_reads: false,
        one_step: false,
        consts: Vec::new(),
        steps: Rc::default(),
        templates: Rc::default(),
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
    pub out: &'a mut dyn Write,
    pub log: &'a mut dyn Write,
    pub db: Option<Db>,
    pub files: Files,
    pub client: Option<Client>,
    pub gate: Arc<Gate>,
    pub logins: Logins,
    /// The files that visitors are still taking.
    pub sending: Vec<Weak<Vec<u8>>>,
    pub patterns: HashMap<String, Pattern>,
    events: Vec<String>,
    event_memory: Vec<Charge>,
    pub started: Instant,
    /// Whether a GET request is being answered, which must change nothing.
    pub only_reads: bool,
    /// Whether the changes to the database are kept all together or not at all.
    pub one_step: bool,
    consts: Vec<Value>,
    /// The short cuts of each function.
    pub steps: Rc<[Vec<Step>]>,
    /// Each constant as a template of HTML, if it could be one.
    pub templates: Rc<[Option<Vec<Piece<'a>>>]>,
}

/// Reads a constant as a template of HTML. Most are none, and those that are used as one are looked at then.
fn template(c: &Const) -> Option<Vec<Piece<'_>>> {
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

    fn pop_n(&mut self, f: &Frame, n: usize) -> Res<Vec<Value>> {
        let at = self.last(f, n)?;
        let mut values = Vec::with_capacity(n);
        for v in self.0.drain(at..) {
            values.push(v.ok_or(FAULT)?);
        }
        Ok(values)
    }

    /// Forgets everything from this place on.
    #[inline]
    pub fn cut(&mut self, at: usize) {
        while self.0.len() > at {
            self.0.pop();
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
        canonical(&event).ok_or(FAULT).map(Some)
    }

    /// Records why something was stopped. The log may be what is full, so this has no limit.
    fn stopped(&mut self, d: Doom) {
        if self.config.audit {
            let event = serde_json::json!({ "event": "doomed", "code": d.code, "reason": d.msg });
            self.events.extend(canonical(&event));
        }
    }

    /// Records a request that was stopped, and tells the operator.
    pub fn doomed(&mut self, d: Doom) -> Res<()> {
        self.stopped(d);
        self.tell(&format!("DOOMED[{}]: {} (this request was stopped, fail-closed)", d.code, d.msg))
    }

    /// Writes a line for the operator. It must hold no value of the program.
    pub fn tell(&mut self, line: &str) -> Res<()> {
        let written = writeln!(self.log, "{line}").and_then(|()| self.log.flush());
        written.map_err(|_| doom("R050", "the log could not be written"))
    }

    /// Writes the audit events so far.
    pub fn report(&mut self) -> Res<()> {
        self.event_memory.clear();
        for event in std::mem::take(&mut self.events) {
            self.tell(&format!("audit {event}"))?;
        }
        Ok(())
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
        self.prepare()?;
        self.unnumbered()?;
        self.call(self.program.main().ok_or(FAULT)?, Vec::new())?;
        // The program may have made its tables just now.
        self.unnumbered()?;
        if self.program.routes.is_empty() {
            Ok(())
        } else {
            self.serve()
        }
    }

    /// Refuses a database whose tables number their records, if the operator does not allow them.
    fn unnumbered(&mut self) -> Res<()> {
        if self.config.numbered || (self.db.is_none() && !self.config.db.as_ref().is_some_and(|p| p.exists()))
        {
            return Ok(());
        }
        let db = match self.db.take() {
            Some(db) => db,
            None => Db::open(self.config.db.as_deref())?,
        };
        if self.db.insert(db).numbered_tables()?.is_empty() {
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
        let program = self.program;
        let mut callers: Vec<Frame> = Vec::new();
        let argc = args.len();
        let mut s = Stack(args.into_iter().map(Some).collect());
        let all = self.steps.clone();
        let function = |at: usize| match (program.functions.get(at), all.get(at)) {
            (Some(f), Some(steps)) => Ok((f, steps.as_slice())),
            _ => Err(FAULT),
        };
        let nobody = Frame { function: at, pc: 0, locals: 0, operands: 0 };
        let (mut running, mut steps) = function(at)?;
        let mut f = s.enter(at, running, &nobody, argc)?;
        loop {
            let instr = match steps.get(f.pc).ok_or(FAULT)? {
                Step::One(instr) => instr,
                step => {
                    if let Some(cost) = steps::hurry(&mut s, &mut f, step, self.fuel) {
                        self.fuel -= cost;
                        continue;
                    }
                    running.code.get(f.pc).ok_or(FAULT)?
                }
            };
            self.fuel = self.fuel.checked_sub(1).ok_or(FUEL)?;
            f.pc += 1;
            match *instr {
                Instr::Const(i) => s.push(self.consts.get(i).ok_or(FAULT)?.copy()),
                Instr::Load(i) => match s.local(&f, i)? {
                    Some(v) => {
                        let v = v.copy();
                        s.push(v);
                    }
                    None => return Err(doom("R005", "read of a variable that was never set")),
                },
                Instr::Store(i) => {
                    let v = s.pop(&f)?;
                    *s.local(&f, i)? = Some(v);
                }
                Instr::Pop => {
                    s.pop(&f)?;
                }
                Instr::Jmp(to) => f.pc = to,
                Instr::JmpF(to) => {
                    let v = s.pop(&f)?;
                    undecided(&v)?;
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
                    (running, steps) = function(func)?;
                    let callee = s.enter(func, running, &f, argc)?;
                    callers.push(std::mem::replace(&mut f, callee));
                }
                Instr::Ret => {
                    let v = s.pop(&f)?;
                    s.cut(f.locals);
                    match callers.pop() {
                        Some(caller) => f = caller,
                        None => return Ok(v),
                    }
                    (running, steps) = function(f.function)?;
                    s.push(v);
                }
                instr => {
                    self.module = running.module;
                    let v = self.value(instr, &mut s, &f)?;
                    s.push(v);
                }
            }
        }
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
            Instr::Neg => match s.pop(f)? {
                Value { data: Data::Int(n), label } if !label.secret() => {
                    Ok(Value::int(n.checked_neg().ok_or(OVERFLOW)?, label))
                }
                v => {
                    undecided(&v)?;
                    Err(doom("R004", "'-' needs an integer"))
                }
            },
            Instr::CallB(Builtin::Html) => {
                let (values, parts) = (s.pop(f)?, s.pop(f)?);
                self.html(&parts, values)
            }
            Instr::CallB(b) => {
                let args = s.pop_n(f, b.runtime_arity())?;
                self.builtin(b, args)
            }
            Instr::MkList(n) => {
                let items = s.pop_n(f, n)?;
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
                let mut label = Label::NONE;
                for p in parts {
                    let p = p.as_ref().ok_or(FAULT)?;
                    label = label.join(p.deep());
                    buf.value(p, false)?;
                }
                s.cut(at);
                Ok(Value::new(Data::Str(self.heap.built(buf, None)?), label))
            }
            _ => Err(FAULT),
        }
    }

    fn index(&self, of: &Value, i: &Value) -> Res<Value> {
        undecided(i)?;
        let (l, n) = match (&of.data, &i.data) {
            (Data::List(l), Data::Int(n)) => (l, n),
            (Data::Map(m), _) => return self.heap.get(m, of.label, i),
            _ => return Err(doom("R004", "indexing needs a list and an integer, or a map and a string")),
        };
        let item = usize::try_from(*n).ok().and_then(|n| l.items().get(n));
        let mut v = item.ok_or(doom("R002", "index out of bounds"))?.clone();
        v.label = v.label.join(of.label).join(i.label);
        Ok(v)
    }

    fn arith(&self, op: Arith, x: Value, y: Value) -> Res<Value> {
        let label = x.label.join(y.label);
        if let (Arith::Add, Some(a), Some(b)) = (op, x.as_text(), y.as_text()) {
            if a.chars() + b.chars() > limits::TEXT {
                return Err(TEXT_LIMIT);
            }
            let bytes = a.as_str().len() + b.as_str().len();
            let (mut buf, before) = TextBuf::after(x.into_text().ok_or(FAULT)?, bytes);
            buf.value(&y, false)?;
            return Ok(Value::new(Data::Str(self.heap.built(buf, before)?), label));
        }
        let (Data::Int(a), Data::Int(b)) = (&x.data, &y.data) else {
            return Err(doom("R004", "arithmetic needs integers, or '+' two strings"));
        };
        // Where a calculation stops would show how large the number is.
        undecided(&x)?;
        undecided(&y)?;
        Ok(Value::int(calculate(op, *a, *b)?, label))
    }
}

#[inline]
pub(crate) fn calculate(op: Arith, a: i64, b: i64) -> Res<i64> {
    if b == 0 && matches!(op, Arith::Div | Arith::Mod) {
        return Err(doom("R003", "division by zero"));
    }
    let n = match op {
        Arith::Add => a.checked_add(b),
        Arith::Sub => a.checked_sub(b),
        Arith::Mul => a.checked_mul(b),
        Arith::Div => floor_div(a, b),
        Arith::Mod => Some(floor_mod(a, b)),
    };
    n.ok_or(OVERFLOW)
}

/// What is left after `floor_div`, with the sign of `b`. It always fits, although the quotient or its
/// product with `b` may not. `b` is not 0.
fn floor_mod(a: i64, b: i64) -> i64 {
    let r = a.wrapping_rem(b);
    if r != 0 && (r < 0) != (b < 0) {
        r.wrapping_add(b)
    } else {
        r
    }
}

/// Division rounded towards negative infinity. `None` on overflow or a zero divisor.
fn floor_div(a: i64, b: i64) -> Option<i64> {
    let q = a.checked_div(b)?;
    let inexact = a.checked_rem(b)? != 0;
    if inexact && (a < 0) != (b < 0) {
        q.checked_sub(1)
    } else {
        Some(q)
    }
}

#[inline]
pub(crate) fn holds(op: Cmp, a: i64, b: i64) -> bool {
    match op {
        Cmp::Eq => a == b,
        Cmp::Ne => a != b,
        Cmp::Lt => a < b,
        Cmp::Le => a <= b,
        Cmp::Gt => a > b,
        Cmp::Ge => a >= b,
    }
}

fn compare(op: Cmp, x: &Value, y: &Value) -> Res<Value> {
    if let (Data::Int(a), Data::Int(b)) = (&x.data, &y.data) {
        // Whether two numbers are the same shows neither of them.
        return Ok(Value::bool(holds(op, *a, *b), x.label.join(y.label).without(Label::NUMBER)));
    }
    let r = match op {
        Cmp::Eq => equal(x, y)?,
        Cmp::Ne => !equal(x, y)?,
        Cmp::Lt | Cmp::Le | Cmp::Gt | Cmp::Ge => return Err(doom("R004", "ordering needs integers")),
    };
    let label = x.deep().join(y.deep()).without(Label::NUMBER);
    let empty = |v: &Value| matches!(&v.data, Data::Str(t) if t.chars() == 0) && v.label == Label::NONE;
    Ok(Value::bool(r, if empty(x) || empty(y) { label.without(Label::S) } else { label }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{floor_div, floor_mod};

    #[test]
    fn floor_division() {
        for (a, b, q) in [
            (7, 2, 3),
            (-7, 2, -4),
            (7, -2, -4),
            (-7, -2, 3),
            (6, -2, -3),
            (0, -5, 0),
            (i64::MIN, 1, i64::MIN),
        ] {
            assert_eq!(floor_div(a, b).unwrap(), q, "{a} / {b}");
        }
        assert_eq!(floor_div(i64::MIN, -1), None);
    }

    #[test]
    fn what_is_left_always_fits() {
        const ENDS: [i64; 9] = [i64::MIN, i64::MIN + 1, -7, -2, -1, 1, 3, i64::MAX - 1, i64::MAX];
        for (a, b) in ENDS.iter().flat_map(|a| ENDS.map(|b| (*a, b))) {
            let expected = (i128::from(a).rem_euclid(i128::from(b).abs()), i128::from(b));
            let expected = if expected.0 != 0 && b < 0 { expected.0 + expected.1 } else { expected.0 };
            assert_eq!(i128::from(floor_mod(a, b)), expected, "{a} % {b}");
            let q = floor_div(a, b).map(i128::from);
            assert!(q.is_none_or(|q| q * i128::from(b) + expected == i128::from(a)), "{a} / {b}");
        }
    }
}
