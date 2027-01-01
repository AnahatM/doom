//! The sealed container (SPEC.md sections 9.1 and 9.3).

use crate::accounts::Keeper;
use crate::html::{self, Piece};
use crate::job::{self, Job};
use crate::migration::Migration;
use crate::route::{Access, Live, Login, Route};
use crate::tool::Tool;
use crate::{canonical, Builtin, Cap, Const, Function, Instr, Module, Program};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

pub const MAGIC: &str = "DOOMED";
/// Artifacts that use only Part A.
pub const VERSION: u64 = 1;
/// Artifacts that use a built-in of Part B, which a Part A runtime does not know.
pub const VERSION_B: u64 = 2;
/// Artifacts with more than one module. Each module holds its manifest and its functions.
pub const VERSION_MODULES: u64 = 3;
/// Artifacts that use the standard library of section 14. The form is that of version 3, and there
/// may be only one module.
pub const VERSION_LIBRARY: u64 = 4;
/// Artifacts that use random ids of records. The form is that of version 4.
pub const VERSION_ID: u64 = 5;
/// The first version with `secret.equals`.
pub const VERSION_SECRET: u64 = 6;
/// The first version with the functions on texts and lists.
pub const VERSION_TEXT: u64 = 7;
/// The first version with contracts.
pub const VERSION_CONTRACT: u64 = 8;
/// The first version with `file`.
pub const VERSION_FILES: u64 = 9;
/// The first version with what expects less of other servers: `http.try_get`, `http.try_post`, `json.read`
/// and `text.decimal`.
pub const VERSION_OUTSIDE: u64 = 9;
/// The first version with dates, uploads and the later functions on files, texts and lists.
pub const VERSION_LIBRARY_2: u64 = 10;
/// The first version with jobs, which an older runtime would never run.
pub const VERSION_SERVER: u64 = 10;
/// The first version with migrations, which an older runtime would never run.
pub const VERSION_DATA: u64 = 10;
/// The first version with `text.url`, and with pages in which a value leaves out its attribute or stands in a
/// `<meta>`.
pub const VERSION_FORMS: u64 = 10;
/// Live routes.
pub const VERSION_LIVE: u64 = 10;

/// The first version with accounts that the runtime keeps, `fresh` and e-mail.
pub const VERSION_ACCOUNTS: u64 = 10;
/// The first version with routes that take JSON of a type, tools for agents, `json.answer`, `json.schema`,
/// `personal.*` and the capability `net.header`.
pub const VERSION_CONNECTED: u64 = 10;

/// The only signature algorithm of section 13.
pub const ED25519: &str = "ed25519";

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Exactly `N` bytes in lowercase hex, so that every value has one spelling.
pub fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let digit = |b: &u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    };
    let pairs = text.as_bytes().chunks(2).map(|pair| match pair {
        [high, low] => Some(digit(high)? * 16 + digit(low)?),
        _ => None,
    });
    pairs.collect::<Option<Vec<u8>>>()?.try_into().ok()
}

/// The name of an Ed25519 public key: the first 16 hex digits of its SHA-256.
pub fn key_id(public_key: &[u8; 32]) -> String {
    sha256_hex(public_key).chars().take(16).collect()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// The seal of a canonical body: lowercase hex SHA-256.
pub fn seal_hex(canonical_body: &str) -> String {
    sha256_hex(canonical_body.as_bytes())
}

/// The Part A signature of a canonical body: lowercase hex HMAC-SHA-256.
pub fn mac_hex(key: &[u8], canonical_body: &str) -> Option<String> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).ok()?;
    mac.update(canonical_body.as_bytes());
    Some(hex(&mac.finalize().into_bytes()))
}

/// Whether a list of types mentions this one.
fn has(c: &Const, ty: &str) -> bool {
    let names = |t: &String| t.split(|c: char| !c.is_ascii_alphanumeric()).any(|word| word == ty);
    matches!(c, Const::List(types) if types.iter().any(names))
}

/// The oldest version whose runtimes do what this program needs.
fn version(p: &Program) -> u64 {
    let calls = || {
        p.functions.iter().flat_map(|f| &f.code).filter_map(|i| match i {
            Instr::CallB(b) => Some(*b),
            _ => None,
        })
    };
    // Older runtimes escape a URL like any other text, which does not stop `javascript:`.
    let has_url = |c: &Const| match c {
        Const::List(parts) => {
            let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
            html::scan(&parts).is_ok_and(|t| t.pieces.iter().any(|p| matches!(p, Piece::Url(_))))
        }
        _ => false,
    };
    let base = if p.modules.len() > 1 { VERSION_MODULES } else { VERSION };
    let base = if p.routes.iter().any(|r| r.upload) { VERSION_LIBRARY_2 } else { base };
    let base = if p.routes.iter().any(|r| r.live != Live::No) { VERSION_LIVE } else { base };
    let connected = p.toolbox.is_some()
        || p.routes.iter().any(|r| r.json.is_some() || r.aside)
        || p.modules.iter().any(|m| m.manifest.contains_key(&Cap::NetHeader));
    let accounts = p.login.as_ref().is_some_and(|l| l.keeper.accounts().is_some());
    let newer = accounts || p.routes.iter().any(|r| r.fresh.is_some()) || !p.migrations.is_empty();
    let base = if connected || newer { base.max(VERSION_CONNECTED) } else { base };
    let newest = calls().map(Builtin::since).fold(base, u64::max);
    let page = calls().any(|b| b == Builtin::Html) && p.consts.iter().any(has_url);
    // In the columns of a typed query, or in the shape of a JSON text.
    let typed = |b| matches!(b, Builtin::DbQueryTyped | Builtin::JsonBuild | Builtin::JsonParse);
    let written = calls().any(|b| b == Builtin::JsonBuild) && p.consts.iter().any(|c| has(c, "Json"));
    if !p.jobs.is_empty() || written {
        newest.max(VERSION_CONNECTED)
    } else if calls().any(typed) && p.consts.iter().any(|c| has(c, "Id")) {
        newest.max(VERSION_ID)
    } else if page || !p.routes.is_empty() || p.login.is_some() {
        newest.max(VERSION_LIBRARY)
    } else {
        newest
    }
}

fn instr_json(i: Instr, p: &Program, packaged: bool) -> Value {
    let name = |f: &Function| match p.modules.get(f.module) {
        Some(m) if packaged => format!("{}.{}", m.name, f.name),
        _ => f.name.clone(),
    };
    let (a, b) = match i {
        Instr::Call { func, argc } => (json!(p.functions.get(func).map(name)), argc),
        Instr::CallB(b) => (json!(b.name()), b.runtime_arity()),
        Instr::Const(n)
        | Instr::Load(n)
        | Instr::Store(n)
        | Instr::Jmp(n)
        | Instr::JmpF(n)
        | Instr::MkList(n)
        | Instr::Concat(n) => (json!(n), 0),
        Instr::Pop
        | Instr::Arith(_)
        | Instr::Cmp(_)
        | Instr::Not
        | Instr::Neg
        | Instr::Ret
        | Instr::Index => (json!(0), 0),
    };
    json!([i.op(), a, b])
}

/// How a route or a log-in names a function.
fn full_name(at: usize, p: &Program) -> Option<String> {
    let f = p.functions.get(at)?;
    Some(format!("{}.{}", p.modules.get(f.module)?.name, f.name))
}

/// A route says who may use it in exactly one way: `public`, `guard` or `login`.
fn route_json(r: &Route, p: &Program) -> Value {
    let name = |at: usize| full_name(at, p);
    let mut route =
        json!({ "method": r.method.name(), "path": r.path.to_string(), "handler": name(r.handler) });
    match r.access {
        Access::Guard(guard) => route["guard"] = json!(name(guard)),
        Access::Public => route["public"] = json!(true),
        Access::Login => route["login"] = json!(true),
    }
    if r.shared {
        route["shared"] = json!(true);
    }
    if r.upload {
        route["upload"] = json!(true);
    }
    if let Some(seconds) = r.fresh {
        route["fresh"] = json!(job::written(seconds));
    }
    if r.aside {
        route["aside"] = json!(true);
    }
    if let Some(body) = &r.json {
        route["json"] = json!(body.shape.texts());
        if let Some(keeps) = body.keeps {
            route["keeps"] = json!(full_name(keeps, p));
        }
    }
    if r.live != Live::No {
        route["live"] = r.live.time().map_or(json!(true), |time| json!(time));
    }
    route
}

/// A log-in names the function that finds an account, or says `accounts` if the runtime keeps them.
fn login_json(l: &Login, p: &Program) -> Value {
    let mut login = json!({ "path": l.path.to_string(), "page": full_name(l.page, p) });
    match &l.keeper {
        Keeper::Program(account) => login["account"] = json!(full_name(*account, p)),
        Keeper::Runtime(a) => {
            login["accounts"] = json!(true);
            if let Some(factor) = a.factor.name() {
                login["second_factor"] = json!(factor);
            }
            if let Some(mail) = &a.mail {
                login["mail"] = json!(mail.site);
                if mail.open {
                    login["open"] = json!(true);
                }
            }
        }
    }
    login
}

/// A job says when it runs in exactly one way: `every` or `daily`.
fn job_json(j: &Job, p: &Program) -> Value {
    let mut job = json!({ "handler": full_name(j.handler, p) });
    job[j.when.word()] = json!(j.when.time());
    job
}

fn tool_json(t: &Tool, p: &Program) -> Value {
    let mut tool = json!({
        "name": t.name, "about": t.about, "handler": full_name(t.handler, p),
        "takes": t.takes.shape.texts(), "notes": t.takes.about_texts(),
    });
    match t.guard() {
        Some(guard) => tool["guard"] = json!(full_name(guard, p)),
        None => tool["public"] = json!(true),
    }
    if let Some(keeps) = t.keeps {
        tool["keeps"] = json!(full_name(keeps, p));
    }
    for (flag, is) in [("shared", t.shared), ("reads", t.reads), ("aside", t.aside)] {
        if is {
            tool[flag] = json!(true);
        }
    }
    tool
}

/// The `body` object for a program and its verdict, which also gets the table of lines. There every version
/// takes it, also the older runtimes.
pub fn body_of(p: &Program, mut verdict: Value) -> Value {
    if let Some(lines) = p.lines.json(p.functions.iter().map(|f| f.code.len())) {
        verdict["lines"] = lines;
    }
    let version = version(p);
    let packaged = version >= VERSION_MODULES;
    let manifest = |m: &Module| -> Map<String, Value> {
        m.manifest.iter().map(|(cap, params)| (cap.name().to_string(), json!(params))).collect()
    };
    let consts: Vec<Value> = p
        .consts
        .iter()
        .map(|c| match c {
            Const::None => Value::Null,
            Const::Bool(b) => json!(b),
            Const::Int(n) => json!(n),
            Const::Str(s) => json!(s),
            Const::List(l) => json!(l),
        })
        .collect();
    let function = |f: &Function| {
        let code: Vec<Value> = f.code.iter().map(|i| instr_json(*i, p, packaged)).collect();
        json!({ "params": f.params, "nlocals": f.nlocals, "code": code })
    };
    let (false, [only]) = (packaged, p.modules.as_slice()) else {
        let mut modules = Map::new();
        for (i, m) in p.modules.iter().enumerate() {
            let mut functions = Map::new();
            for f in p.functions.iter().filter(|f| f.module == i) {
                let mut body = function(f);
                body["public"] = json!(f.public);
                functions.insert(f.name.clone(), body);
            }
            modules.insert(m.name.clone(), json!({ "manifest": manifest(m), "functions": functions }));
        }
        let mut body = json!({
            "magic": MAGIC, "version": version,
            "module": p.modules.get(p.entry).map(|m| &m.name),
            "modules": modules, "consts": consts, "verdict": verdict,
        });
        if !p.routes.is_empty() {
            body["routes"] = p.routes.iter().map(|r| route_json(r, p)).collect();
        }
        if !p.migrations.is_empty() {
            body["migrations"] = p.migrations.iter().map(Migration::json).collect();
        }
        if let Some(l) = &p.login {
            body["login"] = login_json(l, p);
        }
        if !p.jobs.is_empty() {
            body["jobs"] = p.jobs.iter().map(|j| job_json(j, p)).collect();
        }
        if let Some(b) = &p.toolbox {
            let tools: Vec<Value> = b.tools.iter().map(|t| tool_json(t, p)).collect();
            body["tools"] = json!({ "server": b.server, "path": b.path.to_string(), "list": tools });
        }
        return body;
    };
    let functions: Map<String, Value> = p.functions.iter().map(|f| (f.name.clone(), function(f))).collect();
    json!({
        "magic": MAGIC, "version": version, "module": only.name, "manifest": manifest(only),
        "consts": consts, "functions": functions, "verdict": verdict,
    })
}

/// Seals a body, signs it if a key is given, and returns the text of the `.doomed` file.
pub fn seal_artifact(body: Value, key: Option<&[u8]>) -> Option<String> {
    seal_signed(body, key, |_| Vec::new())
}

/// Like [`seal_artifact`], with the entries for `signatures` that `sign` makes for the canonical body.
pub fn seal_signed(body: Value, key: Option<&[u8]>, sign: impl FnOnce(&str) -> Vec<Value>) -> Option<String> {
    let text = canonical(&body)?;
    let mut artifact = json!({ "seal": seal_hex(&text) });
    if let Some(key) = key {
        artifact["signature"] = json!(mac_hex(key, &text)?);
    }
    let signatures = sign(&text);
    if !signatures.is_empty() {
        artifact["signatures"] = json!(signatures);
    }
    // `body` comes first in the canonical form, and its text is there already.
    let rest = canonical(&artifact)?;
    Some(format!("{{\"body\":{text},{}", rest.strip_prefix('{')?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_digests() {
        assert_eq!(seal_hex("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(
            mac_hex(b"key", "The quick brown fox jumps over the lazy dog").unwrap(),
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
    }

    #[test]
    fn hex_has_one_spelling() {
        assert_eq!(unhex("00ff1a"), Some([0, 255, 26]));
        for bad in ["", "00ff", "00ff1", "00ff1a00", "00FF1A", "0x001a", "00ff1\u{e9}", " 0ff1a"] {
            assert_eq!(unhex::<3>(bad), None, "{bad}");
        }
    }
}
