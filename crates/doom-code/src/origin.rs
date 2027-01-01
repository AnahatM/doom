//! Where a request goes, and which key goes with it (SPEC.md section 14.4).

use crate::flaws::names_credential;
use crate::url::{fill, UrlPart};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Scheme, host and port of a server.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Origin {
    pub secure: bool,
    /// A name in lower case, or an address without brackets.
    pub host: String,
    pub port: u16,
}

impl Origin {
    /// Reads `https://host`, `http://host` or either with `:port`, and nothing after it.
    pub fn parse(text: &str) -> Option<Self> {
        let (secure, rest) = match text.strip_prefix("https://") {
            Some(rest) => (true, rest),
            None => (false, text.strip_prefix("http://")?),
        };
        let bracketed = rest.strip_prefix('[').and_then(|r| r.split_once(']'));
        let (host, port) = match bracketed {
            Some((address, after)) => (address.parse::<Ipv6Addr>().ok()?.to_string(), after),
            None => {
                let end = rest.find(':').unwrap_or(rest.len());
                let (host, after) = rest.split_at_checked(end)?;
                (name(host)?, after)
            }
        };
        let port = match port.strip_prefix(':') {
            Some(digits) if digits.bytes().all(|b| b.is_ascii_digit()) => {
                digits.parse().ok().filter(|p| *p > 0)?
            }
            None if port.is_empty() => Self::usual(secure),
            _ => return None,
        };
        Some(Origin { secure, host, port })
    }

    /// The origin a URL begins with, and what follows it.
    pub fn split(url: &str) -> Option<(Self, &str)> {
        let start = url.find("://")? + 3;
        let end = url.get(start..)?.find(['/', '?', '#', '\\']).map_or(url.len(), |at| start + at);
        let (origin, rest) = url.split_at_checked(end)?;
        Some((Self::parse(origin)?, rest))
    }

    fn usual(secure: bool) -> u16 {
        if secure {
            443
        } else {
            80
        }
    }

    /// The address, if the origin has one instead of a name.
    pub fn address(&self) -> Option<IpAddr> {
        self.host.parse().ok()
    }

    /// The value of the `Host` header.
    pub fn authority(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        if self.port == Self::usual(self.secure) {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }
}

/// A host name in lower case, or an IPv4 address in its usual form. Other spellings of an address,
/// such as `127.1` or `0x7f000001`, are refused because systems disagree on what they mean.
pub(crate) fn name(host: &str) -> Option<String> {
    let label = |l: &str| {
        (1..=63).contains(&l.len())
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            && !l.starts_with('-')
            && !l.ends_with('-')
    };
    if host.len() > 253 || !host.split('.').all(label) {
        return None;
    }
    let last = host.rsplit('.').next()?;
    let number = last.bytes().all(|b| b.is_ascii_digit())
        || last.get(..2).is_some_and(|start| start.eq_ignore_ascii_case("0x"));
    if number && host.parse::<Ipv4Addr>().is_err() {
        return None;
    }
    Some(host.to_ascii_lowercase())
}

/// Checks the text an author wrote around the values of a request URL. Returns where it leads, or why
/// it is refused.
pub fn destination(parts: &[&str]) -> Result<Origin, &'static str> {
    let first = parts.first().copied().unwrap_or_default();
    let Some((origin, rest)) = Origin::split(first) else {
        return Err("the URL must begin with http:// or https:// and a host");
    };
    if rest.is_empty() && parts.len() > 1 {
        return Err("a value may only follow the '/' after the host");
    }
    if !rest.is_empty() && !rest.starts_with('/') {
        return Err("write a '/' after the host");
    }
    literal(rest, parts.get(1..).unwrap_or_default())?;
    Ok(origin)
}

/// Checks what an author wrote of a path and query: `rest`, and the text after each value.
pub(crate) fn literal(rest: &str, after: &[&str]) -> Result<(), &'static str> {
    let texts = std::iter::once(rest).chain(after.iter().copied());
    for text in texts {
        if !text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~/?&=:@!$'()*+,;%[]".contains(&b)) {
            return Err(
                "this character does not belong in a URL; write it as % and two hex digits, or as a value",
            );
        }
        let encoded = |piece: &str| {
            piece.as_bytes().first_chunk().is_some_and(|two: &[u8; 2]| two.iter().all(u8::is_ascii_hexdigit))
        };
        if !text.split('%').skip(1).all(encoded) {
            return Err("'%' must be followed by two hex digits");
        }
    }
    // A value cannot become `..`, so only what the author wrote needs a look. `\0` stands for a value.
    let path = std::iter::once(rest).chain(after.iter().copied()).collect::<Vec<_>>().join("\0");
    let path = path.split('?').next().unwrap_or_default().to_ascii_lowercase().replace("%2e", ".");
    if path.split('/').any(|s| s == "." || s == "..") {
        return Err("'.' and '..' in the path are not allowed");
    }
    Ok(())
}

/// The path and query of a request with its values filled in. `None` if a value is not acceptable
/// where it stands. [`destination`] must have accepted `parts`.
pub fn target(parts: &[&str], values: &[String]) -> Option<String> {
    let url = filled(parts, values)?;
    let (_, rest) = Origin::split(&url)?;
    Some(if rest.is_empty() { "/".into() } else { rest.into() })
}

/// The URL with its values filled in.
pub(crate) fn filled(parts: &[&str], values: &[String]) -> Option<String> {
    let mut all = Vec::new();
    let mut query = false;
    for (i, part) in parts.iter().enumerate() {
        all.push(UrlPart::Literal(*part));
        query |= part.contains('?');
        if let Some(v) = values.get(i) {
            // `/users/` + "" + `/delete` would be another address.
            if v.is_empty() && !query {
                return None;
            }
            all.push(UrlPart::Value(v.as_str()));
        }
    }
    fill(&all).map(|url| url.concat())
}

/// A grant of `net.key`: `https://api.example.com Authorization: Bearer <API_KEY>`. The runtime adds
/// the header to every request of the module to that origin. The program never holds the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetKey {
    pub origin: Origin,
    pub header: String,
    pub before: String,
    /// The name of the secret.
    pub secret: String,
    pub after: String,
}

/// Headers that say how a message is read or what the client sends itself.
const RESERVED: [&str; 16] = [
    "accept",
    "accept-encoding",
    "connection",
    "content-encoding",
    "content-length",
    "content-type",
    "cookie",
    "expect",
    "host",
    "keep-alive",
    "proxy-connection",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "user-agent",
];

/// Whether an author can have a header of this name sent. `form` says how the whole is written.
fn free(header: &str, form: &'static str) -> Result<(), &'static str> {
    if header.is_empty() || !header.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err(form);
    }
    if RESERVED.contains(&header.to_ascii_lowercase().as_str()) {
        return Err("this header is set by the runtime");
    }
    Ok(())
}

/// A grant of `net.header`: `https://api.example.com Api-Version: 2`. The runtime adds the header to every
/// request of the module to that origin. Its value stands in the program for everybody to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetHeader {
    pub origin: Origin,
    pub header: String,
    pub value: String,
}

impl NetHeader {
    pub fn parse(grant: &str) -> Result<Self, &'static str> {
        const FORM: &str = "write it as \"https://host Header-Name: value\"";
        let (origin, rest) = grant.split_once(' ').ok_or(FORM)?;
        let origin = Origin::parse(origin).ok_or(FORM)?;
        let (header, value) = rest.split_once(": ").ok_or(FORM)?;
        free(header, FORM)?;
        if names_credential(header) {
            return Err("a header that proves who calls belongs into net.key, with the name of a secret");
        }
        // `<NAME>` would look like a secret that is filled in.
        let plain = value.bytes().all(|b| (b' '..=b'~').contains(&b) && b != b'<' && b != b'>');
        if !plain || value.trim() != value || value.is_empty() {
            return Err(FORM);
        }
        Ok(NetHeader { origin, header: header.into(), value: value.into() })
    }
}

impl NetKey {
    pub fn parse(grant: &str) -> Result<Self, &'static str> {
        const FORM: &str = "write it as \"https://host Header-Name: <SECRET_NAME>\"";
        let (origin, rest) = grant.split_once(' ').ok_or(FORM)?;
        let origin = Origin::parse(origin).ok_or(FORM)?;
        let (header, value) = rest.split_once(": ").ok_or(FORM)?;
        let (before, rest) = value
            .split_once('<')
            .ok_or("the key itself must not be written here; name it, as in <API_KEY>")?;
        let (secret, after) = rest.split_once('>').ok_or(FORM)?;
        free(header, FORM)?;
        if secret.is_empty() || !secret.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(FORM);
        }
        let plain = |t: &str| t.bytes().all(|b| (b' '..=b'~').contains(&b) && b != b'<' && b != b'>');
        if !plain(before) || !plain(after) {
            return Err(FORM);
        }
        if !origin.secure && !origin.address().is_some_and(|a| a.is_loopback()) {
            return Err("a key is only sent over https");
        }
        Ok(NetKey {
            origin,
            header: header.into(),
            before: before.into(),
            secret: secret.into(),
            after: after.into(),
        })
    }

    /// The value of the header. `None` if the key has characters that cannot stand in one.
    pub fn value(&self, key: &str) -> Option<String> {
        let whole = !key.is_empty() && key.bytes().all(|b| (b'!'..=b'~').contains(&b));
        whole.then(|| format!("{}{key}{}", self.before, self.after))
    }
}

/// Whether an address is on the public internet, so that a name leading there cannot be a way to
/// reach the machine itself or its private network.
pub fn public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(a) => public_v4(a),
        IpAddr::V6(a) => {
            let [first, second, ..] = a.segments();
            let [.., w, x, y, z] = a.octets();
            let embedded = Ipv4Addr::new(w, x, y, z);
            match (first, second) {
                // Addresses of the other kind inside this one: mapped, and translated by the network.
                (0x64, 0xff9b) if a.octets().get(4..12) == Some(&[0; 8]) => public_v4(embedded),
                // 6to4 carries an IPv4 address after its prefix, 2001::/23 holds tunnels and tests.
                (0x2002, _) => false,
                (0x2001, s) if s < 0x200 => false,
                // Documentation.
                (0x2001, 0xdb8) => false,
                (0x3fff, s) if s < 0x1000 => false,
                (0..=0x1fff, _) => a.to_ipv4_mapped().is_some_and(public_v4),
                _ => first < 0x4000,
            }
        }
    }
}

fn public_v4(a: Ipv4Addr) -> bool {
    let special = match a.octets() {
        [0 | 10 | 127, ..] | [224..=255, ..] => true,
        [100, b, ..] => (64..128).contains(&b),
        [169, 254, ..] | [192, 168, ..] | [198, 18 | 19, ..] => true,
        [172, b, ..] => (16..32).contains(&b),
        [192, 0, 0 | 2, _] | [192, 88, 99, _] | [198, 51, 100, _] | [203, 0, 113, _] => true,
        _ => false,
    };
    !special
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin(secure: bool, host: &str, port: u16) -> Option<Origin> {
        Some(Origin { secure, host: host.into(), port })
    }

    #[test]
    fn origins() {
        assert_eq!(Origin::parse("https://api.example.com"), origin(true, "api.example.com", 443));
        assert_eq!(Origin::parse("https://API.example.com:443"), origin(true, "api.example.com", 443));
        assert_eq!(Origin::parse("http://127.0.0.1:9000"), origin(false, "127.0.0.1", 9000));
        assert_eq!(Origin::parse("http://[::1]:9000"), origin(false, "::1", 9000));
        for bad in [
            "",
            "https://",
            "ftp://a",
            "HTTPS://a",
            "//a",
            "a.example",
            "https://a/",
            "https://a/b",
            "https://a?b",
            "https://a#b",
            "https://user@a",
            "https://user:pw@a",
            "https://a:",
            "https://a:0",
            "https://a:65536",
            "https://a:+1",
            "https://a:1:2",
            "https://a b",
            "https://a\n",
            "https://a\\b",
            "https://a.",
            "https://.a",
            "https://a..b",
            "https://-a",
            "https://\u{e9}.example",
            "https://%61",
            "https://127.1",
            "https://0x7f.1",
            "https://0x7f000001",
            "https://2130706433",
            "https://127.0.0.01",
            "https://1.2.3.4.5",
            "https://a.1",
            "https://[::1",
            "https://[::1]x",
            "https://[1.2.3.4]",
            "https://[fe80::1%1]",
            "https://::1",
        ] {
            assert_eq!(Origin::parse(bad), None, "{bad:?}");
        }
        assert_eq!(Origin::parse("https://a:8443").unwrap().authority(), "a:8443");
        assert_eq!(Origin::parse("https://a:443").unwrap().authority(), "a");
        assert_eq!(Origin::parse("http://[::1]:81").unwrap().authority(), "[::1]:81");
    }

    #[test]
    fn destinations() {
        for ok in [
            &["https://a.example"][..],
            &["https://a.example/"],
            &["https://a.example/u/", "/x?q=", "&r=%20"],
            &["https://a.example/?u=http://b/.."],
            &["https://a.example/..a/.b"],
        ] {
            assert_eq!(destination(ok).map(|o| o.host), Ok("a.example".into()), "{ok:?}");
        }
        for bad in [
            &[][..],
            &[""],
            &["", "/x"],
            &["https://", "/x"],
            &["https://a", ".example/"],
            &["https://a.example", ""],
            &["https://a.example:", "/"],
            &["https://a.example?q=", ""],
            &["https://a.example#x"],
            &["https://a.example/#", ""],
            &["https://a.example\\@b.example/"],
            &["https://a.example@b.example/"],
            &["https://a.example/a b"],
            &["https://a.example/a\r\nX: y"],
            &["https://a.example/\u{e9}"],
            &["https://a.example/%2"],
            &["https://a.example/%", "41"],
            &["https://a.example/a/../b"],
            &["https://a.example/%2E%2e/b"],
            &["https://a.example/", "/./b"],
            &["https://a.example/a\0b"],
        ] {
            assert!(destination(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn values_stay_in_their_place() {
        let fill = |parts: &[&str], values: &[&str]| {
            target(parts, &values.iter().map(|v| (*v).to_string()).collect::<Vec<_>>())
        };
        assert_eq!(fill(&["https://a"], &[]).as_deref(), Some("/"));
        assert_eq!(
            fill(&["https://a/u/", "/x?q=", ""], &["a/b?\r\nX: y", ""]).as_deref(),
            Some("/u/a%2Fb%3F%0D%0AX%3A%20y/x?q=")
        );
        assert_eq!(fill(&["https://a/?q=", ""], &["..&r=1#"]).as_deref(), Some("/?q=..%26r%3D1%23"));
        for climbs in ["..", ".", ""] {
            assert_eq!(fill(&["https://a/u/", "/x"], &[climbs]), None, "{climbs:?}");
        }
        assert_eq!(fill(&["https://a/u/.", "/x"], &["."]), None);
    }

    #[test]
    fn keys_go_to_one_origin() {
        let key = NetKey::parse("https://api.example.com Authorization: Bearer <API_KEY>").unwrap();
        assert_eq!((key.origin.host.as_str(), key.header.as_str()), ("api.example.com", "Authorization"));
        assert_eq!(
            (key.before.as_str(), key.secret.as_str(), key.after.as_str()),
            ("Bearer ", "API_KEY", "")
        );
        assert_eq!(key.value("k-1").as_deref(), Some("Bearer k-1"));
        for bad in ["", "a\r\nX: y", "a b", "\u{e9}", "a\0"] {
            assert_eq!(key.value(bad), None, "{bad:?}");
        }
        assert!(NetKey::parse("http://127.0.0.1:9000 X-Key: <K>").is_ok());
        for bad in [
            "",
            "https://a.example",
            "https://a.example X-Key: abc",
            "https://a.example X-Key: <K",
            "https://a.example X-Key: <>",
            "https://a.example X-Key: <K> <L>",
            "https://a.example X-Key: <K>\r\nY: z",
            "https://a.example X-Key:<K>",
            "https://a.example : <K>",
            "https://a.example X Key: <K>",
            "https://a.example Host: <K>",
            "https://a.example content-length: <K>",
            "https://a.example Transfer-Encoding: <K>",
            "https://a.example/x X-Key: <K>",
            "http://a.example X-Key: <K>",
            "http://10.0.0.1 X-Key: <K>",
        ] {
            assert!(NetKey::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn fixed_headers() {
        let made = NetHeader::parse("https://api.example.com Api-Version: 2026-10-21").unwrap();
        assert_eq!((made.header.as_str(), made.value.as_str()), ("Api-Version", "2026-10-21"));
        assert_eq!(made.origin.host, "api.example.com");
        assert!(NetHeader::parse("http://a.example X-Y: a: b").is_ok());
        for bad in [
            "",
            "https://a.example",
            "https://a.example X-Y",
            "https://a.example X-Y:a",
            "https://a.example X-Y: ",
            "https://a.example X-Y:  a",
            "https://a.example X-Y: a\r\nZ: b",
            "https://a.example X-Y: <KEY>",
            "https://a.example/x X-Y: a",
            "https://a.example Host: b.example",
            "https://a.example Content-Length: 1",
            "https://a.example Authorization: x",
            "https://a.example X-Api-Key: x",
            "https://a.example X Y: a",
        ] {
            assert!(NetHeader::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn private_addresses() {
        for yes in [
            "1.1.1.1",
            "8.8.8.8",
            "100.63.0.1",
            "172.32.0.1",
            "192.0.1.1",
            "223.255.255.255",
            "2606:4700:4700::1111",
            "::ffff:8.8.8.8",
            "64:ff9b::808:808",
            "2001:4860:4860::8888",
        ] {
            assert!(public(yes.parse().unwrap()), "{yes}");
        }
        for no in [
            "0.0.0.0",
            "10.0.0.1",
            "100.64.0.1",
            "100.127.255.255",
            "127.0.0.1",
            "127.255.255.255",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.1",
            "192.0.2.1",
            "192.88.99.1",
            "192.168.1.1",
            "198.18.0.1",
            "198.19.0.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:10.0.0.1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "::127.0.0.1",
            "64:ff9b::a00:1",
            "64:ff9b:1::808:808",
            "100::1",
            "2001::1",
            "2001:db8::1",
            "2002:7f00:1::",
            "2002:808:808::",
            "3fff::1",
            "fc00::1",
            "fd00:ec2::254",
            "fe80::1",
            "fec0::1",
            "ff02::1",
            "4000::1",
            "5f00::1",
        ] {
            assert!(!public(no.parse().unwrap()), "{no}");
        }
    }

    #[test]
    fn a_name_and_a_key_have_one_form() {
        let long = |last: usize| format!("{}{}", "a.".repeat(100), "b".repeat(last));
        assert!(name(&long(53)).is_some() && name(&long(54)).is_none());
        let why = |grant: &str| NetKey::parse(grant).err();
        let form = why("https://a.example");
        assert!(form.is_some());
        for bad in
            ["Key: <A-B>", "Key: <A B>", "Key: a\u{1}<A>", "Key: \u{e9}<A>", "Key: <A>\u{1}", "Key: a>b<A>"]
        {
            assert_eq!(why(&format!("https://a.example {bad}")), form, "{bad:?}");
        }
        assert_eq!(why("https://a.example Key: a <A_1> b"), None);
    }
}
