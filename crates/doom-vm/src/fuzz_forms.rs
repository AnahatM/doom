//! Random forms with files. Whatever the server accepts means one thing only: written down again as a browser
//! would write it, it is read as the same fields and files.

use super::{garble, Rng, MARKUP, PATHS};
use crate::multipart::Files;
use crate::request::{Fields, Request};
use crate::wire::Source;
use doom_code::route::Route;
use serde_json::{json, Value};

const BOUNDARY: &str = "aB3--c";

/// Lets a route take files, and gives its handler one more parameter.
pub(super) fn take_files(rng: &mut Rng, body: &mut Value) -> Option<()> {
    let routes = body.get_mut("routes")?.as_array_mut()?;
    let at = rng.below(routes.len());
    let route = routes.get_mut(at)?.as_object_mut()?;
    route.insert("method".into(), json!(if rng.one_in(2) { "PUT" } else { "POST" }));
    if route.insert("upload".into(), json!(true)).is_some() {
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

/// Another kind of log-in, or a route that asks for the password again. Some of these the judge refuses.
pub(super) fn other_login(rng: &mut Rng, body: &mut Value) -> Option<()> {
    if rng.one_in(2) {
        let routes = body.get_mut("routes")?.as_array_mut()?;
        let at = rng.below(routes.len());
        let route = routes.get_mut(at)?.as_object_mut()?;
        if route.remove("fresh").is_none() {
            route.insert("fresh".into(), json!(rng.pick(&["10s", "5m", "8h"])?));
        }
        return Some(());
    }
    let login = body.get_mut("login")?.as_object_mut()?;
    match rng.below(4) {
        0 => drop(login.insert("second_factor".into(), json!(rng.pick(&["allowed", "required"])?))),
        1 => drop(login.remove("second_factor")),
        2 => drop(login.remove("open")),
        _ => drop(login.insert("open".into(), json!(true))),
    }
    Some(())
}

fn part(rng: &mut Rng) -> Vec<u8> {
    const NAMES: [&str; 6] = ["photo", "a", "title", "password", "_charset_", "\u{e9}"];
    const TYPES: [&str; 4] =
        ["", "\r\nContent-Type: image/png", "\r\nContent-Type: text/plain; charset=utf-7", "\r\nX: y"];
    const CONTENTS: [&[u8]; 8] = [
        b"",
        b"\x89PNG\r\n\x1a\n<zq9 x='\"&>",
        b"\xff\xd8\xff\xe0",
        b"PK\x03\x04",
        b"--aB3--",
        b"\r\n--aB3--cd",
        b"text\r\n",
        b"\0\0\0\x18ftypisom\0\0\0\0isomavif",
    ];
    let name = rng.pick(&NAMES).unwrap();
    let shown = [MARKUP.replace('"', ""), PATHS[2].into(), "a.png".into(), String::new()];
    let file = match rng.pick(&shown).filter(|_| !rng.one_in(3)) {
        Some(shown) => format!("; filename=\"{shown}\"{}", rng.pick(&TYPES).unwrap()),
        None => String::new(),
    };
    let head = format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"{file}\r\n\r\n");
    [head.as_bytes(), rng.pick(&CONTENTS).unwrap(), b"\r\n"].concat()
}

/// A request with files for one of the routes that take them, mostly in order.
pub(super) fn request(rng: &mut Rng, routes: &[Route], port: &str) -> Option<Vec<u8>> {
    let routes: Vec<&Route> = routes.iter().filter(|r| r.upload).collect();
    let route = rng.pick(&routes)?;
    let mut body: Vec<u8> = (0..rng.below(4)).flat_map(|_| part(rng)).collect();
    body.extend(format!("--{BOUNDARY}--\r\n").bytes());
    if rng.one_in(3) {
        garble(rng, &mut body);
    }
    let path = route.path.to_string().replace(['{', '}'], "");
    let head = format!(
        "{} {path} HTTP/1.1\r\nHost: localhost:{port}\r\nSec-Fetch-Site: same-origin\r\n\
         Content-Type: multipart/form-data; boundary={BOUNDARY}\r\nContent-Length: {}\r\n\r\n",
        route.method.name(),
        body.len()
    );
    Some([head.into_bytes(), body].concat())
}

fn written(fields: &Fields, files: &Files) -> Vec<u8> {
    let mut out = Vec::new();
    let mut add = |head: String, content: &[u8]| {
        let head = format!("--{BOUNDARY}\r\nContent-Disposition: form-data; {head}\r\n\r\n");
        out.extend([head.as_bytes(), content, b"\r\n"].concat());
    };
    for (name, value) in fields {
        add(format!("name=\"{name}\""), value.as_bytes());
    }
    for (name, file) in files {
        add(format!("name=\"{name}\"; filename=\"{}\"", file.name), file.bytes());
    }
    out.extend(format!("--{BOUNDARY}--").bytes());
    out
}

/// What is wrong if the form of a request could be read in another way.
pub(super) fn one_meaning(request: &Request) -> Result<(), String> {
    if !request.files.is_empty() {
        let again = written(&request.form, &request.files);
        let mut stream = again.as_slice();
        let read = crate::multipart::read(
            &mut Source::new(&mut stream),
            again.len(),
            BOUNDARY,
            &crate::room::Room::new(crate::multipart::ALL),
        );
        if read.as_ref().map(|(form, files)| (form, files)) != Ok((&request.form, &request.files)) {
            return Err(format!("a form has two meanings: {:?} {:?}", request.form, request.files));
        }
    }
    Ok(())
}
