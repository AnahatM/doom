//! One mail as it goes over the wire (RFC 5322, SPEC.md section 14.13). Every part was checked before it comes
//! here, and is written so that it could not leave its place even if it had not been.

use crate::doom::{doom, Doom, Res};
use crate::password::{base64, random};
use doom_code::mail::{address, subject, Relay};
use doom_code::{calendar, hex};
use std::time::{SystemTime, UNIX_EPOCH};

const NO_SENDER: Doom =
    doom("R050", "the secret MAIL_FROM, or else MAIL_USER, must be the address that mail comes from");

/// Longest line of a mail, without its end, and of an encoded word in a header.
const LINE: usize = 76;
const WORD: usize = 45;

/// Whose mail it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The program sends it.
    Program,
    /// Somebody chooses a password with it.
    Link,
    /// Tells somebody what happened to their account. The mail begins with this sentence.
    Notice(&'static str),
}

impl Kind {
    /// Where it stands in lists of all kinds.
    pub fn at(self) -> usize {
        match self {
            Kind::Program => 0,
            Kind::Link => 1,
            Kind::Notice(_) => 2,
        }
    }
}

/// A mail that waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Letter {
    pub relay: Relay,
    pub to: String,
    pub subject: String,
    pub body: String,
    pub html: bool,
    pub kind: Kind,
}

/// Who a mail comes from: the address, and the whole header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sender {
    pub address: String,
    header: String,
}

impl Sender {
    /// Reads `notes@example.com` or `Notes <notes@example.com>`.
    pub fn new(text: &str) -> Res<Sender> {
        let (name, inner) = match text.strip_suffix('>').and_then(|t| t.split_once('<')) {
            Some((name, inner)) => (name.trim(), inner),
            None => ("", text),
        };
        let address = address(inner).ok_or(NO_SENDER)?;
        if name.is_empty() {
            return Ok(Sender { header: address.clone(), address });
        }
        subject(name).map_err(|_| NO_SENDER)?;
        Ok(Sender { header: format!("{} <{address}>", phrase(name)), address })
    }

    /// The name of the computer that the address belongs to.
    pub fn domain(&self) -> &str {
        self.address.split_once('@').map_or("", |(_, domain)| domain)
    }
}

fn padded(bytes: &[u8]) -> String {
    let mut text = base64(bytes);
    while !text.len().is_multiple_of(4) {
        text.push('=');
    }
    text
}

/// The same for the lines with which the runtime signs in.
pub(crate) fn encoded(bytes: &[u8]) -> String {
    padded(bytes)
}

/// Text for a header. What is not plain is written in encoded words, each on a line of its own (RFC 2047), and
/// so is text that only looks like one.
fn words(text: &str) -> String {
    let plain = text.bytes().all(|b| (b' '..=b'~').contains(&b)) && !text.contains("=?");
    if plain && text.trim() == text {
        return text.into();
    }
    let mut words = Vec::new();
    let mut word = String::new();
    for c in text.chars() {
        if word.len() + c.len_utf8() > WORD {
            words.push(std::mem::take(&mut word));
        }
        word.push(c);
    }
    words.push(word);
    let word = |w: &String| format!("=?utf-8?B?{}?=", padded(w.as_bytes()));
    words.iter().map(word).collect::<Vec<_>>().join("\r\n ")
}

/// A name before an address, which has signs with a meaning in this place.
fn phrase(name: &str) -> String {
    let atom = |b: u8| b.is_ascii_alphanumeric() || b == b' ' || b == b'-';
    match words(name) {
        same if same != name => same,
        _ if name.bytes().all(atom) => name.into(),
        _ => format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\"")),
    }
}

/// Quoted-printable (RFC 2045): short lines of plain signs, whatever the text holds.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push_str("\r\n");
        }
        let mut used = 0;
        for (i, b) in line.bytes().enumerate() {
            let last = i + 1 == line.len();
            let plain = matches!(b, b'!'..=b'<' | b'>'..=b'~') || (matches!(b, b' ' | b'\t') && !last);
            let width = if plain { 1 } else { 3 };
            // One place stays free for the sign that says that the line goes on.
            if used + width > LINE - 1 {
                out.push_str("=\r\n");
                used = 0;
            }
            if plain {
                out.push(char::from(b));
            } else {
                out.push_str(&format!("={b:02X}"));
            }
            used += width;
        }
    }
    out
}

fn date(milliseconds: i64) -> String {
    let form = calendar::Form::new("DD MMM YYYY hh:mm:ss");
    let text = form.ok().and_then(|form| form.write(milliseconds)).unwrap_or_default();
    format!("{text} +0000")
}

impl Letter {
    /// The whole mail, with lines that end in CR LF. `sender` says who it comes from.
    pub fn message(&self, sender: &Sender) -> Res<String> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let mut id = [0; 16];
        random(&mut id)?;
        let kind = if self.html { "html" } else { "plain" };
        Ok(format!(
            "Date: {}\r\nFrom: {}\r\nTo: {}\r\nSubject: {}\r\nMessage-ID: <{}@{}>\r\nMIME-Version: 1.0\r\n\
             Content-Type: text/{kind}; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\
             Auto-Submitted: auto-generated\r\n\r\n{}\r\n",
            date(i64::try_from(now).unwrap_or(0)),
            sender.header,
            self.to,
            words(&self.subject),
            hex(&id),
            sender.domain(),
            quoted(&self.body),
        ))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn letter(subject: &str, body: &str) -> Letter {
        let relay = Relay::parse("smtp.example.com").unwrap();
        Letter {
            relay,
            to: "ann@example.com".into(),
            subject: subject.into(),
            body: body.into(),
            html: false,
            kind: Kind::Program,
        }
    }

    #[test]
    fn one_mail() {
        let sender = Sender::new("Notes <notes@example.com>").unwrap();
        let text = letter("Hello", "Hi Ann,\nit costs 5 = five.\n").message(&sender).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        let lines: Vec<&str> = head.split("\r\n").collect();
        assert_eq!(
            lines.get(1..4).unwrap(),
            ["From: Notes <notes@example.com>", "To: ann@example.com", "Subject: Hello"]
        );
        assert_eq!(body, "Hi Ann,\r\nit costs 5 =3D five.\r\n\r\n");
        assert!(!head.contains('\r') || head.matches("\r\n").count() == 8, "{head}");
        assert_eq!(date(1_798_639_509_000), "30 Dec 2026 14:05:09 +0000");
    }

    /// Whatever stands in a subject or a name, it stays in its header.
    #[test]
    fn nothing_begins_a_new_header() {
        for text in [
            "a\r\nBcc: bob@example.com",
            "a\nBcc: bob@example.com",
            "a\r\n\r\nbody",
            "a\u{2028}b",
            "=?utf-8?B?DQpCY2M6IGJvYkBleGFtcGxlLmNvbQ==?=",
            " a",
            "\u{e4}".repeat(200).as_str(),
        ] {
            let shown = words(text);
            for line in shown.split("\r\n ") {
                assert!(line.len() <= LINE && line.bytes().all(|b| (b'!'..=b'~').contains(&b)), "{line:?}");
                assert!(line.starts_with("=?utf-8?B?") && line.ends_with("?="), "{line:?}");
            }
        }
        assert_eq!(words("Your order, 5 pieces"), "Your order, 5 pieces");
        assert_eq!(words("\u{e4}"), "=?utf-8?B?w6Q=?=");
        assert_eq!(phrase("Tea, \"fine\" <x>"), "\"Tea, \\\"fine\\\" <x>\"");
    }

    #[test]
    fn who_it_comes_from() {
        assert_eq!(Sender::new("Notes@Example.com").unwrap().address, "notes@example.com");
        for bad in [
            "",
            "notes",
            "Notes",
            "a@example.com, b@example.com",
            "Notes <a@example.com>, b",
            "x\r\ny <a@example.com>",
            "<a@example.com> x",
        ] {
            assert_eq!(Sender::new(bad), Err(NO_SENDER), "{bad:?}");
        }
    }

    #[test]
    fn lines_stay_short() {
        let long = "x".repeat(500) + &"\u{20ac}".repeat(100) + " \n.\nFrom a\t";
        let text = quoted(&long);
        assert!(text.split("\r\n").all(|line| line.len() <= LINE), "{text}");
        assert!(text.contains("=20\r\n.\r\nFrom a=09"));
        assert_eq!(quoted("a\r\nb\rc\nd"), "a\r\nb\r\nc\r\nd");
        assert_eq!(quoted("\0\u{7f}"), "=00=7F");
        // What was written can be read again.
        let joined = text.replace("=\r\n", "");
        assert_eq!(joined.matches("=E2=82=AC").count(), 100);
    }
}
