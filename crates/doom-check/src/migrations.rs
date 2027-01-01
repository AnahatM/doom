//! The migrations of a program (SPEC.md section 14.12): statements for the database that run once, before
//! `main`. They hold no code, so that nothing but their text decides what they do.

use crate::scope::Scope;
use crate::statement::Statement;
use crate::Report;
use doom_code::migration::{valid_name, Migration, MOST};
use doom_code::sql::numbers_records;
use doom_code::{Builtin, Cap, Manifest};
use doom_syntax::{ExprKind, Stmt, StmtKind, StrLit};
use std::collections::HashMap;

/// The text of a statement in a migration.
fn literal(s: &Stmt) -> Result<&StrLit, &'static str> {
    const ONLY: &str = "a migration holds only db.exec(\"...\"), so that it does the same on every computer";
    let StmtKind::Expr(e) = &s.kind else { return Err(ONLY) };
    match &e.kind {
        ExprKind::Call(name, args) if name == Builtin::DbExec.name() => match args.as_slice() {
            [arg] => match &arg.kind {
                ExprKind::Str(t) if t.holes.is_empty() => Ok(t),
                _ => Err("a statement in a migration is one literal text without holes; write the value into the SQL"),
            },
            _ => Err(ONLY),
        },
        _ => Err(ONLY),
    }
}

/// What the program changes, and each statement with its place.
pub(crate) fn resolve(
    scope: &Scope,
    manifests: &[Manifest],
    report: &mut Report,
) -> (Vec<Migration>, Vec<Statement>) {
    let (mut all, mut statements) = (Vec::new(), Vec::new());
    let mut lines: HashMap<&str, u32> = HashMap::new();
    for (at, module) in scope.modules.iter().enumerate() {
        report.module = at;
        for m in &module.migrations {
            if at != 0 {
                let msg = "migrations stand in the module that is run, so that one file shows every change to the tables, in order";
                report.error(m.line, "B001", msg);
                continue;
            }
            if !manifests.first().is_some_and(|m| m.contains_key(&Cap::Db)) {
                let msg = "a migration needs capability 'db', which this module does not declare";
                report.error(m.line, "B010", msg);
            }
            if !valid_name(&m.name) {
                let msg = "the name of a migration is a short text such as \"001 customers\", with letters, digits, blanks and . _ - + , ( ) & : /";
                report.error(m.line, "B001", msg);
            }
            if let Some(line) = lines.insert(&m.name, m.line) {
                let msg = format!("the migration in line {line} has the same name, and each runs only once");
                report.error(m.line, "B005", msg);
            }
            if !(1..=MOST).contains(&m.body.len()) || all.len() == MOST {
                let msg =
                    format!("a program has at most {MOST} migrations, and each holds 1 to {MOST} statements");
                report.error(m.line, "B001", msg);
                continue;
            }
            let mut texts = Vec::new();
            for s in &m.body {
                let t = match literal(s) {
                    Ok(t) => t,
                    Err(why) => {
                        report.error(s.line, "B020", why);
                        continue;
                    }
                };
                let sql = t.plain().unwrap_or_default().to_string();
                if let Some(column) = numbers_records(&sql) {
                    let read =
                        |parts: &[&str]| numbers_records(parts.concat().trim_end().trim_end_matches(','));
                    report.numbered(t.line_of(&column, read), &column);
                }
                texts.push(sql.clone());
                let name = format!("migrate \"{}\"", m.name);
                statements.push(Statement {
                    module: at,
                    function: name,
                    sql,
                    text: t.clone(),
                    reads: false,
                    fields: None,
                    migration: Some(all.len()),
                });
            }
            all.push(Migration { name: m.name.clone(), statements: texts });
        }
    }
    report.module = 0;
    (all, statements)
}
