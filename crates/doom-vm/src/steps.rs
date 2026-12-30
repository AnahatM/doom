//! Short cuts for instructions that often stand together, such as `n = n + 1` or `if n < 10`.
//!
//! A short cut does what its instructions would do one after the other, for the same fuel, if every
//! value in it is a number that is not secret. In any other case, and if the fuel would not last for
//! all of them, nothing has happened yet and the machine takes the instructions one by one. So what a
//! program does, where it stops and why, is decided by the instructions alone.
//!
//! The short cut that begins at an instruction stands at the same position, and a jump into the middle
//! of it finds what begins there.

use crate::machine::{calculate, holds, Frame, Stack};
use crate::value::{Data, Label, Value};
use doom_code::{Arith, Cmp, Const, Function, Instr};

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

#[derive(Debug, Clone, Copy)]
pub(crate) enum Step {
    /// The instruction alone.
    One(Instr),
    /// Reads a variable that gets a new value before anything could read it again. Its value can move,
    /// and whoever gets it is the only one who has it.
    Last(u32),
    Numbers {
        x: From,
        y: From,
        what: What,
        len: u32,
    },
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

/// Whether the variable gets a new value soon, before `code` reads it, jumps or returns.
fn replaced(local: usize, code: &[Instr]) -> bool {
    for instr in code.iter().take(AHEAD) {
        match instr {
            Instr::Store(i) if *i == local => return true,
            Instr::Load(i) if *i == local => return false,
            Instr::Jmp(_) | Instr::JmpF(_) | Instr::Ret => return false,
            _ => {}
        }
    }
    false
}

/// The step that begins at each instruction of `f`.
pub(crate) fn of(f: &Function, consts: &[Const]) -> Vec<Step> {
    let step = |at: usize, instr: Instr| {
        let code = f.code.get(at..).unwrap_or_default();
        if let Some(step) = numbers(code, consts) {
            return step;
        }
        match (
            instr,
            small(match instr {
                Instr::Load(i) => i,
                _ => 0,
            }),
        ) {
            (Instr::Load(i), Some(short)) if replaced(i, code.get(1..).unwrap_or_default()) => {
                Step::Last(short)
            }
            _ => Step::One(instr),
        }
    };
    f.code.iter().enumerate().map(|(at, instr)| step(at, *instr)).collect()
}

/// The number in `v`, if it is one and not secret.
#[inline(always)]
fn plain(v: &Option<Value>) -> Option<(i64, Label)> {
    match v {
        Some(Value { data: Data::Int(n), label }) if !label.secret() => Some((*n, *label)),
        _ => None,
    }
}

/// Puts a number in the place of `old`.
#[inline(always)]
fn set(old: &mut Option<Value>, n: i64, label: Label) {
    match old {
        Some(Value { data: Data::Int(m), label: l }) => (*m, *l) = (n, label),
        _ => *old = Some(Value::int(n, label)),
    }
}

/// Takes a short cut, and says what it cost. `None` if it does not lead there; then nothing changed.
#[inline(always)]
pub(crate) fn hurry(s: &mut Stack, f: &mut Frame, step: &Step, fuel: u64) -> Option<u64> {
    let (locals, operands) = (f.locals, f.operands);
    let place = |i: u32| Some(locals.saturating_add(i as usize)).filter(|at| *at < operands);
    let (x, y, what, len) = match step {
        Step::One(_) => return None,
        Step::Last(i) => {
            let v = s.0.get_mut(place(*i)?)?;
            if fuel == 0 || v.is_none() {
                return None;
            }
            let v = v.take();
            s.0.push(v);
            f.pc += 1;
            return Some(1);
        }
        Step::Numbers { x, y, what, len } => (x, y, what, *len),
    };
    if fuel < u64::from(len) {
        return None;
    }
    // Where the operands end that are left after this.
    let mut left = s.0.len();
    let mut read = |from: &From| match from {
        From::Const(n) => Some((i64::from(*n), Label::NONE)),
        From::Local(i) => plain(s.0.get(place(*i)?)?),
        From::Operand => {
            left = left.checked_sub(1).filter(|at| *at >= operands)?;
            plain(s.0.get(left)?)
        }
    };
    let (y, y_label) = read(y)?;
    let (x, x_label) = read(x)?;
    let label = x_label.join(y_label);
    let next = f.pc + len as usize;
    match what {
        What::Test { op, or } => {
            f.pc = if holds(*op, x, y) { next } else { *or as usize };
            s.cut(left);
        }
        What::Calculate { op, to } => {
            let n = calculate(*op, x, y).ok()?;
            match to {
                Some(to) => {
                    set(s.0.get_mut(place(*to)?)?, n, label);
                    s.cut(left);
                }
                None => match s.0.get_mut(left) {
                    Some(old) => {
                        set(old, n, label);
                        s.cut(left + 1);
                    }
                    None => s.0.push(Some(Value::int(n, label))),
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
