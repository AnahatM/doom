//! The tools: what each one is for, and what it does. A call runs in a process of its own, whose folder is the
//! one that the server was started for.

use super::guides;
use super::place::{self, Place};
use crate::doomfile::Doomfile;
use crate::finding::{self, Finding};
use crate::package::{Sources, Texts};
use crate::repairs::{Draft, Repaired};
use crate::{approval, attached, confined, examined, explain, fmt, prove, review, ruled, seen, testing};
use doom_code::visible_lines;
use serde_json::{json, Map, Value};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How many findings one answer has. More would only be read after the first ones are corrected.
const FINDINGS: usize = 100;
/// The name of a program that has no file.
const UNNAMED: &str = "source.doom";
const RUNS: u64 = 10_000;

/// The folder that the server may use, and what the client asks for.
pub(super) struct Asked<'a> {
    root: &'a Path,
    arguments: &'a Map<String, Value>,
}

pub(super) enum Answer {
    Data(Value),
    Text(String),
}

/// Why a tool did nothing. The model reads this and tries again.
pub(super) type Done = Result<Answer, String>;

pub(super) struct Tool {
    pub name: &'static str,
    title: &'static str,
    about: &'static str,
    arguments: &'static [Argument],
    work: fn(&Asked) -> Done,
    /// Whether it changes files of the client.
    changes: bool,
    /// Whether it writes files of its own while it works.
    pub writes_files: bool,
    pub time: Duration,
}

struct Argument {
    name: &'static str,
    kind: &'static str,
    about: &'static str,
}

const fn text(name: &'static str, about: &'static str) -> Argument {
    Argument { name, kind: "string", about }
}

const fn tool(
    name: &'static str,
    title: &'static str,
    about: &'static str,
    arguments: &'static [Argument],
    work: fn(&Asked) -> Done,
) -> Tool {
    let time = Duration::from_secs(30);
    Tool { name, title, about, arguments, work, changes: false, writes_files: false, time }
}

const PATH: Argument =
    text("path", "A folder with a Doomfile, or a .doom file. Default: the folder of the server");
const SOURCE: Argument = text("source", "The text of one module, instead of a path");

const TOOLS: [Tool; 8] = [
    tool(
        "check",
        "Check a Doom program",
        "Find everything that is wrong with a Doom program, all at once. Call it after every change. Each finding has \
         file, line, code, message and fix, and edits if there is one right repair; rules has a wrong and a right \
         program for each code.",
        &[PATH, SOURCE],
        check,
    ),
    Tool {
        changes: true,
        ..tool(
            "fix",
            "Repair a Doom program",
            "Make the repairs that have one right answer, and check again. It never adds a permission. Call it when \
             check shows edits; correct the other findings yourself.",
            &[
                PATH,
                Argument { name: "dry_run", kind: "boolean", about: "Change nothing, and show what would change" },
            ],
            fix,
        )
    },
    Tool {
        changes: true,
        ..tool(
            "format",
            "Format Doom source",
            "Give source the usual layout. With a path it changes the files; with source it returns the text.",
            &[
                PATH,
                SOURCE,
                Argument { name: "check", kind: "boolean", about: "Change nothing, and name the files that differ" },
            ],
            format,
        )
    },
    Tool {
        writes_files: true,
        time: Duration::from_secs(120),
        ..tool(
            "test",
            "Run the tests",
            "Run the tests in files named *_test.doom, and try every contract with generated values. Tests reach no \
             file, database, program or server outside, so this is safe for code that nobody has read. Call it when \
             check is ok.",
            &[
                PATH,
                Argument { name: "runs", kind: "integer", about: "How often a test with parameters runs; default 100" },
                Argument { name: "seed", kind: "integer", about: "Make the same values as the run with this number" },
                Argument { name: "trace", kind: "string", about: "Run only the test with this name, and show its calls, results, effects and conditions with their lines" },
            ],
            test,
        )
    },
    tool(
        "prove",
        "Prove contracts",
        "Say which contracts, calculations, divisions and indexes can never fail, and which are only checked while \
         the program runs. For each that is only checked: why, an example of values with which it goes wrong, and a \
         line to suggest that is enough for the proof. Call it after you write a contract. Change the code if the \
         example can happen; never weaken a contract.",
        &[PATH, SOURCE],
        prove,
    ),
    tool(
        "explain",
        "Explain an error code",
        "Say what a code such as B035 or R021 means, why it is a problem, and what to do, with a wrong and a right \
         program. Without a code it lists all.",
        &[text("code", "A code such as B035")],
        explain,
    ),
    tool(
        "guide",
        "Read the guides",
        "Read how Doom works. Begin with topic short: the whole language on one page. Without arguments it lists the \
         topics; search finds sections in all of them.",
        &[
            text("topic", "A topic such as short, language, web, contracts or cookbook"),
            text("section", "A heading of this topic, for a long one"),
            text("search", "Words to look for in all guides"),
        ],
        guides::answer,
    ),
    tool(
        "review",
        "Show what a person has to look at",
        "Show what a program may do: pages and who opens them, jobs that run by themselves, permissions with their lines, servers, secrets, \
         accepted patterns, unproved contracts. With old it shows only what changed, and marks what became wider. \
         Call it before you hand a program over, and tell the person about everything that is wider: \
         also a contract that is gone or weaker, and a new requires.",
        &[PATH, text("old", "An older version to compare with: a folder, .doom file, .doomed artifact or .doompack")],
        review,
    ),
];

pub(super) fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}

pub(super) fn list() -> Vec<Value> {
    let property = |a: &Argument| (a.name.to_string(), json!({ "type": a.kind, "description": a.about }));
    let one = |t: &Tool| {
        json!({
            "name": t.name,
            "title": t.title,
            "description": t.about,
            "inputSchema": {
                "type": "object",
                "properties": t.arguments.iter().map(property).collect::<Value>(),
                "additionalProperties": false,
            },
            "annotations": {
                "readOnlyHint": !t.changes, "destructiveHint": t.changes, "idempotentHint": true,
                "openWorldHint": false,
            },
        })
    };
    TOOLS.iter().map(one).collect()
}

/// The result of a call that could not do its work.
pub(super) fn unusable(why: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": why }], "isError": true })
}

/// `doom mcp --call`: one call from standard input, answered on standard output.
pub(crate) fn answer() -> u8 {
    let mut asked = String::new();
    if io::stdin().lock().read_line(&mut asked).is_err() {
        return crate::REFUSED;
    }
    attached::end_with_stdin(|| {});
    let asked: Value = serde_json::from_str(&asked).unwrap_or_default();
    let done = match (asked["tool"].as_str().and_then(find), asked["arguments"].as_object()) {
        (Some(tool), Some(arguments)) => called(tool, arguments),
        _ => Err("there is no such tool".into()),
    };
    let result = match done {
        Ok(Answer::Text(text)) => json!({ "content": [{ "type": "text", "text": text }], "isError": false }),
        // Clients that do not know structured content read the same as text.
        Ok(Answer::Data(data)) => json!({
            "content": [{ "type": "text", "text": data.to_string() }],
            "structuredContent": data, "isError": false,
        }),
        Err(why) => unusable(&visible_lines(&why)),
    };
    u8::from(write!(io::stdout(), "{result}").is_err())
}

fn called(tool: &Tool, arguments: &Map<String, Value>) -> Done {
    for (name, value) in arguments {
        let Some(known) = tool.arguments.iter().find(|a| a.name == name) else {
            let all: Vec<&str> = tool.arguments.iter().map(|a| a.name).collect();
            return Err(format!("{} has no argument {name:?}; it takes {}", tool.name, all.join(", ")));
        };
        let fits = match known.kind {
            "string" => value.is_string(),
            "boolean" => value.is_boolean(),
            _ => value.is_u64(),
        };
        if !fits {
            let kind = match known.kind {
                "integer" => "whole number, 0 or more",
                kind => kind,
            };
            return Err(format!("the argument {name:?} of {} must be a {kind}", tool.name));
        }
    }
    let root = std::env::current_dir().and_then(|d| d.canonicalize()).map_err(|e| e.to_string())?;
    confined::begin(&root, approval::approver_outside());
    (tool.work)(&Asked { root: &root, arguments })
}

impl Asked<'_> {
    pub fn text(&self, name: &str) -> Option<&str> {
        self.arguments.get(name)?.as_str()
    }

    fn flag(&self, name: &str) -> bool {
        self.arguments.get(name).and_then(Value::as_bool).unwrap_or_default()
    }

    fn number(&self, name: &str, most: u64) -> Result<Option<u32>, String> {
        let Some(n) = self.arguments.get(name).and_then(Value::as_u64) else { return Ok(None) };
        let fits = u32::try_from(n).ok().filter(|_| n <= most);
        fits.map(Some).ok_or_else(|| format!("{name:?} may be at most {most}"))
    }

    fn place(&self) -> Result<Place, String> {
        place::find(self.root, self.text("path"))
    }

    /// The program that was handed over as text, if it was.
    fn source(&self) -> Result<Option<Texts>, String> {
        match (self.text("source"), self.text("path")) {
            (Some(_), Some(_)) => Err("give a path or a source, not both".into()),
            (Some(source), None) => Ok(Some(Texts::from([(UNNAMED.to_string(), source.to_string())]))),
            (None, _) => Ok(None),
        }
    }

    /// Runs `work` with the program that the client means. A program without a file has no rules and no other
    /// modules.
    fn with_program<T>(
        &self,
        work: impl FnOnce(&Path, Option<&Doomfile>, Sources) -> Result<T, Vec<Finding>>,
    ) -> Result<(Result<T, Vec<Finding>>, String), String> {
        if let Some(texts) = self.source()? {
            return Ok((work(Path::new(UNNAMED), None, Sources::Given(&texts)), ".".into()));
        }
        let place = self.place()?;
        let done = || {
            place.enter(self.root)?;
            let rules = ruled(&[], None)?;
            let file = place.entry(rules.as_ref());
            work(&crate::entry(file.as_deref(), rules.as_ref())?, rules.as_ref(), Sources::Disk)
        };
        Ok((done(), place.folder))
    }
}

/// A document with the folder that its files are in, and not too many findings.
fn shown(mut document: Value, folder: &str) -> Done {
    document["folder"] = json!(folder);
    let left_out = document["findings"].as_array().map_or(0, |f| f.len().saturating_sub(FINDINGS));
    if let Some(findings) = document["findings"].as_array_mut().filter(|_| left_out > 0) {
        findings.truncate(FINDINGS);
        document["left_out"] = json!(left_out);
    }
    Ok(Answer::Data(seen(document)))
}

fn check(asked: &Asked) -> Done {
    let (done, folder) = asked.with_program(|entry, rules, from| {
        examined(entry, rules, from, None).map_err(|mut findings| {
            Draft::new(entry, rules, true, from).offer(&mut findings);
            findings
        })
    })?;
    shown(finding::document(&done), &folder)
}

fn fix(asked: &Asked) -> Done {
    let dry_run = asked.flag("dry_run");
    let (done, folder) = asked.with_program(|entry, rules, from| {
        let mut draft = Draft::new(entry, rules, true, from);
        let (repaired, left) = draft.repair_all();
        if !dry_run && !repaired.is_empty() {
            draft.write().map_err(|why| vec![why])?;
        }
        Ok((repaired, left))
    })?;
    let document = match done {
        Ok((repaired, left)) => {
            let unchanged = dry_run && !repaired.is_empty();
            let mut document = finding::refusal(&left);
            document["ok"] = json!(left.is_empty() && !unchanged);
            document["fixed"] = repaired.iter().map(Repaired::json).collect();
            document["written"] = json!(!dry_run && !repaired.is_empty());
            document
        }
        Err(found) => finding::refusal(&found),
    };
    shown(document, &folder)
}

fn format(asked: &Asked) -> Done {
    if let Some(source) = asked.text("source").filter(|_| asked.text("path").is_none()) {
        return match doom_syntax::format(source) {
            // The text of the client itself, to the letter.
            Ok(text) => Ok(Answer::Data(json!({
                "ok": true, "changed": text != source, "text": text, "findings": [], "folder": ".",
            }))),
            Err(e) => {
                let found = Finding::new(Path::new(UNNAMED), e.line, "B001", &e.msg);
                shown(finding::refusal(&[found]), ".")
            }
        };
    }
    let only_look = asked.flag("check");
    asked.source()?;
    let place = asked.place()?;
    let done = place.enter(asked.root).and_then(|rules| {
        let files = match &place.file {
            Some(file) => vec![file.clone()],
            None => crate::package::sources(rules.as_ref().map_or(Path::new("main.doom"), |r| &r.entry))?,
        };
        fmt::format(&files, only_look)
    });
    shown(fmt::document(&done, only_look), &place.folder)
}

fn test(asked: &Asked) -> Done {
    let runs = asked.number("runs", RUNS)?.unwrap_or(crate::property::RUNS).max(1);
    let seed = asked.number("seed", u64::from(u32::MAX))?;
    let watched = asked.text("trace").map(|name| testing::Watched { name, json: true });
    let place = asked.place()?;
    let run = || {
        place.enter(asked.root)?;
        let rules = ruled(&[], None)?;
        let files: Vec<PathBuf> = match &place.file {
            Some(file) => vec![file.clone()],
            None => testing::files(rules.as_ref())?,
        };
        testing::run(&files, rules.as_ref(), testing::plan(runs, seed)?, watched)
    };
    shown(testing::document(&run()), &place.folder)
}

fn prove(asked: &Asked) -> Done {
    let (done, folder) = asked.with_program(prove::run)?;
    shown(
        done.as_ref().map_or_else(
            |found| finding::refusal(found),
            |lines| prove::document(lines, !prove::fails(lines)),
        ),
        &folder,
    )
}

fn explain(asked: &Asked) -> Done {
    let Some(code) = asked.text("code") else {
        let all = explain::ENTRIES.iter().map(|e| json!({ "code": e.code, "title": e.title }));
        return Ok(Answer::Data(json!({ "codes": all.collect::<Vec<_>>() })));
    };
    let entry =
        explain::find(code.trim()).ok_or("there is no such code; call explain without one for a list")?;
    Ok(Answer::Data(entry.json()))
}

fn review(asked: &Asked) -> Done {
    // Both places are looked at before either is read.
    let whole = |path: Option<&str>| -> Result<PathBuf, String> {
        let place = place::find(asked.root, path)?;
        if let Err(found) = place.enter(asked.root) {
            return Err(found.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n"));
        }
        Ok(place.file.map_or(place.home.clone(), |file| place.home.join(file)))
    };
    let old = asked.text("old").map(|old| whole(Some(old))).transpose()?;
    let new = whole(asked.text("path"))?;
    let done = review::of(old.as_deref(), Some(&new));
    shown(done.map_or_else(|why| why.json(), |review| review.json()), ".")
}
