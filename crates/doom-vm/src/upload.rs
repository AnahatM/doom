//! What a program can do with a file that a visitor sent (SPEC.md section 14.10). It never gets the bytes:
//! it can ask what the file is, take it as text, and store it under a name that fits.

use crate::builtins::{no_secret, undecided, INVALID};
use crate::doom::{doom, Doom, Res, FAULT};
use crate::machine::Machine;
use crate::multipart::Sent;
use crate::request::{printable, Request};
use crate::upload_kinds::kind;
use crate::value::{Charge, Data, Label, Value};
use doom_code::flaws::names_credential;
use doom_code::{limits, served, Builtin, Cap};
use std::collections::BTreeMap;
use std::rc::Rc;

const NOT_UPLOAD: Doom = doom("R004", "this function needs a file that a visitor sent");
const NOT_FITTING: Doom = doom("R040", "the name of the file does not fit what is in it");

/// A file that a visitor sent, as a value. It has no text form and cannot be compared.
#[derive(Debug)]
pub(crate) struct Upload {
    sent: Sent,
    _charge: Charge,
}

/// The bytes that hexadecimal digits stand for.
fn bytes(hex: &str) -> Option<Vec<u8>> {
    let digit = |b: &u8| char::from(*b).to_digit(16);
    let pairs = hex.as_bytes().chunks(2).map(|pair| match pair {
        [high, low] => u8::try_from(digit(high)? * 16 + digit(low)?).ok(),
        _ => None,
    });
    pairs.collect()
}

impl Machine<'_> {
    fn held(&self, sent: Sent, label: Label) -> Res<Value> {
        let _charge = self.heap.charge(sent.bytes().len() + sent.name.len())?;
        Ok(Value::new(Data::Upload(Rc::new(Upload { sent, _charge })), label))
    }

    /// The files of a request, by the names of their fields. They have the labels that a field has.
    pub fn uploads(&self, request: &Request, label: Label) -> Res<Value> {
        let label = label.join(Label::VISITOR);
        let one = |(field, sent): &(String, Sent)| {
            let secret = if names_credential(field) { Label::S } else { Label::NONE };
            Ok((field.clone(), self.held(sent.clone(), label.join(secret))?))
        };
        let all = request.files.iter().map(one).collect::<Res<BTreeMap<_, _>>>()?;
        self.heap.map_of(all, label)
    }

    pub(crate) fn upload(&mut self, b: Builtin, x: &Value, second: Option<&Value>) -> Res<Value> {
        if b == Builtin::UploadSample {
            return self.sample(x, second.ok_or(FAULT)?);
        }
        let Data::Upload(file) = &x.data else { return Err(NOT_UPLOAD) };
        let bytes = file.sent.bytes();
        match b {
            Builtin::UploadName => self.heap.str(file.sent.name.clone(), x.label),
            Builtin::UploadSize => Ok(Value::int(i64::try_from(bytes.len()).map_err(|_| FAULT)?, x.label)),
            Builtin::UploadKind => self.heap.str(kind(bytes).unwrap_or_default().into(), x.label),
            Builtin::UploadText => {
                undecided(x)?;
                self.spend(bytes.len())?;
                // A field of a form could not hold anything else.
                let text = std::str::from_utf8(bytes).ok().filter(|t| printable(t));
                let text = text.filter(|t| t.len() <= limits::TEXT || t.chars().count() <= limits::TEXT);
                let text = text.map(|t| self.heap.str(t.into(), x.label)).transpose()?;
                self.heap.list(text.into_iter().collect(), x.label)
            }
            Builtin::UploadSave => {
                no_secret(x)?;
                let at = self.place(Cap::FsWrite, second.ok_or(FAULT)?)?;
                let wanted = served::keeps(&at.path()).ok_or(NOT_FITTING)?;
                if kind(bytes) != Some(wanted) {
                    return Err(NOT_FITTING);
                }
                self.spend(bytes.len())?;
                let new = {
                    let _alone = self.shared.writing()?;
                    self.files.create(&self.config.root, &at, bytes)?
                };
                if new {
                    self.saved.push(at.place);
                }
                Ok(Value::bool(new, Label::U))
            }
            _ => Err(FAULT),
        }
    }

    /// A file for a test. Outside of one, every file comes from a visitor.
    fn sample(&mut self, name: &Value, hex: &Value) -> Res<Value> {
        const WRONG: Doom = doom("R004", "upload.sample() needs two strings");
        if !self.config.isolated {
            return Err(doom("R050", "only a test can make up a file of a visitor"));
        }
        undecided(name)?;
        undecided(hex)?;
        let (Data::Str(name_text), Data::Str(hex_text)) = (&name.data, &hex.data) else { return Err(WRONG) };
        self.spend(hex_text.as_str().len())?;
        let bytes = bytes(hex_text.as_str()).ok_or(INVALID)?;
        let label = name.label.join(hex.label).derived().join(Label::U).join(Label::VISITOR);
        self.held(Sent::made(name_text.as_str().into(), bytes), label)
    }

    /// Removes the files that a request stored before it was stopped, as if it had never been there. Says how many
    /// are gone and how many are left, or nothing if there were none.
    pub fn unsave(&mut self) -> Res<Option<(usize, usize)>> {
        let saved = std::mem::take(&mut self.saved);
        if saved.is_empty() {
            return Ok(None);
        }
        let _alone = self.shared.writing()?;
        let gone = saved.iter().filter(|at| self.files.remove(&self.config.root, at)).count();
        Ok(Some((gone, saved.len() - gone)))
    }
}

#[cfg(test)]
#[path = "upload_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests;
