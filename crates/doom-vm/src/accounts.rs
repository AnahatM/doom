//! Accounts that the runtime keeps (SPEC.md section 14.14): the functions for programs, the second factor, and
//! the links by which somebody gets a password. No program sees a hash, a secret, a code or a link.

use crate::builtins::{clock, no_secret, text};
use crate::db::{Kept, Link};
use crate::doom::{doom, Doom, Res, FAULT};
use crate::letter::{Kind, Letter};
use crate::machine::Machine;
use crate::password;
use crate::post::To;
use crate::totp::{self, Typed};
use crate::value::{Data, Label, Value};
use doom_code::accounts::{self as rules, Accounts, Keeper, Page};
use doom_code::mail::address;
use doom_code::{hex, sha256_hex, Builtin, Cap};
use serde_json::json;
use std::net::IpAddr;
use std::time::Instant;

const NONE: Doom = doom("R020", "this program has no accounts that the runtime keeps");

/// Seconds for which a link is good that somebody asked for, and one that invites somebody.
const ASKED: u64 = 3_600;
const INVITED: u64 = 3 * 24 * 3_600;

/// Why somebody gets a link. It leads to the same page, and sets a password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reason {
    /// They asked for it: the password is lost, or they want an account.
    Asked,
    /// Somebody else gave them an account.
    Invited,
}

/// Somebody who asked for a link.
pub(crate) struct Asked {
    /// The address, in its one form.
    pub name: String,
    pub network: Option<IpAddr>,
    /// Whether they signed in before on this browser.
    pub known: bool,
}

/// What an account needs besides the password, and what was given.
pub(crate) enum Proof {
    /// It has no second factor.
    Unneeded,
    /// A code from the app, with its step of time.
    App(u64),
    /// The digest of a recovery code.
    Recovery(String),
    Wrong,
}

/// A secret for accounts without one, so that looking at a code takes the same work for everybody.
const NOBODY: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

pub(crate) fn link_digest(token: &str) -> String {
    sha256_hex(format!("link:{token}").as_bytes())
}

fn code_digest(name: &str, code: &str) -> String {
    sha256_hex(format!("code:{name}:{code}").as_bytes())
}

/// Seconds since 1970.
fn now() -> Res<u64> {
    clock().map(|since| since.as_secs())
}

impl Machine<'_> {
    /// The accounts that the log-in declares.
    pub(crate) fn kept_accounts(&self) -> Option<&Accounts> {
        self.program.login.as_ref()?.keeper.accounts()
    }

    /// Makes the tables before anything else runs, so that every machine finds them.
    pub(crate) fn open_accounts(&mut self) -> Res<()> {
        let Some(accounts) = self.kept_accounts() else { return Ok(()) };
        let granted = |cap| self.grants.get(self.program.entry).is_some_and(|g| g.contains_key(&cap));
        if !granted(Cap::Db) || (accounts.mail.is_some() && !granted(Cap::Mail)) {
            return Err(doom("R020", "capability was not granted"));
        }
        self.db()?.make_accounts()
    }

    /// The one form of a name. With mail it is an address.
    pub(crate) fn account_name(&self, text: &str) -> Option<String> {
        if self.kept_accounts().is_some_and(|a| a.mail.is_some()) {
            address(text.trim())
        } else {
            rules::name(text)
        }
    }

    /// What is stored for the person of this name, which has its one form.
    pub(crate) fn kept(&mut self, name: &str) -> Res<Option<Kept>> {
        self.accounts_db()?.kept(name)
    }

    /// The database for a statement of the runtime. In a request it belongs to the changes of this request.
    pub(crate) fn accounts_db(&mut self) -> Res<&crate::db::Db> {
        let one_step = self.one_step;
        let db = self.db()?;
        if one_step {
            db.begin()?;
        }
        Ok(db)
    }

    pub(crate) fn change_account(&mut self, b: Builtin, x: &Value, second: Option<&Value>) -> Res<Value> {
        self.granted(Cap::Db)?;
        let tested = self.config.isolated;
        if self.kept_accounts().is_none() {
            if !tested {
                return Err(NONE);
            }
            // The test of a package has no log-in of its own.
            self.db()?.make_accounts()?;
        }
        no_secret(x)?;
        let name = self.account_name(text(x, "the name of an account must be a string")?);
        match b {
            Builtin::AccountCreate => {
                let password = second.ok_or(FAULT)?;
                if password.as_text().is_some_and(|p| p.chars() < password::MIN_PASSWORD) {
                    return Err(password::TOO_SHORT);
                }
                // The same work whether or not the name is taken.
                let hash = self.password(b, password, password::hash)?;
                let made = match &name {
                    Some(name) => self.accounts_db()?.add_account(name, &hash, now()?)?,
                    None => false,
                };
                // It can be written in another way now, so it does not say who is signed in.
                let label = x.deep().derived();
                let name = name.filter(|_| made).map(|name| self.heap.str(name, label)).transpose()?;
                self.heap.list(name.into_iter().collect(), label)
            }
            Builtin::AccountInvite => {
                if !tested && self.kept_accounts().is_none_or(|a| a.mail.is_none()) {
                    return Err(NONE);
                }
                self.audit(json!({ "event": b.name() }))?;
                let accepted = match name {
                    Some(_) if tested => true,
                    Some(name) => self.invite(&name)?,
                    None => false,
                };
                Ok(Value::new(Data::Bool(accepted), Label::NONE))
            }
            Builtin::AccountRemove => {
                // Something beside the name, or the name in other letters, can be another account.
                let named = x.deep().who() && name.as_deref() != x.as_text().map(|t| t.as_str());
                if x.deep().only(Label::PERSONAL.join(Label::UNSURE)) != Label::NONE || named {
                    return Err(doom(
                        "R037",
                        "an account is named by the request and not by who is signed in",
                    ));
                }
                let gone = match &name {
                    Some(name) => self.accounts_db()?.remove_account(name)?,
                    None => false,
                };
                // Its sessions end with their next request, because there is no such account any more.
                self.audit(json!({ "event": b.name(), "found": gone }))?;
                Ok(Value::none())
            }
            _ => Err(FAULT),
        }
    }

    // ---- the second factor

    /// What the code that somebody typed is worth for this account. It is not used yet. The work is the same
    /// whether or not there is such an account, and whether or not it has a second factor.
    pub(crate) fn proof(&mut self, name: &str, kept: Option<&Kept>, typed: &str) -> Res<Proof> {
        let secret = kept.and_then(|k| k.secret.as_deref());
        let wall = now()?;
        let found = match totp::tidy(typed) {
            Typed::Code(code) => {
                let step = totp::step(secret.unwrap_or(NOBODY), &code, wall, kept.and_then(|k| k.step));
                step.map(Proof::App)
            }
            Typed::Recovery(code) => {
                let digest = code_digest(name, &code);
                self.accounts_db()?.has_code(name, &digest)?.then_some(Proof::Recovery(digest))
            }
            Typed::Other => None,
        };
        Ok(if secret.is_none() { Proof::Unneeded } else { found.unwrap_or(Proof::Wrong) })
    }

    /// Uses up a code, together with the change that it is for. Each counts once.
    pub(crate) fn use_proof(&mut self, name: &str, proof: &Proof) -> Res<()> {
        match proof {
            Proof::Unneeded => Ok(()),
            Proof::App(step) => self.accounts_db()?.use_step(name, *step),
            Proof::Recovery(digest) => {
                if !self.accounts_db()?.use_code(name, digest)? {
                    return Err(FAULT);
                }
                let left = self.accounts_db()?.codes_left(name)?;
                self.note(json!({ "event": "login.recovery", "name": name, "left": left }))?;
                self.notice(name, "One of your recovery codes was used.")
            }
            Proof::Wrong => Err(FAULT),
        }
    }

    /// Sets the second factor, with the step of the code that proved it, and gives new recovery codes for it.
    pub(crate) fn begin_factor(&mut self, name: &str, secret: &str, step: u64) -> Res<Vec<String>> {
        self.accounts_db()?.set_factor(name, Some((secret, step)))?;
        self.note(json!({ "event": "account.factor", "name": name, "on": true }))?;
        self.notice(name, "Two-factor sign-in was set up with a new app.")?;
        self.set_codes(name)
    }

    /// Other recovery codes for the same app. Somebody can sign in later with them, so the owner is told.
    pub(crate) fn new_codes(&mut self, name: &str) -> Res<Vec<String>> {
        self.notice(name, "Your account has new recovery codes. The old ones no longer work.")?;
        self.set_codes(name)
    }

    fn set_codes(&mut self, name: &str) -> Res<Vec<String>> {
        let codes = totp::recovery()?;
        let digests: Vec<String> = codes.iter().map(|code| code_digest(name, code)).collect();
        self.accounts_db()?.set_codes(name, &digests)?;
        self.note(json!({ "event": "account.codes", "name": name }))?;
        Ok(codes)
    }

    pub(crate) fn end_factor(&mut self, name: &str) -> Res<()> {
        self.accounts_db()?.set_factor(name, None)?;
        self.accounts_db()?.set_codes(name, &[])?;
        self.note(json!({ "event": "account.factor", "name": name, "on": false }))?;
        self.notice(name, "Two-factor sign-in was turned off.")
    }

    // ---- passwords and links

    /// Stores a password that somebody chose. All links end with it, and so do all sessions.
    pub(crate) fn new_password(&mut self, name: &str, hash: &str) -> Res<()> {
        let db = self.accounts_db()?;
        let new = db.add_account(name, hash, now()?)?;
        if !new {
            db.set_hash(name, hash)?;
        }
        db.end_links(name)?;
        let event = if new { "account.created" } else { "account.password" };
        self.note(json!({ "event": event, "name": name }))?;
        if new {
            return Ok(());
        }
        self.notice(name, "Your password was changed, and every other browser was signed out.")
    }

    /// The person to whom a link belongs, if it is still good: it is not too old, was not used, and nothing about
    /// the account changed since.
    pub(crate) fn link_of(&mut self, token: &str) -> Res<Option<String>> {
        let now = now()?;
        let Some(link) = self.accounts_db()?.link(&link_digest(token), now)? else { return Ok(None) };
        let account = self.kept(&link.name)?.map(|k| k.mark()).unwrap_or_default();
        Ok((account == link.account).then_some(link.name))
    }

    /// Sends the link that somebody asked for, if there is a reason to and there were not too many.
    pub(crate) fn send_asked(&mut self, asked: &Asked) -> Res<()> {
        let open = self.kept_accounts().and_then(|a| a.mail.as_ref()).ok_or(FAULT)?.open;
        let (name, now) = (asked.name.as_str(), Instant::now());
        // Whoever shows with their browser that they signed in here has a limit of their own, so that no stranger
        // can use it up.
        if !asked.known && !self.shared.post.ask(asked.network, name, now) {
            return self.too_many();
        }
        let kept = self.kept(name)?;
        let group = match (&kept, asked.known) {
            (None, _) => To::Stranger,
            (Some(_), false) => To::Account,
            (Some(_), true) => To::Known,
        };
        let wanted = kept.is_some() || open;
        let fits = self.shared.post.link(name, group, wanted, now);
        if wanted && !fits {
            self.too_many()?;
        }
        self.send_link(name, Reason::Asked, kept.as_ref(), fits).map(drop)
    }

    /// Sends an invitation, and says whether there were not too many. The answer is the same if there is an
    /// account already, which needs none.
    fn invite(&mut self, name: &str) -> Res<bool> {
        let kept = self.kept(name)?;
        if !self.shared.post.invite(name, Instant::now()) {
            self.too_many()?;
            return Ok(false);
        }
        self.send_link(name, Reason::Invited, kept.as_ref(), kept.is_none())
    }

    fn too_many(&mut self) -> Res<()> {
        self.note(json!({ "event": "account.link", "refused": "too many" }))
    }

    /// Makes a link for this address and writes the mail with it, if it is wanted. Everything but that is the same
    /// for every address, so that the next request does not tell who has an account. Returns whether there was a
    /// place for the mail, which is asked in any case.
    fn send_link(&mut self, name: &str, reason: Reason, kept: Option<&Kept>, wanted: bool) -> Res<bool> {
        let mut bytes = [0; 32];
        password::random(&mut bytes)?;
        let token = hex(&bytes);
        // Nobody gets to know the token of an address that is not wanted.
        let account = if wanted { kept.map(Kept::mark).unwrap_or_default() } else { "nobody".into() };
        let life = if reason == Reason::Invited { INVITED } else { ASKED };
        let link = Link { name: name.into(), account };
        let now = now()?;
        self.accounts_db()?.add_link(&link_digest(&token), &link, now, life)?;
        // A name without an account can be anything that somebody typed.
        self.note(match kept {
            Some(_) => json!({ "event": "account.link", "name": name }),
            None => json!({ "event": "account.link" }),
        })?;
        let placed = self.shared.post.link_place();
        if placed && !wanted {
            self.shared.post.leave(Kind::Link);
        } else if !placed && wanted {
            self.too_many()?;
        }
        if !placed || !wanted {
            return Ok(placed);
        }
        let site = self.site()?;
        let place = site.split_once("://").map_or(site.as_str(), |(_, host)| host).to_string();
        let first = match reason {
            Reason::Asked => format!("Somebody asked for this link on {place}. It was probably you."),
            Reason::Invited => format!("You are invited to {place}."),
        };
        let (time, other) = match reason {
            Reason::Asked => ("an hour", "If you did not ask for it"),
            Reason::Invited => ("three days", "If you do not want to join"),
        };
        let path = self.own_path(Page::New)?;
        let body = format!(
            "{first}\n\nChoose a password for {name}:\n\n{site}{path}?token={token}\n\nThe link works once, within \
             {time}. Do not share it. {other}, ignore this email.\n"
        );
        let letter = self.letter(name, &format!("Your link for {place}"), body, Kind::Link);
        // If the letter cannot be written, its place is free again.
        self.outbox.push(letter.inspect_err(|_| self.shared.post.leave(Kind::Link))?);
        Ok(true)
    }

    /// Tells the owner of an account what happened to it, if the runtime can write to them.
    fn notice(&mut self, name: &str, what: &'static str) -> Res<()> {
        if self.kept_accounts().is_none_or(|a| a.mail.is_none()) {
            return Ok(());
        }
        let site = self.site()?;
        let place = site.split_once("://").map_or(site.as_str(), |(_, host)| host).to_string();
        let path = self.own_path(Page::Mail)?;
        let body = format!(
            "{what}\n\nThe account is {name} on {place}. If this was not you, reset your password now:\n\n\
             {site}{path}\n"
        );
        let letter = self.letter(name, &format!("Your account on {place}"), body, Kind::Notice(what))?;
        self.outbox.push(letter);
        Ok(())
    }

    fn letter(&mut self, to: &str, subject: &str, body: String, kind: Kind) -> Res<Letter> {
        self.module = self.program.entry;
        let relay = self.relay()?;
        self.note(json!({ "event": "mail.send", "host": relay.server.host, "bytes": body.len() }))?;
        Ok(Letter { relay, to: to.into(), subject: subject.into(), body, html: false, kind })
    }

    /// Where links lead. It comes from the program, and never from a request. If mail is only written into a
    /// folder, it is this computer.
    fn site(&self) -> Res<String> {
        if self.config.mail_folder.is_some() {
            let port = crate::serve::granted_port(self.program).ok_or(FAULT)?;
            return Ok(format!("http://localhost:{port}"));
        }
        self.kept_accounts().and_then(|a| a.mail.as_ref()).map(|m| m.site.clone()).ok_or(FAULT)
    }

    /// The path of a page of the runtime.
    pub(crate) fn own_path(&self, page: Page) -> Res<String> {
        let login = self.program.login.as_ref().ok_or(FAULT)?;
        Ok(rules::below(&login.path, page).to_string())
    }

    /// Whether the program keeps the accounts itself, as those of version 0.1 do.
    pub(crate) fn keeps_accounts(&self) -> bool {
        matches!(self.program.login.as_ref().map(|l| &l.keeper), Some(Keeper::Program(_)))
    }
}
