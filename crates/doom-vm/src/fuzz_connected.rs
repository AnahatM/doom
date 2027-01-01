//! Random JSON for routes and tools. What the server takes as a value of a type is JSON for every other reader
//! too, and written down again it is the same value.

use super::{Rng, MARKUP, PATHS};
use crate::request::{Request, To};
use crate::serve::Answer;
use crate::tolerant;
use crate::value::{Heap, Label};
use doom_code::shape::{Shape, Type};
use doom_code::Program;
use serde_json::{json, Map, Value};

const SHAPES: [&[&str]; 6] = [
    &["1", "name:Str,count:Int"],
    &["1", "password:Str,more:Option[1],lines:List[2]", "id:Id,ok:Bool"],
    &["List[1]", "a:Option[Int]"],
    &["Map[Str]"],
    &["Map[List[Option[1]]]", "token:Map[Str]"],
    &["1", ""],
];

/// The functions of the module that runs, by name with their parameters.
fn own(body: &Value) -> Option<(String, Vec<(String, u64)>)> {
    let entry = body["module"].as_str()?.to_string();
    let functions = body["modules"].get(&entry)?["functions"].as_object()?;
    let all = functions.iter().filter_map(|(name, f)| Some((name.clone(), f["params"].as_u64()?)));
    Some((entry, all.collect()))
}

/// Lets a route take JSON. Its handler has one more parameter then.
pub(super) fn take_json(rng: &mut Rng, body: &mut Value) -> Option<()> {
    let routes = body.get_mut("routes")?.as_array_mut()?;
    let at = rng.below(routes.len());
    let route = routes.get_mut(at)?.as_object_mut()?;
    route.insert("method".into(), json!(*rng.pick(&["POST", "PUT", "PATCH"])?));
    if route.insert("json".into(), json!(rng.pick(&SHAPES)?)).is_some() || route.contains_key("upload") {
        return None;
    }
    let (module, handler) = route["handler"].as_str()?.split_once('.')?;
    let (module, handler) = (module.to_string(), handler.to_string());
    let f = body["modules"].get_mut(module)?["functions"].get_mut(handler)?;
    let params = f["params"].as_u64()? + 1;
    f["nlocals"] = json!(f["nlocals"].as_u64()?.max(params));
    f["params"] = json!(params);
    Some(())
}

/// Makes a tool of any function that the program has.
pub(super) fn offer(rng: &mut Rng, body: &mut Value) -> Option<()> {
    let (entry, functions) = own(body)?;
    let (name, params) = rng.pick(&functions)?.clone();
    let guards: Vec<&String> = functions.iter().filter(|(_, n)| *n == 1).map(|(name, _)| name).collect();
    let guard = rng.pick(&guards).filter(|_| params > 0 && rng.one_in(2)).map(|g| (*g).clone());
    let types = ["Str", "Int", "Id", "Option[Str]", "List[Str]", "Map[Int]"];
    let own = params - u64::from(guard.is_some());
    let fields: Vec<String> = (0..own)
        .map(|n| format!("{}{n}:{}", if n == 1 { "token" } else { "a" }, rng.pick(&types).unwrap()))
        .collect();
    let mut notes = vec![String::new(); 2];
    notes.extend(fields.iter().map(|_| MARKUP.to_string()));
    let mut tool = json!({
        "name": format!("t{}", rng.below(4)), "about": "x", "handler": format!("{entry}.{name}"),
        "takes": ["1", fields.join(",")], "notes": notes,
    });
    match guard {
        Some(guard) => tool["guard"] = json!(format!("{entry}.{guard}")),
        None => tool["public"] = json!(true),
    }
    if let Some(word) = *rng.pick(&[None, Some("reads"), Some("aside")])? {
        tool[word] = json!(true);
    }
    let tools =
        body.as_object_mut()?.entry("tools").or_insert(json!({ "server": "m", "path": "/mcp", "list": [] }));
    tools["list"].as_array_mut()?.push(tool);
    Some(())
}

/// A value that mostly fits the type.
fn value(rng: &mut Rng, ty: &Type, shape: &Shape, depth: usize) -> Value {
    if depth > 4 || rng.one_in(20) {
        return rng
            .pick(&[json!(null), json!(1.5), json!("x"), json!([]), json!({})])
            .cloned()
            .unwrap_or_default();
    }
    match ty {
        Type::Int => json!(rng.next() as i64 >> rng.below(60)),
        Type::Bool => json!(rng.one_in(2)),
        Type::Str => json!(rng.pick(&[MARKUP, PATHS[0], "", "a\u{0}b", "x' OR '1'='1", "\u{202e}"])),
        Type::Id => json!("0190aaaa-0000-4000-8000-0123456789ab"),
        Type::Json => json!(1),
        Type::Option(_) if rng.one_in(3) => Value::Null,
        Type::Option(inner) => value(rng, inner, shape, depth),
        Type::List(inner) => (0..rng.below(4)).map(|_| value(rng, inner, shape, depth + 1)).collect(),
        Type::Map(inner) => {
            let names = ["a", "password", "\u{7f}", "a b"];
            let one =
                |rng: &mut Rng| (rng.pick(&names).unwrap().to_string(), value(rng, inner, shape, depth + 1));
            (0..rng.below(4)).map(|_| one(rng)).collect()
        }
        Type::Struct(at) => {
            let mut out = Map::new();
            for (name, ty) in shape.structs.get(*at).into_iter().flatten() {
                if !rng.one_in(30) {
                    out.insert(name.clone(), value(rng, ty, shape, depth + 1));
                }
            }
            Value::Object(out)
        }
    }
}

/// A request with JSON for a route or a tool that takes some.
pub(super) fn request(rng: &mut Rng, program: &Program, port: &str) -> Option<Vec<u8>> {
    let routes: Vec<_> = program.routes.iter().filter(|r| r.json.is_some()).collect();
    let tool = program.toolbox.as_ref().filter(|_| routes.is_empty() || rng.one_in(2));
    let (method, path, body, more) = if let Some(toolbox) = tool {
        let tool = rng.pick(&toolbox.tools)?;
        let arguments = value(rng, &tool.takes.shape.root, &tool.takes.shape, 0);
        let method =
            *rng.pick(&["tools/call", "tools/call", "tools/call", "tools/list", "server/discover"])?;
        let version = *rng.pick(&["2026-07-28", "2026-07-28", "2026-07-28", "2025-11-25", "2024-11-05"])?;
        let message = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": {
            "name": tool.name, "arguments": arguments,
            "_meta": { "io.modelcontextprotocol/protocolVersion": version, "io.modelcontextprotocol/clientCapabilities": {} },
        } });
        let token = if rng.one_in(3) { "" } else { "Authorization: Bearer 1\r\n" };
        let head = format!(
            "{token}MCP-Protocol-Version: {version}\r\nMcp-Method: {method}\r\nMcp-Name: {}\r\n",
            tool.name
        );
        ("POST", toolbox.path.to_string(), message, head)
    } else {
        let route = rng.pick(&routes)?;
        let shape = &route.json.as_ref()?.shape;
        let head = "Sec-Fetch-Site: same-origin\r\nAuthorization: Bearer 1\r\n".to_string();
        (
            route.method.name(),
            route.path.to_string().replace(['{', '}'], ""),
            value(rng, &shape.root, shape, 0),
            head,
        )
    };
    let mut body = body.to_string();
    // A name that stands twice cannot be made with `json!`.
    if rng.one_in(10) {
        body = body.replacen('{', "{\"name\":\"b\",", 1);
    }
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: application/json\r\n{more}Content-Length: {}\r\n\r\n",
        body.len()
    );
    Some((head + &body).into_bytes())
}

/// What is wrong if a body could be read in another way.
pub(super) fn one_meaning(request: &Request, program: &Program) -> Result<(), String> {
    let To::Route(at) = request.to else { return Ok(()) };
    let Some(shape) = program.routes.get(at).and_then(|r| r.json.as_ref()).map(|b| &b.shape) else {
        return Ok(());
    };
    let heap = Heap::new();
    let Ok(value) = tolerant::given(&request.body, shape, &heap, Label::U) else { return Ok(()) };
    if doom_judge::parse(request.body.as_bytes()).is_none() {
        return Err(format!("no other reader takes this for JSON: {:?}", request.body));
    }
    let text = crate::json::build(&value, shape).map_err(|d| format!("{}: {}", d.code, d.msg))?;
    let again = tolerant::given(&text, shape, &heap, Label::U).ok();
    let again = again.and_then(|v| crate::json::build(&v, shape).ok());
    if again.as_ref() == Some(&text) {
        Ok(())
    } else {
        Err(format!("JSON has two meanings: {:?}", request.body))
    }
}

/// Whether an agent can read an answer that is meant for one.
pub(super) fn readable(answer: &Answer) -> Result<(), String> {
    let json = answer.kind.ends_with("json") && answer.status != 202;
    if json
        && serde_json::from_str::<Value>(&answer.body).is_err()
        && doom_judge::parse(answer.body.as_bytes()).is_none()
    {
        return Err(format!("an answer is no JSON: {:?}", answer.body.chars().take(200).collect::<String>()));
    }
    Ok(())
}
