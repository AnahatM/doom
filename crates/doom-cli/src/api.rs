//! `doom api` (SPEC.md section 2.16): the routes of a program as OpenAPI 3.1, for programs that call it and for
//! the tools that make clients and pages out of such a description.

use crate::finding::Finding;
use crate::shown::Shown;
use crate::{compile, entry, package, ruled, say, tell, Extent, Sources, REFUSED};
use doom_check::{Api, Body, Caller, Entry, Said};
use doom_code::described::{Described, Reader, Writer};
use doom_code::status;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const SCHEMAS: &str = "#/components/schemas/";
/// The cookie of the log-in.
const SESSION: &str = "__Host-doom";

/// Writes the description, or says what is wrong with the program.
pub(crate) fn run(source: Option<&Path>, out: Option<&Path>) -> u8 {
    let made = describe(source).and_then(|document| {
        let text = format!("{document:#}\n");
        let Some(out) = out else {
            tell(text.trim_end());
            return Ok(());
        };
        let written = std::fs::write(out, text).map(|()| tell(format_args!("wrote {}", out.shown())));
        written.map_err(|e| vec![Finding::error(format!("cannot write {}: {e}", out.shown()))])
    });
    match made {
        Ok(()) => 0,
        Err(found) => {
            found.iter().for_each(say);
            say("nothing was described");
            REFUSED
        }
    }
}

fn describe(source: Option<&Path>) -> Result<Value, Vec<Finding>> {
    let rules = ruled(source.map(Path::to_path_buf).as_slice(), None)?;
    let package = package::load(&entry(source, rules.as_ref())?, rules.as_ref(), Sources::Disk)?;
    // Only a program that would be built has an answer to describe.
    compile(&package, rules.as_ref(), Extent::Whole(None), None, &[])?.fit()?;
    let api = doom_check::api(&package.modules).filter(|api| !api.entries.is_empty());
    let api = api.ok_or_else(|| vec![Finding::error("this program has no routes".to_string())])?;
    let own = package.modules.first().map(|m| m.name.clone()).unwrap_or_default();
    let (title, version) = match &rules {
        Some(rules) => (rules.name.clone(), rules.version.clone()),
        None => (own, "0.0.0".into()),
    };
    Ok(document(&api, &title, &version))
}

/// What all entries share, by name.
#[derive(Default)]
struct Parts {
    schemas: BTreeMap<String, Value>,
    security: BTreeMap<String, Value>,
}

impl Parts {
    /// The schema of a type, whose structs become parts that every entry can name.
    fn schema(&mut self, ty: &Described) -> Value {
        let writer = Writer { of: ty, reader: Reader::Sender, place: SCHEMAS };
        let all: BTreeSet<usize> = (0..ty.shape.structs.len()).collect();
        self.schemas.extend(writer.named(&all));
        writer.of_type(&ty.shape.root)
    }

    /// Who may call, for the entry itself.
    fn caller(&mut self, caller: &Caller) -> Option<Value> {
        let (name, scheme) = match caller {
            Caller::Public => return Some(json!([])),
            Caller::Login => (
                "login".to_string(),
                json!({ "type": "apiKey", "in": "cookie", "name": SESSION, "description": "The session of somebody who signed in on the log-in page." }),
            ),
            Caller::Guard(by, Some(header)) => (
                by.clone(),
                json!({ "type": "apiKey", "in": "header", "name": header, "description": format!("Whom {by}() lets in.") }),
            ),
            Caller::Guard(_, None) => return None,
        };
        let asked = json!([{ name.clone(): [] }]);
        self.security.insert(name, scheme);
        Some(asked)
    }
}

fn document(api: &Api, title: &str, version: &str) -> Value {
    let mut parts = Parts::default();
    let mut paths: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
    let mut named = BTreeSet::new();
    for e in &api.entries {
        let mut id = e.handler.clone();
        // One function can answer several routes, and each needs a name of its own.
        while !named.insert(id.clone()) {
            id = format!("{id}_{}", e.method.to_ascii_lowercase());
        }
        let made = operation(e, id, &mut parts);
        paths.entry(e.path.clone()).or_default().insert(e.method.to_ascii_lowercase(), made);
    }
    let mut info = json!({ "title": title, "version": version });
    if !api.about.is_empty() {
        info["description"] = json!(api.about);
    }
    let mut out = json!({ "openapi": "3.1.0", "info": info, "paths": paths });
    let Parts { schemas, security } = parts;
    for (name, all) in [("schemas", schemas), ("securitySchemes", security)] {
        if !all.is_empty() {
            out["components"][name] = json!(all);
        }
    }
    out
}

fn operation(e: &Entry, id: String, parts: &mut Parts) -> Value {
    let mut out = json!({ "operationId": id });
    let mut about = e.about.clone();
    if let Some((first, _)) = about.split_once('\n') {
        out["summary"] = json!(first);
    } else if !about.is_empty() {
        out["summary"] = json!(std::mem::take(&mut about));
    }
    match parts.caller(&e.caller) {
        Some(security) => out["security"] = security,
        None => {
            if let Caller::Guard(by, _) = &e.caller {
                about = format!("{about}\n\nOnly for whom {by}() lets in.").trim().to_string();
            }
        }
    }
    if !about.is_empty() {
        out["description"] = json!(about);
    }
    let text = json!({ "type": "string" });
    let value = |name: &String| json!({ "name": name, "in": "path", "required": true, "schema": text });
    let field = |name: &String| json!({ "name": name, "in": "query", "schema": text });
    let mut parameters: Vec<Value> = e.values.iter().map(value).chain(e.query.iter().map(field)).collect();
    if e.method != "GET" {
        parameters.push(json!({
            "name": "Origin", "in": "header", "required": true, "schema": text,
            "description": "The address of this server, such as https://api.example.com. Browsers send it by themselves. Without it the answer is 403, so that no other web site can send a request.",
        }));
    }
    if !parameters.is_empty() {
        out["parameters"] = json!(parameters);
    }
    if let Some(content) = body(&e.body, parts) {
        out["requestBody"] = json!({ "required": true, "content": content });
    }
    out["responses"] = responses(e, parts);
    out
}

fn body(body: &Body, parts: &mut Parts) -> Option<Value> {
    let form = |fields: &[String], files: &[String]| {
        let text = fields.iter().map(|f| (f.clone(), json!({ "type": "string" })));
        let files =
            files.iter().map(|f| (f.clone(), json!({ "contentMediaType": "application/octet-stream" })));
        json!({ "schema": { "type": "object", "properties": text.chain(files).collect::<Map<_, _>>() } })
    };
    Some(match body {
        Body::None => return None,
        Body::Json(ty) => json!({ "application/json": { "schema": parts.schema(ty) } }),
        Body::Form(fields) => json!({ "application/x-www-form-urlencoded": form(fields, &[]) }),
        Body::Files(fields, files) => json!({ "multipart/form-data": form(fields, files) }),
    })
}

/// The answer of the runtime to JSON that does not fit its type.
fn problem() -> Value {
    let text = json!({ "type": "string" });
    json!({
        "description": "The JSON does not fit. `field` says where, and `expected` what should stand there.",
        "content": { "application/problem+json": { "schema": {
            "type": "object", "required": ["status", "title", "field", "expected"],
            "properties": { "status": { "type": "integer" }, "title": text, "field": text, "expected": text },
        } } },
    })
}

fn responses(e: &Entry, parts: &mut Parts) -> Value {
    let mut out: BTreeMap<String, Value> = BTreeMap::new();
    // All types of JSON with one status.
    let mut kinds: BTreeMap<u16, Vec<Value>> = BTreeMap::new();
    for (status, said) in &e.replies {
        let answer = out.entry(status.to_string()).or_insert_with(|| {
            json!({ "description": status::meaning(*status).unwrap_or("Leads to another page of this server") })
        });
        match said {
            Said::Redirect => answer["headers"] = json!({ "Location": { "schema": { "type": "string" } } }),
            Said::Html => answer["content"]["text/html"] = json!({}),
            Said::File => answer["content"]["application/octet-stream"] = json!({}),
            Said::Json(ty) => {
                let schema = ty.as_ref().map_or_else(|| json!({}), |ty| parts.schema(ty));
                let all = kinds.entry(*status).or_default();
                if !all.contains(&schema) {
                    all.push(schema);
                }
                let one = if let [one] = all.as_slice() { one.clone() } else { json!({ "anyOf": all }) };
                answer["content"]["application/json"] = json!({ "schema": one });
            }
        }
    }
    if out.is_empty() {
        out.insert("default".into(), json!({ "description": "The answer of the program" }));
    }
    let mut add = |status: &str, answer: Value| {
        out.entry(status.into()).or_insert(answer);
    };
    match &e.caller {
        Caller::Public => {}
        Caller::Login => {
            add("303", json!({ "description": "Leads to the log-in page if nobody is signed in" }))
        }
        Caller::Guard(by, _) => {
            add("403", json!({ "description": format!("{by}() does not let the caller in") }))
        }
    }
    if e.aside {
        add("503", json!({ "description": "Too many requests that ask other servers wait already" }));
    }
    if matches!(e.body, Body::Json(_)) {
        match out.get_mut("400") {
            Some(own) => {
                own["content"]["application/problem+json"] =
                    problem()["content"]["application/problem+json"].take()
            }
            None => drop(out.insert("400".into(), problem())),
        }
        out.insert("415".into(), json!({ "description": "The body is not application/json" }));
    }
    json!(out)
}
