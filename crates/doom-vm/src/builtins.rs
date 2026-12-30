//! Built-ins (SPEC.md section 8). Every effect of a program goes through here, behind the
//! manifest and the labels.

use crate::db::{Column, Db};
use crate::doom::{doom, Doom, Res, FAULT, FUEL, OVERFLOW, TEXT_LIMIT};
use crate::http::{self, Client};
use crate::machine::Machine;
use crate::value::{equal, Content, Data, Label, TextBuf, Value};
use crate::{
    contract,
    files::{self, Files},
    json as shaped, password, process, tolerant,
};
use doom_code::html::{self, Piece};
use doom_code::origin::{destination, target, NetKey, Origin};
use doom_code::route;
use doom_code::shape::Shape;
use doom_code::url::{self, UrlPart};
use doom_code::{flaws, id, limits, served, Builtin, Cap, Pattern, Place};
use serde_json::json;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SECRET: Doom = doom("R030", "secret value reached a sink");
const SECRET_DECIDES: Doom = doom("R038", "a secret decides what the program does next");
const NOT_CONSTANT: Doom = doom("R031", "non-constant value used as code");
/// Something that shows or takes the number of a record.
pub(crate) const NUMBERED: Doom = doom("R041", "the number of a record is used as a reference to it");
pub(crate) const INVALID: Doom = doom("R040", "input failed validation");
/// Most bytes one `random.bytes` returns.
const MAX_RANDOM: usize = 1_024;
/// Longest message in one record of the log, in scalar values. What is left out is counted.
const MAX_RECORD: usize = 8_192;
/// Longest path and query of a request, in bytes.
const MAX_TARGET: usize = 16 * 1024;
/// Longest text `expect` accepts, in scalar values.
const MAX_EXPECT: usize = 4_096;

fn no_secret(v: &Value) -> Res<()> {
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
fn code(v: &Value) -> Res<()> {
    if v.deep().clean() {
        Ok(())
    } else {
        Err(NOT_CONSTANT)
    }
}

fn text<'v>(v: &'v Value, wrong: &'static str) -> Res<&'v str> {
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
    const WRONG: &str = "malformed JSON shape";
    code(v)?;
    let texts = list(v, WRONG)?.iter().map(|t| text(t, WRONG)).collect::<Res<Vec<&str>>>()?;
    Shape::parse(&texts).ok_or(doom("R004", WRONG))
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
fn link(
    buf: &mut TextBuf,
    parts: &[UrlPart<&str, usize>],
    value: impl Fn(usize) -> Res<String>,
) -> Res<bool> {
    let texts = parts
        .iter()
        .map(|p| match p {
            UrlPart::Literal(t) => Ok(UrlPart::Literal((*t).to_string())),
            UrlPart::Value(i) => value(*i).map(UrlPart::Value),
        })
        .collect::<Res<Vec<UrlPart<String, String>>>>()?;
    let parts: Vec<UrlPart<&str, &str>> = texts.iter().map(UrlPart::as_strs).collect();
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

fn clock() -> Res<Duration> {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_err(|_| doom("R050", "the clock shows a time before 1970"))
}

/// Text for a JSON string in the log. Characters that end a line, control a terminal, or are
/// invisible or turn the direction of text around are written as escapes, so that what a visitor
/// sends can neither look like another record nor hide.
fn visible(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let hidden = c.is_control()
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}');
        if hidden {
            for unit in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        } else {
            if matches!(c, '"' | '\\') {
                out.push('\\');
            }
            out.push(c);
        }
    }
    out
}

impl Machine<'_> {
    /// Charges for work that depends on the size of a text.
    pub(crate) fn spend(&mut self, bytes: usize) -> Res<()> {
        self.fuel = self.fuel.checked_sub((bytes / 64) as u64 + 1).ok_or(FUEL)?;
        Ok(())
    }

    fn password<T>(&mut self, b: Builtin, p: &Value, work: impl FnOnce(&str) -> Res<T>) -> Res<T> {
        let password = p.as_text().ok_or(doom("R004", "a password must be a string"))?;
        if password.chars() > password::MAX_PASSWORD {
            return Err(INVALID);
        }
        self.fuel = self.fuel.checked_sub(password::FUEL).ok_or(FUEL)?;
        self.audit(json!({ "event": b.name() }))?;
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

    fn granted(&self, cap: Cap) -> Res<&[String]> {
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

    fn line(&mut self, s: &str) -> Res<Value> {
        let lost = |_| doom("R050", "output could not be written");
        self.out.write_all(s.as_bytes()).map_err(lost)?;
        self.out.write_all(b"\n").map_err(lost)?;
        self.out.flush().map_err(lost)?;
        Ok(Value::none())
    }

    /// Writes one record of the log: one line, whatever `message` contains.
    fn record(&mut self, message: &str) -> Res<Value> {
        let module = self.program.modules.get(self.module).ok_or(FAULT)?;
        let end = message.char_indices().nth(MAX_RECORD).map_or(message.len(), |(at, _)| at);
        let (message, rest) = message.split_at_checked(end).ok_or(FAULT)?;
        let cut = if rest.is_empty() { String::new() } else { format!("\"cut\":{},", rest.chars().count()) };
        let line = format!(
            "log {{{cut}\"message\":\"{}\",\"module\":\"{}\",\"time\":{}}}\n",
            visible(message),
            visible(&module.name),
            clock()?.as_millis()
        );
        self.log
            .write_all(line.as_bytes())
            .and_then(|()| self.log.flush())
            .map_err(|_| doom("R050", "the log could not be written"))?;
        Ok(Value::none())
    }

    /// Matches a path to a granted root. Opening it can still show that it leads out of there.
    fn place(&mut self, cap: Cap, path: &Value) -> Res<Place> {
        let grants = self.granted(cap)?;
        no_secret(path)?;
        let name = text(path, "path must be a string")?;
        let label = path.deep();
        if label.anonymous() {
            return Err(doom("R037", "a file name uses the request but not who is signed in"));
        }
        // From the files of one person, `..` could lead to those of another.
        if label.about() != Label::NONE && name.split(['/', '\\']).any(|part| part == "." || part == "..") {
            return Err(doom("R037", "a file name for a signed-in person contains '.' or '..'"));
        }
        let found = Place::find(name, grants).ok_or(files::ESCAPE)?;
        self.audit(json!({ "event": cap.name(), "path": found.path() }))?;
        Ok(found)
    }

    pub(crate) fn builtin(&mut self, b: Builtin, args: Vec<Value>) -> Res<Value> {
        if self.only_reads && b.changes() {
            return Err(doom("R020", "a GET request must not change anything"));
        }
        if matches!(b, Builtin::Requires | Builtin::Ensures) {
            return contract::holds(b, &args);
        }
        if b.takes_apart() {
            return self.apart(b, &args);
        }
        match b {
            Builtin::Map => return self.heap.empty_map(),
            Builtin::TimeNow => return milliseconds(clock()?),
            Builtin::TimeMonotonic => return milliseconds(self.started.elapsed()),
            Builtin::IdNew => {
                let mut bytes = [0; 16];
                password::random(&mut bytes)?;
                return self.heap.str(id::random(bytes), Label::NONE);
            }
            _ => {}
        }
        let mut args = args.into_iter();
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
            | Builtin::Requires
            | Builtin::Ensures => Err(FAULT),
            Builtin::IdParse => {
                let text = text(&x, "id.parse() needs a string")?;
                undecided(&x)?;
                let found = id::valid(text).then(|| self.heap.str(text.into(), x.label.converted()));
                // Whether there is one says something about the text.
                self.heap.list(found.transpose()?.into_iter().collect(), x.label.converted())
            }
            Builtin::JsonBuild => {
                let shape = shape(y()?)?;
                no_secret(&x)?;
                let text = shaped::build(&x, &shape)?;
                self.spend(text.len())?;
                Ok(Value::new(Data::Json(self.heap.text(text)?), x.deep()))
            }
            Builtin::JsonParse => {
                let shape = shape(y()?)?;
                let text = text(&x, "json.parse() needs a string")?;
                undecided(&x)?;
                self.spend(text.len())?;
                shaped::parse(text, &shape, &self.heap, x.label.join(Label::U))
            }
            Builtin::JsonRead => {
                let shape = shape(y()?)?;
                let text = text(&x, "json.read() needs a string")?;
                undecided(&x)?;
                self.spend(text.len())?;
                let label = x.label.join(Label::U);
                let found = tolerant::read(text, &shape, &self.heap, label)?;
                // Whether it fits says something about the text.
                self.heap.list(found.into_iter().collect(), label)
            }
            Builtin::Hmac => {
                let key = text(&x, "the key of hmac() must be a string")?;
                if x.label != Label::S || key.is_empty() {
                    return Err(doom("R035", "the key of hmac() must be a secret"));
                }
                let mac = doom_code::mac_hex(key.as_bytes(), &y()?.text_form(false)?).ok_or(FAULT)?;
                self.heap.str(mac, y()?.deep().about())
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
                self.heap.str(hash, x.label.about())
            }
            Builtin::PasswordVerify => {
                const WRONG: &str = "the stored hash must be an Option of a string";
                let stored = match list(y()?, WRONG)? {
                    [] => None,
                    [hash] => Some(text(hash, WRONG)?),
                    _ => return Err(doom("R004", WRONG)),
                };
                let same = self.password(b, &x, |p| password::verify(p, stored))?;
                Ok(Value::bool(same, x.label.join(y()?.deep()).only(Label::PERSONAL)))
            }
            Builtin::SecretEquals => {
                const WRONG: &str = "secret.equals() needs two strings";
                let other = y()?;
                text(&x, WRONG)?;
                text(other, WRONG)?;
                self.audit(json!({ "event": b.name() }))?;
                Ok(Value::bool(equal(&x, other)?, x.label.join(other.label).only(Label::PERSONAL)))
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
                let value = value.ok_or(doom("R050", "secret is not provisioned"))?;
                self.audit(json!({ "event": "secret.read", "name": name }))?;
                self.heap.str(value, Label::S)
            }
            Builtin::Print => {
                if x.deep().secret() {
                    self.audit(json!({ "event": "redacted", "sink": "print" }))?;
                }
                self.line(&x.text_form(true)?)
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
            Builtin::Html => self.html(&x, second.ok_or(FAULT)?),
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
                self.heap.str(value.as_str().into(), x.label.checked())
            }
            Builtin::Hash => {
                let label = x.deep();
                if label.secret() && label.untrusted() {
                    return Err(doom("R036", "hash() does not protect a password or token from outside"));
                }
                // Anyone can hash all the small numbers.
                let kept = label.about().join(label.only(Label::NUMBER));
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
                let label = x.label.only(Label::S).join(x.deep().only(Label::PERSONAL));
                Ok(Value::int(i64::try_from(n).map_err(|_| OVERFLOW)?, label))
            }
            Builtin::Str => self.heap.str(x.text_form(false)?, x.deep()),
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
                Ok(Value::int(s.parse().map_err(|_| OVERFLOW)?, x.label.converted()))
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
                self.heap.str(self.files.read(&self.config.root, &at)?, Label::U)
            }
            Builtin::File => self.file(&x),
            Builtin::FsWrite => {
                let data = y()?;
                self.granted(Cap::FsWrite)?;
                no_secret(data)?;
                let data = data.text_form(false)?;
                let at = self.place(Cap::FsWrite, &x)?;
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
                let to = self.heap.str(to.ok_or(INVALID)?, y()?.deep())?;
                self.heap.list(vec![Value::int(303, Label::NONE), to], Label::NONE)
            }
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
        let label = path.deep().without(Label::NUMBER).join(Label::U);
        let name = at.path();
        let found = match served::kind(&name) {
            Some(kind) => self.files.find(&self.config.root, &at)?.map(|found| (kind, found)),
            None => None,
        };
        let Some((kind, (file, size))) = found else {
            return self.heap.list(vec![Value::int(404, Label::NONE), Value::none()], label);
        };
        self.spend(size)?;
        let bytes = Files::bytes(file, size)?;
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
        let sent = body.as_ref().map_or(0, |(_, b)| b.len());
        self.fuel = self.fuel.checked_sub(http::FUEL).ok_or(FUEL)?;
        self.spend(sent)?;
        let names: Vec<&str> = keys.iter().map(|(name, _)| name.as_str()).collect();
        let scheme = if origin.secure { "https" } else { "http" };
        let to = format!("{scheme}://{}", origin.authority());
        self.audit(
            json!({ "event": "http.send", "method": method, "origin": to, "keys": names, "bytes": sent }),
        )?;
        self.outside()?;
        let client = match &self.client {
            Some(client) => client,
            None => self.client.insert(Client::new()?),
        };
        let body = body.as_ref().map(|(kind, text)| (*kind, text.as_str()));
        let request = http::Request { origin: &origin, method, target: &target, headers: &headers, body };
        let (address, reply) = match client.send(&request) {
            // What the program may be told is that there is no answer. The reason is for the operator.
            Err(why) if tries && why.code == http::FAILED => {
                self.audit(json!({ "event": "http.failed", "origin": to, "reason": why.msg }))?;
                return self.heap.list(Vec::new(), Label::U);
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

    pub(crate) fn html(&mut self, parts: &Value, mut values: Value) -> Res<Value> {
        const WRONG: &str = "malformed template";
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
        let pieces = match (ready, &scanned) {
            (Some(pieces), _) | (None, Ok(pieces)) => pieces,
            (None, Err(_)) => return Err(doom("R034", "a value stands where HTML is not safe")),
        };
        // With a little more for each value, because numbers and escaped characters need it.
        let size = |v: &Value| v.as_text().map_or(0, |t| t.as_str().len()) + 32;
        let size = given.iter().chain(texts.items()).map(size).sum();
        // A page often grows by a piece at its end, and then the page itself goes on.
        let first = match pieces.first() {
            Some(Piece::Markup(i)) => values.take_markup(*i),
            _ => None,
        };
        let begun = first.is_some();
        let (mut buf, before) = match first {
            Some(t) => TextBuf::after(t, size),
            None => (TextBuf::with_room(size), None),
        };
        let given = list(&values, WRONG)?;
        let value = |i: usize| given.get(i).ok_or(FAULT);
        let plain = |i: usize| match value(i)? {
            Value { data: Data::Html(_), .. } => Err(doom("R004", "markup is only allowed between tags")),
            v => Ok(v),
        };
        // A link or a form field with the number of a record invites others.
        let reference = |i: usize| if value(i)?.deep().number() { Err(NUMBERED) } else { plain(i) };
        let mut dead = 0;
        for piece in pieces.iter().skip(begun.into()) {
            match piece {
                Piece::Literal(t) => buf.push(t)?,
                Piece::Markup(i) => match value(*i)? {
                    Value { data: Data::Html(t), .. } => buf.text(t)?,
                    v => buf.escaped_value(v)?,
                },
                Piece::Text(i) => buf.escaped_value(plain(*i)?)?,
                Piece::Attribute(i) => buf.escaped_value(reference(*i)?)?,
                Piece::Url(parts) => {
                    if !link(&mut buf, parts, |i| reference(i)?.text_form(false))? {
                        dead += 1;
                    }
                }
            }
        }
        // One bad link that somebody stored must not take the page away from everyone else.
        if dead > 0 {
            self.audit(json!({ "event": "link.replaced", "links": dead }))?;
        }
        // Escaped text is safe as markup, but it is still untrusted data everywhere else.
        let label = label.without(Label::NUMBER);
        Ok(Value::new(Data::Html(self.heap.built(buf, before)?), label))
    }

    /// `row` is the list of column types of a typed query.
    fn database(&mut self, b: Builtin, template: &Value, params: &Value, row: Option<&Value>) -> Res<Value> {
        self.granted(Cap::Db)?;
        code(template)?;
        let row = row.map(columns).transpose()?;
        let sql = text(template, "SQL template must be a string")?;
        no_secret(params)?;
        if params.deep().anonymous() {
            return Err(doom("R037", "a query uses the request but not who is signed in"));
        }
        let params: Vec<&Value> = list(params, "SQL parameters must be a list")?.iter().collect();
        if self.config.audit {
            let event = if b == Builtin::DbExec { "db.exec" } else { "db.query" };
            self.audit(json!({ "event": event, "sql": sql, "bound": params.len() }))?;
        }
        let db = match self.db.take() {
            Some(db) => db,
            None => Db::open(self.config.db.as_deref())?,
        };
        let db = self.db.insert(db);
        if self.one_step {
            db.begin()?;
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
        self.heap.str(process::run(program, &argv)?, Label::U)
    }
}
