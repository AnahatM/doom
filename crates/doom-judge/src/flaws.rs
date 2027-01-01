//! Known security flaws that show in compiled code (SPEC.md section 6.5). The compiler refuses the
//! same ones; checking again covers artifacts that another compiler made.

use crate::{refuse, Res};
use doom_code::flaws::{holds_key, runner, Runner};
use doom_code::route::Access;
use doom_code::{Cap, Instr, Program};
use serde_json::{Map, Value};
use std::collections::BTreeSet;

/// Whether a key stands anywhere: in a constant, a name, a route, a permission or the compiler's remarks.
fn holds(o: &Map<String, Value>) -> bool {
    o.iter().any(|(k, v)| holds_key(k) || leaks(v))
}

fn leaks(v: &Value) -> bool {
    match v {
        Value::String(s) => holds_key(s),
        Value::Array(a) => a.iter().any(leaks),
        Value::Object(o) => holds(o),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

/// `body` is what `program` was read from.
pub(crate) fn check(body: &Map<String, Value>, program: &Program) -> Res<()> {
    if holds(body) {
        return refuse("J009", "the program contains a text that has the form of a key or password");
    }
    let mut used: BTreeSet<(usize, Cap)> = BTreeSet::new();
    for f in &program.functions {
        for i in &f.code {
            if let Instr::CallB(b) = i {
                used.extend(Cap::ALL.iter().filter(|c| b.uses(**c)).map(|c| (f.module, *c)));
            }
        }
    }
    if !program.routes.is_empty() || program.toolbox.is_some() {
        used.insert((program.entry, Cap::HttpServe));
    }
    if !program.migrations.is_empty() {
        used.insert((program.entry, Cap::Db));
    }
    if let Some(accounts) = program.login.as_ref().and_then(|l| l.keeper.accounts()) {
        used.insert((program.entry, Cap::Db));
        if accounts.mail.is_some() {
            used.insert((program.entry, Cap::Mail));
        }
    }
    if program.login.is_some() && !program.routes.iter().any(|r| r.access == Access::Login) {
        return refuse("J009", "the log-in protects nothing");
    }
    for (at, module) in program.modules.iter().enumerate() {
        for (cap, params) in &module.manifest {
            if *cap == Cap::Exec && params.iter().any(|p| runner(p) == Some(Runner::Shell)) {
                return refuse("J009", format!("module {:?} may start a command shell", module.name));
            }
            if !used.contains(&(at, *cap)) {
                return refuse(
                    "J009",
                    format!("module {:?} declares '{}' and never uses it", module.name, cap.name()),
                );
            }
        }
    }
    Ok(())
}
