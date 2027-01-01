//! E-mail (SPEC.md section 14.13): the server that takes it, addresses and subjects. The compiler, the judge
//! and the runtime check them with the same code, so nothing can hide in one of them.

use crate::origin::{self, Origin};
use crate::shown::hidden;

/// The secrets with which the runtime signs in at the mail server. No program sees them.
pub const USER: &str = "MAIL_USER";
pub const PASSWORD: &str = "MAIL_PASSWORD";
/// Who a mail comes from, if [`USER`] is no address. It may have a name: `Notes <notes@example.com>`.
pub const FROM: &str = "MAIL_FROM";

/// The mail server of a grant such as `smtp.example.com`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relay {
    pub server: Origin,
    /// Whether the connection begins in the clear and is encrypted before anything else is said. Otherwise it
    /// is encrypted from the start.
    pub starttls: bool,
}

/// Encrypted from the start (RFC 8314), and after `STARTTLS`.
const IMPLICIT: u16 = 465;
const STARTTLS: u16 = 587;

impl Relay {
    /// Reads `host`, `host:port` or `host:port starttls`. Each server has one way to write it.
    pub fn parse(grant: &str) -> Result<Relay, &'static str> {
        const FORM: &str = "write the mail server as its name, such as \"smtp.example.com\", or with a port";
        let (address, word) = match grant.strip_suffix(" starttls") {
            Some(address) => (address, true),
            None => (grant, false),
        };
        let mut server = Origin::parse(&format!("https://{address}")).ok_or(FORM)?;
        // An IPv6 address has colons of its own, in brackets.
        let ported = address.rsplit(']').next().is_some_and(|rest| rest.contains(':'));
        if !ported {
            server.port = IMPLICIT;
        } else if server.port == IMPLICIT {
            return Err("leave out the port 465, which is the usual one");
        }
        if server.port == 25 {
            return Err("port 25 is for mail between servers; a program hands it in on 465 or 587");
        }
        if word && matches!(server.port, IMPLICIT | STARTTLS) {
            return Err("the word 'starttls' is for other ports than 465 and 587, where it is known");
        }
        if address != address.to_ascii_lowercase() {
            return Err("write the mail server in lower case");
        }
        Ok(Relay { starttls: word || server.port == STARTTLS, server })
    }
}

/// Longest address (RFC 5321), and the longest part before the `@`.
const LONGEST: usize = 254;
const LONGEST_LOCAL: usize = 64;

/// The one form of an address, with small letters. `None` if it is no plain address: quoted parts, comments,
/// names around it, several of them, and addresses of a computer instead of a name are not accepted.
pub fn address(text: &str) -> Option<String> {
    let (local, domain) = text.split_once('@').filter(|_| text.len() <= LONGEST)?;
    let sign = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+/=?^_`{|}~-".contains(&b);
    let atoms = local.split('.').all(|atom| !atom.is_empty() && atom.bytes().all(sign));
    // The last part of a name is no number, so this is no address of a computer either.
    let top = domain.rsplit_once('.')?.1;
    let named = origin::name(domain).filter(|_| !domain.contains('_') && top.len() >= 2 && !numeric(top))?;
    (atoms && local.len() <= LONGEST_LOCAL).then(|| format!("{}@{named}", local.to_ascii_lowercase()))
}

fn numeric(label: &str) -> bool {
    label.bytes().all(|b| b.is_ascii_digit())
}

/// The mailbox that an address most likely leads to. Many servers ignore dots and what follows a `+`, and
/// limits on mail must not be avoided with them. It is no address to write to.
pub fn mailbox(address: &str) -> String {
    let (local, domain) = address.split_once('@').unwrap_or((address, ""));
    let local = local.split('+').next().unwrap_or_default().replace('.', "");
    format!("{local}@{domain}").to_ascii_lowercase()
}

/// Longest subject, in scalar values, and longest text of a mail.
pub const MAX_SUBJECT: usize = 200;
pub const MAX_BODY: usize = 100_000;

/// Whether a text can be the subject of a mail: one line without anything that is not seen.
pub fn subject(text: &str) -> Result<(), &'static str> {
    if text.trim().is_empty() {
        return Err("a mail needs a subject");
    }
    if text.contains(hidden) {
        return Err("a subject is one line without control characters or others that nobody sees");
    }
    if text.chars().count() > MAX_SUBJECT {
        return Err("a subject has at most 200 characters");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_servers() {
        for (text, port, starttls) in [
            ("smtp.example.com", 465, false),
            ("smtp.example.com:587", 587, true),
            ("smtp.example.com:2465", 2465, false),
            ("smtp.example.com:2525 starttls", 2525, true),
            ("127.0.0.1:9925", 9925, false),
            ("[::1]", 465, false),
            ("[::1]:9925 starttls", 9925, true),
        ] {
            let relay = Relay::parse(text).unwrap();
            assert_eq!((relay.server.port, relay.starttls), (port, starttls), "{text}");
        }
        for bad in [
            "",
            "smtp.example.com:465",
            "smtp.example.com:25",
            "smtp.example.com:587 starttls",
            "smtp.example.com:465 starttls",
            "smtp.example.com starttls",
            "smtp.example.com:2525 STARTTLS",
            "smtp.example.com:2525  starttls",
            "smtp.example.com:2525 plain",
            "SMTP.example.com",
            "smtps://smtp.example.com",
            "smtp.example.com/",
            "smtp.example.com:",
            "smtp.example.com:0",
            "user:password@smtp.example.com",
            "smtp.example.com\r\nX",
            "a b",
            "*.example.com",
        ] {
            assert!(Relay::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn addresses() {
        for (text, kept) in [
            ("ann@example.com", "ann@example.com"),
            ("Ann.Lee+notes@Mail.Example.COM", "ann.lee+notes@mail.example.com"),
            ("o'neil@example.co", "o'neil@example.co"),
        ] {
            assert_eq!(address(text).as_deref(), Some(kept));
        }
        for bad in [
            "",
            "ann",
            "@example.com",
            "ann@",
            "ann@localhost",
            "ann@example.c",
            "ann@example.com.",
            "ann@.example.com",
            "ann@-a.example",
            "ann@127.0.0.1",
            "ann@[127.0.0.1]",
            "ann@example.123",
            "ann@a_b.example",
            ".ann@example.com",
            "ann.@example.com",
            "a..b@example.com",
            "ann lee@example.com",
            "\"ann\"@example.com",
            "Ann <ann@example.com>",
            "<ann@example.com>",
            "ann@example.com,bob@example.com",
            "ann@example.com;bob@example.com",
            "ann@example.com bob@example.com",
            "ann@bob@example.com",
            "ann@example.com\r\nBcc: bob@example.com",
            "ann@example.com\n",
            "ann@example.com\0",
            "ann(comment)@example.com",
            "\u{e4}nn@example.com",
            "ann@ex\u{e4}mple.com",
            "ann@example.com ",
            " ann@example.com",
            "ann:x@example.com",
        ] {
            assert_eq!(address(bad), None, "{bad:?}");
        }
        assert_eq!(address(&format!("{}@example.com", "a".repeat(65))), None);
        assert_eq!(address(&format!("a@{}.com", "a.".repeat(130))), None);
        assert_eq!(mailbox("a.n.n+x@example.com"), mailbox("ann@example.com"));
    }

    #[test]
    fn subjects() {
        assert!(subject("Your order \u{2013} \u{fc}ber").is_ok());
        let long = "a".repeat(MAX_SUBJECT + 1);
        for bad in
            ["", " ", "a\r\nBcc: x@y.zz", "a\nb", "a\rb", "a\tb", "a\0", "a\u{2028}b", "a\u{202e}b", &long]
        {
            assert!(subject(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn an_address_has_a_length() {
        let long = |n: usize| format!("{}@{}{}.example", "a".repeat(60), "b.".repeat(80), "c".repeat(n));
        assert_eq!((long(25).len(), address(&long(25)).is_some()), (LONGEST, true));
        assert_eq!(address(&long(26)), None);
    }
}
