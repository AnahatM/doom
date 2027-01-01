//! What the compiler and the trusted base agree on: capabilities and built-ins, bytecode, the
//! sealed container, and the code generator that produces them (SPEC.md sections 7 and 9.1 to 9.3).
//!
//! This crate knows nothing about source text. The compiler hands it the small checked form in
//! [`ir`], so the judge and the runtime never link the parser or the checker.
#![forbid(unsafe_code)]

pub mod accounts;
mod builtin;
pub mod calendar;
mod canonical;
mod codegen;
mod composed;
mod container;
pub mod described;
pub mod flaws;
mod grant;
pub mod html;
pub mod id;
mod instr;
pub mod ir;
pub mod job;
pub mod label;
pub mod lines;
pub mod mail;
pub mod migration;
mod name;
pub mod origin;
mod pattern;
mod program;
pub mod route;
mod script;
pub mod served;
pub mod shape;
mod shown;
mod signs;
pub mod sql;
pub mod status;
pub mod tool;
pub mod url;

pub use builtin::{Builtin, Cap};
pub use canonical::canonical;
pub use codegen::generate;
pub use container::{
    body_of, hex, key_id, mac_hex, seal_artifact, seal_hex, seal_signed, sha256_hex, unhex, ED25519, MAGIC,
    VERSION, VERSION_ACCOUNTS, VERSION_B, VERSION_CONNECTED, VERSION_CONTRACT, VERSION_DATA, VERSION_FILES,
    VERSION_ID, VERSION_LIBRARY, VERSION_LIBRARY_2, VERSION_LIVE, VERSION_MODULES, VERSION_OUTSIDE,
    VERSION_SECRET, VERSION_SERVER, VERSION_TEXT,
};
pub use grant::{covered, literal_path_covered, narrowed, unusable, valid_root, Place};
pub use instr::{Arith, Cmp, Instr};
pub use name::Name;
pub use pattern::Pattern;
pub use program::{Const, Function, Manifest, Module, Program};
pub use shown::{hidden, hides_something, moves, on_one_line, visible, visible_lines};

/// Limits of SPEC.md section 7. Changing one changes the language.
pub mod limits {
    pub const TEXT: usize = 1_000_000;
    pub const LIST: usize = 100_000;
    /// Bytes of a file that `file` sends.
    pub const FILE: usize = 16 * 1024 * 1024;
    /// Bytes of a request with files.
    pub const UPLOAD: usize = 16 * 1024 * 1024;
    /// Bytes of a file that `fs.append` makes longer and `fs.lines` reads.
    pub const LOG: u64 = 1024 * 1024 * 1024;
    /// Lines that `fs.lines` gives at once.
    pub const LINES: usize = 10_000;
    pub const STACK: usize = 1_024;
    pub const LOCALS: usize = 4_096;
    pub const DEPTH: usize = 200;
    pub const FUEL: u64 = 2_000_000;
    /// For each migration, because a table can have many rows.
    pub const MIGRATION_FUEL: u64 = 50_000_000;
    /// Lists nested inside lists.
    pub const NESTING: u32 = 200;
    /// Live bytes one run may hold in strings, lists and audit events.
    pub const HEAP: usize = 512 * 1024 * 1024;
}
