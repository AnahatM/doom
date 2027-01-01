//! Writes the values of an HTML template into a page, each in the form of its place (SPEC.md section 6.4).

use crate::builtins::{link, NUMBERED};
use crate::doom::{doom, Doom, Res, FAULT};
use crate::value::{Data, TextBuf, Value};
use doom_code::html::{Piece, Template, Whole};

const MARKUP: Doom = doom("R004", "markup is only allowed between tags");

/// A page that is being written.
pub(crate) struct Page<'v> {
    pub given: &'v [Value],
    pub buf: TextBuf,
    /// How many links lead nowhere because their address was not safe.
    pub dead: usize,
}

/// The value itself, if it may stand in an attribute.
fn plain(v: &Value) -> Res<&Value> {
    if matches!(v.data, Data::Html(_)) {
        Err(MARKUP)
    } else {
        Ok(v)
    }
}

/// The value that an Option holds, or `v` itself.
fn opened(v: &Value) -> Res<&Value> {
    let Data::List(l) = &v.data else { return Ok(v) };
    match l.items() {
        [one] if !matches!(one.data, Data::List(_) | Data::Map(_)) => Ok(one),
        _ => Err(doom("R004", "an attribute has one value or none")),
    }
}

/// What stands in the place of the attribute, or `None` if its value is written.
fn instead<'t>(w: &Whole<'t>, v: &Value) -> Res<Option<&'t str>> {
    match &v.data {
        Data::Bool(_) if w.flag && v.deep().number() => Err(NUMBERED),
        Data::Bool(there) if w.flag => Ok(Some(if *there { w.bare } else { "" })),
        _ if w.flag => Err(doom("R004", "this attribute is there or not, so its value is a boolean")),
        Data::List(l) if l.items().is_empty() => Ok(Some("")),
        _ => Ok(None),
    }
}

impl Page<'_> {
    fn value(&self, hole: usize) -> Res<&Value> {
        self.given.get(hole).ok_or(FAULT)
    }

    /// Writes one piece. `OPTION` says whether its value can be an Option.
    #[inline]
    pub fn piece<const OPTION: bool>(&mut self, piece: &Piece) -> Res<()> {
        let given = self.given;
        let shown = |i: usize| {
            let v = given.get(i).ok_or(FAULT)?;
            plain(if OPTION { opened(v)? } else { v })
        };
        // A link or a form field with the number of a record invites others.
        let reference = |i: usize| {
            if given.get(i).ok_or(FAULT)?.deep().number() {
                Err(NUMBERED)
            } else {
                shown(i)
            }
        };
        match piece {
            Piece::Literal(t) => self.buf.push(t),
            Piece::Markup(i) => match given.get(*i).ok_or(FAULT)? {
                Value { data: Data::Html(t), .. } => self.buf.text(t),
                v => self.buf.escaped_value(v),
            },
            Piece::Text(i) => self.buf.escaped_value(shown(*i)?),
            Piece::Attribute(i) => self.buf.escaped_value(reference(*i)?),
            Piece::Url(parts) => {
                let safe = link(&mut self.buf, parts, |i| reference(i)?.text_form(false))?;
                self.dead += usize::from(!safe);
                Ok(())
            }
        }
    }

    /// Writes a template in which values can leave out their attributes, from the piece at `from` on.
    pub fn choices(&mut self, template: &Template, from: usize) -> Res<()> {
        let mut whole = template.whole.iter().peekable();
        // Whether the attribute that comes next is gone, and how much of the text after it goes too.
        let (mut gone, mut cut) = (false, 0);
        for (at, piece) in template.pieces.iter().enumerate().skip(from) {
            if whole.next_if(|w| w.piece == at).is_some() {
                if !gone {
                    self.piece::<true>(piece)?;
                }
                (gone, cut) = (false, usize::from(gone));
                continue;
            }
            let Piece::Literal(text) = piece else {
                self.piece::<false>(piece)?;
                continue;
            };
            // The quote behind a value.
            let text = text.get(std::mem::take(&mut cut)..).unwrap_or_default();
            let Some(w) = whole.peek().filter(|w| w.piece == at + 1) else {
                self.buf.push(text)?;
                continue;
            };
            match instead(w, self.value(w.hole)?)? {
                None => self.buf.push(text)?,
                Some(bare) => {
                    gone = true;
                    self.buf.push(text.get(..text.len().saturating_sub(w.lead)).unwrap_or_default())?;
                    self.buf.push(bare)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    use crate::value::Label;

    /// Whether an attribute is there can show the number of a record as well as a link with it.
    #[test]
    fn an_attribute_that_is_there_shows_no_number() {
        let whole = Whole { name: "open", flag: true, hole: 0, piece: 1, lead: 0, bare: " open" };
        let code = |v: Value| instead(&whole, &v).map_err(|d| d.code);
        assert_eq!(code(Value::bool(true, Label::NONE)), Ok(Some(" open")));
        assert_eq!(code(Value::bool(false, Label::NONE)), Ok(Some("")));
        assert_eq!(code(Value::bool(true, Label::NUMBER)), Err("R041"));
        assert_eq!(code(Value::int(1, Label::NONE)), Err("R004"));
    }

    /// Only the text right before a value that takes the place of its attribute is changed.
    #[test]
    fn a_value_before_an_attribute_changes_nothing_else() {
        use crate::machine::{machine, Config};
        use serde_json::json;
        let code = json!([
            ["CONST", 1, 0],
            ["CONST", 2, 0],
            ["CONST", 3, 0],
            ["MKLIST", 2, 0],
            ["CALLB", "html.choice", 2],
            ["CALLB", "respond", 1],
            ["RET", 0, 0]
        ]);
        let body = json!({
            "magic": "DOOMED", "version": doom_code::VERSION_ACCOUNTS, "module": "m", "verdict": {},
            "consts": [null, ["<p>", "</p><input checked=\"", "\">"], "a", false],
            "modules": { "m": { "manifest": {}, "functions": {
                "main": { "params": 0, "nlocals": 0, "public": false, "code": code } } } }
        });
        let sealed = doom_code::seal_artifact(body, None).unwrap();
        let judged = doom_judge::judge(sealed.as_bytes(), doom_judge::Trust::default()).unwrap();
        let (mut out, mut log) = (Vec::new(), Vec::new());
        let mut m = machine(&judged, Config::default(), &mut out, &mut log);
        m.prepare().unwrap();
        m.call(judged.program().main().unwrap(), Vec::new()).unwrap();
        drop(m);
        assert_eq!(String::from_utf8(out).unwrap().trim_end(), "<p>a</p><input>");
    }
}
