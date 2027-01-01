//! Random live routes and the requests of their script, and what must hold for every answer.

use super::Rng;
use crate::live::{Asked, Part};
use crate::request::{Request, To};
use crate::serve::Answer;
use doom_code::route::{Live, Method, Route};
use serde_json::{json, Value};

/// Makes a route live, mostly in a form that the judge accepts.
pub(super) fn make(rng: &mut Rng, body: &mut Value) -> Option<()> {
    let routes = body.get_mut("routes")?.as_array_mut()?;
    let at = rng.below(routes.len());
    let forms = [
        json!(true),
        json!(true),
        json!("10s"),
        json!("1d"),
        json!(false),
        json!("9s"),
        json!(10),
        json!("60s"),
    ];
    let form = rng.pick(&forms).cloned()?;
    routes.get_mut(at)?.as_object_mut()?.insert("live".into(), form);
    Some(())
}

/// Adds the header of the script to a request.
pub(super) fn ask(rng: &mut Rng, raw: &mut Vec<u8>) {
    const ASKED: [&str; 6] = ["page", "page", "refresh", "", "Page", "page\r\nDoom-Live: page"];
    const SITES: [&str; 4] = ["", "", "\r\nSec-Fetch-Site: same-origin", "\r\nSec-Fetch-Site: cross-site"];
    let Some(at) = raw.windows(2).position(|w| w == b"\r\n") else { return };
    let (asked, site) = (rng.pick(&ASKED).unwrap_or(&""), rng.pick(&SITES).unwrap_or(&""));
    raw.splice(at..at, format!("\r\nDoom-Live: {asked}{site}").into_bytes());
}

/// The script stands only on pages of live routes, and only answers to it say so.
pub(super) fn sound(answer: &Answer, request: &Request, routes: &[Route]) -> Result<(), String> {
    let route = if let To::Route(at) = request.to { routes.get(at) } else { None };
    let live = route.is_some_and(|r| r.live != Live::No);
    let bytes = answer.bytes(false, false);
    let head = String::from_utf8_lossy(&bytes);
    let head = head.split("\r\n\r\n").next().unwrap_or_default();
    if head.contains("script-src") != (answer.live == Part::Has)
        || head.contains("Doom-Live:") != matches!(answer.live, Part::Gets(..))
    {
        return Err("the headers of a live page do not fit it".into());
    }
    let page = answer.kind.starts_with("text/html") && answer.file.is_none();
    let opened = live && page && request.live.is_none() && route.is_some_and(|r| r.method == Method::Get);
    if (answer.live == Part::Has) != opened {
        return Err("a script stands where none was declared, or is missing".into());
    }
    if matches!(answer.live, Part::Gets(..)) != (live && page && request.live.is_some())
        || (request.live.is_some() && !live)
    {
        return Err("an answer says that it is for the script, and is not".into());
    }
    if request.headers.keys().any(|name| name == crate::live::HEADER) {
        return Err("the program sees whether the script asks".into());
    }
    if request.live == Some(Asked::Refresh) && !request.only_reads() {
        return Err("a page asks for itself with a method that changes something".into());
    }
    Ok(())
}
