//! Why a build was refused, as a line for people or as JSON for programs.

use crate::explain;
use doom_code::flaws::holds_key;
use serde_json::{json, Value};
use std::fmt;
use std::path::{Path, PathBuf};

pub(crate) struct Finding {
    /// The file and line, unless it is about the command and not about a source file.
    at: Option<(PathBuf, u32)>,
    code: Option<String>,
    msg: String,
}

impl Finding {
    pub fn new(file: &Path, line: u32, code: &str, msg: &str) -> Finding {
        // Messages quote names, and somebody may have made a name of a key.
        let msg = if holds_key(msg) { "the name here has the form of a key or password" } else { msg };
        Finding { at: Some((file.into(), line)), code: Some(code.into()), msg: msg.into() }
    }

    /// Something that is wrong with the command, or with the files it needs.
    pub fn error(msg: impl Into<String>) -> Finding {
        Finding { at: None, code: None, msg: msg.into() }
    }

    /// Something that only the server can see, so that no line is known.
    pub fn on_server(code: &str, msg: impl Into<String>) -> Finding {
        Finding { code: Some(code.into()), ..Finding::error(msg) }
    }

    fn json(&self) -> Value {
        let mut out = json!({ "message": self.msg });
        if let Some((file, line)) = &self.at {
            out["file"] = json!(file.to_string_lossy());
            out["line"] = json!(line);
        }
        if let Some(code) = &self.code {
            out["code"] = json!(code);
        }
        if let Some(entry) = self.rule() {
            out["title"] = json!(entry.title);
            out["fix"] = json!(entry.fix);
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

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if let Some((file, line)) = &self.at {
            write!(f, "{}:{line}: ", file.display())?;
        }
        match &self.code {
            Some(code) => write!(f, "error[{code}]: {}", self.msg),
            None => write!(f, "error: {}", self.msg),
        }
    }
}

/// A control that the compiler added.
pub(crate) struct Hardened {
    pub file: PathBuf,
    pub line: u32,
    pub msg: String,
}

/// What `doom build` did, or `doom check` would let it do.
pub(crate) struct Built {
    /// The file that was written, and who signed it.
    pub artifact: Option<(PathBuf, String)>,
    pub capabilities: String,
    pub hardened: Vec<Hardened>,
    /// How many contracts are proved, and how many are checked at run time.
    pub contracts: Option<(usize, usize)>,
}

/// The one document that `doom build --json` and `doom check --json` print.
pub(crate) fn document(done: &Result<Built, Vec<Finding>>) -> Value {
    let hardened =
        |h: &Hardened| json!({ "file": h.file.to_string_lossy(), "line": h.line, "message": h.msg });
    match done {
        Ok(b) => {
            let mut out = json!({
                "ok": true,
                "capabilities": b.capabilities,
                "hardened": b.hardened.iter().map(hardened).collect::<Vec<_>>(),
                "findings": [],
            });
            if let Some((proved, checked)) = b.contracts {
                out["contracts"] = json!({ "proved": proved, "checked": checked });
            }
            if let Some((artifact, signed)) = &b.artifact {
                out["artifact"] = json!(artifact.to_string_lossy());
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
    json!({
        "ok": false,
        "findings": found.iter().map(Finding::json).collect::<Vec<_>>(),
        "rules": codes.map(|e| (e.code.to_string(), e.json())).collect::<Value>(),
    })
}
