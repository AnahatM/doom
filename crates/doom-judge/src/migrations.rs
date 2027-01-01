//! Reads the changes to the tables of the database that a program brings (SPEC.md section 14.12).

use crate::body::only_keys;
use crate::{refuse, Refusal, Res};
use doom_code::migration::{valid_name, Migration, MOST};
use doom_code::{limits, Cap, Manifest};
use serde_json::Value;
use std::collections::HashSet;

/// `manifest` is that of the module that runs, which makes the changes.
pub(crate) fn read(found: &Value, manifest: Option<&Manifest>) -> Res<Vec<Migration>> {
    let malformed = || Refusal { code: "J001", msg: "malformed migration".into() };
    if !manifest.is_some_and(|m| m.contains_key(&Cap::Db)) {
        return refuse("J006", "migrations without the capability 'db' in the module that runs");
    }
    let some = |v: &Value| v.as_array().filter(|all| (1..=MOST).contains(&all.len())).cloned();
    let mut names = HashSet::new();
    let mut all = Vec::new();
    for m in some(found).ok_or_else(malformed)? {
        let m = m.as_object().ok_or_else(malformed)?;
        only_keys(m, &["name", "statements"])?;
        let name = m.get("name").and_then(Value::as_str).filter(|n| valid_name(n)).ok_or_else(malformed)?;
        if !names.insert(name.to_string()) {
            return refuse("J001", "two migrations have the same name");
        }
        let text = |s: &Value| s.as_str().filter(|s| s.chars().count() <= limits::TEXT).map(String::from);
        let statements = m.get("statements").and_then(some).ok_or_else(malformed)?;
        let statements = statements.iter().map(text).collect::<Option<_>>().ok_or_else(malformed)?;
        all.push(Migration { name: name.into(), statements });
    }
    Ok(all)
}
