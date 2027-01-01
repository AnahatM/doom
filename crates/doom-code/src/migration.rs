//! Changes to the tables of a database that run once (SPEC.md section 14.12). They are data and no code: a
//! name, and the statements as they stand in the source.

use crate::{canonical, sha256_hex};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Migration {
    pub name: String,
    pub statements: Vec<String>,
}

/// Migrations that one program may have, and statements in one of them.
pub const MOST: usize = 1_000;
/// Longest name, in characters.
const LONGEST: usize = 100;

/// What the names of the runtime's own tables begin with. No program reads or changes such a table.
pub const RESERVED: &str = "_doom_";

/// Whether a table with this name belongs to the runtime.
pub fn names_reserved(table: &str) -> bool {
    table.get(..RESERVED.len()).is_some_and(|start| start.eq_ignore_ascii_case(RESERVED))
}

/// Whether the text of a statement that makes or renames a table could name one of the runtime. A name in SQL
/// has only one spelling, but for capital letters.
pub fn reserved(text: &str) -> bool {
    text.to_ascii_lowercase().contains(RESERVED)
}

/// Whether a migration can be called like this. The name stands in messages.
pub fn valid_name(name: &str) -> bool {
    let plain = |c: char| c.is_alphanumeric() || " ._-+,()&:/".contains(c);
    !name.trim().is_empty() && name.chars().count() <= LONGEST && name.chars().all(plain)
}

impl Migration {
    /// What tells whether the statements are still those that ran.
    pub fn digest(&self) -> String {
        sha256_hex(canonical(&json!(self.statements)).unwrap_or_default().as_bytes())
    }

    pub(crate) fn json(&self) -> Value {
        json!({ "name": self.name, "statements": self.statements })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_digests() {
        for good in ["1", "001 customers", "2026-12-30: add e-mail (again)", "\u{e9}t\u{e9}"] {
            assert!(valid_name(good), "{good}");
        }
        for bad in ["", " ", "a\nb", "a\u{1b}[2J", "a\"b", "a\u{202e}b", "a{b}", "\u{200b}"] {
            assert!(!valid_name(bad), "{bad:?}");
        }
        assert!(!valid_name(&"a".repeat(101)));
        let of = |all: &[&str]| {
            Migration { name: "a".into(), statements: all.iter().map(|s| s.to_string()).collect() }.digest()
        };
        assert_eq!(of(&["a", "b"]), of(&["a", "b"]));
        assert!(
            of(&["a", "b"]) != of(&["ab"]) && of(&["a", "b"]) != of(&["b", "a"]) && of(&["a"]) != of(&["a "])
        );
        assert!(reserved("ALTER TABLE t RENAME TO \"_DOOM_migrations\"") && !reserved("doom_t"));
        assert!(
            names_reserved("_Doom_x") && !names_reserved("a_doom_x") && !names_reserved("\u{e9}\u{e9}\u{e9}")
        );
    }
}
