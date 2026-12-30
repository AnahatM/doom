//! Instructions (SPEC.md section 7).

use crate::Builtin;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arith {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// One instruction with its operands resolved: jump targets, locals, constants and functions are
/// indexes. The judge is the only code that builds these from an artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Instr {
    Const(usize),
    Load(usize),
    Store(usize),
    Pop,
    Arith(Arith),
    Cmp(Cmp),
    Not,
    Neg,
    Jmp(usize),
    JmpF(usize),
    Call { func: usize, argc: usize },
    CallB(Builtin),
    Ret,
    MkList(usize),
    Index,
    Concat(usize),
}

impl Instr {
    pub fn op(self) -> &'static str {
        match self {
            Instr::Const(_) => "CONST",
            Instr::Load(_) => "LOAD",
            Instr::Store(_) => "STORE",
            Instr::Pop => "POP",
            Instr::Arith(Arith::Add) => "ADD",
            Instr::Arith(Arith::Sub) => "SUB",
            Instr::Arith(Arith::Mul) => "MUL",
            Instr::Arith(Arith::Div) => "DIV",
            Instr::Arith(Arith::Mod) => "MOD",
            Instr::Cmp(Cmp::Eq) => "EQ",
            Instr::Cmp(Cmp::Ne) => "NE",
            Instr::Cmp(Cmp::Lt) => "LT",
            Instr::Cmp(Cmp::Le) => "LE",
            Instr::Cmp(Cmp::Gt) => "GT",
            Instr::Cmp(Cmp::Ge) => "GE",
            Instr::Not => "NOT",
            Instr::Neg => "NEG",
            Instr::Jmp(_) => "JMP",
            Instr::JmpF(_) => "JMPF",
            Instr::Call { .. } => "CALL",
            Instr::CallB(_) => "CALLB",
            Instr::Ret => "RET",
            Instr::MkList(_) => "MKLIST",
            Instr::Index => "INDEX",
            Instr::Concat(_) => "CONCAT",
        }
    }

    /// How many operands the instruction takes off the stack.
    pub fn pops(self) -> usize {
        match self {
            Instr::Const(_) | Instr::Load(_) | Instr::Jmp(_) => 0,
            Instr::Store(_) | Instr::Pop | Instr::Not | Instr::Neg | Instr::JmpF(_) | Instr::Ret => 1,
            Instr::Arith(_) | Instr::Cmp(_) | Instr::Index => 2,
            Instr::Call { argc, .. } => argc,
            Instr::CallB(b) => b.runtime_arity(),
            Instr::MkList(n) | Instr::Concat(n) => n,
        }
    }

    /// How many results it leaves on the stack: 0 or 1.
    pub fn pushes(self) -> usize {
        match self {
            Instr::Store(_) | Instr::Pop | Instr::Jmp(_) | Instr::JmpF(_) | Instr::Ret => 0,
            _ => 1,
        }
    }
}
