//! Why a build was refused, as a line for people or as JSON for programs.

use crate::explain;
use crate::repairs::Edit;
use crate::shown::Shown;
use doom_code::flaws::holds_key;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub(crate) struct Finding {
    /// The file and line, unless it is about the command and not about a source file.
    at: Option<(PathBuf, u32)>,
    code: Option<String>,
    msg: String,
    /// The repair, if there is one right answer and it was looked for.
    pub edits: Vec<Edit>,
}

impl Finding {
    pub fn new(file: &Path, line: u32, code: &str, msg: &str) -> Finding {
        // Messages quote names, and somebody may have made a name of a key.
        let msg = if holds_key(msg) { "the name here has the form of a key or password" } else { msg };
        Finding { at: Some((file.into(), line)), code: Some(code.into()), msg: msg.into(), edits: Vec::new() }
    }

    /// Something that is wrong with the command, or with the files it needs.
    pub fn error(msg: impl Into<String>) -> Finding {
        Finding { at: None, code: None, msg: msg.into(), edits: Vec::new() }
    }

    /// Something that only the server can see, so that no line is known.
    pub fn on_server(code: &str, msg: impl Into<String>) -> Finding {
        Finding { code: Some(code.into()), ..Finding::error(msg) }
    }

    fn json(&self) -> Value {
        let mut out = json!({ "message": self.msg });
        if let Some((file, line)) = &self.at {
            out["file"] = json!(file.shown());
            out["line"] = json!(line);
        }
        if let Some(code) = &self.code {
            out["code"] = json!(code);
        }
        if let Some(entry) = self.rule() {
            out["title"] = json!(entry.title);
            out["fix"] = json!(entry.fix);
        }
        if !self.edits.is_empty() {
            out["edits"] = self.edits.iter().map(Edit::json).collect();
        }
        out
    }

    pub fn place(&self) -> Option<(&Path, u32)> {
        self.at.as_ref().map(|(file, line)| (file.as_path(), *line))
    }

    pub fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }

    pub fn msg(&self) -> &str {
        &self.msg
    }

    pub fn rule(&self) -> Option<&'static explain::Entry> {
        explain::find(self.code.as_ref()?)
    }
}

impl Finding {
    /// The line for something that did not stop the build.
    pub fn warning(&self) -> String {
        self.to_string().replacen("error[", "warning[", 1)
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if let Some((file, line)) = &self.at {
            write!(f, "{}:{line}: ", file.shown())?;
        }
        match &self.code {
            Some(code) => write!(f, "error[{code}]: {}", self.msg),
            None => write!(f, "error: {}", self.msg),
        }
    }
}

/// A control that the compiler added, or something else to know about a line.
pub(crate) struct Hardened {
    pub file: PathBuf,
    pub line: u32,
    pub msg: String,
    /// The dependency that the module belongs to.
    pub dependency: Option<String>,
}

/// What `doom build` did, or `doom check` would let it do.
pub(crate) struct Built {
    /// The file that was written, and who signed it.
    pub artifact: Option<(PathBuf, String)>,
    pub capabilities: String,
    pub hardened: Vec<Hardened>,
    /// Statements that do not fit the tables, if this did not stop the build.
    pub unfit: Vec<Finding>,
    /// What could go wrong with the database.
    pub remarks: Vec<Hardened>,
    /// How many contracts are proved, and how many are checked at run time.
    pub contracts: Option<(usize, usize)>,
}

impl Built {
    /// How many places were hardened in each dependency. Nobody changes its code here, so the number is enough.
    pub fn elsewhere(&self) -> BTreeMap<&str, usize> {
        let mut count = BTreeMap::new();
        self.hardened.iter().filter_map(|h| h.dependency.as_deref()).for_each(|name| {
            *count.entry(name).or_default() += 1;
        });
        count
    }
}

/// The one document that `doom build --json` and `doom check --json` print.
pub(crate) fn document(done: &Result<Built, Vec<Finding>>) -> Value {
    let hardened = |h: &Hardened| json!({ "file": h.file.shown(), "line": h.line, "message": h.msg });
    match done {
        Ok(b) => {
            let mut out = json!({
                "ok": true,
                "capabilities": b.capabilities,
                "hardened": b.hardened.iter().filter(|h| h.dependency.is_none()).map(hardened).collect::<Vec<_>>(),
                "findings": [],
            });
            let elsewhere = b.elsewhere();
            if !elsewhere.is_empty() {
                out["hardened_in_dependencies"] = json!(elsewhere);
            }
            if !b.unfit.is_empty() {
                out["warnings"] = b.unfit.iter().map(Finding::json).collect();
            }
            if !b.remarks.is_empty() {
                out["notes"] = b.remarks.iter().map(hardened).collect();
            }
            if let Some((proved, checked)) = b.contracts {
                out["contracts"] = json!({ "proved": proved, "checked": checked });
            }
            if let Some((artifact, signed)) = &b.artifact {
                out["artifact"] = json!(artifact.shown());
                out["signed"] = json!(signed);
            }
            out
        }
        Err(found) => refusal(found),
    }
}

/// The same for something that the judge or a server refused.
pub(crate) fn refused(code: &str, msg: &str) -> Value {
    refusal(&[Finding::on_server(code, msg)])
}

/// The document of everything that was not built.
pub(crate) fn refusal(found: &[Finding]) -> Value {
    // Each rule once, however often it was broken.
    let codes = found.iter().filter_map(Finding::rule);
    // The example of a syntax error is about routes, and would only mislead about anything else.
    let about_routes = found.iter().any(|f| f.msg.contains("route"));
    let shown = |e: &explain::Entry| {
        let mut rule = e.json();
        if let Some(rule) = rule.as_object_mut().filter(|_| e.code == "B001" && !about_routes) {
            rule.remove("example");
        }
        rule
    };
    json!({
        "ok": false,
        "findings": found.iter().map(Finding::json).collect::<Vec<_>>(),
        "rules": codes.map(|e| (e.code.to_string(), shown(e))).collect::<Value>(),
    })
}
