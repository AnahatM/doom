//! Stack-height dataflow: check 8 of SPEC.md section 9.4.

use crate::{Refusal, Res};
use doom_code::{limits, Instr};

/// `name` is for messages only.
pub(crate) fn check(name: &str, code: &[Instr]) -> Res<()> {
    let bad = |pc: usize, what: &str| Err(Refusal { code: "J005", msg: format!("{name:?} at {pc}: {what}") });
    // Height before each instruction, once known.
    let mut heights: Vec<Option<usize>> = vec![None; code.len()];
    let mut work = vec![(0usize, 0usize)];
    while let Some((pc, height)) = work.pop() {
        let (Some(slot), Some(instr)) = (heights.get_mut(pc), code.get(pc).copied()) else {
            return bad(pc, "execution can fall off the end");
        };
        match *slot {
            Some(known) if known == height => continue,
            Some(_) => return bad(pc, "inconsistent stack height"),
            None => *slot = Some(height),
        }
        let Some(rest) = height.checked_sub(instr.pops()) else {
            return bad(pc, "stack underflow");
        };
        let after = rest + instr.pushes();
        if after > limits::STACK {
            return bad(pc, "stack too deep");
        }
        match instr {
            Instr::Ret if height != 1 => return bad(pc, "unbalanced stack at return"),
            Instr::Ret => {}
            Instr::Jmp(to) => work.push((to, after)),
            Instr::JmpF(to) => work.extend([(to, after), (pc + 1, after)]),
            _ => work.push((pc + 1, after)),
        }
    }
    Ok(())
}
