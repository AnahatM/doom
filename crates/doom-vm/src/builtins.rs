//! Built-ins (SPEC.md section 8). Every effect of a program goes through here, behind the
//! manifest and the labels.

use crate::db::{Column, Db};
use crate::doom::{doom, Doom, Res, FAULT, FUEL, OVERFLOW, TEXT_LIMIT};
use crate::http::{self, Client};
use crate::joined;
use crate::machine::{Machine, May};
use crate::page::Page;
use crate::value::{equal, Content, Data, Label, TextBuf, Value};
use crate::{
    contract,
    files::{self, Files, Spot},
    json as shaped, password, process, tolerant,
};
use doom_code::html::{self, Piece};
use doom_code::origin::{destination, target, NetHeader, NetKey, Origin};
use doom_code::route;
use doom_code::shape::Shape;
use doom_code::url::{self, UrlPart};
use doom_code::{flaws, id, limits, served, Builtin, Cap, Name, Pattern, Place};
use serde_json::json;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SECRET: Doom = doom("R030", "secret value reached a sink");
const SECRET_DECIDES: Doom = doom("R038", "a secret decides what the program does next");
const NOT_CONSTANT: Doom = doom("R031", "non-constant value used as code");
pub(crate) const DOUBTFUL: Doom =
    doom("R037", "a text with the name of the person in it could be read as one with another name");
pub(crate) const UNNAMED: Doom = doom("R037", "a file name uses the request but not who is signed in");
/// Something that shows or takes the number of a record.
pub(crate) const NUMBERED: Doom = doom("R041", "the number of a record is used as a reference to it");
pub(crate) const INVALID: Doom = doom("R040", "input failed validation");
const ENDS: Doom = doom("R050", "the server ends");
/// Most bytes one `random.bytes` returns.
const MAX_RANDOM: usize = 1_024;
/// Longest message in one record of the log, in scalar values. What is left out is counted.
const MAX_RECORD: usize = 8_192;
/// Longest path and query of a request, in bytes.
const MAX_TARGET: usize = 16 * 1024;
/// Longest text `expect` accepts, in scalar values.
const MAX_EXPECT: usize = 4_096;

pub(crate) fn no_secret(v: &Value) -> Res<()> {
    if v.deep().secret() {
        Err(SECRET)
    } else {
        Ok(())
    }
}

/// What a program does next, and which value it takes, must not depend on a secret. Otherwise it
/// could ask one question after the other and tell the answers.
pub(crate) fn undecided(v: &Value) -> Res<()> {
    if v.deep().secret() {
        Err(SECRET_DECIDES)
    } else {
        Ok(())
    }
}

/// A value in a code position must be built from constants only.
pub(crate) fn code(v: &Value) -> Res<()> {
    if v.deep().clean() {
        Ok(())
    } else {
        Err(NOT_CONSTANT)
    }
}

pub(crate) fn text<'v>(v: &'v Value, wrong: &'static str) -> Res<&'v str> {
    v.as_text().map(|t| t.as_str()).ok_or(doom("R004", wrong))
}

fn list<'v>(v: &'v Value, wrong: &'static str) -> Res<&'v [Value]> {
    v.as_list().map(|l| l.items()).ok_or(doom("R004", wrong))
}

/// Splits a template into the texts of the author and the values between them.
fn template<'p, 'v>(parts: &'p Value, values: &'v Value) -> Res<(Vec<&'p str>, &'v [Value])> {
    const WRONG: &str = "malformed template";
    code(parts)?;
    let (parts, values) = (list(parts, WRONG)?, list(values, WRONG)?);
    let parts = parts.iter().map(|p| text(p, WRONG)).collect::<Res<Vec<&str>>>()?;
    if parts.len() != values.len() + 1 {
        return Err(doom("R004", WRONG));
    }
    Ok((parts, values))
}

/// The texts of values that become part of a URL.
fn pieces(values: &[Value]) -> Res<Vec<String>> {
    let piece = |v: &Value| no_secret(v).and_then(|()| v.text_form(false));
    values.iter().map(piece).collect()
}

/// Reads the column types of a typed query, such as `["Int", "Str?"]`. The compiler wrote them, so
/// like the statement itself they must be constant.
fn columns(row: &Value) -> Res<Vec<Column>> {
    const WRONG: &str = "malformed row type";
    code(row)?;
    let types = list(row, WRONG)?.iter();
    types.map(|t| Column::parse(text(t, WRONG)?).ok_or(doom("R004", WRONG))).collect()
}

/// The shape of a value that crosses into or out of JSON. The compiler wrote it.
fn shape(v: &Value) -> Res<Shape> {
    code(v)?;
    Shape::parse(&text_list(v)?).ok_or(doom("R004", SHAPE))
}

const SHAPE: &str = "malformed JSON shape";

/// The texts of a list that the compiler wrote about a type.
pub(crate) fn text_list(v: &Value) -> Res<Vec<&str>> {
    list(v, SHAPE)?.iter().map(|t| text(t, SHAPE)).collect()
}

/// The label of what is read out of a JSON text. Each part of it could be the one that a visitor wrote, also if the
/// name of a person stands beside it.
fn read(text: Label) -> Label {
    text.derived().join(Label::U)
}

/// The label of what another server or program gives back. What it says about a person is as much theirs, and it can
/// repeat what a visitor had sent to it.
fn returned(sent: Label) -> Label {
    Label::U.join(sent.only(Label::OWN.join(Label::PERSONAL)))
}

/// The content type and text of a request body.
fn message(body: &Value) -> Res<(&'static str, String)> {
    no_secret(body)?;
    Ok(match &body.data {
        Data::Map(fields) => {
            let mut form = String::new();
            for (name, value) in fields.iter() {
                let value = text(value, "a form holds text only")?;
                let and = if form.is_empty() { "" } else { "&" };
                form.push_str(&format!(
                    "{and}{}={}",
                    url::percent_encoded(name),
                    url::percent_encoded(value)
                ));
                if form.len() > limits::TEXT * 4 {
                    return Err(TEXT_LIMIT);
                }
            }
            ("application/x-www-form-urlencoded", form)
        }
        Data::Json(t) => ("application/json", t.as_str().to_string()),
        _ => ("text/plain; charset=utf-8", text(body, "a request sends text, JSON or a form")?.to_string()),
    })
}

/// What an attribute gets instead of a URL that is not safe to follow. Browsers do nothing with it.
const DEAD_LINK: &str = "about:invalid";

/// Writes an attribute that holds a URL. Returns whether the URL was safe.
pub(crate) fn link(
    buf: &mut TextBuf,
    parts: &[UrlPart<&str, usize>],
    value: impl Fn(usize) -> Res<String>,
) -> Res<bool> {
    let text = |p: &UrlPart<&str, usize>| match p {
        UrlPart::Literal(_) => Ok(String::new()),
        UrlPart::Value(i) => value(*i),
    };
    let values = parts.iter().map(text).collect::<Res<Vec<String>>>()?;
    let both = parts.iter().zip(&values);
    let parts: Vec<UrlPart<&str, &str>> = both.map(|(p, v)| p.with(v)).collect();
    let Some(filled) = url::fill(&parts) else {
        buf.push(DEAD_LINK)?;
        return Ok(false);
    };
    for (part, text) in parts.iter().zip(filled) {
        match part {
            UrlPart::Literal(t) => buf.push(t)?,
            UrlPart::Value(_) => buf.escaped(&text)?,
        }
    }
    Ok(true)
}

fn milliseconds(t: Duration) -> Res<Value> {
    Ok(Value::int(i64::try_from(t.as_millis()).map_err(|_| OVERFLOW)?, Label::NONE))
}

pub(crate) fn clock() -> Res<Duration> {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_err(|_| doom("R050", "the clock shows a time before 1970"))
}

/// Charges for work that depends on the size of a text.
pub(crate) fn pay(fuel: &mut u64, bytes: usize) -> Res<()> {
    *fuel = fuel.checked_sub((bytes / 64) as u64 + 1).ok_or(FUEL)?;
    Ok(())
}

impl Machine<'_> {
    pub(crate) fn spend(&mut self, bytes: usize) -> Res<()> {
        pay(&mut self.fuel, bytes)
    }

    pub(crate) fn password<T>(&mut self, b: Builtin, p: &Value, work: impl FnOnce(&str) -> Res<T>) -> Res<T> {
        let password = p.as_text().ok_or(doom("R004", "a password must be a string"))?;
        if password.chars() > password::MAX_PASSWORD {
            return Err(INVALID);
        }
        self.fuel = self.fuel.checked_sub(password::FUEL).ok_or(FUEL)?;
        self.audit(json!({ "event": b.name() }))?;
        // One at a time in the whole process, however many requests ask for it. The lock protects no data, so it
        // does not matter how the one before ended.
        let _alone = self.shared.password.lock().unwrap_or_else(PoisonError::into_inner);
        let _held = self.heap.charge(password::MEMORY)?;
        work(password.as_str())
    }

    /// The parameters granted for `cap` to the module whose code is running.
    /// Before anything that reaches beyond this process and its files.
    pub fn outside(&self) -> Res<()> {
        if self.config.isolated {
            Err(doom("R050", "a test starts no program and uses no network"))
        } else {
            Ok(())
        }
    }

    pub(crate) fn granted(&self, cap: Cap) -> Res<&[String]> {
        let params = self.grants.get(self.module).ok_or(FAULT)?.get(&cap);
        params.map(Vec::as_slice).ok_or(doom("R020", "capability was not granted"))
    }

    fn granted_name(&self, cap: Cap, name: &str) -> Res<()> {
        if self.granted(cap)?.iter().any(|p| p == name) {
            Ok(())
        } else {
            Err(doom("R020", "resource is not allowed by the capability"))
        }
    }

    fn line(&self, s: &str) -> Res<Value> {
        self.shared.print(&format!("{s}\n"))?;
        Ok(Value::none())
    }

    /// Writes one record of the log: one line, whatever `message` contains.
    fn record(&self, message: &str) -> Res<Value> {
        let module = self.program.modules.get(self.module).ok_or(FAULT)?;
        let end = message.char_indices().nth(MAX_RECORD).map_or(message.len(), |(at, _)| at);
        let (message, rest) = message.split_at_checked(end).ok_or(FAULT)?;
        clock()?;
        let line = self.shared.format().message(message, &module.name, rest.chars().count(), self.turn.id);
        self.shared.log(&line)?;
        Ok(Value::none())
    }

    /// Matches a path to a granted root, and says whether it is about a person. Opening it can still show that it
    /// leads out of there, or to somebody else.
    pub(crate) fn place(&mut self, cap: Cap, path: &Value) -> Res<Spot> {
        let grants = self.granted(cap)?;
        no_secret(path)?;
        let name = text(path, "path must be a string")?;
        let label = path.deep();
        if label.anonymous() {
            return Err(UNNAMED);
        }
        if label.doubtful() && !label.who() {
            return Err(DOUBTFUL);
        }
        let person = label.about() != Label::NONE || label.only(Label::UNSURE) != Label::NONE;
        if person && (label.only(Label::PARTED) != Label::NONE || name.split(['/', '\\']).any(files::astray))
        {
            return Err(files::ELSEWHERE);
        }
        let found = Place::find(name, grants).ok_or(files::ESCAPE)?;
        self.audit(json!({ "event": cap.name(), "path": found.path() }))?;
        Ok(Spot { place: found, person })
    }

    /// The text of what goes into a file.
    pub(crate) fn written(&self, data: &Value) -> Res<String> {
        self.granted(Cap::FsWrite)?;
        no_secret(data)?;
        data.text_form(false)
    }

    pub(crate) fn builtin(&mut self, b: Builtin, mut args: Vec<Value>) -> Res<Value> {
        self.files.allow(self.fuel);
        let made = self.act(b, &mut args);
        // Their room serves the next call too.
        args.clear();
        self.args = args;
        // The search for the spelling of a name in folders, whether or not it led to something.
        self.fuel = self.fuel.checked_sub(self.files.allow(0)).ok_or(FUEL)?;
        let made = made?;
        // Without a rule of its own, a built-in gives nothing that says who is signed in.
        match b.name_after() {
            Name::Kept => Ok(made),
            Name::Items => Ok(Value { label: made.label.nameless(), ..made }),
            Name::Gone if !made.deep().who() => Ok(made),
            Name::Gone if matches!(made.data, Data::List(_) | Data::Map(_)) => Err(FAULT),
            Name::Gone => Ok(Value { label: made.label.derived(), ..made }),
        }
    }

    /// Takes the values out of `args`.
    fn act(&mut self, b: Builtin, args: &mut Vec<Value>) -> Res<Value> {
        match self.may {
            May::Look if b.changes() => return Err(doom("R020", "a GET request must not change anything")),
            May::Ask if b.changes_here() => {
                return Err(doom("R020", "what runs aside must not change anything here"));
            }
            _ => {}
        }
        if self.gathers && (b.noticed() || self.db.as_ref().is_some_and(Db::gathered_enough)) {
            self.keep()?;
        }
        if matches!(b, Builtin::Requires | Builtin::Ensures) {
            return contract::holds(b, args);
        }
        if b.takes_apart() {
            return self.apart(b, args);
        }
        match b {
            Builtin::Map => return self.heap.empty_map(),
            Builtin::TimeNow => return milliseconds(clock()?),
            Builtin::TimeMonotonic => return milliseconds(self.shared.started.elapsed()),
            Builtin::IdNew => {
                let mut bytes = [0; 16];
                password::random(&mut bytes)?;
                return self.heap.str(id::random(bytes), Label::NONE);
            }
            _ => {}
        }
        let mut args = args.drain(..);
        let x = args.next().ok_or(FAULT)?;
        let second = args.next();
        let y = || second.as_ref().ok_or(FAULT);
        match b {
            Builtin::Map | Builtin::TimeNow | Builtin::TimeMonotonic | Builtin::IdNew => Err(FAULT),
            Builtin::TextSplit
            | Builtin::TextJoin
            | Builtin::TextTrim
            | Builtin::TextLower
            | Builtin::TextUpper
            | Builtin::TextContains
            | Builtin::TextStartsWith
            | Builtin::TextEndsWith
            | Builtin::TextReplace
            | Builtin::TextSlice
            | Builtin::TextFind
            | Builtin::TextDecimal
            | Builtin::ListSlice
            | Builtin::ListReverse
            | Builtin::ListSort
            | Builtin::ListContains
            | Builtin::ListRange
            | Builtin::TextRepeat
            | Builtin::TextPad
            | Builtin::TextPadEnd
            | Builtin::ListJoin
            | Builtin::TextCount
            | Builtin::TextLines
            | Builtin::TextLine
            | Builtin::ListSum
            | Builtin::ListMin
            | Builtin::ListMax
            | Builtin::ListUnique
            | Builtin::ListIndex
            | Builtin::TimeText
            | Builtin::TimeDay
            | Builtin::TimeParse
            | Builtin::TimeParts
            | Builtin::TimeOf
            | Builtin::TimeFormat
            | Builtin::TimeAddMonths
            | Builtin::Requires
            | Builtin::Ensures => Err(FAULT),
            Builtin::IdParse => {
                let text = text(&x, "id.parse() needs a string")?;
                undecided(&x)?;
                // One id can be written in large letters too, and then it is not the name.
                let other = text.bytes().any(|b| b.is_ascii_uppercase());
                let label = x.label.converted();
                let label = if other { label.derived() } else { label };
                let found = id::valid(text).then(|| self.heap.str(text.into(), label));
                // Whether there is one says something about the text.
                self.heap.list(found.transpose()?.into_iter().collect(), label.nameless())
            }
            Builtin::JsonBuild => {
                let shape = shape(y()?)?;
                no_secret(&x)?;
                let text = shaped::build(&x, &shape)?;
                self.spend(text.len())?;
                let label = if shaped::says(&x, &shape) { x.deep() } else { x.deep().unsure() };
                Ok(Value::new(Data::Json(self.heap.text(text)?), label))
            }
            Builtin::JsonParse => {
                let shape = shape(y()?)?;
                let text = text(&x, "json.parse() needs a string")?;
                undecided(&x)?;
                self.spend(text.len())?;
                shaped::parse(text, &shape, &self.heap, read(x.label))
            }
            Builtin::JsonRead => {
                let shape = shape(y()?)?;
                let text = text(&x, "json.read() needs a string")?;
                undecided(&x)?;
                self.spend(text.len())?;
                let label = read(x.label);
                let found = tolerant::read(text, &shape, &self.heap, label)?;
                // Whether it fits says something about the text.
                self.heap.list(found.into_iter().collect(), label)
            }
            Builtin::JsonSchema | Builtin::JsonAnswer | Builtin::PersonalShare | Builtin::PersonalRefuse => {
                self.connected(b, x, second)
            }
            Builtin::Hmac => {
                let key = text(&x, "the key of hmac() must be a string")?;
                if x.label != Label::S || key.is_empty() {
                    return Err(doom("R035", "the key of hmac() must be a secret"));
                }
                let mac = doom_code::mac_hex(key.as_bytes(), &y()?.text_form(false)?).ok_or(FAULT)?;
                self.heap.str(mac, y()?.as_text_label().kept())
            }
            Builtin::RandomBytes => {
                let Data::Int(n) = x.data else {
                    return Err(doom("R004", "random.bytes() needs an integer"));
                };
                undecided(&x)?;
                let n = usize::try_from(n).ok().filter(|n| (1..=MAX_RANDOM).contains(n)).ok_or(INVALID)?;
                let mut bytes = vec![0; n];
                password::random(&mut bytes)?;
                self.heap.str(doom_code::hex(&bytes), Label::NONE)
            }
            Builtin::PasswordHash => {
                if x.as_text().is_some_and(|p| p.chars() < password::MIN_PASSWORD) {
                    return Err(password::TOO_SHORT);
                }
                let hash = self.password(b, &x, password::hash)?;
                self.heap.str(hash, x.label.kept())
            }
            Builtin::PasswordVerify => {
                const WRONG: &str = "the stored hash must be an Option of a string";
                let stored = match list(y()?, WRONG)? {
                    [] => None,
                    [hash] => Some(text(hash, WRONG)?),
                    _ => return Err(doom("R004", WRONG)),
                };
                let same = self.password(b, &x, |p| password::verify(p, stored))?;
                Ok(Value::bool(same, x.label.join(y()?.deep()).only(Label::ALONE)))
            }
            Builtin::SecretEquals => {
                const WRONG: &str = "secret.equals() needs two strings";
                let other = y()?;
                text(&x, WRONG)?;
                text(other, WRONG)?;
                self.audit(json!({ "event": b.name() }))?;
                Ok(Value::bool(equal(&x, other)?, x.label.join(other.label).only(Label::ALONE)))
            }
            Builtin::Put => {
                let key = y()?;
                undecided(key)?;
                self.heap.put(x, key, args.next().ok_or(FAULT)?)
            }
            Builtin::Keys => self.heap.keys(&x),
            Builtin::Input => {
                let name = text(&x, "input name must be a string")?;
                undecided(&x)?;
                let value = self.config.inputs.get(name).cloned().unwrap_or_default();
                let label = if flaws::names_secret(name) { Label::U.join(Label::S) } else { Label::U };
                self.heap.str(value, label)
            }
            Builtin::Secret => {
                let name = text(&x, "secret name must be a string")?;
                self.granted_name(Cap::Secrets, name)?;
                let value = self.config.secrets.get(name).cloned();
                let value = value.ok_or(doom(
                    "R050",
                    "secret is not provisioned: secret(\"NAME\") needs the variable DOOM_SECRET_NAME",
                ))?;
                self.audit(json!({ "event": "secret.read", "name": name }))?;
                self.heap.str(value, Label::S)
            }
            Builtin::Print => {
                if x.deep().secret() {
                    self.audit(json!({ "event": "redacted", "sink": "print" }))?;
                }
                let (line, kept) = x.printed()?;
                if kept {
                    self.audit(json!({ "event": "escaped", "sink": "print" }))?;
                }
                self.line(&line)
            }
            Builtin::Log => {
                self.granted(Cap::Log)?;
                if x.deep().secret() {
                    self.audit(json!({ "event": "redacted", "sink": "log" }))?;
                }
                self.audit(json!({ "event": "log" }))?;
                self.record(&x.text_form(true)?)
            }
            Builtin::Respond => {
                no_secret(&x)?;
                if let Data::Html(t) | Data::Json(t) = &x.data {
                    return self.line(t.as_str());
                }
                let mut buf = TextBuf::default();
                buf.escaped(&x.text_form(false)?)?;
                self.audit(json!({ "event": "escaped", "sink": "respond" }))?;
                self.line(&buf.finish())
            }
            Builtin::Html | Builtin::HtmlChoice => self.html(b, &x, second.ok_or(FAULT)?),
            Builtin::Expect => {
                let pattern = y()?;
                code(pattern)?;
                let pattern = text(pattern, "pattern must be a string")?;
                let value = x.as_text().ok_or(doom("R004", "expect() needs a string"))?;
                undecided(&x)?;
                if value.chars() > MAX_EXPECT {
                    return Err(INVALID);
                }
                if !self.patterns.contains_key(pattern) {
                    self.patterns.insert(pattern.into(), Pattern::new(pattern).map_err(|_| INVALID)?);
                }
                if !self.patterns.get(pattern).is_some_and(|p| p.matches(value.as_str())) {
                    return Err(INVALID);
                }
                let label = x.label.checked();
                match &x.data {
                    Data::Str(t) => Ok(Value::new(Data::Str(t.clone()), label)),
                    _ => self.heap.str(value.as_str().into(), label),
                }
            }
            Builtin::Hash => {
                let label = x.deep();
                if label.secret() && label.untrusted() {
                    return Err(doom("R036", "hash() does not protect a password or token from outside"));
                }
                // Anyone can hash all the small numbers.
                let kept = x.as_text_label().kept().join(label.only(Label::NUMBER));
                self.heap.str(doom_code::sha256_hex(x.text_form(false)?.as_bytes()), kept)
            }
            Builtin::Len => {
                let n = match &x.data {
                    Data::Str(t) | Data::Html(t) | Data::Json(t) => t.chars(),
                    Data::List(l) => l.items().len(),
                    Data::Map(m) => m.len(),
                    _ => return Err(doom("R004", "len() needs a string, a list or a map")),
                };
                // How many values there are says nothing about a secret among them.
                let label = x.label.only(Label::S).join(x.deep().only(Label::ALONE));
                Ok(Value::int(i64::try_from(n).map_err(|_| OVERFLOW)?, label))
            }
            Builtin::Str => {
                let label = x.as_text_label();
                let mut buf = TextBuf::default();
                match x.data {
                    Data::Str(_) => return Ok(Value { label, ..x }),
                    Data::Html(_) | Data::Json(_) => return self.heap.str(x.text_form(false)?, label),
                    _ => buf.value(&x, false)?,
                }
                self.heap.joined(buf, None, label)
            }
            Builtin::Int => {
                if matches!(x.data, Data::Int(_)) {
                    return Ok(x);
                }
                undecided(&x)?;
                let s = text(&x, "int() needs a string or an integer")?;
                let digits = s.strip_prefix('-').unwrap_or(s);
                if !(1..=19).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(doom("R040", "input is not an integer"));
                }
                let n: i64 = s.parse().map_err(|_| OVERFLOW)?;
                let label = x.label.converted();
                // `07` is another name than `7`, and the same number.
                let same = !label.who() || n.to_string() == s;
                Ok(Value::int(n, if same { label } else { label.derived() }))
            }
            Builtin::Push => {
                let Value { data: Data::List(l), label } = x else {
                    return Err(doom("R004", "push() needs a list"));
                };
                self.heap.push(l, second.ok_or(FAULT)?, label)
            }
            Builtin::DbQuery | Builtin::DbExec => self.database(b, &x, y()?, None),
            Builtin::DbQueryTyped => {
                let row = args.next().ok_or(FAULT)?;
                self.database(b, &x, y()?, Some(&row))
            }
            Builtin::FsRead => {
                let at = self.place(Cap::FsRead, &x)?;
                let text = {
                    let _whole = self.shared.reading()?;
                    self.files.read(&self.config.root, &at)?
                };
                self.heap.str(text, Label::U)
            }
            Builtin::File => self.file(&x),
            Builtin::FsExists | Builtin::FsList | Builtin::FsLines | Builtin::FsAppend => {
                self.more_on_files(b, &x, second.as_ref())
            }
            Builtin::MailSend => {
                let body = args.next().ok_or(FAULT)?;
                self.send_mail(&x, y()?, &body)
            }
            Builtin::AccountCreate | Builtin::AccountInvite | Builtin::AccountRemove => {
                self.change_account(b, &x, second.as_ref())
            }
            Builtin::UploadName
            | Builtin::UploadSize
            | Builtin::UploadKind
            | Builtin::UploadText
            | Builtin::UploadSave
            | Builtin::UploadSample => self.upload(b, &x, second.as_ref()),
            Builtin::FsWrite => {
                let data = self.written(y()?)?;
                let at = self.place(Cap::FsWrite, &x)?;
                let _alone = self.shared.writing()?;
                self.files.write(&self.config.root, &at, &data)?;
                Ok(Value::none())
            }
            Builtin::Exec => self.exec(&x, y()?),
            Builtin::NetSend => {
                let data = y()?;
                self.granted(Cap::Net)?;
                if x.deep().untrusted() {
                    return Err(doom("R032", "untrusted value chose a network destination"));
                }
                no_secret(&x)?;
                no_secret(data)?;
                let host = text(&x, "host must be a string")?;
                self.granted_name(Cap::Net, host)?;
                let bytes = data.text_form(false)?.len();
                self.audit(
                    json!({ "event": "net.send", "host": host, "bytes": bytes, "note": "simulated" }),
                )?;
                self.heap.str("ok".into(), Label::U)
            }
            Builtin::HttpGet | Builtin::HttpTryGet => self.request(b, &x, y()?, None),
            Builtin::Redirect => {
                let (parts, values) = template(&x, y()?)?;
                if y()?.deep().number() {
                    return Err(NUMBERED);
                }
                route::local(&parts)
                    .map_err(|_| doom("R020", "a redirect leads to a path of this server"))?;
                let to = route::target(&parts, &pieces(values)?).filter(|t| t.len() <= MAX_TARGET);
                let to = self.heap.str(to.ok_or(INVALID)?, y()?.deep().derived())?;
                self.heap.list(vec![Value::int(303, Label::NONE), to], Label::NONE)
            }
            Builtin::TextUrl => self.address(&x, y()?),
            Builtin::NotFound => self.heap.list(vec![Value::int(404, Label::NONE), x], Label::NONE),
            Builtin::Page => self.heap.list(vec![Value::int(200, Label::NONE), x], Label::NONE),
            Builtin::HttpPost | Builtin::HttpTryPost => {
                self.request(b, &x, y()?, Some(&args.next().ok_or(FAULT)?))
            }
        }
    }

    /// An answer with a file, or one with status 404 if there is none or if files of this kind are not
    /// sent. A list of the status and the file, like the other answers.
    fn file(&mut self, path: &Value) -> Res<Value> {
        let at = self.place(Cap::FsRead, path)?;
        // Which file it is stays as untrusted as its name.
        let label = path.deep().derived().without(Label::NUMBER).join(Label::U);
        let name = at.path();
        let shared = self.shared.clone();
        let whole = shared.reading()?;
        let found = match served::kind(&name) {
            Some(kind) => self.files.find(&self.config.root, &at)?.map(|found| (kind, found)),
            None => None,
        };
        let Some((kind, (file, size))) = found else {
            return self.heap.list(vec![Value::int(404, Label::NONE), Value::none()], label);
        };
        self.spend(size)?;
        let bytes = Files::bytes(file, size)?;
        drop(whole);
        let content = Content {
            path: name,
            kind,
            _charge: self.heap.charge(bytes.capacity())?,
            bytes: Arc::new(bytes),
        };
        let content = Value::new(Data::File(Rc::new(content)), label);
        self.heap.list(vec![Value::int(200, Label::NONE), content], label)
    }

    fn request(&mut self, b: Builtin, url: &Value, values: &Value, body: Option<&Value>) -> Res<Value> {
        let method = if body.is_some() { "POST" } else { "GET" };
        let tries = matches!(b, Builtin::HttpTryGet | Builtin::HttpTryPost);
        let grants = self.granted(Cap::Net)?;
        let (parts, values) = template(url, values)?;
        let origin = destination(&parts).map_err(|_| doom("R020", "this URL cannot be requested"))?;
        if !grants.iter().filter_map(|g| Origin::parse(g)).any(|o| o == origin) {
            return Err(doom("R020", "resource is not allowed by the capability"));
        }
        let target = target(&parts, &pieces(values)?).filter(|t| t.len() <= MAX_TARGET).ok_or(INVALID)?;
        let body = body.map(message).transpose()?;
        let mut keys = Vec::new();
        let mut headers = Vec::new();
        for grant in self.granted(Cap::NetKey).unwrap_or_default() {
            let grant = NetKey::parse(grant).map_err(|_| doom("R020", "malformed grant of a key"))?;
            if grant.origin == origin {
                let key = self.config.secrets.get(&grant.secret);
                let key = key.ok_or(doom("R050", "secret not provided by the runtime"))?;
                let value = grant.value(key).ok_or(doom("R050", "this key cannot be sent in a header"))?;
                headers.push((grant.header, value));
                keys.push((grant.secret, key.clone()));
            }
        }
        for grant in self.granted(Cap::NetHeader).unwrap_or_default() {
            let grant = NetHeader::parse(grant).map_err(|_| doom("R020", "malformed grant of a header"))?;
            if grant.origin == origin {
                headers.push((grant.header, grant.value));
            }
        }
        let asks = self.may == May::Ask;
        let ends = self.shared.ends(asks).clone();
        let scheme = if origin.secure { "https" } else { "http" };
        let to = format!("{scheme}://{}", origin.authority());
        // Before the record, which must not name something that was never sent.
        if ends.load(Ordering::Relaxed) {
            if asks && tries && !self.shared.stopped() {
                return self.unanswered(&to, ENDS);
            }
            return Err(ENDS);
        }
        if asks {
            // While somebody else takes their time, the database would have to keep the state that was seen here.
            self.db.as_ref().map_or(Ok(()), Db::commit)?;
        }
        let sent = body.as_ref().map_or(0, |(_, b)| b.len());
        self.fuel = self.fuel.checked_sub(http::FUEL).ok_or(FUEL)?;
        self.spend(sent)?;
        let names: Vec<&str> = keys.iter().map(|(name, _)| name.as_str()).collect();
        self.audit(
            json!({ "event": "http.send", "method": method, "origin": to, "keys": names, "bytes": sent }),
        )?;
        self.outside()?;
        self.report()?;
        let client = match &self.client {
            Some(client) => client,
            None => self.client.insert(Client::new()?),
        };
        let body = body.as_ref().map(|(kind, text)| (*kind, text.as_str()));
        let request = http::Request { origin: &origin, method, target: &target, headers: &headers, body };
        let (address, reply) = match client.send(&request, ends.clone()) {
            Err(why) if why.code == http::FAILED => {
                // The other side did not break off then.
                let why = if ends.load(Ordering::Relaxed) { ENDS } else { why };
                return if tries { self.unanswered(&to, why) } else { Err(why) };
            }
            sent => sent?,
        };
        self.audit(json!({
            "event": "http.reply", "address": address.to_string(), "status": reply.status, "bytes": reply.received
        }))?;
        // What comes back may be shown to anyone, so it must not bring the key along.
        if keys.iter().any(|(_, key)| reply.body.contains(key.as_str())) {
            return Err(doom("R030", "the server repeated the key in its response"));
        }
        self.spend(reply.received)?;
        let body = self.heap.str(reply.body, Label::U)?;
        let response = self.heap.list(vec![Value::int(reply.status.into(), Label::U), body], Label::U)?;
        if tries {
            self.heap.list(vec![response], Label::U)
        } else {
            Ok(response)
        }
    }

    /// What the program may be told is that there is no answer. The reason is for the operator.
    fn unanswered(&mut self, origin: &str, why: Doom) -> Res<Value> {
        self.audit(json!({ "event": "http.failed", "origin": origin, "reason": why.msg }))?;
        self.heap.list(Vec::new(), Label::U)
    }

    /// A path of this server, with the rules of a redirect for what the author wrote. A value that cannot stand
    /// where it does gives an address that leads nowhere, as in a link.
    fn address(&mut self, parts: &Value, values: &Value) -> Res<Value> {
        let label = values.deep().derived();
        let (parts, values) = template(parts, values)?;
        if label.number() {
            return Err(NUMBERED);
        }
        route::local(&parts).map_err(|_| doom("R020", "text.url() gives a path of this server"))?;
        let Some(url) = route::target(&parts, &pieces(values)?) else {
            self.audit(json!({ "event": "link.replaced", "links": 1 }))?;
            return self.heap.str(DEAD_LINK.into(), label);
        };
        self.heap.str(url, label)
    }

    /// Fills the values into a template. With [`Builtin::HtmlChoice`] a value can leave out its attribute, and
    /// may stand in a `<meta>`.
    pub(crate) fn html(&mut self, b: Builtin, parts: &Value, mut values: Value) -> Res<Value> {
        const WRONG: &str = "malformed template";
        const UNSAFE: Doom = doom("R034", "a value stands where HTML is not safe");
        let choice = b == Builtin::HtmlChoice;
        code(parts)?;
        let (texts, given) = (parts.as_list().ok_or(doom("R004", WRONG))?, list(&values, WRONG)?);
        let templates = self.templates.clone();
        // What the compiler checked is checked again, because nothing says a compiler was involved. For a
        // constant this happened before the start.
        let ready = texts.constant().and_then(|n| templates.get(n)).and_then(Option::as_ref);
        let mut scanned = Err("");
        if ready.is_none() || texts.items().len() != given.len() + 1 {
            scanned = html::scan(&template(parts, &values)?.0);
        }
        let mut label = Label::NONE;
        for v in given {
            no_secret(v)?;
            label = label.join(v.deep());
        }
        let found = ready.or(scanned.as_ref().ok()).ok_or(UNSAFE)?;
        // A value that is there or not leaves out what stands beside it.
        let says = !choice && joined::on_page(texts.items(), given).who();
        // Older versions had no values in a `<meta>`, and what they did with an attribute stays as it was.
        let wrong = if choice { found.mixed.is_some() } else { found.meta };
        if wrong {
            return Err(UNSAFE);
        }
        // With a little more for each value, because numbers and escaped characters need it.
        let size = |v: &Value| v.as_text().map_or(0, |t| t.as_str().len()) + 32;
        let size = given.iter().chain(texts.items()).map(size).sum();
        // A page often grows by a piece at its end, and then the page itself goes on.
        let first = match found.pieces.first() {
            Some(Piece::Markup(i)) => values.take_markup(*i),
            _ => None,
        };
        let begun = first.is_some();
        let (buf, before) = match first {
            Some(t) => TextBuf::after(t, size, Label::NONE),
            None => (TextBuf::with_room(size), None),
        };
        let mut page = Page { given: list(&values, WRONG)?, buf, dead: 0 };
        if choice {
            page.choices(found, begun.into())?;
        } else {
            for piece in found.pieces.iter().skip(begun.into()) {
                page.piece::<false>(piece)?;
            }
        }
        let Page { buf, dead, .. } = page;
        // One bad link that somebody stored must not take the page away from everyone else.
        if dead > 0 {
            self.audit(json!({ "event": "link.replaced", "links": dead }))?;
        }
        // Escaped text is safe as markup, but it is still untrusted data everywhere else.
        let label = label.without(Label::NUMBER);
        let label = if says && dead == 0 { label } else { label.unsure() };
        Ok(Value::new(Data::Html(self.heap.built(buf, before)?), label))
    }

    /// `row` is the list of column types of a typed query.
    fn database(&mut self, b: Builtin, template: &Value, params: &Value, row: Option<&Value>) -> Res<Value> {
        self.granted(Cap::Db)?;
        code(template)?;
        let row = row.map(columns).transpose()?;
        let sql = text(template, "SQL template must be a string")?;
        no_secret(params)?;
        let personal = params.deep().only(Label::PERSONAL) != Label::NONE;
        let params: Vec<&Value> = list(params, "SQL parameters must be a list")?.iter().collect();
        if params.iter().any(|p| p.label.doubtful()) && !params.iter().any(|p| p.label.who()) {
            return Err(DOUBTFUL);
        }
        // One of the values has to say it, and not only the list that they are in.
        if personal && !params.iter().any(|p| p.label.who()) {
            return Err(doom("R037", "a query uses the request but not who is signed in"));
        }
        if self.config.audit {
            let event = if b == Builtin::DbExec { "db.exec" } else { "db.query" };
            self.audit(json!({ "event": event, "sql": sql, "bound": params.len() }))?;
        }
        self.db()?;
        let db = self.db.as_ref().ok_or(FAULT)?;
        if self.one_step {
            db.begin()?;
        }
        if self.gathers && b == Builtin::DbExec {
            db.gather(sql)?;
        }
        if b == Builtin::DbExec {
            Ok(Value::int(db.exec(&mut self.fuel, sql, &params)?, Label::NONE))
        } else {
            db.query(&self.heap, &mut self.fuel, sql, &params, row.as_deref())
        }
    }

    fn exec(&mut self, program: &Value, args: &Value) -> Res<Value> {
        self.granted(Cap::Exec)?;
        code(program)?;
        let program = text(program, "program must be a string")?;
        self.granted_name(Cap::Exec, program)?;
        no_secret(args)?;
        let sent = args.deep();
        let mut argv = Vec::new();
        let mut outside = false;
        for a in list(args, "exec() needs a list of arguments")? {
            let s = a.text_form(false)?;
            // `expect` says what form a text has, and not that it is harmless to every program.
            let from_outside = a.deep().join(args.label).outside();
            if from_outside && s.starts_with('-') {
                return Err(doom("R033", "untrusted program argument begins with '-'"));
            }
            outside |= from_outside;
            argv.push(s);
        }
        if outside && flaws::runner(program).is_some() {
            return Err(doom(
                "R031",
                "text from outside in the arguments of a program that runs text as code",
            ));
        }
        self.audit(json!({ "event": "exec", "argv0": program, "args": argv.len() }))?;
        self.outside()?;
        self.report()?;
        self.heap.str(process::run(program, &argv)?, returned(sent))
    }
}

#[cfg(test)]
#[path = "builtins_tests.rs"]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod tests;
