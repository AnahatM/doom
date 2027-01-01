//! Short cuts for instructions that often stand together, such as `n = 3 * n + 1`, `if n % 2 == 0`, `order.name` or
//! what a loop does for each item of a list.
//!
//! A short cut does what its instructions would do one after the other, for the same fuel, if every
//! value has the kind that they need and nothing in it is secret. In any other case, and if the fuel would not last for
//! all of them, nothing has happened yet and the machine takes the instructions one by one. So what a
//! program does, where it stops and why, is decided by the instructions alone.
//!
//! The short cut that begins at an instruction stands at the same position, and a jump into the middle
//! of it finds what begins there.

use crate::machine::{Frame, Stack};
use crate::number::Number;
use crate::value::{Data, Value};
use doom_code::{Arith, Builtin, Cmp, Const, Function, Instr};

/// Where a number comes from.
#[derive(Debug, Clone, Copy)]
pub(crate) enum From {
    Local(u32),
    Const(i32),
    /// The operand on top, or for the left side of two operands the one below it.
    Operand,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum What {
    /// Calculates, and stores the result in a variable or leaves it as an operand.
    Calculate { op: Arith, to: Option<u32> },
    /// Compares, and goes on or jumps.
    Test { op: Cmp, or: u32 },
}

impl What {
    /// Whether operands change, and not only variables.
    #[inline(always)]
    pub fn takes_operands(self, x: From, y: From) -> bool {
        matches!(x, From::Operand)
            || matches!(y, From::Operand)
            || matches!(self, What::Calculate { to: None, .. })
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Step {
    /// The instruction alone.
    One(Instr),
    /// Reads a variable that gets a new value before anything could read it again. Its value can move,
    /// and whoever gets it is the only one who has it.
    Last(u32),
    /// `list[at]` as an operand, which is also how a field of a struct is read.
    Item { list: u32, at: From },
    /// Two numbers, wherever they are.
    Numbers { x: From, y: From, what: What, len: u32 },
    /// `to = from * times + plus`.
    Linear { from: u32, times: i32, plus: i32, to: u32, next: u32, len: u32 },
    /// `from * times + plus` as an operand, such as an argument of a call.
    Given { from: u32, times: i32, plus: i32, len: u32 },
    /// `if x % rest == y`, or with any other comparison. A `rest` of 0 stands for no division.
    Test { x: u32, rest: i32, op: Cmp, y: i32, or: u32, len: u32 },
    /// `if at < len(list)`, where a loop looks whether there is one more item.
    Within { at: u32, list: u32, or: u32 },
    /// `to = list[at]`.
    Next { list: u32, at: u32, to: u32 },
}

fn small(n: usize) -> Option<u32> {
    u32::try_from(n).ok()
}

fn number(instr: Option<&Instr>, consts: &[Const]) -> Option<From> {
    match instr? {
        Instr::Load(i) => small(*i).map(From::Local),
        Instr::Const(i) => match consts.get(*i)? {
            Const::Int(n) => i32::try_from(*n).ok().map(From::Const),
            _ => None,
        },
        _ => None,
    }
}

fn numbers(code: &[Instr], consts: &[Const]) -> Option<Step> {
    let first = number(code.first(), consts);
    let second = first.and(number(code.get(1), consts));
    let (x, y, at) = match (first, second) {
        (Some(x), Some(y)) => (x, y, 2),
        (Some(y), None) => (From::Operand, y, 1),
        _ => (From::Operand, From::Operand, 0),
    };
    let (what, len) = match (code.get(at)?, code.get(at + 1)) {
        (Instr::Arith(op), Some(Instr::Store(to))) => (What::Calculate { op: *op, to: Some(small(*to)?) }, 2),
        (Instr::Arith(op), _) => (What::Calculate { op: *op, to: None }, 1),
        (Instr::Cmp(op), Some(Instr::JmpF(or))) => (What::Test { op: *op, or: small(*or)? }, 2),
        _ => return None,
    };
    Some(Step::Numbers { x, y, what, len: small(at + len)? })
}

/// How far to look for the place where a variable gets a new value. A hostile artifact could otherwise make
/// the preparation take very long.
const AHEAD: usize = 64;

/// Whether the variable gets a new value soon or the function ends, before `code` reads it or jumps.
fn replaced(local: usize, code: &[Instr]) -> bool {
    for instr in code.iter().take(AHEAD) {
        match instr {
            Instr::Store(i) if *i == local => return true,
            Instr::Load(i) if *i == local => return false,
            Instr::Ret => return true,
            Instr::Jmp(_) | Instr::JmpF(_) => return false,
            _ => {}
        }
    }
    false
}

/// The short cuts that change only variables. They have few forms, so that each of them needs little.
fn variables(code: &[Instr], at: usize, consts: &[Const]) -> Option<Step> {
    let code = code.get(at..)?;
    if let [Instr::Load(i), Instr::Load(list), Instr::CallB(Builtin::Len), Instr::Cmp(Cmp::Lt), Instr::JmpF(or), ..] =
        code
    {
        return Some(Step::Within { at: small(*i)?, list: small(*list)?, or: small(*or)? });
    }
    if let [Instr::Load(list), Instr::Load(i), Instr::Index, Instr::Store(to), ..] = code {
        return Some(Step::Next { list: small(*list)?, at: small(*i)?, to: small(*to)? });
    }
    let constant = |instr: &Instr| match number(Some(instr), consts) {
        Some(From::Const(n)) => Some(n),
        _ => None,
    };
    if let [Instr::Load(x), y, Instr::Cmp(op), Instr::JmpF(or), ..] = code {
        return Some(Step::Test {
            x: small(*x)?,
            rest: 0,
            op: *op,
            y: constant(y)?,
            or: small(*or)?,
            len: 4,
        });
    }
    if let [Instr::Load(x), m, Instr::Arith(Arith::Mod), y, Instr::Cmp(op), Instr::JmpF(or), ..] = code {
        let rest = constant(m).filter(|m| *m != 0)?;
        return Some(Step::Test { x: small(*x)?, rest, op: *op, y: constant(y)?, or: small(*or)?, len: 6 });
    }
    let (from, by, op, mut len) = match code {
        [Instr::Load(from), by, Instr::Arith(op), ..] => (*from, constant(by)?, *op, 3),
        [by, Instr::Load(from), Instr::Arith(op @ (Arith::Add | Arith::Mul)), ..] => {
            (*from, constant(by)?, *op, 3)
        }
        _ => return None,
    };
    let (times, mut plus) = match op {
        Arith::Add => (1, by),
        Arith::Sub => (1, by.checked_neg()?),
        Arith::Mul => (by, 0),
        _ => return None,
    };
    // Not after another sum: that one has to fit by itself.
    if let (Arith::Mul, Some([more, Instr::Arith(sum @ (Arith::Add | Arith::Sub)), ..])) =
        (op, code.get(len..))
    {
        if let Some(more) = constant(more) {
            plus = if *sum == Arith::Add { more } else { more.checked_neg()? };
            len += 2;
        }
    }
    let Some(Instr::Store(to)) = code.get(len) else {
        return Some(Step::Given { from: small(from)?, times, plus, len: small(len)? });
    };
    len += 1;
    let mut next = at + len;
    if let Some(Instr::Jmp(again)) = code.get(len) {
        (next, len) = (*again, len + 1);
    }
    Some(Step::Linear {
        from: small(from)?,
        times,
        plus,
        to: small(*to)?,
        next: small(next)?,
        len: small(len)?,
    })
}

fn item(code: &[Instr], consts: &[Const]) -> Option<Step> {
    let [Instr::Load(list), at, Instr::Index, ..] = code else { return None };
    Some(Step::Item { list: small(*list)?, at: number(Some(at), consts)? })
}

/// The step that begins at each instruction of `f`.
pub(crate) fn of(f: &Function, consts: &[Const]) -> Vec<Step> {
    let step = |at: usize, instr: Instr| {
        let code = f.code.get(at..).unwrap_or_default();
        let short =
            variables(&f.code, at, consts).or_else(|| numbers(code, consts)).or_else(|| item(code, consts));
        if let Some(step) = short {
            return step;
        }
        match instr {
            Instr::Load(i) if replaced(i, code.get(1..).unwrap_or_default()) => small(i).map(Step::Last),
            _ => None,
        }
        .unwrap_or(Step::One(instr))
    };
    f.code.iter().enumerate().map(|(at, instr)| step(at, *instr)).collect()
}

/// The number in a variable or operand, if it is one and not secret.
#[inline(always)]
fn plain(v: Option<&Option<Value>>) -> Option<Number> {
    v?.as_ref().and_then(Number::open)
}

/// An item of the list in a variable.
#[inline(always)]
fn taken(list: Option<&Option<Value>>, at: Option<Number>) -> Option<Value> {
    match list? {
        Some(Value { data: Data::List(items), label }) => at?.item(items, *label),
        _ => None,
    }
}

#[inline(always)]
fn linear(from: Option<&Option<Value>>, times: i32, plus: i32) -> Option<Number> {
    let n = plain(from)?.calculate(Arith::Mul, Number::constant(times.into()))?;
    n.calculate(Arith::Add, Number::constant(plus.into()))
}

/// Calculates an operand from a variable. `false` if it does not lead there; then nothing changed.
#[inline(always)]
pub(crate) fn given(
    s: &mut Stack,
    f: &mut Frame,
    (from, times, plus): (u32, i32, i32),
    len: u32,
    fuel: &mut u64,
) -> bool {
    let made =
        s.0.get(f.locals..f.operands).and_then(|locals| linear(locals.get(from as usize), times, plus));
    let (Some(n), Some(left)) = (made, fuel.checked_sub(len.into())) else { return false };
    s.0.push(Some(n.value()));
    (f.pc, *fuel) = (f.pc + len as usize, left);
    true
}

/// Carries out one short cut that changes only variables. Gives the next instruction and how many this stood for.
#[inline(always)]
fn change(locals: &mut [Option<Value>], step: &Step, pc: usize, fuel: u64) -> Option<(usize, u32)> {
    match *step {
        Step::Linear { from, times, plus, to, next, len } => {
            let n = linear(locals.get(from as usize), times, plus)?;
            if fuel < len.into() {
                return None;
            }
            n.replace(locals.get_mut(to as usize)?);
            Some((next as usize, len))
        }
        Step::Test { x, rest, op, y, or, len } => {
            let mut n = plain(locals.get(x as usize))?;
            if rest != 0 {
                n = n.calculate(Arith::Mod, Number::constant(rest.into()))?;
            }
            let next = if n.is(op, Number::constant(y.into())) { pc + len as usize } else { or as usize };
            (fuel >= len.into()).then_some((next, len))
        }
        Step::Within { at, list, or } => {
            const LEN: u32 = 5;
            let at = plain(locals.get(at as usize))?;
            let Some(Value { data: Data::List(items), label }) = locals.get(list as usize)? else {
                return None;
            };
            if label.secret() || fuel < LEN.into() {
                return None;
            }
            let more = at.is(Cmp::Lt, Number::constant(i64::try_from(items.items().len()).ok()?));
            Some((if more { pc + LEN as usize } else { or as usize }, LEN))
        }
        Step::Next { list, at, to } => {
            const LEN: u32 = 4;
            let item = taken(locals.get(list as usize), plain(locals.get(at as usize)))?;
            if fuel < LEN.into() {
                return None;
            }
            *locals.get_mut(to as usize)? = Some(item);
            Some((pc + LEN as usize, LEN))
        }
        Step::Numbers { x, y, what, len } => {
            let read = |from: From| match from {
                From::Const(n) => Some(Number::constant(n.into())),
                From::Local(i) => plain(locals.get(i as usize)),
                From::Operand => None,
            };
            let (x, y) = (read(x)?, read(y)?);
            if fuel < len.into() {
                return None;
            }
            let next = pc + len as usize;
            match what {
                What::Test { op, or } => Some((if x.is(op, y) { next } else { or as usize }, len)),
                What::Calculate { op, to } => {
                    x.calculate(op, y)?.replace(locals.get_mut(to? as usize)?);
                    Some((next, len))
                }
            }
        }
        // Between two of them, as at the end of one side of a condition.
        Step::One(Instr::Jmp(to)) => (fuel > 0).then_some((to, 1)),
        _ => None,
    }
}

/// Carries out such short cuts for as long as one follows the other. It stands on its own, because a small loop keeps
/// what it needs in registers. `false` if not even the first one leads anywhere.
#[inline(never)]
pub(crate) fn changes(s: &mut Stack, f: &mut Frame, steps: &[Step], fuel: &mut u64) -> bool {
    let Some(locals) = s.0.get_mut(f.locals..f.operands) else { return false };
    let (mut pc, mut left) = (f.pc, *fuel);
    while let Some((next, len)) = steps.get(pc).and_then(|step| change(locals, step, pc, left)) {
        pc = next;
        left -= u64::from(len);
    }
    let moved = left != *fuel;
    (f.pc, *fuel) = (pc, left);
    moved
}

/// Compares one number and jumps, which is what most functions begin with.
#[inline(always)]
pub(crate) fn test(s: &mut Stack, f: &mut Frame, step: &Step, fuel: &mut u64) -> bool {
    let done = s.0.get_mut(f.locals..f.operands).and_then(|locals| change(locals, step, f.pc, *fuel));
    let Some((next, len)) = done else { return false };
    (f.pc, *fuel) = (next, *fuel - u64::from(len));
    true
}

/// Takes the value of a variable away, for one unit of fuel. `false` if that is not possible.
#[inline(always)]
pub(crate) fn last(s: &mut Stack, f: &mut Frame, i: u32, fuel: &mut u64) -> bool {
    let at = f.locals.saturating_add(i as usize);
    let Some(v @ Some(_)) = s.0.get_mut(at).filter(|_| at < f.operands) else { return false };
    let Some(left) = fuel.checked_sub(1) else { return false };
    let v = v.take();
    s.0.push(v);
    (f.pc, *fuel) = (f.pc + 1, left);
    true
}

/// Reads an item of a list as an operand. `false` if there is none, or if one of the three instructions has to say why
/// it stops.
#[inline(never)]
pub(crate) fn read_item(s: &mut Stack, f: &mut Frame, list: u32, at: From, fuel: &mut u64) -> bool {
    let read = || {
        let locals = s.0.get(f.locals..f.operands)?;
        let at = match at {
            From::Const(n) => Some(Number::constant(n.into())),
            From::Local(i) => plain(locals.get(i as usize)),
            From::Operand => None,
        };
        Some((taken(locals.get(list as usize), at)?, fuel.checked_sub(3)?))
    };
    let Some((item, left)) = read() else { return false };
    s.0.push(Some(item));
    (f.pc, *fuel) = (f.pc + 3, left);
    true
}

/// Takes a short cut with two numbers, and says what it cost. `None` if it does not lead there; then nothing changed.
#[inline(always)]
pub(crate) fn numbers_only(
    s: &mut Stack,
    f: &mut Frame,
    (x, y): (From, From),
    what: What,
    len: u32,
    fuel: &mut u64,
) -> bool {
    try_numbers(s, f, (x, y), what, len, *fuel).is_some_and(|used| {
        *fuel -= used;
        true
    })
}

#[inline(always)]
fn try_numbers(
    s: &mut Stack,
    f: &mut Frame,
    (x, y): (From, From),
    what: What,
    len: u32,
    fuel: u64,
) -> Option<u64> {
    let (locals, operands) = (f.locals, f.operands);
    let place = |i: u32| Some(locals.saturating_add(i as usize)).filter(|at| *at < operands);
    if fuel < u64::from(len) {
        return None;
    }
    // Where the operands end that are left after this.
    let mut left = s.0.len();
    let mut read = |from: From| match from {
        From::Const(n) => Some(Number::constant(n.into())),
        From::Local(i) => plain(s.0.get(place(i)?)),
        From::Operand => {
            left = left.checked_sub(1).filter(|at| *at >= operands)?;
            plain(s.0.get(left))
        }
    };
    let y = read(y)?;
    let x = read(x)?;
    let next = f.pc + len as usize;
    match what {
        What::Test { op, or } => {
            f.pc = if x.is(op, y) { next } else { or as usize };
            s.cut(left);
        }
        What::Calculate { op, to } => {
            let n = x.calculate(op, y)?;
            match to {
                Some(to) => {
                    n.replace(s.0.get_mut(place(to)?)?);
                    s.cut(left);
                }
                None => match s.0.get_mut(left) {
                    Some(old) => {
                        n.replace(old);
                        s.cut(left + 1);
                    }
                    None => s.0.push(Some(n.value())),
                },
            }
            f.pc = next;
        }
    }
    Some(len.into())
}

#[cfg(test)]
#[path = "steps_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests;
