//! Answers to what an editor asks: layout, explanations, places of definitions, an outline, and names.

use super::names::{self, Name};
use super::{diagnostic, place, Doc, Server};
use crate::repairs::Edit;
use crate::{doomfile, explain, package};
use doom_syntax::{Enum, Function, Module, Param, TypeExpr, Variant};
use serde_json::{json, Value};
use std::collections::{BTreeSet, VecDeque};
use std::path::PathBuf;

/// Kinds of symbols and of completions in the protocol.
const FIELD: u8 = 8;
const FUNCTION: u8 = 12;
const CONSTANT: u8 = 14;
const VARIANT: u8 = 22;
const STRUCT: u8 = 23;
const ENUM: u8 = 10;
const ROUTE: u8 = 24;

/// Where something was found: the address of a file, its text, and the number of a line from 0.
struct Place {
    uri: String,
    text: String,
    line: usize,
    name: String,
}

/// The repairs for findings in these lines.
fn repairs(uri: &str, doc: &Doc, range: &Value) -> Value {
    let line = |end: &str| range[end]["line"].as_u64().unwrap_or(0) + 1;
    let asked = line("start")..=line("end");
    let marks = doc.marks.iter().filter(|m| !m.edits.is_empty() && asked.contains(&u64::from(m.line)));
    // The text may have changed since it was checked.
    let current = marks.filter(|m| m.edits.iter().all(|e| e.fits(&doc.text)));
    current
        .map(|m| {
            let edit = |e: &Edit| json!({ "range": place::span(&doc.text, &e.at), "newText": e.new });
            let edits: Vec<Value> = m.edits.iter().map(edit).collect();
            json!({
                "title": m.edits.iter().map(Edit::told).collect::<Vec<_>>().join(", "),
                "kind": "quickfix",
                "diagnostics": [diagnostic(m, &doc.text)],
                "isPreferred": true,
                "edit": { "changes": { uri: edits } },
            })
        })
        .collect()
}

impl Server {
    /// `None` if there is no such method.
    pub(super) fn asked(&self, method: &str, params: &Value) -> Option<Value> {
        if method == "textDocument/codeAction" {
            let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
            return Some(self.docs.get(uri).map_or(json!([]), |doc| repairs(uri, doc, &params["range"])));
        }
        let answer: fn(&Server, &str, &Doc, &Value) -> Option<Value> = match method {
            "textDocument/formatting" => |_, _, doc, _| formatted(doc),
            "textDocument/hover" => |s, uri, doc, at| s.hover(uri, doc, at),
            "textDocument/definition" => |s, uri, doc, at| s.definition(uri, doc, at),
            "textDocument/documentSymbol" => |_, _, doc, _| Some(outline(doc)),
            "textDocument/completion" => |s, uri, doc, at| s.completion(uri, doc, at),
            _ => return None,
        };
        let found = params["textDocument"]["uri"].as_str().and_then(|uri| Some((uri, self.docs.get(uri)?)));
        // A question about a file that is not open has the answer that there is nothing to say.
        Some(found.and_then(|(uri, doc)| answer(self, uri, doc, &params["position"])).unwrap_or(Value::Null))
    }

    fn hover(&self, uri: &str, doc: &Doc, position: &Value) -> Option<Value> {
        let (number, line, at) = place::cursor(&doc.text, position)?;
        let mut parts = Vec::new();
        let word = place::word(line, at);
        if let Some((word, from, _)) = word {
            // `db` is a capability in `needs db` and a group of built-ins elsewhere.
            let contract = names::CONTRACTS.iter().filter(|n| n.name == word);
            let contract = contract.filter(|_| contract_at(&doc.text, number).is_some());
            let known: Vec<&Name> = contract.chain(names::find(word)).collect();
            let needs = line.get(..from).is_some_and(|before| before.trim_start().starts_with("needs"));
            let capability = |n: &&&Name| n.form.starts_with("needs ") == needs;
            let best = known.iter().find(capability).or(known.first());
            match best {
                Some(n) => parts.push(code_block(n.form) + "\n" + n.what),
                None => {
                    parts.extend(self.find(uri, doc, word, number).map(|p| p.described()));
                    parts.extend(doc.module.as_ref().and_then(|m| field(m, word)));
                }
            }
            if let Some(entry) = explain::find(word) {
                parts.push(explained(entry));
            }
        }
        // Then what is wrong with the line, each rule once.
        let here = doc.marks.iter().filter(|m| m.line as usize == number + 1);
        let codes: BTreeSet<&str> = here.filter_map(|m| m.code.as_deref()).collect();
        parts.extend(codes.into_iter().filter_map(explain::find).map(explained));
        if parts.is_empty() {
            return None;
        }
        let mut answer = json!({ "contents": { "kind": "markdown", "value": parts.join("\n\n---\n\n") } });
        if let Some((_, from, to)) = word {
            answer["range"] = place::range(number, line, from, to);
        }
        Some(answer)
    }

    fn definition(&self, uri: &str, doc: &Doc, position: &Value) -> Option<Value> {
        let (number, line, at) = place::cursor(&doc.text, position)?;
        let (word, _, _) = place::word(line, at)?;
        let found = self.find(uri, doc, word, number)?;
        let line = place::line(&found.text, found.line);
        let from = place::locate(line, &found.name).unwrap_or(0);
        let range = place::range(found.line, line, from, from + found.name.len());
        Some(json!({ "uri": found.uri, "range": range }))
    }

    /// What `word` in line `number` means: a function, a struct, a module or a variable.
    fn find(&self, uri: &str, doc: &Doc, word: &str, number: usize) -> Option<Place> {
        let module = doc.module.as_ref()?;
        let here = |line: u32, name: &str| Place {
            uri: uri.into(),
            text: doc.text.clone(),
            line: (line as usize).saturating_sub(1),
            name: name.into(),
        };
        let (first, rest) = word.split_once('.').map_or((word, None), |(first, rest)| (first, Some(rest)));
        if module.imports.iter().any(|i| i.name == first) {
            let name = rest.and_then(|r| r.split('.').next());
            let mut offered = self.offered(doc, first).into_iter();
            let (uri, text, line) = match name {
                Some(name) => {
                    offered.find_map(|(uri, text, other)| Some((uri, text, declared(&other, name)?)))?
                }
                None => offered.next().map(|(uri, text, _)| (uri, text, 1))?,
            };
            let name = name.unwrap_or(first).into();
            return Some(Place { uri, text, line: (line as usize).saturating_sub(1), name });
        }
        if let Some(line) = variable(module, &doc.text, first, number) {
            return Some(Place { line, ..here(1, first) });
        }
        declared(module, first).map(|line| here(line, first))
    }

    /// An imported module and those that it passes on, each with its address and text.
    fn offered(&self, doc: &Doc, name: &str) -> Vec<(String, String, Module)> {
        /// Modules that are read for one answer.
        const MOST: usize = 100;
        let mut all = Vec::new();
        let mut seen = BTreeSet::new();
        let mut waiting: VecDeque<PathBuf> = self.imported(doc, name).into_iter().collect();
        while let Some(path) = waiting.pop_front().filter(|_| all.len() < MOST) {
            let uri = self.address(&path);
            let open = self.docs.get(&uri).map(|d| d.text.clone());
            let text = open.or_else(|| package::text(&path, &mut package::MAX_SOURCE.clone()).ok());
            let Some((text, module)) = text.and_then(|t| doom_syntax::parse(&t).ok().map(|m| (t, m))) else {
                continue;
            };
            let passed = module.imports.iter().filter(|i| i.public && seen.insert(i.name.clone()));
            waiting.extend(passed.map(|i| path.with_file_name(format!("{}.doom", i.name))));
            all.push((uri, text, module));
        }
        all
    }

    /// Where an imported module is.
    fn imported(&self, doc: &Doc, name: &str) -> Option<PathBuf> {
        let path = doc.path.as_deref()?;
        let file = format!("{name}.doom");
        let beside = path.with_file_name(&file);
        // A dependency has its folder in the Doomfile.
        let vendored = || -> Option<PathBuf> {
            let home = super::examine::home(path);
            let text = std::fs::read_to_string(home.join(doomfile::NAME)).ok()?;
            Some(home.join(&doomfile::from(&text).ok()?.dependencies.get(name)?.path).join(&file))
        };
        if beside.is_file() {
            Some(beside)
        } else {
            vendored()
        }
    }

    fn completion(&self, _: &str, doc: &Doc, position: &Value) -> Option<Value> {
        let (number, line, at) = place::cursor(&doc.text, position)?;
        let before = line.get(..at)?;
        let typed = before.len()
            - before
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'))
                .count();
        let prefix = before.get(typed..)?;
        let mut items: Vec<Value> = Vec::new();
        let mut seen = BTreeSet::new();
        let mut offer = |label: &str, kind: u8, detail: &str, what: &str| {
            if label.starts_with(prefix) && label != prefix && seen.insert(label.to_string()) {
                items.push(json!({
                    "label": label, "kind": kind, "detail": detail, "documentation": what,
                    "textEdit": { "range": place::range(number, line, typed, at), "newText": label },
                }));
            }
        };
        let known = |offer: &mut dyn FnMut(&str, u8, &str, &str), all: &[Name], kind: u8| {
            all.iter().for_each(|n| offer(n.name, kind, n.form, n.what));
        };
        if line.trim_start().starts_with("needs") {
            known(&mut offer, names::CAPABILITIES, 9);
            return Some(json!(items));
        }
        let modules = doc.module.iter().flat_map(|m| &m.imports);
        if let Some((module, _)) = prefix.split_once('.') {
            if modules.clone().any(|i| i.name == module) {
                for (_, _, other) in self.offered(doc, module) {
                    for f in other.functions.iter().filter(|f| f.public) {
                        offer(&format!("{module}.{}", f.name), 3, &signature(f), &f.doc);
                    }
                    for s in other.structs.iter().filter(|s| s.public) {
                        offer(&format!("{module}.{}", s.name), 22, "struct", &s.doc);
                    }
                    for e in other.enums.iter().filter(|e| e.public) {
                        variants(&mut offer, e, &format!("{module}.{}", e.name));
                    }
                    for c in other.consts.iter().filter(|c| c.public) {
                        offer(&format!("{module}.{}", c.name), 21, "constant", "");
                    }
                }
            }
            for e in doc.module.iter().flat_map(|m| &m.enums).filter(|e| e.name == module) {
                variants(&mut offer, e, &e.name);
            }
            known(&mut offer, names::BUILTINS, 3);
            return Some(json!(items));
        }
        if let Some(module) = &doc.module {
            for name in variables(module, &doc.text, number) {
                offer(&name, 6, "variable", "");
            }
            module.functions.iter().for_each(|f| offer(&f.name, 3, &signature(f), &f.doc));
            module.structs.iter().for_each(|s| offer(&s.name, 22, "struct", &s.doc));
            module.enums.iter().for_each(|e| offer(&e.name, 13, "enum", ""));
            module.consts.iter().for_each(|c| offer(&c.name, 21, "constant", ""));
        }
        modules.for_each(|i| offer(&i.name, 9, "module", ""));
        // A contract begins a line, and some words mean something in one kind of contract only.
        let inside = contract_at(&doc.text, number);
        let begins = line.get(..typed).is_some_and(|before| before.trim().is_empty());
        let fits = |n: &&Name| match n.name {
            "result" => inside == Some("ensures"),
            "done" => inside == Some("invariant"),
            "all" | "any" => inside.is_some(),
            _ => begins,
        };
        for n in names::CONTRACTS.iter().filter(fits) {
            offer(n.name, 14, n.form, n.what);
        }
        known(&mut offer, names::BUILTINS, 3);
        known(&mut offer, names::TYPES, 25);
        known(&mut offer, names::KEYWORDS, 14);
        Some(json!(items))
    }
}

impl Place {
    /// The line itself, the contracts below it, and the comment above it.
    fn described(&self) -> String {
        let line = place::line(&self.text, self.line);
        let head = line.split_once('{').filter(|_| line.contains("fn ")).map_or(line, |(head, _)| head);
        let promises = line.contains("fn ") || line.contains("struct ");
        let below = self.text.split('\n').enumerate().skip(self.line + 1);
        let contracts = below.take_while(|(at, _)| promises && contract_at(&self.text, *at).is_some());
        let contracts = contracts
            .map(|(_, line)| format!("\n    {}", line.trim().trim_end_matches('{').trim_end()))
            .collect::<String>();
        let above: Vec<&str> = self.text.lines().take(self.line).collect();
        let comment = above.iter().rev().map(|l| l.trim()).take_while(|l| l.starts_with("//"));
        let mut comment: Vec<&str> = comment.map(|l| l.trim_start_matches('/').trim()).collect();
        comment.reverse();
        code_block(&(head.trim().to_string() + &contracts)) + "\n" + &comment.join("\n")
    }
}

/// Which kind of contract stands in this line, counted from 0. It can have begun in a line above.
fn contract_at(text: &str, number: usize) -> Option<&'static str> {
    let lines: Vec<&str> = text.split('\n').take(number + 1).map(str::trim).collect();
    for (up, line) in lines.iter().rev().enumerate() {
        // The body begins here, so nothing below belongs to the contract.
        if up > 0 && line.ends_with('{') {
            return None;
        }
        let begins = |word: &str| {
            line.strip_prefix(word)
                .is_some_and(|rest| rest.starts_with([' ', '(']) && !rest.starts_with(" = "))
        };
        if let Some(kind) = names::HEADS.into_iter().find(|word| begins(word)) {
            return Some(kind);
        }
        if line.is_empty() || line.starts_with(['{', '}']) || line.ends_with('{') || line.contains("fn ") {
            return None;
        }
    }
    None
}

fn code_block(code: &str) -> String {
    // A line of a file cannot end the block early.
    format!("```doom\n{}\n```", code.replace("```", "` ` `"))
}

fn explained(e: &explain::Entry) -> String {
    format!("**{}: {}**\n\n{}\n\n**What to do:** {}", e.code, e.title, e.why, e.fix)
}

fn formatted(doc: &Doc) -> Option<Value> {
    let new = doom_syntax::format(&doc.text).ok()?;
    if new == doc.text {
        return Some(json!([]));
    }
    let lines = doc.text.split('\n').count();
    let all = json!({ "start": { "line": 0, "character": 0 }, "end": { "line": lines, "character": 0 } });
    Some(json!([{ "range": all, "newText": new }]))
}

/// Offers everything that begins with the name of an enum.
fn variants(offer: &mut dyn FnMut(&str, u8, &str, &str), e: &Enum, name: &str) {
    offer(name, 13, "enum", "");
    for v in &e.variants {
        offer(&format!("{name}.{}", v.name), 20, &variant(v), "");
    }
    if e.variants.iter().all(|v| v.values.is_empty()) {
        offer(
            &format!("{name}.name"),
            3,
            &format!("{name}.name(x: {name}) -> Str"),
            "The name of the variant.",
        );
        let form = format!("{name}.parse(text: Str) -> Option[{name}]");
        offer(&format!("{name}.parse"), 3, &form, "The variant with this name, or none.");
        offer(
            &format!("{name}.all"),
            3,
            &format!("{name}.all() -> List[{name}]"),
            "All variants in their order.",
        );
    }
}

fn variant(v: &Variant) -> String {
    let values: Vec<String> = v.values.iter().map(written).collect();
    if values.is_empty() {
        v.name.clone()
    } else {
        format!("{}({})", v.name, values.join(", "))
    }
}

/// What `///` says about a field, if only one struct of the module has a field of this name.
fn field(module: &Module, word: &str) -> Option<String> {
    let name = word.rsplit('.').next()?;
    let mut all = module.structs.iter().flat_map(|s| s.fields.iter().map(move |f| (s, f)));
    let (of, found) = all.find(|(_, f)| f.name == name)?;
    let told = !found.doc.is_empty() && !all.any(|(_, f)| f.name == name);
    told.then(|| {
        format!("{}\n{}", code_block(&format!("{}.{name}: {}", of.name, written(&found.ty))), found.doc)
    })
}

fn declared(module: &Module, name: &str) -> Option<u32> {
    let functions = module.functions.iter().map(|f| (&f.name, f.line));
    let types = module.structs.iter().map(|s| (&s.name, s.line));
    let types = types.chain(module.enums.iter().map(|e| (&e.name, e.line)));
    let mut all = functions.chain(types).chain(module.consts.iter().map(|c| (&c.name, c.line)));
    all.find(|(known, _)| *known == name).map(|(_, line)| line)
}

/// The names that an arm such as `Paid(day) => ...` in this line gives.
fn named(line: &str) -> Vec<&str> {
    let pattern = line.split_once("=>").and_then(|(before, _)| before.trim_end().strip_suffix(')'));
    let names = pattern.and_then(|p| p.rsplit_once('(')).map(|(_, names)| names.split(','));
    names.into_iter().flatten().map(str::trim).filter(|name| *name != "_").collect()
}

/// The function around a line, counted from 0, and the line on which it begins.
fn around(module: &Module, number: usize) -> Option<(&Function, usize)> {
    let start = |f: &Function| (f.line as usize).saturating_sub(1);
    let inside = module.functions.iter().filter(|f| start(f) <= number);
    inside.max_by_key(|f| f.line).map(|f| (f, start(f)))
}

/// The line on which the variable got its name: the last one before the cursor in the same function.
fn variable(module: &Module, text: &str, name: &str, number: usize) -> Option<usize> {
    let (function, start) = around(module, number)?;
    let lines: Vec<&str> = text.split('\n').skip(start).take(number + 1 - start).collect();
    let made = lines.iter().rposition(|line| {
        let forms = [
            format!("let {name} "),
            format!("let {name}="),
            format!("for {name} "),
            format!(", {name} in "),
            format!("some({name})"),
        ];
        forms.iter().any(|form| line.contains(form)) || named(line).contains(&name)
    });
    let parameter = function.params.iter().find(|p| p.name == name);
    made.map(|at| start + at).or_else(|| parameter.map(|p| (p.ty.line as usize).saturating_sub(1)))
}

/// Every variable that has a name before this line.
fn variables(module: &Module, text: &str, number: usize) -> BTreeSet<String> {
    let Some((function, start)) = around(module, number) else { return BTreeSet::new() };
    let mut found: BTreeSet<String> = function.params.iter().map(|p| p.name.clone()).collect();
    let word = |s: &str| s.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect::<String>();
    for line in text.split('\n').skip(start).take(number - start) {
        for begin in ["let ", "for ", "some("] {
            found.extend(line.split(begin).skip(1).map(word).filter(|w| !w.is_empty()));
        }
        found.extend(named(line).into_iter().map(word).filter(|w| !w.is_empty()));
    }
    found
}

fn written(t: &TypeExpr) -> String {
    t.arg.as_ref().map_or_else(|| t.name.clone(), |arg| format!("{}[{}]", t.name, written(arg)))
}

fn signature(f: &Function) -> String {
    let one = |p: &Param| format!("{}: {}", p.name, written(&p.ty));
    let params: Vec<String> = f.params.iter().map(one).collect();
    let result = f.result.as_ref().map_or_else(String::new, |r| format!(" -> {}", written(r)));
    format!("fn {}({}){result}", f.name, params.join(", "))
}

/// The constants, types, functions, routes and jobs of a file.
fn outline(doc: &Doc) -> Value {
    let Some(module) = &doc.module else { return json!([]) };
    /// What stands inside of something: its name, kind, detail and line.
    type Inside<'a> = (&'a str, u8, String, u32);
    let mut all: Vec<(u32, String, u8, String, Vec<Inside>)> = Vec::new();
    all.extend(module.consts.iter().map(|c| (c.line, c.name.clone(), CONSTANT, "const".into(), Vec::new())));
    all.extend(module.structs.iter().map(|s| {
        let fields = s.fields.iter().map(|p| (p.name.as_str(), FIELD, written(&p.ty), p.ty.line));
        (s.line, s.name.clone(), STRUCT, "struct".into(), fields.collect())
    }));
    all.extend(module.enums.iter().map(|e| {
        let variants = e.variants.iter().map(|v| (v.name.as_str(), VARIANT, variant(v), v.line));
        (e.line, e.name.clone(), ENUM, "enum".into(), variants.collect())
    }));
    all.extend(module.functions.iter().map(|f| (f.line, f.name.clone(), FUNCTION, signature(f), Vec::new())));
    all.extend(module.routes.iter().map(|r| {
        (r.line, format!("{} {}", r.method, r.path.written()), ROUTE, format!("=> {}", r.handler), Vec::new())
    }));
    all.extend(module.jobs.iter().map(|j| {
        let word = if j.daily { "daily" } else { "every" };
        (j.line, format!("{word} {}", j.time), ROUTE, format!("=> {}", j.handler), Vec::new())
    }));
    all.extend(
        module
            .migrations
            .iter()
            .map(|m| (m.line, format!("migrate \"{}\"", m.name), ROUTE, "runs once".into(), Vec::new())),
    );
    all.extend(
        module
            .tools
            .iter()
            .map(|t| (t.line, format!("tool {}", t.name), FUNCTION, format!("=> {}", t.handler), Vec::new())),
    );
    all.sort_by_key(|(line, ..)| *line);
    let last = doc.text.split('\n').count();
    let ends: Vec<usize> = all.iter().skip(1).map(|(line, ..)| *line as usize - 1).chain([last]).collect();
    let shown = all.iter().zip(ends).map(|((line, name, kind, detail, fields), end)| {
        let at = (*line as usize).saturating_sub(1);
        let here = place::whole(&doc.text, at);
        let mut range = here.clone();
        // Up to the next one, or at least to the end of its own line.
        if end > at + 1 {
            range["end"] = json!({ "line": end, "character": 0 });
        }
        let part = |(name, kind, detail, line): &Inside| {
            let at = (*line as usize).saturating_sub(1);
            let line = place::line(&doc.text, at);
            let from = place::locate(line, name).unwrap_or(0);
            let place = place::range(at, line, from, from + name.len());
            json!({ "name": name, "kind": kind, "detail": detail, "range": place, "selectionRange": place })
        };
        json!({
            "name": name, "kind": kind, "detail": detail, "range": range, "selectionRange": here,
            "children": fields.iter().map(part).collect::<Vec<_>>(),
        })
    });
    shown.collect()
}
