//! Pages that change without a reload (SPEC.md section 14.15). The one script that a page may run is made here, and the
//! browser knows it by its digest. A program can neither add one nor change this one.

use crate::doom::Res;
use crate::password::base64;
use crate::request::{Fields, Refused, FORGED, MALFORMED};
use crate::serve::Answer;
use doom_code::route::{Live, Method, Route};
use doom_code::{sha256_hex, unhex};
use std::num::NonZero;
use std::sync::OnceLock;

/// The header with which the script asks, and in which the answer says that it is a page for the script.
pub(crate) const HEADER: &str = "doom-live";

/// Of the pages only: `file` and `json` answer with something else.
pub(crate) const PAGE: &str = "text/html; charset=utf-8";

/// Why the script asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Somebody used a link or a form.
    Page,
    /// Nobody did, so it does not count as a use of the session.
    Refresh,
}

impl Asked {
    /// For the audit.
    pub fn name(self) -> &'static str {
        match self {
            Asked::Page => "page",
            Asked::Refresh => "refresh",
        }
    }
}

/// Tells the script whether the same person as before is signed in. Made from the token of the session, which nobody can
/// find out from it, and not from a name.
pub(crate) type Who = NonZero<u32>;

/// What the script has to do with an answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Part {
    #[default]
    None,
    /// It stands at the end of the page.
    Has,
    /// It asked for the page. It hears which method was answered, after how many seconds to ask again, and for whom.
    Gets(Method, Option<NonZero<u32>>, Option<Who>),
}

impl Part {
    /// The header for the script.
    pub fn header(&self) -> Option<String> {
        let Part::Gets(method, seconds, who) = self else { return None };
        let every = seconds.map(|n| format!(" {n}")).unwrap_or_default();
        let who = who.map(|who| format!("Doom-Session: {who:08x}\r\n")).unwrap_or_default();
        Some(format!("Doom-Live: {}{every}\r\n{who}", method.name()))
    }
}

/// Whether a request comes from the script, and may. `live` says whether its route is live. No other site can send this
/// header, because the browser would have to ask the server for a permission that it never gives.
pub(crate) fn asked(
    header: Option<&str>,
    site: Option<&str>,
    method: Method,
    live: bool,
) -> Result<Option<Asked>, Refused> {
    let asked = match header {
        None => return Ok(None),
        Some("page") => Asked::Page,
        Some("refresh") if method.only_reads() => Asked::Refresh,
        Some(_) => return Err(MALFORMED),
    };
    if site.is_some_and(|site| site != "same-origin") {
        return Err(FORGED);
    }
    match (live, method.only_reads()) {
        (true, _) => Ok(Some(asked)),
        (false, true) => Err(Refused(406, "not a live page")),
        // Its own status, so that the script knows that nothing was run and the browser may send the form.
        (false, false) => Err(Refused(412, "not a live route")),
    }
}

/// A line of the script without the blanks that only people need: those beside a sign, outside of a text in quotes. No
/// quote stands anywhere else in it.
fn squeezed(line: &str) -> String {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
    let mut out = String::with_capacity(line.len());
    let mut quoted = false;
    let mut left = line.trim().chars().peekable();
    while let Some(c) = left.next() {
        quoted ^= c == '\'';
        if c != ' ' || quoted || (word(out.chars().last()) && word(left.peek().copied())) {
            out.push(c);
        }
    }
    out
}

/// The script as it is sent, without comments and needless blanks, and its digest for the policy.
fn script() -> &'static (String, String) {
    static SCRIPT: OnceLock<(String, String)> = OnceLock::new();
    SCRIPT.get_or_init(|| {
        let lines = include_str!("live.js").lines().map(squeezed);
        let mut text = String::new();
        for line in lines.filter(|l| !l.is_empty() && !l.starts_with("//")) {
            // A new line ends a statement, which these signs do as well, or show that it goes on.
            if !text.is_empty() && !text.ends_with([';', '{', '(', ',']) && !line.starts_with('}') {
                text.push('\n');
            }
            text.push_str(&line);
        }
        let digest = unhex::<32>(&sha256_hex(text.as_bytes())).unwrap_or_default();
        (text, format!("{}=", base64(&digest)))
    })
}

/// What a page may do that has the script: run just this text and ask this server. Nothing on it can turn a text into
/// markup or code, because no policy for trusted types may be made.
pub(crate) fn policy() -> String {
    format!(
        "script-src 'sha256-{}'; connect-src 'self'; require-trusted-types-for 'script'; trusted-types 'none'; ",
        script().1
    )
}

/// The answer of a live route: with the script for a browser that opens the page, or marked for the script that asks for it.
pub(crate) fn finish(
    mut answer: Answer,
    route: &Route,
    asked: Option<Asked>,
    who: Option<Who>,
) -> Res<Answer> {
    if route.live == Live::No || answer.kind != PAGE {
        return Ok(answer);
    }
    let seconds = if let Live::Every(seconds) = route.live { Some(seconds) } else { None };
    if asked.is_some() {
        answer.live = Part::Gets(route.method, seconds.and_then(NonZero::new), who);
    } else if route.method.only_reads() {
        // A template ends between tags, so this is an element of its own wherever the page ends.
        let every = seconds.map(|n| format!(" data-every=\"{n}\"")).unwrap_or_default();
        let who = who.map(|who| format!(" data-session=\"{who:08x}\"")).unwrap_or_default();
        answer.body.push_str(&format!("<script{every}{who}>{}</script>", script().0));
        answer.live = Part::Has;
    }
    Ok(answer)
}

/// Takes the header out of a request, so that a program answers the script as it answers everybody.
pub(crate) fn take(headers: &mut Fields) -> Option<String> {
    headers.remove(HEADER)
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
