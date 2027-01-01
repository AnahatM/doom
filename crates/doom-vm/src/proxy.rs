//! Which proxies stand before the server, and what they may say about a visitor (SPEC.md section 13.6). Anybody
//! can send a header, so only one from an address that the operator named counts.

use std::net::IpAddr;

/// The header that most proxies write the address of a visitor in.
const USUAL: &str = "x-forwarded-for";
/// Longest list of addresses in it that is looked at.
const MOST: usize = 50;

/// The proxies that the operator trusts. Without any, no header says who a visitor is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proxies {
    nets: Vec<Net>,
    /// In lower case.
    header: String,
}

impl Default for Proxies {
    fn default() -> Self {
        Proxies { nets: Vec::new(), header: USUAL.into() }
    }
}

/// An address, or all that begin with the same bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Net {
    address: u128,
    mask: u128,
    v4: bool,
}

/// An address as one number. Those of version 4 take part of the numbers of version 6.
fn bits(address: IpAddr) -> (u128, bool) {
    match address.to_canonical() {
        IpAddr::V4(a) => (u128::from(a.to_ipv6_mapped()), true),
        IpAddr::V6(a) => (u128::from(a), false),
    }
}

impl Net {
    fn parse(text: &str) -> Option<Net> {
        let (address, length) = text.split_once('/').map_or((text, None), |(a, n)| (a, Some(n)));
        let address: IpAddr = address.parse().ok()?;
        let whole = if address.is_ipv4() { 32 } else { 128 };
        let plain = |n: &str| n.bytes().all(|b| b.is_ascii_digit()) && !n.starts_with('0');
        let length = match length {
            Some(n) => {
                n.parse().ok().filter(|n| plain(length.unwrap_or_default()) && (8..=whole).contains(n))?
            }
            None => whole,
        };
        let (number, v4) = bits(address);
        // An address of version 4 that is written as one of version 6 would have another length.
        if v4 != address.is_ipv4() {
            return None;
        }
        let mask = u128::MAX.checked_shl(whole - length).unwrap_or(0);
        // Bits after the end would say that somebody meant another net.
        (number & !mask == 0 || length == whole).then_some(Net { address: number & mask, mask, v4 })
    }

    fn holds(self, address: IpAddr) -> bool {
        let (number, v4) = bits(address);
        v4 == self.v4 && number & self.mask == self.address
    }
}

impl Proxies {
    /// Reads addresses such as `10.0.0.2`, `10.0.0.0/8` and `fd00::/8`, and the name of the header.
    pub fn parse(all: &[String], header: Option<&str>) -> Result<Proxies, String> {
        let net = |text: &String| {
            Net::parse(text).ok_or_else(|| {
                format!("{text:?} is no address of a proxy; write one such as 10.0.0.2 or a net such as 10.0.0.0/8")
            })
        };
        let nets = all.iter().map(net).collect::<Result<Vec<_>, _>>()?;
        let header = header.unwrap_or(USUAL).to_ascii_lowercase();
        let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
        // These say something else, and a program or the runtime reads them.
        let other =
            ["authorization", "content-length", "content-type", "cookie", "host", "origin", "sec-fetch-site"];
        if header.is_empty() || !header.bytes().all(plain) || other.contains(&header.as_str()) {
            return Err(format!("{header:?} cannot be the header with the address of a visitor"));
        }
        if nets.is_empty() && header != USUAL {
            return Err(
                "a header with the address of a visitor needs the address of the proxy that sets it".into()
            );
        }
        Ok(Proxies { nets, header })
    }

    pub fn named(&self) -> bool {
        !self.nets.is_empty()
    }

    pub fn trusts(&self, peer: Option<IpAddr>) -> bool {
        peer.is_some_and(|peer| self.nets.iter().any(|net| net.holds(peer)))
    }

    /// The visitor behind these proxies. What stands left of the first stranger is only what that one says.
    /// An address that cannot be read is nobody's, and all of these visitors count as one.
    pub fn visitor(&self, header: Option<&str>) -> Option<IpAddr> {
        let read = |text: &str| -> Option<IpAddr> { text.trim_matches([' ', '\t']).parse().ok() };
        for text in header?.rsplit(',').take(MOST) {
            let address = read(text)?;
            if !self.trusts(Some(address)) {
                return Some(address);
            }
        }
        None
    }

    pub fn header(&self) -> &str {
        &self.header
    }
}

/// Whether nobody outside of this computer reaches an address. The one of all zeros leads here as well.
pub(crate) fn here(address: IpAddr) -> bool {
    let address = address.to_canonical();
    address.is_loopback() || address.is_unspecified()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn proxies(all: &[&str]) -> Result<Proxies, String> {
        Proxies::parse(&all.iter().map(|s| s.to_string()).collect::<Vec<_>>(), None)
    }

    #[test]
    fn only_named_addresses_are_trusted() {
        let p = proxies(&["10.0.0.0/8", "192.168.1.7", "fd00::/8"]).unwrap();
        for (peer, trusted) in [
            ("10.1.2.3", true),
            ("::ffff:10.1.2.3", true),
            ("11.1.2.3", false),
            ("192.168.1.7", true),
            ("192.168.1.70", false),
            ("fd12::1", true),
            ("fe80::1", false),
            ("::1", false),
            ("127.0.0.1", false),
        ] {
            assert_eq!(p.trusts(peer.parse().ok()), trusted, "{peer}");
        }
        assert!(!p.trusts(None) && !Proxies::default().trusts("127.0.0.1".parse().ok()));
        for bad in [
            "",
            "proxy",
            "10.0.0",
            "10.0.0.0/",
            "10.0.0.0/33",
            "0.0.0.0/0",
            "::/0",
            "10.0.0.0/7",
            "10.0.0.1/8",
            "10.0.0.0/08",
            "10.0.0.0/+8",
            " 10.0.0.1",
            "10.0.0.1:80",
            "::ffff:10.0.0.1",
            "*",
        ] {
            assert!(proxies(&[bad]).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_visitor_is_the_first_stranger_from_the_right() {
        let p = proxies(&["10.0.0.0/8"]).unwrap();
        for (header, visitor) in [
            ("203.0.113.9", Some("203.0.113.9")),
            ("1.2.3.4, 203.0.113.9", Some("203.0.113.9")),
            ("1.2.3.4, 203.0.113.9, 10.0.0.3", Some("203.0.113.9")),
            ("203.0.113.9,10.0.0.3,10.9.9.9", Some("203.0.113.9")),
            // Only proxies, something that is no address, and an address after it that would be believed.
            ("10.0.0.3", None),
            ("", None),
            ("203.0.113.9, unknown", None),
            ("203.0.113.9, 1.2.3.4:80", None),
        ] {
            let expected = visitor.map(|v| v.parse::<IpAddr>().unwrap());
            assert_eq!(p.visitor(Some(header)), expected, "{header}");
        }
        assert_eq!(p.visitor(None), None);
        assert_eq!(p.visitor(Some(&"10.0.0.1,".repeat(1_000))), None);
    }

    #[test]
    fn the_header_has_a_name_of_its_own() {
        let with = |header: &str| Proxies::parse(&["10.0.0.1".into()], Some(header));
        assert_eq!(with("CF-Connecting-IP").unwrap().header(), "cf-connecting-ip");
        for bad in ["", "a b", "a:", "Cookie", "HOST", "x\r\ny", "\u{e9}"] {
            assert!(with(bad).is_err(), "{bad:?}");
        }
        assert!(Proxies::parse(&[], Some("X-Real-IP")).is_err());
    }

    /// Both have the same number.
    #[test]
    fn an_address_of_the_other_version_is_another_one() {
        let net = Net::parse("10.0.0.0/8").unwrap();
        assert!(net.holds("10.0.0.1".parse().unwrap()) && net.holds("::ffff:10.0.0.1".parse().unwrap()));
        assert!(!net.holds("::a00:1".parse().unwrap()));
        assert!(!Net::parse("::a00:1").unwrap().holds("10.0.0.1".parse().unwrap()));
    }

    /// Inside, the numbers of the older version are a part of those of the newer one.
    #[test]
    fn a_large_net_holds_no_address_of_the_older_version() {
        let net = Net::parse("::/8").unwrap();
        assert!(net.holds("::5".parse().unwrap()) && !net.holds("10.0.0.1".parse().unwrap()));
    }
}
