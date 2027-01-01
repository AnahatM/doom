//! The runtime (SPEC.md sections 5, 7 and 8). Part of the trusted base.
//!
//! It runs only programs that passed the judge, and re-checks every guarantee that matters at a
//! sink with the labels the values carry: the compiler is not trusted.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod account_pages;
mod accounts;
mod builtins;
mod connected;
mod contract;
mod db;
mod doom;
mod files;
mod given;
mod guess;
mod hands;
mod http;
mod jobs;
mod joined;
mod joints;
mod json;
mod letter;
mod library;
mod live;
mod login;
mod machine;
mod mail;
mod mcp;
mod migrations;
mod multipart;
mod number;
mod numbers;
mod operations;
mod page;
mod password;
mod post;
mod private;
mod process;
mod proxy;
mod qr;
mod queue;
mod records;
mod rehearsal;
mod request;
mod room;
mod serve;
mod sessions;
mod sha1;
mod shared;
mod smtp;
mod steps;
mod text;
mod tolerant;
mod tools;
mod totp;
mod trace;
mod upload;
mod upload_kinds;
mod value;
mod wire;

pub use db::{backup, migrated, status};
pub use doom::Doom;
pub use machine::{run, Config, Outcome};
pub use migrations::{done, Ran};
pub use operations::{CutOff, Operator, Private};
pub use post::Roots;
pub use proxy::Proxies;
pub use records::LogFormat;
pub use rehearsal::{holds_rows, Asked, Column, Seen, Tables, Wrong};
pub use serve::{Site, WORKERS};
pub use sessions::{full_path, SessionFile};
pub use trace::Trace;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod fuzz;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests;
