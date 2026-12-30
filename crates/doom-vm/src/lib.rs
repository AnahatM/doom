//! The runtime (SPEC.md sections 5, 7 and 8). Part of the trusted base.
//!
//! It runs only programs that passed the judge, and re-checks every guarantee that matters at a
//! sink with the labels the values carry: the compiler is not trusted.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod builtins;
mod contract;
mod db;
mod doom;
mod files;
mod http;
mod json;
mod login;
mod machine;
mod password;
mod process;
mod rehearsal;
mod request;
mod serve;
mod steps;
mod text;
mod tolerant;
mod value;
mod wire;

pub use doom::Doom;
pub use machine::{run, Config, Outcome};
pub use rehearsal::{rehearse, Rehearsed, Tried};
pub use serve::Site;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod fuzz;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests;
