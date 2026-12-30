//! What the compiler and the trusted base agree on: capabilities and built-ins, bytecode, the
//! sealed container, and the code generator that produces them (SPEC.md sections 7 and 9.1 to 9.3).
//!
//! This crate knows nothing about source text. The compiler hands it the small checked form in
//! [`ir`], so the judge and the runtime never link the parser or the checker.
#![forbid(unsafe_code)]

mod builtin;
mod canonical;
mod codegen;
mod container;
pub mod flaws;
mod grant;
pub mod html;
pub mod id;
mod instr;
pub mod ir;
pub mod origin;
mod pattern;
mod program;
pub mod route;
pub mod served;
pub mod shape;
pub mod sql;
pub mod url;

pub use builtin::{Builtin, Cap};
pub use canonical::canonical;
pub use codegen::generate;
pub use container::{
    body_of, hex, key_id, mac_hex, seal_artifact, seal_hex, seal_signed, sha256_hex, unhex, ED25519, MAGIC,
    VERSION, VERSION_B, VERSION_CONTRACT, VERSION_FILES, VERSION_ID, VERSION_LIBRARY, VERSION_MODULES,
    VERSION_OUTSIDE, VERSION_SECRET, VERSION_TEXT,
};
pub use grant::{covered, literal_path_covered, narrowed, unusable, valid_root, Place};
pub use instr::{Arith, Cmp, Instr};
pub use pattern::Pattern;
pub use program::{Const, Function, Manifest, Module, Program};

/// Limits of SPEC.md section 7. Changing one changes the language.
pub mod limits {
    pub const TEXT: usize = 1_000_000;
    pub const LIST: usize = 100_000;
    /// Bytes of a file that `file` sends.
    pub const FILE: usize = 16 * 1024 * 1024;
    pub const STACK: usize = 1_024;
    pub const LOCALS: usize = 4_096;
    pub const DEPTH: usize = 200;
    pub const FUEL: u64 = 2_000_000;
    /// Lists nested inside lists.
    pub const NESTING: u32 = 200;
    /// Live bytes one run may hold in strings, lists and audit events.
    pub const HEAP: usize = 512 * 1024 * 1024;
}
