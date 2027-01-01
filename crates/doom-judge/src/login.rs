//! Reads the log-in of an artifact (SPEC.md section 14.3): who keeps the accounts, and the pages around the
//! forms.

use crate::body::{only_keys, text_of};
use crate::{refuse, Refusal, Res};
use doom_code::accounts::{Accounts, Factor, Keeper, Mail};
use doom_code::route::Login;
use doom_code::{Cap, Manifest};
use serde_json::{Map, Value};

fn malformed() -> Refusal {
    Refusal { code: "J001", msg: "malformed route or log-in".into() }
}

/// A flag is `true` or left out, so that there is one form only.
pub(crate) fn flag(from: &Map<String, Value>, key: &str) -> Res<bool> {
    match from.get(key) {
        None => Ok(false),
        Some(Value::Bool(true)) => Ok(true),
        Some(_) => Err(malformed()),
    }
}

/// `newest` says whether this version knows accounts of the runtime, and `function` finds a function by its
/// name and number of parameters.
pub(crate) fn read(
    login: &Value,
    newest: bool,
    manifest: Option<&Manifest>,
    function: impl Fn(&str, usize) -> Res<usize>,
) -> Res<Login> {
    let l = login.as_object().ok_or_else(malformed)?;
    let path = Login::path(text_of(l, "path").ok_or_else(malformed)?).map_err(|_| malformed())?;
    let page = text_of(l, "page").ok_or_else(malformed)?;
    if !newest || !flag(l, "accounts")? {
        only_keys(l, &["path", "account", "page"])?;
        let account = function(text_of(l, "account").ok_or_else(malformed)?, 1)?;
        return Ok(Login { path, keeper: Keeper::Program(account), page: function(page, 1)? });
    }
    only_keys(l, &["path", "accounts", "second_factor", "mail", "open", "page"])?;
    let factor = match l.get("second_factor") {
        None => Factor::None,
        Some(name) => name.as_str().and_then(Factor::from_name).ok_or_else(malformed)?,
    };
    let open = flag(l, "open")?;
    let mail = match l.get("mail") {
        None if open => return Err(malformed()),
        None => None,
        Some(site) => {
            let site = site.as_str().filter(|site| Mail::site(site).is_ok()).ok_or_else(malformed)?;
            Some(Mail { site: site.into(), open })
        }
    };
    let has = |cap| manifest.is_some_and(|m| m.contains_key(&cap));
    if !has(Cap::Db) || (mail.is_some() && !has(Cap::Mail)) {
        return refuse("J006", "accounts without the capabilities 'db' and 'mail' in the module that runs");
    }
    // It takes the title and the form, and before them which page it is, if it wants to know.
    let page = function(page, 2).or_else(|why| function(page, 3).map_err(|_| why))?;
    Ok(Login { path, keeper: Keeper::Runtime(Accounts { factor, mail }), page })
}
