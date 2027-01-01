//! Checks the tools that agents may call, and the JSON that routes take (SPEC.md sections 14.16 and 14.17).

use crate::body::{only_keys, reachable, strings, All};
use crate::{refuse, Refusal, Res};
use doom_code::described::{told, Described};
use doom_code::route::{Access, Login, Route};
use doom_code::shape::{Shape, Type};
use doom_code::tool::{self, Tool, Toolbox};
use doom_code::Cap;
use serde_json::{Map, Value};

fn malformed() -> Refusal {
    Refusal { code: "J001", msg: "malformed tool".into() }
}

/// The type of the JSON that a route takes, if it takes any. At the top there are names or a list, so that
/// nothing at all is no body.
pub(crate) fn body_type(found: &Value) -> Option<Shape> {
    let texts = strings(found)?;
    let shape = Shape::parse(&texts.iter().map(String::as_str).collect::<Vec<_>>())?;
    let whole = matches!(shape.root, Type::Struct(_) | Type::List(_) | Type::Map(_));
    (whole && !shape.holds_json()).then_some(shape)
}

/// What agents may call. No route and no log-in may answer a request for the same path.
pub(crate) fn decode(
    found: &Value,
    entry: usize,
    all: &All,
    routes: &[Route],
    login: Option<&Login>,
) -> Res<Toolbox> {
    if !all.modules.get(entry).is_some_and(|m| m.manifest.contains_key(&Cap::HttpServe)) {
        return refuse("J006", "tools without the capability 'http.serve' in the module that runs");
    }
    let found = found.as_object().ok_or_else(malformed)?;
    only_keys(found, &["server", "path", "list"])?;
    let server =
        found.get("server").and_then(Value::as_str).filter(|s| tool::server(s)).ok_or_else(malformed)?;
    let path = found.get("path").and_then(Value::as_str).and_then(|p| tool::path(p).ok());
    let path = path.ok_or_else(malformed)?;
    // Pages of the runtime are not for agents either.
    let pages = login.map(|l| l.pages(routes.iter().any(|r| r.fresh.is_some()))).unwrap_or_default();
    if routes.iter().any(|r| r.path.meets(&path)) || login.is_some_and(|l| l.owns(&path, &pages)) {
        return refuse("J001", "a route answers requests for the path of the tools");
    }
    let list = found.get("list").and_then(Value::as_array);
    let list = list.filter(|l| (1..=tool::MOST).contains(&l.len())).ok_or_else(malformed)?;
    let mut tools: Vec<Tool> = Vec::with_capacity(list.len());
    for t in list {
        let new = one(t.as_object().ok_or_else(malformed)?, entry, all)?;
        if tools.iter().any(|other| other.name == new.name) {
            return refuse("J001", format!("two tools have the name {:?}", new.name));
        }
        tools.push(new);
    }
    Ok(Toolbox { server: server.into(), path, tools })
}

fn one(t: &Map<String, Value>, entry: usize, all: &All) -> Res<Tool> {
    only_keys(
        t,
        &[
            "name", "about", "takes", "notes", "handler", "guard", "public", "shared", "reads", "aside",
            "keeps",
        ],
    )?;
    let text = |key: &str| t.get(key).and_then(Value::as_str).ok_or_else(malformed);
    // A flag is `true` or left out, so that a tool has one form only.
    let flag = |key: &str| match t.get(key) {
        None => Ok(false),
        Some(Value::Bool(true)) => Ok(true),
        Some(_) => Err(malformed()),
    };
    let (name, about) = (text("name")?, text("about")?);
    if !tool::named(name) || about.is_empty() || !told(about) {
        return Err(malformed());
    }
    let list = |key: &str| t.get(key).and_then(strings).ok_or_else(malformed);
    let (takes, notes) = (list("takes")?, list("notes")?);
    let [takes, notes] = [&takes, &notes].map(|l| l.iter().map(String::as_str).collect::<Vec<_>>());
    let takes =
        Described::parse(&takes, &notes).filter(|d| d.shape.root == Type::Struct(0) && !d.shape.holds_json());
    let takes = takes.ok_or_else(malformed)?;
    let shown = format!("the tool {name:?}");
    let shared = flag("shared")?;
    let access = match (flag("public")?, t.contains_key("guard")) {
        (true, false) if !shared => Access::Public,
        (false, true) => Access::Guard(reachable(text("guard")?, 1, entry, all, &shown)?),
        _ => return refuse("J001", format!("{shown} is either public or guarded")),
    };
    let mut made = Tool {
        name: name.into(),
        about: about.into(),
        takes,
        keeps: None,
        access,
        shared,
        reads: flag("reads")?,
        aside: flag("aside")?,
        handler: 0,
    };
    if made.reads && made.aside {
        return Err(malformed());
    }
    made.handler = reachable(text("handler")?, made.params(), entry, all, &shown)?;
    if t.contains_key("keeps") {
        let own = made.params() - usize::from(made.guard().is_some());
        made.keeps = Some(reachable(text("keeps")?, own, entry, all, &shown)?);
    }
    Ok(made)
}
