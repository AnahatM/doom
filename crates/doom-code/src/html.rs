//! Where each hole of an HTML template stands, and so how its value must be written (SPEC.md
//! section 6.4).
//!
//! The compiler asks before it accepts a template, and the runtime asks again. This is not an HTML
//! parser: it knows the plain cases, in which every browser agrees, and refuses the rest.

use crate::url::{fill, UrlPart};
use std::ops::Range;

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

/// ` title="{x}"`: an attribute with one value and nothing else, which can say that the attribute is left out.
#[derive(Debug, PartialEq, Eq)]
pub struct Whole<'t> {
    pub name: &'t str,
    /// Whether it says something by being there. Its value is a Bool.
    pub flag: bool,
    pub hole: usize,
    /// Where its value stands among the pieces. The text before it ends with the attribute up to its first
    /// quote, and the text after it begins with the other one.
    pub piece: usize,
    /// How many bytes of the text before belong to the attribute, with the space in front of it, so that
    /// nothing of it stays behind.
    pub lead: usize,
    /// The space and the name, which is all of an attribute that is there or not.
    pub bare: &'t str,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Template<'t> {
    pub pieces: Vec<Piece<'t>>,
    pub whole: Vec<Whole<'t>>,
    /// Whether a value stands in a `<meta>`.
    pub meta: bool,
    /// An attribute that is there or not, if its value is not one hole.
    pub mixed: Option<&'t str>,
    /// Markup inside of an element in which a form does not stay whole, with the name of the element.
    pub caught: Vec<(usize, &'static str)>,
    /// Whether it changes where the addresses of the page lead.
    pub base: bool,
}

type Why = &'static str;

const IN_TAG: Why =
    "a value cannot be part of a tag; put it in a quoted attribute or between tags. An attribute that is \
                     there or not takes a Bool, as in required=\"{x}\"";
const UNQUOTED: Why = "put quotes around an attribute that contains a value";
const ACTIVE: Why = "a value in this element could run as code or load it";
const OPEN: Why = "the template must begin and end between tags";
const ODD: Why = "this markup is read in different ways; write '<' as &lt; and keep tags simple";

const IN_FOREIGN: Why = "no value can stand inside of <svg>, <math> or <noscript>, because browsers read these by rules \
     of their own; choose between whole pictures with 'match', each with its <svg>, or draw with CSS, with the charts of \
     ui such as ui.lines, or with a picture file in an <img>";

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
/// A form in one of these loses its beginning, sends what is typed into it elsewhere, or is no part of the page. The
/// last ones only make it hard to use.
const CATCHES: [&str; 13] = [
    "form", "select", "datalist", "button", "template", "table", "object", "a", "marquee", "label", "audio",
    "video", "canvas",
];
/// A table while one of its cells is open, where everything stays as it is.
const CELL: &str = "td";
const CELLS: [&str; 3] = ["td", "th", "caption"];
/// What ends a cell without its end tag.
const ROWS: [&str; 6] = ["tr", "tbody", "thead", "tfoot", "col", "colgroup"];
/// What stands for an element that ends in another order than it began. Browsers do not agree with the source then.
const CROOKED: &str = "an element that ends inside of another one";
const NEVER: [&str; 6] = ["style", "srcdoc", "srcset", "imagesrcset", "ping", "attributionsrc"];
/// Attributes that say something by being there, whatever their value is.
const FLAGS: [&str; 21] = [
    "autofocus",
    "autoplay",
    "checked",
    "controls",
    "default",
    "disabled",
    "formnovalidate",
    "hidden",
    "inert",
    "ismap",
    "itemscope",
    "loop",
    "multiple",
    "muted",
    "novalidate",
    "open",
    "playsinline",
    "readonly",
    "required",
    "reversed",
    "selected",
];

/// What a `<meta>` may be about if a value stands in it. Nothing here changes what a browser does with the page.
const ABOUT: [&str; 19] = [
    "description",
    "author",
    "keywords",
    "application-name",
    "theme-color",
    "og:title",
    "og:description",
    "og:site_name",
    "og:type",
    "og:locale",
    "og:image:alt",
    "article:author",
    "article:section",
    "article:tag",
    "article:published_time",
    "article:modified_time",
    "twitter:title",
    "twitter:description",
    "twitter:image:alt",
];
/// The same where the content is a URL.
const ABOUT_URL: [&str; 3] = ["og:url", "og:image", "twitter:image"];
/// What else such a `<meta>` may have.
const BESIDE: [&str; 3] = ["id", "lang", "media"];
const META: Why =
    "a value in <meta> is only possible in the content of a description, author, keywords, og:title or \
                   similar name, which the same tag has once, and never with http-equiv";

/// Splits a template into its pieces. `parts` is the text around the holes, so it has one entry more
/// than there are holes.
pub fn scan<'t>(parts: &[&'t str]) -> Result<Template<'t>, Why> {
    let out = Template {
        pieces: Vec::new(),
        whole: Vec::new(),
        meta: false,
        mixed: None,
        caught: Vec::new(),
        base: false,
    };
    let mut s = Scan { parts, part: 0, at: 0, from: 0, foreign: None, open: Vec::new(), outside: 0, out };
    loop {
        match s.next() {
            Next::End => break,
            Next::Hole if s.foreign.is_some() => return Err(IN_FOREIGN),
            Next::Hole => {
                let caught = s.open.iter().rfind(|name| **name != CELL).map(|name| (s.part, *name));
                s.out.caught.extend(caught);
                s.hole(Piece::Markup);
            }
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

/// Whether a form stays whole in a page, with the text before it and after it. This is for a form of the runtime,
/// into which people type what no program may see.
pub fn holds_form(before: &str, after: &str) -> Result<(), Why> {
    let found = scan(&[before, after])?;
    if found.base {
        return Err("a page with this form cannot have <base>");
    }
    match (found.caught.as_slice(), found.pieces.iter().any(|p| matches!(p, Piece::Markup(_)))) {
        ([], true) => Ok(()),
        _ => Err("the form does not stay whole at this place"),
    }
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
    /// The elements of [`CATCHES`] around this point, the innermost one last.
    open: Vec<&'static str>,
    /// How many of them are outside of the foreign element.
    outside: usize,
    out: Template<'t>,
}

/// What the attributes of a `<meta>` say.
#[derive(Default)]
struct Meta<'t> {
    /// Each `name` and `property`, with its text.
    about: Vec<Option<&'t str>>,
    contents: usize,
    /// Whether it has an attribute that does not belong beside a value.
    strange: bool,
    /// A content with values, and where in the template it stands.
    content: Option<(usize, Vec<UrlPart<&'t str, usize>>)>,
}

impl<'t> Meta<'t> {
    fn saw(&mut self, name: &str, text: Option<&'t str>) {
        match name {
            "name" | "property" => self.about.push(text),
            "content" => self.contents += 1,
            _ => self.strange |= !BESIDE.contains(&name),
        }
    }

    /// The pieces of the content, if it may have values.
    fn pieces(&self, value: Vec<UrlPart<&'t str, usize>>) -> Result<Vec<Piece<'t>>, Why> {
        let about = match self.about.as_slice() {
            [Some(about)] if self.contents == 1 && !self.strange => about.to_ascii_lowercase(),
            _ => return Err(META),
        };
        if ABOUT_URL.contains(&about.as_str()) {
            check_url(&value)?;
            return Ok(vec![Piece::Url(value)]);
        }
        ABOUT.contains(&about.as_str()).then(|| texts(value, Piece::Text)).ok_or(META)
    }
}

/// Each value of an attribute that holds no URL as a piece of this kind.
fn texts<'t>(value: Vec<UrlPart<&'t str, usize>>, kind: fn(usize) -> Piece<'t>) -> Vec<Piece<'t>> {
    let piece = |p| match p {
        UrlPart::Literal(text) => Piece::Literal(text),
        UrlPart::Value(hole) => kind(hole),
    };
    value.into_iter().map(piece).collect()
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
        self.literal(text);
    }

    fn literal(&mut self, text: &'t str) {
        if !text.is_empty() {
            self.out.pieces.push(Piece::Literal(text));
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
        self.out.pieces.push(piece(hole));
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
                if let Some(ended) = one_of(&CATCHES, &name) {
                    self.ended(ended);
                } else if one_of(&CELLS, &name).is_some() || one_of(&ROWS, &name).is_some() {
                    self.cell(CELL, "table");
                }
                if let Some((open, depth)) = self.foreign.filter(|(open, _)| *open == name) {
                    self.foreign = (depth > 1).then_some((open, depth - 1));
                    if self.foreign.is_none() && self.open.len() != self.outside {
                        self.open.push(CROOKED);
                    }
                }
                Ok(())
            }
            Next::Char(_) => self.element(),
        }
    }

    /// Passes the end of such an element. One that ends out of order leaves a mark that nothing ends, because some
    /// browsers ignore it.
    fn ended(&mut self, name: &'static str) {
        let least = if self.foreign.is_some() { self.outside } else { 0 };
        if name == "table" {
            self.cell(CELL, "table");
        }
        if self.open.len() > least && self.open.last() == Some(&name) {
            self.open.pop();
        } else if !(self.open.is_empty() && least == 0) {
            self.open.push(CROOKED);
        }
    }

    /// Enters or leaves a cell of the innermost table, if nothing else is open in it.
    fn cell(&mut self, from: &str, to: &'static str) {
        self.open.last_mut().into_iter().filter(|name| **name == from).for_each(|name| *name = to);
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
        let mut meta = (self.foreign.is_none() && name == "meta").then(Meta::default);
        let plain = self.foreign.is_none() && foreign.is_none() && one_of(&LOADS, &name).is_none();
        let around = self.foreign.is_some() || foreign.is_some();
        let empty = self.attributes(plain || meta.is_some(), &mut meta).map_err(|why| {
            if around && why == ACTIVE {
                IN_FOREIGN
            } else {
                why
            }
        })?;
        self.out.base |= name == "base";
        // A `/>` does not end them.
        self.open.extend(one_of(&CATCHES, &name));
        if one_of(&ROWS, &name).is_some() {
            self.cell(CELL, "table");
        } else if one_of(&CELLS, &name).is_some() {
            self.cell("table", CELL);
        }
        if let Some((at, value)) = meta.as_mut().and_then(|m| m.content.take()) {
            let pieces = meta.map_or(Err(META), |m| m.pieces(value))?;
            self.out.pieces.splice(at..at, pieces);
            self.out.meta = true;
        }
        if empty && (raw.is_some() || text.is_some() || foreign == Some("noscript")) {
            return Err("this element needs an end tag; '/>' does not close it");
        }
        if let Some(name) = foreign.filter(|_| !empty) {
            if self.foreign.is_none() {
                self.outside = self.open.len();
            }
            self.foreign = Some((name, self.foreign.map_or(1, |(_, depth)| depth + 1)));
        }
        match (raw, text) {
            (Some(name), _) => self.raw(name),
            (_, Some(name)) => self.escapable(name),
            _ => Ok(()),
        }
    }

    /// The attributes up to and with the `>`. Returns whether the tag ended in `/>`.
    fn attributes(&mut self, holes: bool, meta: &mut Option<Meta<'t>>) -> Result<bool, Why> {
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
            let start = self.at;
            let name = self.take(|c| c.is_ascii_alphanumeric() || "_:.-".contains(c));
            let spelled = start..self.at;
            let name = name.to_ascii_lowercase();
            let spaced = !self.take(space).is_empty();
            if self.eat('=') {
                self.take(space);
                match self.next() {
                    Next::Char(quote @ ('"' | '\'')) => self.quoted(quote, (&name, spelled), holes, meta)?,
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
                        meta.iter_mut().for_each(|m| m.saw(&name, Some(value)));
                    }
                }
            } else {
                meta.iter_mut().for_each(|m| m.saw(&name, None));
                if spaced {
                    continue;
                }
            }
            match self.next() {
                Next::Char(c) if space(c) || c == '/' || c == '>' => {}
                Next::Char(_) => return Err(ODD),
                Next::Hole => return Err(IN_TAG),
                Next::End => return Err(OPEN),
            }
        }
    }

    /// An attribute from its first quote on. `name` is in lowercase, and stands at `spelled`.
    fn quoted(
        &mut self,
        quote: char,
        (name, spelled): (&str, Range<usize>),
        holes: bool,
        meta: &mut Option<Meta<'t>>,
    ) -> Result<(), Why> {
        self.skip(1);
        let (all, begun, opened) = (self.text(), self.from, self.at);
        let mut value = Vec::new();
        loop {
            let text = self.take(|c| c != quote);
            if self.foreign.is_some() && text.contains('<') {
                return Err(ODD);
            }
            match self.next() {
                Next::Char(_) if value.is_empty() => {
                    // Without a value it is a part of the text around it.
                    self.skip(1);
                    meta.iter_mut().for_each(|m| m.saw(name, Some(text)));
                    return Ok(());
                }
                Next::End => return Err(OPEN),
                Next::Hole if !holes => return Err(ACTIVE),
                Next::Hole | Next::Char(_) => {}
            }
            if !text.is_empty() {
                value.push(UrlPart::Literal(text));
            }
            self.from = self.at;
            if matches!(self.next(), Next::Char(_)) {
                break;
            }
            value.push(UrlPart::Value(self.pass()));
        }
        self.skip(1);
        if name.starts_with("on") || NEVER.contains(&name) {
            return Err("a value in this attribute could run as code or load it");
        }
        let part = |range: Range<usize>| all.get(range).unwrap_or_default();
        if let Some(meta) = meta {
            if name != "content" || meta.content.is_some() {
                return Err(META);
            }
            meta.saw(name, None);
            self.literal(part(begun..opened));
            meta.content = Some((self.out.pieces.len(), value));
            return Ok(());
        }
        let whole = if let [UrlPart::Value(hole)] = value.as_slice() { Some(*hole) } else { None };
        let flag = FLAGS.contains(&name);
        if whole.is_none() && flag {
            self.out.mixed = self.out.mixed.or(Some(part(spelled.clone())));
        }
        // Names an author made up are judged by what they seem to hold, such as `data-url`.
        let url = URLS.contains(&name) || ["url", "uri", "src", "href"].iter().any(|s| name.contains(s));
        let mut pieces = if url {
            check_url(&value)?;
            vec![Piece::Url(value)]
        } else if SHOWN.contains(&name) || name.starts_with("aria-") {
            texts(value, Piece::Text)
        } else {
            texts(value, Piece::Attribute)
        };
        self.literal(part(begun..opened));
        if let Some(hole) = whole {
            // Without the space, a `/` would belong to a value without quotes in front of it.
            let tight = !matches!(self.next(), Next::Char('/'));
            let before = part(begun..spelled.start);
            let start = begun + if tight { before.trim_end_matches(space).len() } else { before.len() };
            let (name, bare) = (part(spelled.clone()), part(start..spelled.end));
            let piece = self.out.pieces.len();
            self.out.whole.push(Whole { name, flag, hole, piece, lead: opened - start, bare });
        }
        self.out.pieces.append(&mut pieces);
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
                Next::Hole if self.foreign.is_some() => return Err(IN_FOREIGN),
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
        let mut next = 0;
        let mut number = |n: usize, kind: &'static str| {
            assert_eq!(n, next, "{template}");
            next += 1;
            kind
        };
        let mut out = String::new();
        for p in scan(&parts)?.pieces {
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
    fn a_form_stays_whole() {
        let held = |page: &str| {
            let (before, after) = page.split_once('~').unwrap();
            holds_form(before, after).is_ok()
        };
        for good in [
            "~",
            "<!DOCTYPE html><html lang='en'><head><title>a</title><style>p { color: red }</style></head><body>\
             <h1>a</h1>~</body></html>",
            "<main><section class='card'><p>a<br><img src='/a.png' alt='a'><div>~</div></section></main>",
            // What ended before does not matter, and neither does what comes after.
            "<form method=post><select name=a><option>b</select><button>c</button></form>~<form>d</form>",
            "<a href='/'><svg viewBox='0 0 1 1'><a><path d='M0 0'/></a></svg></a><table><tr><td>a</table>~",
            "<ul><li><a href='/'>a</a><li><a href='/b'>b</a></ul>~<table>",
            "</form>~",
            "<table><caption>~</caption><tr><td>a</table>",
            "<table><tr><td>a<td><table><tr><th>~</table></table>",
        ] {
            assert!(held(good), "{good}");
        }
        for bad in [
            "<form>~</form>",
            "<FORM\nmethod=post action='/taken'>~",
            "<form/>~",
            "<form><div></form></div><form>~",
            "<form><form></form>~",
            "<select>~</select>",
            "<select name=a><option>~</option></select>",
            "<datalist><option>~</datalist>",
            "<button>~</button>",
            "<template>~</template>",
            "<table>~</table>",
            "<table><tr>~</table>",
            "<table><tr><td>a</td>~</table>",
            "<table><tr><td>a<tr>~</table>",
            "<form><table><tr><td>~</table></form>",
            "<table><tr><td><form></table></form>~",
            "<object data='/a'>~</object>",
            "<a href='/taken'>~</a>",
            "<label>~</label>",
            "<textarea>~</textarea>",
            "<title>~</title>",
            "<style>~</style>",
            "<script>~</script>",
            "<iframe>~</iframe>",
            "<noscript>~</noscript>",
            "<svg><foreignObject>~</foreignObject></svg>",
            "<math>~</math>",
            "<!--~-->",
            "<!-- <p>~",
            "<p title='~'>",
            "<p title='a>~",
            "<p ~>",
            "<plaintext>~",
            "<xmp>~</xmp>",
            // The end of the first one does not count for a browser, or not for each.
            "<select><template></select></template>~",
            "<button><marquee></button></marquee>~",
            "<form><noscript></form></noscript>~",
            "<select><svg></select></svg>~",
            "<svg><form></svg></form>~",
            "<base href='https://evil.example/'>~",
            "~<base href='https://evil.example/'>",
            "~<p title='",
            "~<textarea>",
        ] {
            assert!(!held(bad), "{bad}");
        }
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
    fn an_attribute_with_one_value_is_whole() {
        // Each with `|` around the attributes that can go, and then what a true one leaves.
        let whole = |template: &'static str| {
            let parts: Vec<&str> = template.split('~').collect();
            let found = scan(&parts).unwrap();
            let mut out = String::new();
            for (at, p) in found.pieces.iter().enumerate() {
                let text = if let Piece::Literal(t) = p { *t } else { "~" };
                match found.whole.iter().find(|w| w.piece == at + 1) {
                    Some(w) => {
                        let (before, own) = text.split_at(text.len() - w.lead);
                        out += &format!("{before}|{own}");
                    }
                    None => out += text,
                }
            }
            for w in found.whole {
                assert_eq!(found.pieces[w.piece + 1], Piece::Literal(parts[w.hole + 1]), "{template}");
                out += &format!("[{}{}]", w.bare, if w.flag { "!" } else { "" });
            }
            out
        };
        for (template, wanted) in [
            ("<p title='~'>", "<p| title='~'>[ title]"),
            ("<input  Required = \"~\" a>", "<input|  Required = \"~\" a>[  Required!]"),
            ("<a\nhref='~' id=\"~\">", "<a|\nhref='~'| id=\"~\">[\nhref][ id]"),
            // The space stays where a `/` would join the text before it.
            ("<input type=text open='~'/>", "<input type=text |open='~'/>[open!]"),
            ("<input type=text open='~' />", "<input type=text| open='~' />[ open!]"),
            ("<input checked  open='~'>", "<input checked|  open='~'>[  open!]"),
            ("<p title='a~'>", "<p title='a~'>"),
            ("<p title='~~'>", "<p title='~~'>"),
        ] {
            assert_eq!(whole(template), wanted, "{template}");
        }
        let mixed = |template: &'static str| scan(&template.split('~').collect::<Vec<_>>()).unwrap().mixed;
        assert_eq!(mixed("<input Required='~~' open='x ~'>"), Some("Required"));
        assert_eq!(mixed("<input required='~' title='a ~' data-open='a ~'>"), None);
    }

    #[test]
    fn a_meta_says_what_it_is_about() {
        for (template, places) in [
            ("<meta name='description' content='~'>", "<meta name='description' content='{text}'>"),
            (
                "<meta content='a ~ b' name=Author id=x>~",
                "<meta content='a {text} b' name=Author id=x>{markup}",
            ),
            (
                "<meta property=\"og:image\" content=\"~\"/>",
                "<meta property=\"og:image\" content=\"{url}\"/>",
            ),
            (
                "<meta charset=utf-8><meta http-equiv=refresh content='5'>~",
                "<meta charset=utf-8><meta http-equiv=refresh content='5'>{markup}",
            ),
        ] {
            assert_eq!(shown(template).as_deref(), Ok(places));
        }
        let meta = |template: &'static str| scan(&template.split('~').collect::<Vec<_>>()).map(|t| t.meta);
        assert_eq!(meta("<meta name=x content=y><p title='~'>"), Ok(false));
        assert_eq!(meta("<meta name=keywords content='~'>"), Ok(true));
        for bad in [
            "<meta name='refresh' content='~'>",
            "<meta name=description content='~' http-equiv>",
            "<meta name=description content='~' onload=x>",
            "<meta property=og:image content='https://~/'>",
            "<meta property=og:url content='x:~'>",
            "<meta name=description content='~' content='~'>",
            "<meta name=description title='~' content=x>",
            "<meta name=description lang='~' content=x>",
        ] {
            assert!(meta(bad).is_err(), "{bad}");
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

    /// Each refusal says why, so that nobody looks for the mistake in the wrong place.
    #[test]
    fn a_refusal_names_its_reason() {
        for (template, why) in [
            ("<~>", IN_TAG),
            ("</~>", IN_TAG),
            ("<p~>", IN_TAG),
            ("</p~>", IN_TAG),
            ("</p ~>", IN_TAG),
            ("</p", OPEN),
            ("</p ", OPEN),
            ("</p x>", ODD),
            ("</>", ODD),
            ("</1>", ODD),
            ("<p", OPEN),
            ("<p ", OPEN),
            ("<p ~>", IN_TAG),
            ("<p a", OPEN),
            ("<p a ~>", IN_TAG),
            ("<p a~>", IN_TAG),
            ("<p =x>", ODD),
            ("<p a=>", ODD),
            ("<p a=b=c>", ODD),
            ("<p a=b\"c>", ODD),
            ("<p a=~>", UNQUOTED),
            ("<p a= ~>", UNQUOTED),
            ("<p a=b~>", UNQUOTED),
            ("<p a=b", OPEN),
            ("<p a=", OPEN),
            ("<p a='x'~>", IN_TAG),
            ("<p a='x'", OPEN),
            ("<p a='x'b>", ODD),
            ("<p a='x", OPEN),
            ("<p a='~", OPEN),
            ("<p / a>", ODD),
            ("<p /~>", ODD),
            ("<!-- ~ -->", "a comment cannot contain a value and must end in the same template"),
            ("<!-->-->", ODD),
            ("<!--->-->", ODD),
            ("<!-- --!> -->", ODD),
            ("<!DOCTYPE svg>", "only <!DOCTYPE html> and comments may begin with '<!'"),
            ("<!DOCTYPE html", "only <!DOCTYPE html> and comments may begin with '<!'"),
            ("<![CDATA[x]]>", "only <!DOCTYPE html> and comments may begin with '<!'"),
            ("<svg><!-- a --></svg>", ODD),
            ("<svg><math></math></svg>", ODD),
            ("<svg><style></style></svg>", ODD),
            ("<svg><p a='<'></p></svg>", ODD),
            ("<svg>~</svg>", IN_FOREIGN),
            ("<svg><g></g>~</svg>", IN_FOREIGN),
            ("<svg><title>~</title></svg>", IN_FOREIGN),
            ("<svg><path d='~'/></svg>", IN_FOREIGN),
            ("<noscript/>", "this element needs an end tag; '/>' does not close it"),
            ("<title/>", "this element needs an end tag; '/>' does not close it"),
            ("<style/>", "this element needs an end tag; '/>' does not close it"),
            ("<xmp>", "this obsolete element changes how the rest of the page is read"),
            ("<title><b></title>", ODD),
            ("<title></b></title>", ODD),
            ("<title>a", OPEN),
            ("<style>~</style>", ACTIVE),
            ("<style>a", OPEN),
            ("<script><!-- </script>", ODD),
            ("<script>a</script ~>", IN_TAG),
            ("<p onclick='~'>", "a value in this attribute could run as code or load it"),
            ("<p style='~'>", "a value in this attribute could run as code or load it"),
            (
                "<a href='//~'>",
                "a value cannot choose the host of a URL, and the scheme must be http, https or mailto",
            ),
            (
                "<a href='/a b~'>",
                "in a URL with a value, write neither spaces nor '\\', and '&' only after a '?'",
            ),
            (
                "<a href='/a\\~'>",
                "in a URL with a value, write neither spaces nor '\\', and '&' only after a '?'",
            ),
            (
                "<a href='/a\u{1}~'>",
                "in a URL with a value, write neither spaces nor '\\', and '&' only after a '?'",
            ),
            (
                "<a href='/a&b~'>",
                "in a URL with a value, write neither spaces nor '\\', and '&' only after a '?'",
            ),
            ("<meta lang='~'>", META),
            ("<meta content='~' content='~' name=author>", META),
            ("<meta name=refresh content='~'>", META),
        ] {
            assert_eq!(shown(template), Err(why), "{template}");
        }
        // These come close to one of them.
        for good in [
            "<!DOCTYPE  html >",
            "<svg><g></g></svg>~",
            "<a href='/a?b&c=~'>",
            "<p a = b >",
            "<p a/>",
            "<title>a</title >",
            "<svg><a></a></svg>~",
        ] {
            assert!(shown(good).is_ok(), "{good}");
        }
    }

    /// A browser goes on with the title where no `/` stands.
    #[test]
    fn a_title_ends_only_with_an_end_tag() {
        assert!(shown("<title>a</title>").is_ok());
        for open in ["<title>a<title>", "<textarea>a<textarea><b>"] {
            assert!(shown(open).is_err(), "{open}");
        }
    }

    /// Browsers ignore a cell without a table, so it does not take the log-in out of the form of the program around it.
    #[test]
    fn a_cell_hides_no_form() {
        assert!(holds_form("<table><tr><td>", "</td></tr></table>").is_ok());
        for before in [
            "<form><td>",
            "<form><th>",
            "<form><caption>",
            "<form></td>",
            "<form><tr>",
            "<table><td><form><td>",
        ] {
            assert!(holds_form(before, "").is_err(), "{before}");
        }
        assert!(holds_form("<table><form></table></table>", "").is_err());
    }

    #[test]
    fn a_name_of_a_tag_has_letters_digits_and_dashes() {
        for template in ["<p$>", "<p_a>", "<p:a>", "<p=>", "</p$>", "</p_a>", "<title>a</title$>"] {
            assert_eq!(shown(template), Err(ODD), "{template}");
        }
    }
}
