//! `mail.send` (SPEC.md section 14.13): who may get what, checked again whoever compiled the
//! program, and how mail leaves a request that was answered.

use crate::builtins::{no_secret, text, INVALID};
use crate::doom::{doom, Doom, Res, FAULT, FUEL, TEXT_LIMIT};
use crate::letter::{Kind, Letter};
use crate::machine::Machine;
use crate::post::{Courier, Report};
use crate::value::{Data, Label, Value};
use doom_code::mail::{self, Relay};
use doom_code::{Builtin, Cap};
use serde_json::json;
use std::time::Instant;

/// Fuel for one mail, so that one run makes at most 2,000 of them.
const COST: u64 = 1_000;

const STRANGER: Doom = doom("R032", "untrusted value chose who gets a mail");
const PRIVATE: Doom = doom("R037", "a mail to somebody else has data of the person who is signed in");
const OTHER: Doom =
    doom("R037", "the name of the person is not written as an address is, so it could be another one");
const UNSENT: Doom = doom("R050", "a mail could not be sent");

impl Machine<'_> {
    pub(crate) fn send_mail(&mut self, to: &Value, subject: &Value, body: &Value) -> Res<Value> {
        let relay = self.relay()?;
        for part in [to, subject, body] {
            no_secret(part)?;
        }
        let who = to.deep();
        let to = text(to, "an address must be a string")?;
        let address = mail::address(to).ok_or(INVALID)?;
        // Only the name itself, as an address is written: `ANN@` and `ann@` are one mailbox, and what is joined to a
        // name can make another one of it.
        let own = who.who() && who.only(Label::PERSONAL) == Label::NONE;
        if own && address != to {
            return Err(OTHER);
        }
        if !own {
            if who.untrusted() || who.visitor() {
                return Err(STRANGER);
            }
            let all = who.join(subject.deep()).join(body.deep());
            if all.only(Label::OWN) != Label::NONE {
                return Err(PRIVATE);
            }
        }
        let subject = text(subject, "a subject must be a string")?;
        mail::subject(subject).map_err(|_| INVALID)?;
        let html = matches!(body.data, Data::Html(_));
        let body = body.text_form(false)?;
        if body.len() > mail::MAX_BODY && body.chars().count() > mail::MAX_BODY {
            return Err(TEXT_LIMIT);
        }
        self.fuel = self.fuel.checked_sub(COST).ok_or(FUEL)?;
        self.spend(body.len())?;
        let host = relay.server.host.clone();
        let placed = self.shared.post.place(&address, Instant::now());
        let name = if placed { Builtin::MailSend.name() } else { "mail.refused" };
        self.audit(json!({ "event": name, "host": host, "bytes": body.len() }))?;
        if placed {
            self.outbox.push(Letter {
                relay,
                to: address,
                subject: subject.into(),
                body,
                html,
                kind: Kind::Program,
            });
        }
        Ok(Value::bool(placed, Label::NONE))
    }

    /// The mail server of the module whose code is running.
    pub(crate) fn relay(&self) -> Res<Relay> {
        let grant = self.granted(Cap::Mail)?.first().ok_or(FAULT)?;
        Relay::parse(grant).map_err(|_| doom("R020", "malformed grant of a mail server"))
    }

    /// Whether any module may send mail here. A test sends none, after every check was made.
    pub(crate) fn mails(&self) -> bool {
        !self.config.isolated && self.grants.iter().any(|g| g.contains_key(&Cap::Mail))
    }

    /// A folder takes the mail only while the server is for this computer alone. Asked before a port is opened to
    /// others, and again before anything is written.
    pub(crate) fn mail_stays_here(&self) -> Res<()> {
        if let Some(folder) = &self.config.mail_folder {
            let site = &self.config.site;
            if site.https || !site.hosts.is_empty() || !site.listen.is_loopback() {
                return Err(doom(
                    "R020",
                    "mail goes into a folder only while nobody else can reach the server",
                ));
            }
            if self.reaches(folder) {
                return Err(doom("R020", "the program could reach the folder with the mail"));
            }
        }
        Ok(())
    }

    /// Who hands the mail in. Its secrets are looked for before `main` runs, and not at the first mail.
    pub(crate) fn courier(&self) -> Res<Courier> {
        self.mail_stays_here()?;
        Courier::new(&self.config)
    }

    /// Hands over what one request has written, once it is certain that it counts.
    pub(crate) fn post_mail(&mut self) -> Res<()> {
        if self.config.isolated || self.outbox.is_empty() {
            self.drop_mail();
            return Ok(());
        }
        // The record comes first, because a mail cannot be called back.
        self.report()?;
        self.shared.post.put(std::mem::take(&mut self.outbox));
        Ok(())
    }

    /// Forgets what a request has written that was stopped.
    pub(crate) fn drop_mail(&mut self) {
        self.shared.post.forget(std::mem::take(&mut self.outbox));
    }

    /// Tells the operator what became of a mail, and never whose it was.
    pub(crate) fn mailed(&mut self, report: Report) -> Res<()> {
        self.module = self.program.entry;
        self.shared.operations.numbers.mail(report.failed.is_none());
        match report.failed {
            None => {
                self.note(json!({ "event": "mail.sent", "host": report.host, "tries": report.tries }))?;
            }
            Some(why) => {
                self.note(json!({
                    "event": "mail.failed", "host": report.host, "tries": report.tries, "reason": why
                }))?;
                self.tell(&format!("a mail could not be sent: {why}"))?;
            }
        }
        Ok(())
    }

    /// Waits until the mail of a program without a server is sent.
    pub(crate) fn finish_mail(&mut self, courier: &Courier) -> Res<()> {
        let shared = self.shared.clone();
        let mut failed = false;
        for report in shared.post.finish(courier) {
            failed |= report.failed.is_some();
            self.mailed(report)?;
        }
        if failed {
            return Err(UNSENT);
        }
        Ok(())
    }
}
