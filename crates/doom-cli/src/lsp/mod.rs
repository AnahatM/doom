//! `doom lsp` (SPEC.md section 2.7): a language server for editors, over stdin and stdout.
//!
//! It reads source files, and checks and formats what the editor sends. It runs no program, writes no file and
//! uses no network. A message that makes no sense gets an error, and the next one is read.

mod answers;
mod examine;
mod names;
mod place;
mod wire;

use crate::{doomfile, package, say};
use doom_code::visible_lines;
use doom_syntax::Module;
use examine::Mark;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::{self, BufReader, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::mpsc::{sync_channel, TryRecvError};

/// How many files may be open at once.
const MOST_FILES: usize = 1_000;
const ERRORS: &str = "https://github.com/doom-lang/doom/blob/main/docs/errors.md";

const MALFORMED: i32 = -32_700;
const INVALID: i32 = -32_600;
const UNKNOWN: i32 = -32_601;
const FAILED: i32 = -32_603;
const NOT_READY: i32 = -32_002;

/// A file that is open in the editor, as it is there.
struct Doc {
    path: Option<PathBuf>,
    text: String,
    /// The last version without a syntax error, for questions in the middle of a change.
    module: Option<Module>,
    marks: Vec<Mark>,
}

#[derive(Default)]
struct Server {
    docs: HashMap<String, Doc>,
    /// Files whose findings may have changed.
    stale: BTreeSet<String>,
    /// For which files each package, or single file, has shown something.
    shown: HashMap<String, BTreeSet<String>>,
    ready: bool,
    stopping: bool,
}

/// Serves until the editor says that it is done, and gives the exit code.
pub(crate) fn serve() -> u8 {
    // The reader has a thread of its own, so that ten changes in a row are checked once.
    let (send, messages) = sync_channel(64);
    std::thread::spawn(move || {
        let mut from = BufReader::new(io::stdin());
        loop {
            let message = wire::read(&mut from);
            let last = !matches!(message, Ok(Some(_)));
            if send.send(message).is_err() || last {
                return;
            }
        }
    });
    let mut server = Server::default();
    let mut out = io::stdout().lock();
    loop {
        let next = match messages.try_recv() {
            Err(TryRecvError::Empty) => {
                let done = guarded(&mut server, Server::refresh).unwrap_or_default();
                if send_all(&mut out, &done).is_err() {
                    return 1;
                }
                messages.recv().ok()
            }
            other => other.ok(),
        };
        let message = match next {
            Some(Ok(Some(Ok(message)))) => message,
            Some(Ok(Some(Err(())))) => {
                let answer = wire::error(&Value::Null, MALFORMED, "this message is not JSON");
                if send_all(&mut out, &[answer]).is_err() {
                    return 1;
                }
                continue;
            }
            Some(Err(e)) => {
                say(format_args!("error: {e}"));
                return 1;
            }
            // The editor is gone.
            Some(Ok(None)) | None => return u8::from(!server.stopping),
        };
        if message["method"] == "exit" {
            return u8::from(!server.stopping);
        }
        let answer = guarded(&mut server, |s| s.handle(&message));
        let id = &message["id"];
        let answer = answer.unwrap_or_else(|| {
            (!id.is_null()).then(|| wire::error(id, FAILED, "internal fault")).into_iter().collect()
        });
        if send_all(&mut out, &answer).is_err() {
            return 1;
        }
    }
}

/// One bad file must not end the conversation about all others.
fn guarded<T>(server: &mut Server, work: impl FnOnce(&mut Server) -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(|| work(server))).ok()
}

fn send_all(out: &mut impl Write, messages: &[Value]) -> io::Result<()> {
    messages.iter().try_for_each(|m| wire::write(out, m))
}

impl Server {
    /// The answer to one message, if it asks for one.
    fn handle(&mut self, message: &Value) -> Vec<Value> {
        let id = &message["id"];
        let Some(method) = message["method"].as_str() else {
            // The answer to a question that this server never asks, or no message at all.
            let answer = !id.is_null() && message.get("result").is_none() && message.get("error").is_none();
            let id = if message.is_object() { id } else { &Value::Null };
            let wrong = answer || !message.is_object();
            return wrong.then(|| wire::error(id, INVALID, "this is no request")).into_iter().collect();
        };
        let params = &message["params"];
        if id.is_null() {
            if self.ready {
                self.told(method, params);
            }
            return Vec::new();
        }
        vec![match method {
            "initialize" => {
                self.ready = true;
                wire::result(id, capabilities())
            }
            _ if !self.ready => wire::error(id, NOT_READY, "the conversation begins with initialize"),
            "shutdown" => {
                self.stopping = true;
                wire::result(id, Value::Null)
            }
            _ if self.stopping => wire::error(id, INVALID, "the server is shutting down"),
            _ => match self.asked(method, params) {
                Some(answer) => wire::result(id, answer),
                None => wire::error(id, UNKNOWN, "this server does not know the method"),
            },
        }]
    }

    fn told(&mut self, method: &str, params: &Value) {
        let document = &params["textDocument"];
        let Some(uri) = document["uri"].as_str().map(String::from) else { return };
        let text = match method {
            "textDocument/didOpen" => document["text"].as_str(),
            // The whole text each time, as this server asks for.
            "textDocument/didChange" if self.docs.contains_key(&uri) => {
                let last = params["contentChanges"].as_array().and_then(|c| c.last());
                last.filter(|c| c.get("range").is_none()).and_then(|c| c["text"].as_str())
            }
            "textDocument/didSave" => {
                self.neighbours(&uri);
                None
            }
            "textDocument/didClose" => {
                self.neighbours(&uri);
                self.docs.remove(&uri);
                None
            }
            _ => None,
        };
        let Some(text) = text else { return };
        if text.len() > package::MAX_SOURCE
            || (self.docs.len() >= MOST_FILES && !self.docs.contains_key(&uri))
        {
            return;
        }
        let parsed = doom_syntax::parse(text).ok();
        let before = self.docs.remove(&uri);
        let (module, marks) = before.map_or((None, Vec::new()), |d| (d.module, d.marks));
        let doc = Doc { path: place::path(&uri), text: text.into(), module: parsed.or(module), marks };
        self.docs.insert(uri.clone(), doc);
        self.neighbours(&uri);
    }

    /// Marks this file as changed, and with it those that may use it.
    fn neighbours(&mut self, uri: &str) {
        let home = |d: &Doc| d.path.as_deref().map(examine::home);
        let here = self.docs.get(uri).and_then(home);
        let near = self.docs.iter().filter(|(other, d)| *other == uri || (here.is_some() && home(d) == here));
        self.stale.extend(near.map(|(uri, _)| uri.clone()));
        self.stale.insert(uri.into());
    }

    /// Checks what changed, and says what is wrong now.
    fn refresh(&mut self) -> Vec<Value> {
        let mut out = Vec::new();
        let mut covered: HashSet<String> = HashSet::new();
        while let Some(uri) = self.stale.pop_first() {
            let Some(doc) = self.docs.get(&uri) else {
                // It was closed. With the last file of a package, its findings go too.
                let home = place::path(&uri).map(|p| examine::home(&p));
                let left = |d: &Doc| d.path.as_deref().map(examine::home) == home;
                let gone = (!self.docs.values().any(left)).then_some(home).flatten();
                let package = gone.map(|home| place::uri(&home.join(doomfile::NAME)));
                let units = [Some(uri), package].into_iter().flatten();
                let quiet: BTreeSet<String> = units.filter_map(|u| self.shown.remove(&u)).flatten().collect();
                out.extend(quiet.iter().map(|uri| published(uri, &[], "")));
                continue;
            };
            let Some(path) = doc.path.clone() else {
                let marks = examine::alone(&doc.text);
                out.push(published(&uri, &marks, &doc.text));
                self.remember(&uri, marks);
                continue;
            };
            if covered.contains(&place::key(&path)) {
                continue;
            }
            let found = {
                let texts: HashMap<String, &str> = self
                    .docs
                    .values()
                    .filter_map(|d| Some((place::key(d.path.as_deref()?), d.text.as_str())))
                    .collect();
                examine::file(&path, &texts)
            };
            covered.extend(found.members.iter().map(|m| place::key(m)));
            // One unit is a whole package, or a file by itself.
            let unit = found.package.as_deref().map_or_else(|| uri.clone(), place::uri);
            let mut by_file: HashMap<String, Vec<Mark>> = HashMap::from([(uri.clone(), Vec::new())]);
            for member in &found.members {
                by_file.entry(self.address(member)).or_default();
            }
            for (file, mark) in found.marks {
                by_file.entry(self.address(&file)).or_default().push(mark);
            }
            let now: BTreeSet<String> =
                by_file.iter().filter(|(_, m)| !m.is_empty()).map(|(uri, _)| uri.clone()).collect();
            let before = self.shown.insert(unit, now).unwrap_or_default();
            for uri in before {
                by_file.entry(uri).or_default();
            }
            let mut all: Vec<_> = by_file.into_iter().collect();
            all.sort_by(|(a, _), (b, _)| a.cmp(b));
            for (uri, marks) in all {
                let open = self.docs.get(&uri).map(|d| d.text.clone());
                let read = || {
                    let path = place::path(&uri)?;
                    package::text(&path, &mut package::MAX_SOURCE.clone()).ok()
                };
                let text = if marks.is_empty() { open } else { open.or_else(read) };
                out.push(published(&uri, &marks, &text.unwrap_or_default()));
                self.remember(&uri, marks);
            }
        }
        out
    }

    fn remember(&mut self, uri: &str, marks: Vec<Mark>) {
        if let Some(doc) = self.docs.get_mut(uri) {
            doc.marks = marks;
        }
    }

    /// The address by which the editor knows a file.
    fn address(&self, path: &std::path::Path) -> String {
        let key = place::key(path);
        let same = |d: &Doc| d.path.as_deref().is_some_and(|p| place::key(p) == key);
        self.docs.iter().find(|(_, d)| same(d)).map_or_else(|| place::uri(path), |(uri, _)| uri.clone())
    }
}

/// What this server can do.
fn capabilities() -> Value {
    json!({
        "capabilities": {
            "positionEncoding": "utf-16",
            "textDocumentSync": { "openClose": true, "change": 1, "save": true },
            "documentFormattingProvider": true,
            "hoverProvider": true,
            "definitionProvider": true,
            "codeActionProvider": { "codeActionKinds": ["quickfix"] },
            "documentSymbolProvider": true,
            "completionProvider": { "triggerCharacters": ["."] },
        },
        "serverInfo": { "name": "doom", "version": env!("CARGO_PKG_VERSION") },
    })
}

fn diagnostic(m: &Mark, text: &str) -> Value {
    let mut out = json!({
        "range": place::whole(text, m.line.saturating_sub(1) as usize),
        "severity": if m.hint { 4 } else { 1 },
        "source": "doom",
        "message": visible_lines(&m.fix.map_or_else(|| m.msg.clone(), |fix| format!("{}\nWhat to do: {fix}", m.msg))),
    });
    if let Some(code) = &m.code {
        out["code"] = json!(code);
        out["codeDescription"] = json!({ "href": format!("{ERRORS}#{}", code.to_ascii_lowercase()) });
    }
    out
}

fn published(uri: &str, marks: &[Mark], text: &str) -> Value {
    let all: Vec<Value> = marks.iter().map(|m| diagnostic(m, text)).collect();
    wire::notify("textDocument/publishDiagnostics", json!({ "uri": uri, "diagnostics": all }))
}
