//! Why a run was stopped.

/// A runtime stop. The message is always fixed text, never a runtime value, so that a doom cannot
/// carry a secret or untrusted text to the terminal or the audit log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Doom {
    pub code: &'static str,
    pub msg: &'static str,
}

pub(crate) type Res<T> = Result<T, Doom>;

pub(crate) const fn doom(code: &'static str, msg: &'static str) -> Doom {
    Doom { code, msg }
}

pub(crate) const OVERFLOW: Doom = doom("R001", "integer overflow");
pub(crate) const FUEL: Doom = doom("R010", "instruction budget exhausted");
pub(crate) const TEXT_LIMIT: Doom = doom("R012", "string size limit exceeded");
pub(crate) const LIST_LIMIT: Doom = doom("R012", "list size limit exceeded");
pub(crate) const HEAP_LIMIT: Doom = doom("R012", "memory limit exceeded");
/// Something the judge should have made impossible.
pub(crate) const FAULT: Doom = doom("R099", "internal fault");
