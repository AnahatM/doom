//! Where each hole of an HTML template stands, and so how its value must be written (SPEC.md
//! section 6.4).
//!
//! The compiler asks before it accepts a template, and the runtime asks again. This is not an HTML
//! parser: it knows the plain cases, in which every browser agrees, and refuses the rest.

use crate::url::{fill, UrlPart};

#[derive(Debug, PartialEq, Eq)]
pub enum Piece<'t> {
    Literal(&'t str),
    /// The value with this number, between tags: escaped, or as it is if it is markup.
    Markup(usize),
    /// In a title, a text area or an attribute that people read: escaped. Markup would be read as text
    /// there.
    Text(usize),
    /// In any other quoted attribute, such as the `value` of a form field: escaped.
    Attribute(usize),
    /// A quoted attribute that holds a URL with values in it.
    Url(Vec<UrlPart<&'t str, usize>>),
}

type Why = &'static str;

const IN_TAG: Why = "a value cannot be part of a tag; put it in a quoted attribute or between tags";
const UNQUOTED: Why = "put quotes around an attribute that contains a value";
const ACTIVE: Why = "a value in this element could run as code or load it";
const OPEN: Why = "the template must begin and end between tags";
const ODD: Why = "this markup is read in different ways; write '<' as &lt; and keep tags simple";

/// Their content is not markup and ends at the first matching end tag.
const RAW: [&str; 3] = ["script", "style", "iframe"];
/// As above, but character references work inside.
const TEXT: [&str; 2] = ["title", "textarea"];
/// Read by other rules than the rest of the page, or by different ones in different browsers.
const FOREIGN: [&str; 3] = ["svg", "math", "noscript"];
/// Obsolete elements that change how everything after them is read.
const GONE: [&str; 7] = ["plaintext", "xmp", "noembed", "noframes", "frameset", "frame", "applet"];
/// Every attribute of these can load or redirect to active content.
const LOADS: [&str; 7] = ["script", "link", "base", "meta", "object", "embed", "iframe"];
const URLS: [&str; 7] = ["action", "formaction", "cite", "poster", "background", "longdesc", "manifest"];
/// Attributes whose text the browser shows or reads out. Those that begin with `aria-` count too.
const SHOWN: [&str; 3] = ["title", "alt", "placeholder"];
const NEVER: [&str; 6] = ["style", "srcdoc", "srcset", "imagesrcset", "ping", "attributionsrc"];

/// Splits a template into its pieces. `parts` is the text around the holes, so it has one entry more
/// than there are holes.
pub fn scan<'t>(parts: &[&'t str]) -> Result<Vec<Piece<'t>>, Why> {
    let mut s = Scan { parts, part: 0, at: 0, from: 0, foreign: None, out: Vec::new() };
    loop {
        match s.next() {
            Next::End => break,
            Next::Hole if s.foreign.is_some() => return Err(ACTIVE),
            Next::Hole => s.hole(Piece::Markup),
            Next::Char('<') => s.tag()?,
            Next::Char(_) => s.skip(1),
        }
    }
    if s.foreign.is_some() {
        return Err("close this element in the same template");
    }
    s.flush();
    Ok(s.out)
}

enum Next {
    Char(char),
    Hole,
    End,
}

struct Scan<'t, 'p> {
    parts: &'p [&'t str],
    part: usize,
    at: usize,
    /// Start of the text of this part that is not in `out` yet.
    from: usize,
    /// The foreign element around this point, and how many of that name are open.
    foreign: Option<(&'static str, usize)>,
    out: Vec<Piece<'t>>,
}

fn space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c')
}

fn one_of(names: &[&'static str], name: &str) -> Option<&'static str> {
    names.iter().copied().find(|n| *n == name)
}

impl<'t> Scan<'t, '_> {
    fn text(&self) -> &'t str {
        self.parts.get(self.part).copied().unwrap_or_default()
    }

    /// What is left of the text before the next hole.
    fn rest(&self) -> &'t str {
        self.text().get(self.at..).unwrap_or_default()
    }

    fn next(&self) -> Next {
        match self.rest().chars().next() {
            Some(c) => Next::Char(c),
            None if self.part + 1 < self.parts.len() => Next::Hole,
            None => Next::End,
        }
    }

    fn skip(&mut self, chars: usize) {
        self.at += self.rest().chars().take(chars).map(char::len_utf8).sum::<usize>();
    }

    /// Skips what matches and returns it.
    fn take(&mut self, wanted: impl Fn(char) -> bool) -> &'t str {
        let rest = self.rest();
        let len = rest.find(|c| !wanted(c)).unwrap_or(rest.len());
        self.at += len;
        rest.get(..len).unwrap_or_default()
    }

    fn eat(&mut self, c: char) -> bool {
        let found = self.rest().starts_with(c);
        if found {
            self.skip(1);
        }
        found
    }

    /// The text of this part since `from`.
    fn since(&mut self) -> &'t str {
        let text = self.text().get(self.from..self.at).unwrap_or_default();
        self.from = self.at;
        text
    }

    fn flush(&mut self) {
        let text = self.since();
        if !text.is_empty() {
            self.out.push(Piece::Literal(text));
        }
    }

    /// Passes the hole that comes next and returns its number.
    fn pass(&mut self) -> usize {
        (self.part, self.at, self.from) = (self.part + 1, 0, 0);
        self.part - 1
    }

    fn hole(&mut self, piece: fn(usize) -> Piece<'t>) {
        self.flush();
        let hole = self.pass();
        self.out.push(piece(hole));
    }

    fn tag(&mut self) -> Result<(), Why> {
        self.skip(1);
        match self.next() {
            Next::Hole => Err(IN_TAG),
            Next::End => Err(OPEN),
            Next::Char('!') if self.foreign.is_some() => Err(ODD),
            Next::Char('!') if self.rest().starts_with("!--") => self.comment(),
            Next::Char('!') => self.doctype(),
            Next::Char('/') => {
                self.skip(1);
                let name = self.name()?;
                self.close()?;
                if let Some((open, depth)) = self.foreign.filter(|(open, _)| *open == name) {
                    self.foreign = (depth > 1).then_some((open, depth - 1));
                }
                Ok(())
            }
            Next::Char(_) => self.element(),
        }
    }

    fn comment(&mut self) -> Result<(), Why> {
        self.skip(3);
        let rest = self.rest();
        let Some(end) = rest.find("-->") else {
            return Err("a comment cannot contain a value and must end in the same template");
        };
        // A browser ends the comment early at these.
        let body = rest.get(..end).unwrap_or_default();
        if body.starts_with(['>']) || body.starts_with("->") || body.contains("--!>") {
            return Err(ODD);
        }
        self.at += end + 3;
        Ok(())
    }

    fn doctype(&mut self) -> Result<(), Why> {
        let words = self.take(|c| c != '>');
        let words: Vec<String> =
            words.split(space).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
        if words == ["!doctype", "html"] && self.eat('>') {
            Ok(())
        } else {
            Err("only <!DOCTYPE html> and comments may begin with '<!'")
        }
    }

    /// The name of a tag, in lowercase.
    fn name(&mut self) -> Result<String, Why> {
        if !self.rest().starts_with(|c: char| c.is_ascii_alphabetic()) {
            return Err(if matches!(self.next(), Next::Hole) { IN_TAG } else { ODD });
        }
        let name = self.take(|c| c.is_ascii_alphanumeric() || c == '-').to_ascii_lowercase();
        match self.next() {
            Next::Char(c) if space(c) || c == '/' || c == '>' => Ok(name),
            Next::Char(_) => Err(ODD),
            Next::Hole => Err(IN_TAG),
            Next::End => Err(OPEN),
        }
    }

    /// The rest of an end tag.
    fn close(&mut self) -> Result<(), Why> {
        self.take(space);
        match self.next() {
            Next::Char('>') => {
                self.skip(1);
                Ok(())
            }
            Next::Char(_) => Err(ODD),
            Next::Hole => Err(IN_TAG),
            Next::End => Err(OPEN),
        }
    }

    fn element(&mut self) -> Result<(), Why> {
        let name = self.name()?;
        if one_of(&GONE, &name).is_some() {
            return Err("this obsolete element changes how the rest of the page is read");
        }
        let foreign = one_of(&FOREIGN, &name);
        let raw = one_of(&RAW, &name);
        let text = one_of(&TEXT, &name);
        // Around a foreign element, only more of the same and plain elements.
        if self.foreign.is_some_and(|(open, _)| raw.is_some() || foreign.is_some_and(|f| f != open)) {
            return Err(ODD);
        }
        let holes = self.foreign.is_none() && foreign.is_none() && one_of(&LOADS, &name).is_none();
        let empty = self.attributes(holes)?;
        if empty && (raw.is_some() || text.is_some() || foreign == Some("noscript")) {
            return Err("this element needs an end tag; '/>' does not close it");
        }
        if let Some(name) = foreign.filter(|_| !empty) {
            self.foreign = Some((name, self.foreign.map_or(1, |(_, depth)| depth + 1)));
        }
        match (raw, text) {
            (Some(name), _) => self.raw(name),
            (_, Some(name)) => self.escapable(name),
            _ => Ok(()),
        }
    }

    /// The attributes up to and with the `>`. Returns whether the tag ended in `/>`.
    fn attributes(&mut self, holes: bool) -> Result<bool, Why> {
        loop {
            self.take(space);
            match self.next() {
                Next::Hole => return Err(IN_TAG),
                Next::End => return Err(OPEN),
                Next::Char('>') => {
                    self.skip(1);
                    return Ok(false);
                }
                Next::Char('/') => {
                    self.skip(1);
                    return if self.eat('>') { Ok(true) } else { Err(ODD) };
                }
                Next::Char(c) if c.is_ascii_alphabetic() || c == '_' || c == ':' => {}
                Next::Char(_) => return Err(ODD),
            }
            let name = self.take(|c| c.is_ascii_alphanumeric() || "_:.-".contains(c)).to_ascii_lowercase();
            let spaced = !self.take(space).is_empty();
            if self.eat('=') {
                self.take(space);
                match self.next() {
                    Next::Char(quote @ ('"' | '\'')) => self.quoted(quote, &name, holes)?,
                    _ => {
                        let value = self.take(|c| !space(c) && c != '>');
                        if value.contains(['"', '\'', '`', '<', '=']) {
                            return Err(ODD);
                        }
                        match self.next() {
                            Next::Hole => return Err(UNQUOTED),
                            Next::End => return Err(OPEN),
                            Next::Char(_) if value.is_empty() => return Err(ODD),
                            Next::Char(_) => {}
                        }
                    }
                }
            } else if spaced {
                continue;
            }
            match self.next() {
                Next::Char(c) if space(c) || c == '/' || c == '>' => {}
                Next::Char(_) => return Err(ODD),
                Next::Hole => return Err(IN_TAG),
                Next::End => return Err(OPEN),
            }
        }
    }

    fn quoted(&mut self, quote: char, name: &str, holes: bool) -> Result<(), Why> {
        self.skip(1);
        self.flush();
        let mut value = Vec::new();
        loop {
            let text = self.take(|c| c != quote);
            if self.foreign.is_some() && text.contains('<') {
                return Err(ODD);
            }
            let text = self.since();
            if !text.is_empty() {
                value.push(UrlPart::Literal(text));
            }
            match self.next() {
                Next::Char(_) => break,
                Next::End => return Err(OPEN),
                Next::Hole if !holes => return Err(ACTIVE),
                Next::Hole => value.push(UrlPart::Value(self.pass())),
            }
        }
        self.skip(1);
        if !value.iter().any(|p| matches!(p, UrlPart::Value(_))) {
            self.out.extend(value.into_iter().filter_map(|p| match p {
                UrlPart::Literal(text) => Some(Piece::Literal(text)),
                UrlPart::Value(_) => None,
            }));
            return Ok(());
        }
        if name.starts_with("on") || NEVER.contains(&name) {
            return Err("a value in this attribute could run as code or load it");
        }
        // Names an author made up are judged by what they seem to hold, such as `data-url`.
        if URLS.contains(&name) || ["url", "uri", "src", "href"].iter().any(|s| name.contains(s)) {
            check_url(&value)?;
            self.out.push(Piece::Url(value));
        } else {
            self.out.extend(value.into_iter().map(|p| match p {
                UrlPart::Literal(text) => Piece::Literal(text),
                UrlPart::Value(hole) if SHOWN.contains(&name) || name.starts_with("aria-") => {
                    Piece::Text(hole)
                }
                UrlPart::Value(hole) => Piece::Attribute(hole),
            }));
        }
        Ok(())
    }

    /// The content of a raw element, up to and with its end tag.
    fn raw(&mut self, name: &str) -> Result<(), Why> {
        let rest = self.rest();
        let end = rest.match_indices("</").map(|(at, _)| at).find(|at| {
            rest.get(at + 2..at + 2 + name.len()).is_some_and(|found| found.eq_ignore_ascii_case(name))
        });
        let Some(end) = end else {
            return Err(if self.part + 1 < self.parts.len() { ACTIVE } else { OPEN });
        };
        // In a script, `<!--` can make the browser skip the end tag.
        if rest.get(..end).is_some_and(|body| body.contains("<!--")) {
            return Err(ODD);
        }
        self.at += end + 2 + name.len();
        self.close()
    }

    /// The content of a title or a text area, up to and with its end tag.
    fn escapable(&mut self, name: &str) -> Result<(), Why> {
        loop {
            self.take(|c| c != '<');
            match self.next() {
                Next::Hole if self.foreign.is_some() => return Err(ACTIVE),
                Next::Hole => self.hole(Piece::Text),
                Next::End => return Err(OPEN),
                Next::Char(_) => {
                    self.skip(1);
                    if !self.eat('/') || self.name()? != name {
                        return Err(ODD);
                    }
                    return self.close();
                }
            }
        }
    }
}

/// What can be decided about a URL before its values are known.
fn check_url(value: &[UrlPart<&str, usize>]) -> Result<(), Why> {
    // A browser decodes `&#58;` to `:` and `&#47;` to `/`, so before the query there is no `&`.
    let mut query = false;
    for text in value.iter().filter_map(|p| match p {
        UrlPart::Literal(text) => Some(*text),
        UrlPart::Value(_) => None,
    }) {
        for c in text.chars() {
            query |= c == '?' || c == '#';
            if c == '\\' || c.is_ascii_control() || c == ' ' || (c == '&' && !query) {
                return Err("in a URL with a value, write neither spaces nor '\\', and '&' only after a '?'");
            }
        }
    }
    if let [UrlPart::Literal(_), ..] = value {
        let sample: Vec<UrlPart<&str, &str>> = value
            .iter()
            .map(|p| match p {
                UrlPart::Literal(text) => UrlPart::Literal(*text),
                UrlPart::Value(_) => UrlPart::Value("x"),
            })
            .collect();
        if fill(&sample).is_none() {
            return Err(
                "a value cannot choose the host of a URL, and the scheme must be http, https or mailto",
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `~` stands for a hole. Shows each hole as `{markup}`, `{text}`, `{attribute}` or `{url}`.
    fn shown(template: &str) -> Result<String, Why> {
        let parts: Vec<&str> = template.split('~').collect();
        let pieces = scan(&parts)?;
        let mut next = 0;
        let mut number = |n: usize, kind: &'static str| {
            assert_eq!(n, next, "{template}");
            next += 1;
            kind
        };
        let mut out = String::new();
        for p in pieces {
            match p {
                Piece::Literal(t) => out.push_str(t),
                Piece::Markup(n) => out.push_str(number(n, "{markup}")),
                Piece::Text(n) => out.push_str(number(n, "{text}")),
                Piece::Attribute(n) => out.push_str(number(n, "{attribute}")),
                Piece::Url(parts) => {
                    for p in parts {
                        out.push_str(match p {
                            UrlPart::Literal(t) => t,
                            UrlPart::Value(n) => number(n, "{url}"),
                        });
                    }
                }
            }
        }
        assert_eq!(next, parts.len() - 1, "{template}");
        Ok(out)
    }

    #[test]
    fn holes_are_known_by_their_place() {
        for (template, places) in [
            ("", ""),
            ("~", "{markup}"),
            ("<p>~~</p>", "<p>{markup}{markup}</p>"),
            ("<p title=\"a ~ b\" class='~'>", "<p title=\"a {text} b\" class='{attribute}'>"),
            (
                "<img ALT='~' aria-label='~' data-title='~'>",
                "<img ALT='{text}' aria-label='{text}' data-title='{attribute}'>",
            ),
            ("<a href='~'>~</a>", "<a href='{url}'>{markup}</a>"),
            ("<a href=\"/u/~?a=~&b=~\">", "<a href=\"/u/{url}?a={url}&b={url}\">"),
            ("<div data-user='~' data-url='~'/>", "<div data-user='{attribute}' data-url='{url}'/>"),
            ("<title>a ~</title ><b>~</b>", "<title>a {text}</title ><b>{markup}</b>"),
            ("<textarea rows=3>~</textarea>", "<textarea rows=3>{text}</textarea>"),
            (
                "<!DOCTYPE html><!-- it's --><input disabled value='~'>",
                "<!DOCTYPE html><!-- it's --><input disabled value='{attribute}'>",
            ),
            ("<script>if (a</b) x='<p>'</SCRIPT>~", "<script>if (a</b) x='<p>'</SCRIPT>{markup}"),
            ("<style>p > b {}</style>~", "<style>p > b {}</style>{markup}"),
            (
                "<svg><svg><title>x</title><path d='M0 0'/></svg></svg>~",
                "<svg><svg><title>x</title><path d='M0 0'/></svg></svg>{markup}",
            ),
            ("<svg/>~", "<svg/>{markup}"),
            ("a &amp; b > c ~", "a &amp; b > c {markup}"),
            ("<input value = '~' >", "<input value = '{attribute}' >"),
        ] {
            assert_eq!(shown(template).as_deref(), Ok(places));
        }
    }

    #[test]
    fn everything_else_is_refused() {
        for bad in [
            // Tags and attributes.
            "<~>",
            "</~>",
            "<p~>",
            "<p ~>",
            "<p ~='x'>",
            "<p a~='x'>",
            "<p title=~>",
            "<p title=a~>",
            "<p title= ~>",
            "<p title='x'~>",
            "<p title='x'class='~'>",
            "<p title~>",
            "<p / title='~'>",
            "<p \"~\">",
            "<p title=\"x\" \"~\">",
            "<p a=b=~>",
            "<p =~>",
            "<p title=`~`>",
            "<p title=<~>",
            // Code.
            "<p onclick='~'>",
            "<p ONCLICK='f(~)'>",
            "<p style='color:~'>",
            "<img srcset='~'>",
            "<a ping='~'>",
            "<script>~</script>",
            "<script>'</b>~'</script>",
            "<style>~</style>",
            "<script src='~'></script>",
            "<link href='~'>",
            "<base href='~'>",
            "<meta http-equiv='refresh' content='0;url=~'>",
            "<object data='~'></object>",
            "<embed src='~'>",
            "<iframe src='~'></iframe>",
            "<iframe>~</iframe>",
            "<iframe srcdoc='~'></iframe>",
            // Elements with rules of their own.
            "<svg>~</svg>",
            "<svg a='~'/>",
            "<svg><a href='~'/></svg>",
            "<svg><title>~</title></svg>",
            "<svg><svg/>~</svg>",
            "<math>~</math>",
            "<noscript>~</noscript>",
            "<svg>",
            "<noscript>",
            "<noscript><p title='</noscript>'></noscript>~",
            "<noscript><!-- </noscript> -->~",
            "<svg><style></svg>",
            "<svg><![CDATA[</svg>]]>~",
            "<svg><math></math></svg>",
            "<noscript/>~",
            "<plaintext>~",
            "<xmp>~</xmp>",
            "<noembed></noembed>~",
            "<noframes></noframes>~",
            // Where a browser and a quick look disagree.
            "<!-- ~ -->",
            "<!--> ~ -->",
            "<!---> ~ -->",
            "<!-- a --!> ~ -->",
            "<!-- ",
            "<!x ~>",
            "<!DOCTYPE ~>",
            "<?x ~ ?>",
            "a < ~",
            "<~",
            "a <",
            "<3 ~",
            "</ p>~",
            "</p title='~'>",
            "<title><b>~</b></title>",
            "<title/>~",
            "<script/>~",
            "<textarea>~",
            "<script><!-- <script> </script> ~",
            "<script>x",
            // Unfinished templates.
            "<p",
            "<p title",
            "<p title='",
            "<p title='~",
            "<p title=",
            "</p",
            "</script",
            "<p /",
            "<title>",
            // URLs.
            "<a href='https://~/'>",
            "<a href='https://a.example~/'>",
            "<a href='//~'>",
            "<a href='/\\~'>",
            "<a href='javascript:~'>",
            "<a href='~&#58;~'>",
            "<a href='/&#47;~'>",
            "<a href='/&sol;~'>",
            "<a href='/ /~'>",
            "<a href='/\t/~'>",
            "<a href=' ~'>",
            "<img src='data:~'>",
            "<form action='x:~'>",
            "<a xlink:href='x:~'>",
            "<b data-src='x:~'>",
        ] {
            assert!(shown(bad).is_err(), "{bad}");
        }
    }
}
