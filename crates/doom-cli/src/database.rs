//! `doom db` (SPEC.md section 2.15): which migrations ran on a database, and a copy of it.

use crate::shown::Shown;
use crate::{
    deployfile, doomfile, keys, package, ruled, say, tell, tell_document, temporary, Extent, REFUSED,
};
use doom_code::calendar;
use doom_code::migration::{valid_name, Migration};
use serde_json::json;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The database that is meant: the one that is named, or that of the Deployfile here.
fn meant(named: Option<PathBuf>) -> Result<PathBuf, String> {
    let at = |p: doomfile::Problem| format!("{}:{}: {}", deployfile::NAME, p.line, p.msg);
    let server = deployfile::here().map_err(at)?;
    let path = match (named, server) {
        (Some(_), Some(_)) => return Err("the Deployfile here names the database, so leave out --db".into()),
        (Some(path), None) => path,
        (None, Some(server)) => server.database.ok_or("the Deployfile here names no database")?,
        (None, None) => return Err("name the database with --db FILE".into()),
    };
    // Opening it would make a new one.
    if path.is_file() {
        Ok(path)
    } else {
        Err(format!("there is no database {}", path.shown()))
    }
}

/// The migrations of the package here, if there is one.
fn own() -> Result<Option<Vec<Migration>>, String> {
    let shown =
        |found: Vec<crate::Finding>| found.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n");
    let Some(rules) = ruled(&[], None).map_err(shown)? else { return Ok(None) };
    let package = package::load(&rules.entry, Some(&rules), package::Sources::Disk).map_err(shown)?;
    let sealed = crate::compile(&package, Some(&rules), Extent::Whole(None), None, &[]).map_err(shown)?;
    Ok(Some(sealed.judged.program().migrations.clone()))
}

/// What ran, what waits, and whether the program here could start. The last one says that it could not.
fn status(database: Option<PathBuf>, as_json: bool) -> Result<bool, String> {
    let path = meant(database)?;
    let ran = doom_vm::status(&path).map_err(|e| format!("cannot read {}: {e}", path.shown()))?;
    let own = own()?;
    let wanted = own.unwrap_or_default();
    let stops = if wanted.is_empty() { None } else { doom_vm::done(&ran, &wanted).err() };
    let stops = stops.map(|(d, about)| format!("{}: {about}", d.msg));
    let waiting: Vec<&str> =
        wanted.iter().map(|m| m.name.as_str()).filter(|n| !ran.iter().any(|r| r.name == *n)).collect();
    // The file could come from anybody.
    let name = |r: &doom_vm::Ran| if valid_name(&r.name) { r.name.clone() } else { "(a broken name)".into() };
    if as_json {
        let one = |r: &doom_vm::Ran| json!({ "name": name(r), "time": r.time });
        let ran: Vec<_> = ran.iter().map(one).collect();
        let document = json!({ "ok": stops.is_none(), "ran": ran, "waiting": waiting, "message": stops });
        tell_document(document);
        return Ok(stops.is_none());
    }
    for r in &ran {
        let time = calendar::text(r.time).unwrap_or_default();
        tell(format_args!("ran      {time}  {}", name(r)));
    }
    waiting.iter().for_each(|n| tell(format_args!("waiting  {n}")));
    if ran.is_empty() && waiting.is_empty() {
        tell("no migration ran on this database");
    }
    if let Some(why) = &stops {
        say(format_args!("the program here would be stopped with R046: {why}"));
    }
    Ok(stops.is_none())
}

/// Writes a copy that only this user can read, and never over something that is there.
fn backup(to: &Path, database: Option<PathBuf>) -> Result<(), String> {
    let from = meant(database)?;
    let failed = |e: String| format!("cannot write {}: {e}", to.shown());
    if to.symlink_metadata().is_ok() {
        return Err(failed("something is there already".into()));
    }
    // It gets its name when it is complete, so that half of a copy never looks like one.
    let part = to.with_file_name(temporary("doom-copy").map_err(|e| failed(e.to_string()))?);
    let copy = || {
        drop(keys::create_private(&part).map_err(|e| e.to_string())?);
        doom_vm::backup(&from, &part)?;
        // A link to it fails if somebody was faster, and a new name would not.
        match std::fs::hard_link(&part, to) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Err("something is there already".to_string()),
            Err(_) => std::fs::rename(&part, to).map_err(|e| e.to_string()),
            Ok(()) => Ok(()),
        }
    };
    let done = copy().map_err(failed);
    let _ = std::fs::remove_file(&part);
    done
}

pub(crate) fn run(command: Command) -> u8 {
    let done = match command {
        Command::Status { db, json } => status(db, json),
        Command::Backup { file, db } => {
            backup(&file, db).map(|()| tell(format_args!("copied to {}", file.shown()))).map(|()| true)
        }
    };
    match done {
        Ok(true) => 0,
        Ok(false) => REFUSED,
        Err(why) => {
            say(format_args!("error: {why}"));
            REFUSED
        }
    }
}

#[derive(clap::Subcommand)]
pub(crate) enum Command {
    /// List the migrations that ran on a database, and those of the package here that did not
    Status {
        /// The database [default: that of the Deployfile here]
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the result as one JSON document
        #[arg(long)]
        json: bool,
    },
    /// Write a copy of a database, also while a server uses it
    Backup {
        /// The new file
        file: PathBuf,
        /// The database [default: that of the Deployfile here]
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
    },
}
