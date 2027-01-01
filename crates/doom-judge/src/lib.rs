//! The judge: decides whether an artifact may run (SPEC.md section 9.4). Part of the trusted base.
//!
//! It trusts nothing in the file. The only way to obtain a [`Judged`] program, which is all the
//! runtime accepts, is to pass every check here.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod body;
mod flaws;
mod json;
mod login;
mod migrations;
mod signature;
mod stack;
mod tools;

use doom_code::lines::Lines;
use doom_code::{canonical, seal_hex, Program};
pub use json::parse;
use serde_json::Value;
pub use signature::{PublicKey, Signer, Trust};

/// Largest artifact the judge reads, in bytes.
pub const MAX_ARTIFACT: usize = 64 * 1024 * 1024;

/// Why an artifact was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub code: &'static str,
    pub msg: String,
}

type Res<T> = Result<T, Refusal>;

fn refuse<T>(code: &'static str, msg: impl Into<String>) -> Res<T> {
    Err(Refusal { code, msg: msg.into() })
}

/// A program that passed the judge.
#[derive(Debug)]
pub struct Judged {
    program: Program,
    verdict: Value,
    signer: Option<Signer>,
}

impl Judged {
    pub fn program(&self) -> &Program {
        &self.program
    }

    /// What the compiler recorded. Informative only: nothing here was verified.
    pub fn verdict(&self) -> &Value {
        &self.verdict
    }

    /// Whose signature was verified. `None` if none was checked.
    pub fn signer(&self) -> Option<&Signer> {
        self.signer.as_ref()
    }
}

/// Runs every check in order and stops at the first failure.
pub fn judge(file: &[u8], trust: Trust) -> Res<Judged> {
    if file.len() > MAX_ARTIFACT {
        return refuse("J001", "artifact is too large");
    }
    let Some(Value::Object(mut artifact)) = json::parse(file) else {
        return refuse("J001", "not a Doom artifact");
    };
    let Some(body @ Value::Object(_)) = artifact.remove("body") else {
        return refuse("J001", "artifact has no body");
    };
    let Some(text) = canonical(&body) else {
        return refuse("J001", "body has no canonical form");
    };
    if artifact.get("seal").and_then(Value::as_str) != Some(seal_hex(&text).as_str()) {
        return refuse("J002", "seal mismatch: the artifact was modified after it was built");
    }
    let signer = signature::check(&artifact, &text, trust)?;
    let Value::Object(mut body) = body else {
        return refuse("J001", "artifact has no body");
    };
    let mut program = body::decode(&body)?;
    for f in &program.functions {
        stack::check(&program.shown(f), &f.code)?;
    }
    flaws::check(&body, &program)?;
    let mut verdict = body.remove("verdict").unwrap_or(Value::Null);
    if let Some(lines) = verdict.as_object_mut().and_then(|v| v.remove("lines")) {
        let known = Lines::read(&lines, program.modules.len(), program.functions.len());
        program.lines =
            known.ok_or(Refusal { code: "J001", msg: "the table of lines is malformed".into() })?;
    }
    Ok(Judged { program, verdict, signer })
}

/// Checks the Ed25519 `signatures` of anything that is no artifact. One of the keys must have signed the text.
pub fn signed(signatures: Option<&Value>, text: &str, keys: &[PublicKey]) -> Res<Signer> {
    match signatures {
        Some(found) => signature::public_key(found, text, keys),
        None => refuse("J003", "there is no signature"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests;
