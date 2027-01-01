//! Hands a mail to the one server that may take it (RFC 5321, 3207, 4954 and 8314; SPEC.md section 14.13).
//!
//! Nothing but the greeting is said before the connection is encrypted and the server has proved its name.
//! What it said until then counts for nothing afterwards.

use crate::doom::Doom;
use crate::http::{connect, resolve, Client, UNREACHABLE};
use crate::letter::{encoded, Letter, Sender};
use crate::wire::{failure, Source, SLOW, UNPROVEN};
use doom_code::mail::Relay;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

/// Time for one try, from the first look for the server to its last word.
const WHOLE: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 30 });
/// Bytes and lines of one answer. Real ones have a few hundred bytes.
const ANSWER: usize = 16 * 1024;
const LINES: usize = 100;

/// Why a mail was not taken. The text is fixed and holds nothing that the server said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// It may work later.
    Now(&'static str),
    /// Trying again would not help.
    Always(&'static str),
}

type Res<T> = Result<T, Refused>;

const UNREADABLE: Refused = Refused::Now("the mail server gave an answer that is not valid, or broke off");
const NO_TLS: Refused = Refused::Always("the mail server does not encrypt the connection");
const INJECTED: Refused = Refused::Now("somebody added to what the mail server said before it was encrypted");
const NO_LOGIN: Refused = Refused::Always("the mail server offers no way to sign in that Doom knows");
const UNKNOWN: Refused = Refused::Always("the mail server did not accept MAIL_USER and MAIL_PASSWORD");

fn broken(d: Doom) -> Refused {
    match d {
        SLOW => Refused::Now("the mail server took too long"),
        UNPROVEN => Refused::Now("the mail server could not prove that it is the right one"),
        // A private address will not become a public one.
        d if d.code == "R020" => Refused::Always("the name of the mail server leads to a private address"),
        UNREACHABLE => Refused::Now("the mail server could not be reached"),
        _ => UNREADABLE,
    }
}

/// How the runtime signs in.
#[derive(Clone)]
pub(crate) struct Account {
    pub user: String,
    pub password: String,
}

/// One connection. `S` is the stream in the clear, or the encrypted one around it.
struct Talk<'s, S> {
    source: Source<'s, S>,
}

impl<'s, S: Read + Write> Talk<'s, S> {
    fn on(stream: &'s mut S) -> Self {
        Talk { source: Source::new(stream) }
    }

    fn say(&mut self, bytes: &[u8]) -> Res<()> {
        let stream = self.source.stream();
        stream.write_all(bytes).and_then(|()| stream.flush()).map_err(|e| broken(failure(&e)))
    }

    /// The code and the texts of an answer. All of its lines have to have one code.
    fn hear(&mut self) -> Res<(u16, Vec<String>)> {
        let (mut left, mut code, mut texts) = (ANSWER, None, Vec::new());
        for _ in 0..LINES {
            let line = self.source.line(&mut left).map_err(broken)?;
            let line = String::from_utf8_lossy(&line).into_owned();
            let (digits, rest) = line.split_at_checked(3).ok_or(UNREADABLE)?;
            let found = digits.parse::<u16>().ok().filter(|n| (200..600).contains(n)).ok_or(UNREADABLE)?;
            if !digits.bytes().all(|b| b.is_ascii_digit()) || code.is_some_and(|code| code != found) {
                return Err(UNREADABLE);
            }
            code = Some(found);
            let (goes_on, text) = match rest.split_at_checked(1) {
                None => (false, ""),
                Some((" ", text)) => (false, text),
                Some(("-", text)) => (true, text),
                Some(_) => return Err(UNREADABLE),
            };
            texts.push(text.to_string());
            if !goes_on {
                return Ok((found, texts));
            }
        }
        Err(UNREADABLE)
    }

    /// Says a line and hears the answer to it, which must have this code.
    fn ask(&mut self, line: &str, wanted: u16, other: &'static str) -> Res<Vec<String>> {
        self.say(format!("{line}\r\n").as_bytes())?;
        self.expect(wanted, other)
    }

    fn expect(&mut self, wanted: u16, other: &'static str) -> Res<Vec<String>> {
        match self.hear()? {
            (code, texts) if code == wanted => Ok(texts),
            (500.., _) => Err(Refused::Always(other)),
            _ => Err(Refused::Now(other)),
        }
    }

    /// What the server can do, in capital letters.
    fn greet(&mut self, name: &str) -> Res<Vec<String>> {
        let texts = self.ask(&format!("EHLO {name}"), 250, "the mail server did not answer the greeting")?;
        Ok(texts.iter().skip(1).map(|t| t.trim().to_ascii_uppercase()).collect())
    }

    fn sign_in(&mut self, offered: &[String], account: &Account) -> Res<()> {
        let ways = offered.iter().find_map(|line| line.strip_prefix("AUTH "));
        let has = |way: &str| ways.is_some_and(|ways| ways.split(' ').any(|w| w == way));
        let unknown = |why: Refused| if matches!(why, Refused::Always(_)) { UNKNOWN } else { why };
        const WHAT: &str = "the mail server did not let the program sign in";
        if has("PLAIN") {
            let both = encoded(format!("\0{}\0{}", account.user, account.password).as_bytes());
            return self.ask(&format!("AUTH PLAIN {both}"), 235, WHAT).map(drop).map_err(unknown);
        }
        if !has("LOGIN") {
            return Err(NO_LOGIN);
        }
        self.ask("AUTH LOGIN", 334, WHAT)?;
        self.ask(&encoded(account.user.as_bytes()), 334, WHAT).map_err(unknown)?;
        self.ask(&encoded(account.password.as_bytes()), 235, WHAT).map(drop).map_err(unknown)
    }

    /// Everything after the connection is encrypted.
    fn hand_in(&mut self, account: &Account, from: &Sender, to: &str, message: &str) -> Res<()> {
        let offered = self.greet(from.domain())?;
        self.sign_in(&offered, account)?;
        self.ask(
            &format!("MAIL FROM:<{}>", from.address),
            250,
            "the mail server does not take mail from this address",
        )?;
        const NOBODY: &str = "the mail server does not take mail for this person";
        self.ask(&format!("RCPT TO:<{to}>"), 250, NOBODY)?;
        const UNWANTED: &str = "the mail server did not take the mail";
        self.ask("DATA", 354, UNWANTED)?;
        self.say(stuffed(message).as_bytes())?;
        self.expect(250, UNWANTED)?;
        // The mail is theirs now, whatever they say to this.
        let _ = self.say(b"QUIT\r\n");
        Ok(())
    }
}

/// The mail with its end. A line that begins with a dot gets another one, or a line with one dot alone would
/// end the mail, and what follows would be commands.
fn stuffed(message: &str) -> String {
    let mut out = String::with_capacity(message.len() + 8);
    for line in message.split_inclusive("\r\n") {
        if line.starts_with('.') {
            out.push('.');
        }
        out.push_str(line);
    }
    if !out.ends_with("\r\n") {
        out.push_str("\r\n");
    }
    out + ".\r\n"
}

/// Hands one mail in. Every try has a connection of its own.
pub(crate) fn send(client: &Client, account: &Account, from: &Sender, letter: &Letter) -> Res<()> {
    let until = Instant::now() + WHOLE;
    let message = letter.message(from).map_err(broken)?;
    let Relay { server, starttls } = &letter.relay;
    let addresses = resolve(server).map_err(broken)?;
    let (_, mut stream) = connect(&addresses, until).map_err(broken)?;
    const BUSY: &str = "the mail server takes no mail now";
    if *starttls {
        let mut clear = Talk::on(&mut stream);
        clear.expect(220, BUSY)?;
        let offered = clear.greet(from.domain())?;
        if !offered.iter().any(|line| line == "STARTTLS") {
            return Err(NO_TLS);
        }
        clear.ask("STARTTLS", 220, "the mail server does not encrypt the connection")?;
        // Whoever sits in between could have sent this along, to have it count as said by the server.
        if clear.source.ahead() {
            return Err(INJECTED);
        }
    }
    let mut stream = client.secured(&server.host, stream).map_err(broken)?;
    let mut talk = Talk::on(&mut stream);
    if !*starttls {
        talk.expect(220, BUSY)?;
    }
    talk.hand_in(account, from, &letter.to, &message)
}

#[cfg(test)]
#[path = "smtp_tests.rs"]
mod tests;
