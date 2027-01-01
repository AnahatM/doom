#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use doom_code::accounts::Keeper;
use doom_code::route::Access;

fn gate() -> Gate {
    let route = |method, path: &str| Route {
        method,
        path: Path::parse(path).unwrap(),
        access: Access::Public,
        shared: false,
        upload: false,
        fresh: None,
        json: None,
        live: Live::No,
        aside: false,
        handler: 0,
    };
    let routes = [route(Method::Get, "/a/{x}"), route(Method::Post, "/a/{x}")];
    let login = Login { path: Login::path("/login").unwrap(), keeper: Keeper::Program(0), page: 0 };
    Gate::new(&routes, Some(&login), vec!["localhost:1".into()], usual())
}

fn read(raw: &[u8]) -> Result<Request, Refused> {
    gate().read(&mut &raw[..])
}

/// Gives its bytes one at a time.
struct Drip<'a>(&'a [u8]);

impl Read for Drip<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(&mut buf[..1])
    }
}

const POST: &str = "POST /a/b%20c?q=1 HTTP/1.1\r\nHost: localhost:1\r\nSec-Fetch-Site: same-origin\r\n\
    Content-Type: application/x-www-form-urlencoded; charset=utf-8\r\nContent-Length: 7\r\n\r\nk=v+%2B&";

#[test]
fn a_form() {
    let request = read(POST.as_bytes()).unwrap();
    let one = |k: &str, v: &str| Fields::from([(k.to_string(), v.to_string())]);
    assert_eq!((request.to, request.method.as_str()), (To::Route(1), "POST"));
    assert_eq!(request.target, "/a/b%20c?q=1");
    assert_eq!(
        (&request.path, &request.query, &request.form),
        (&one("x", "b c"), &one("q", "1"), &one("k", "v +"))
    );
    assert_eq!((request.headers.len(), request.body.as_str()), (4, ""));
    assert_eq!(gate().read(&mut Drip(POST.as_bytes())), Ok(request));
}

/// Every request that is cut short is refused, wherever the cut is.
#[test]
fn requests_that_end_early() {
    for end in 0..POST.len() - 1 {
        assert!(read(&POST.as_bytes()[..end]).is_err(), "{end}");
    }
}

/// Changing any one byte gives a request that is refused or read without a panic, and one that is
/// read never got past the checks of its host and origin.
#[test]
fn requests_with_one_byte_changed() {
    let mut accepted = 0;
    for at in 0..POST.len() {
        for byte in [0, b'\t', b'\n', b'\r', b' ', b'%', b'&', b':', b'/', b'a', 0x7f, 0x80, 0xff] {
            let mut raw = POST.as_bytes().to_vec();
            raw[at] = byte;
            if let Ok(request) = read(&raw) {
                accepted += 1;
                assert!(request.headers["host"].eq_ignore_ascii_case("localhost:1"));
                assert_eq!(request.headers["sec-fetch-site"], "same-origin");
                let all = [&request.path, &request.query, &request.form, &request.headers];
                let texts = all.iter().flat_map(|f| f.iter()).flat_map(|(k, v)| [k, v]);
                assert!(texts.chain([&request.body]).all(|t| printable(t)));
            }
        }
    }
    assert!(accepted > 50, "{accepted}");
}

#[test]
fn who_sent_it() {
    let host = "a.example:8080";
    assert!(same_site(host, Some("same-origin"), None, true));
    assert!(same_site(host, Some("none"), Some("null"), true));
    assert!(same_site(host, None, Some("https://A.example:8080"), true));
    for (site, origin) in [
        (None, None),
        (Some("same-site"), Some("http://a.example:8080")),
        (Some("cross-site"), Some("http://a.example:8080")),
        (Some("Same-Origin"), None),
        (Some(""), Some("http://a.example:8080")),
        (None, Some("null")),
        (None, Some("a.example:8080")),
        (None, Some("ftp://a.example:8080")),
        (None, Some("http://a.example")),
        (None, Some("http://a.example:8080/")),
        (None, Some("http://a.example:80801")),
    ] {
        assert!(!same_site(host, site, origin, false), "{site:?} {origin:?}");
    }
}

#[test]
fn requests_of_the_log_in() {
    let to = |line: &str| {
        let raw = format!("{line} HTTP/1.1\r\nHost: localhost:1\r\nSec-Fetch-Site: same-origin\r\n\r\n");
        read(raw.as_bytes()).map(|r| r.to).map_err(|r| r.0)
    };
    assert_eq!(to("GET /login?next=/a/b"), Ok(To::LoginPage));
    assert_eq!(to("HEAD /login"), Ok(To::LoginPage));
    assert_eq!(to("POST /login"), Ok(To::Login));
    assert_eq!(to("POST /logout"), Ok(To::Logout));
    // A link or a picture must not be able to sign anyone out.
    assert_eq!((to("GET /logout"), to("DELETE /login"), to("GET /login/")), (Err(405), Err(405), Err(404)));
}

#[test]
fn a_visitor_is_only_sent_to_pages_of_the_program() {
    for page in ["/a/b", "/a/b?q=1&r=%2F", "/a/%2e", "/a/javascript:x"] {
        assert_eq!(gate().leads_to_page(page), page != "/a/%2e", "{page}");
    }
    for elsewhere in [
        "https://evil.example/a/b",
        "//evil.example/a/b",
        "//evil.example",
        "/\\evil.example",
        "\\\\evil.example",
        "/a/b\\",
        "/a//evil.example",
        "javascript:alert(1)",
        "/a/b\r\nX: y",
        " /a/b",
        "/a/b#c",
        "/a/%2F%2Fevil.example",
        "a/b",
        "",
        "/",
        "/login",
        "/logout",
        "/a/b?q=1&q=2",
        "/a/\u{e9}",
    ] {
        assert!(!gate().leads_to_page(elsewhere), "{elsewhere:?}");
    }
}

#[test]
fn cookies_of_the_log_in_are_taken_out() {
    let cookies = |sent: &str| {
        let raw = format!("GET /a/b HTTP/1.1\r\nHost: localhost:1\r\nCookie: {sent}\r\n\r\n");
        let r = read(raw.as_bytes()).unwrap();
        let text = |t: Option<String>| t.unwrap_or("-".into());
        (text(r.session), text(r.known), text(r.headers.get("cookie").cloned()))
    };
    let is = |sent: &str, session: &str, known: &str, rest: &str| {
        assert_eq!(cookies(sent), (session.into(), known.into(), rest.into()), "{sent}");
    };
    is("a=1; __Host-doom=x; __Host-doom-known=y; b=2", "x", "y", "a=1; b=2");
    is("__Host-doom=x", "x", "-", "-");
    is("__Host-doom=x;__Host-doom-known=y", "x", "y", "-");
    is("__Host-doom=a=b", "a=b", "-", "-");
    // Which of two is the right one is not known.
    is("__Host-doom=x; __Host-doom=y", "-", "-", "-");
    is("__Host-doom=x; __Host-doom=x", "-", "-", "-");
    is("__host-doom=x; doom=y; __Host-doom", "-", "-", "__host-doom=x; doom=y; __Host-doom");
}

fn limited(limits: Limits) -> Gate {
    let route = Route {
        method: Method::Post,
        path: Path::parse("/").unwrap(),
        access: Access::Public,
        shared: false,
        upload: false,
        fresh: None,
        json: None,
        live: Live::No,
        aside: false,
        handler: 0,
    };
    Gate::new(&[route], None, vec!["a.example".into()], limits)
}

#[test]
fn behind_a_proxy_only_https_counts() {
    let gate = limited(Limits { https: true, ..usual() });
    let post = |more: &str| {
        let raw = format!("POST / HTTP/1.1\r\nHost: a.example\r\n{more}\r\n");
        gate.read(&mut raw.as_bytes()).map(|_| ()).map_err(|r| r.0)
    };
    assert_eq!(post("X-Forwarded-Proto: https\r\nSec-Fetch-Site: same-origin\r\n"), Ok(()));
    assert_eq!(post("X-Forwarded-Proto: https\r\nOrigin: https://a.example\r\n"), Ok(()));
    for refused in [
        "Sec-Fetch-Site: same-origin\r\n",
        "X-Forwarded-Proto: http\r\nSec-Fetch-Site: same-origin\r\n",
        "X-Forwarded-Proto: https, http\r\nSec-Fetch-Site: same-origin\r\n",
        // The page that sent it was open to anyone on the way.
        "X-Forwarded-Proto: https\r\nOrigin: http://a.example\r\n",
    ] {
        assert_eq!(post(refused), Err(403), "{refused}");
    }
    // Two answers to one question.
    assert_eq!(post("X-Forwarded-Proto: https\r\nX-Forwarded-Proto: https\r\n"), Err(400));
    assert!(same_site("a", None, Some("http://a"), false) && !same_site("a", None, Some("http://a"), true));
}

#[test]
fn the_operator_can_only_lower_the_size_of_a_request() {
    let gate = limited(Limits { body: 4, ..usual() });
    let post = |body: &str| {
        let raw = format!(
            "POST / HTTP/1.1\r\nHost: a.example\r\nSec-Fetch-Site: none\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        gate.read(&mut raw.as_bytes()).map(|r| r.body).map_err(|r| r.0)
    };
    assert_eq!((post("1234"), post("12345")), (Ok("1234".into()), Err(413)));
    let mut site = crate::Site { body: usize::MAX, ..Default::default() };
    site.shorten();
    assert_eq!(site.body, BODY);
}

#[test]
fn requests_are_counted_for_each_address() {
    let start = Instant::now();
    let request = |seen: &str| {
        let gate = limited(usual());
        let raw = format!("POST / HTTP/1.1\r\nHost: a.example\r\nSec-Fetch-Site: none\r\n{seen}\r\n");
        gate.read(&mut raw.as_bytes())
    };
    let ip = |s: &str| Some(s.parse().unwrap());
    let gate = limited(Limits { rate: Some(2), ..usual() });
    let ask = |from: &str, seen: &str, at: u64| {
        gate.admit(request(seen), ip(from), start + Duration::from_secs(at)).map(|_| ()).map_err(|r| r.0)
    };
    assert_eq!(
        [ask("10.0.0.1", "", 0), ask("10.0.0.1", "", 1), ask("10.0.0.1", "", 59)],
        [Ok(()), Ok(()), Err(429)]
    );
    assert_eq!(ask("10.0.0.2", "", 59), Ok(()));
    // Without a proxy, a visitor cannot take another address by saying so.
    assert_eq!(ask("10.0.0.1", "X-Forwarded-For: 10.0.0.9\r\n", 59), Err(429));
    assert_eq!(ask("10.0.0.1", "", 60), Ok(()));
    // One home has many addresses of IPv6.
    assert_eq!(
        [ask("2001:db8::1", "", 61), ask("2001:db8::2", "", 61), ask("2001:db8::3", "", 61)],
        [Ok(()), Ok(()), Err(429)]
    );
    assert_eq!(ask("2001:db8:0:1::1", "", 61), Ok(()));
    assert_eq!(ask("::ffff:10.0.0.1", "", 61).and(ask("10.0.0.1", "", 61)), Err(429));
    // Requests that cannot be read count too.
    let broken =
        || gate.admit(Err(MALFORMED), ip("10.0.0.7"), start + Duration::from_secs(62)).map_err(|r| r.0);
    assert_eq!([broken().err(), broken().err(), broken().err()], [Some(400), Some(400), Some(429)]);

    // Behind a proxy, what it saw counts, and not what the visitor wrote before it.
    let gate = limited(Limits { rate: Some(1), https: true, ..usual() });
    let ask = |seen: &str| {
        let raw = format!("POST / HTTP/1.1\r\nHost: a.example\r\nX-Forwarded-Proto: https\r\nSec-Fetch-Site: none\r\nX-Forwarded-For: {seen}\r\n\r\n");
        gate.admit(gate.read(&mut raw.as_bytes()), ip("127.0.0.1"), start).map(|_| ()).map_err(|r| r.0)
    };
    assert_eq!([ask("10.0.0.1"), ask("10.0.0.2"), ask("10.9.9.9, 10.0.0.1")], [Ok(()), Ok(()), Err(429)]);
}

/// Limits for each network hold only if something says from which one a request comes. Behind a proxy that nobody
/// named, all visitors would share one, and a single one of them could use it up.
#[test]
fn a_request_knows_its_network() {
    let from = |https: bool, peer: &str, seen: &str| {
        let gate = limited(Limits { https, ..usual() });
        let raw = format!("POST / HTTP/1.1\r\nHost: a.example\r\nX-Forwarded-Proto: https\r\nSec-Fetch-Site: none\r\n{seen}\r\n");
        let read = gate.read(&mut raw.as_bytes());
        gate.admit(read, peer.parse().ok(), Instant::now()).unwrap().network.map(|n| n.to_string())
    };
    let is = |found: Option<String>, network: &str| assert_eq!(found.as_deref(), Some(network));
    is(from(false, "203.0.113.7", ""), "203.0.113.7");
    is(from(false, "::ffff:203.0.113.7", "X-Forwarded-For: 198.51.100.1\r\n"), "203.0.113.7");
    is(from(false, "2001:db8:1:2:3::4", ""), "2001:db8:1:2::");
    for silent in
        ["127.0.0.1", "10.1.2.3", "192.168.0.1", "172.17.0.1", "::1", "fd00::1", "fe80::1", "::ffff:10.0.0.1"]
    {
        assert_eq!(from(false, silent, ""), None, "{silent}");
    }
    is(from(true, "127.0.0.1", "X-Forwarded-For: 198.51.100.1, 203.0.113.7\r\n"), "203.0.113.7");
    // With the name of the proxy, its word counts and nobody else's. Then an address of a private network is that
    // of a visitor, and the proxy itself is none.
    let named = |peer: &str, seen: &str| {
        let proxies = Proxies::parse(&["10.0.0.0/8".into()], None).unwrap();
        let gate = limited(Limits { proxies, ..usual() });
        let raw = format!("POST / HTTP/1.1\r\nHost: a.example\r\nSec-Fetch-Site: none\r\n{seen}\r\n");
        let read = gate.read(&mut raw.as_bytes());
        gate.admit(read, peer.parse().ok(), Instant::now()).unwrap().network.map(|n| n.to_string())
    };
    is(named("10.0.0.2", "X-Forwarded-For: 198.51.100.1, 203.0.113.7, 10.0.0.3\r\n"), "203.0.113.7");
    is(named("10.0.0.2", "X-Forwarded-For: 192.168.0.7\r\n"), "192.168.0.7");
    is(named("192.168.0.7", "X-Forwarded-For: 203.0.113.7\r\n"), "192.168.0.7");
    assert_eq!(named("10.0.0.2", ""), None);
    assert_eq!(named("10.0.0.2", "X-Forwarded-For: nonsense\r\n"), None);
}

#[test]
fn many_addresses_do_not_fill_the_memory() {
    let mut counts = Counts::default();
    let now = Instant::now();
    for i in 0..ADDRESSES as u32 + 5 {
        counts.count(Some(IpAddr::V4(i.into())), now);
    }
    assert!(counts.found.len() <= ADDRESSES + 1);
    assert_eq!(counts.found[&None], 5);
    assert_eq!(counts.count(Some(IpAddr::V4(3.into())), now), 2);
}

#[test]
fn fields_have_names_and_limits() {
    let head = |text: &str| fields_of_head(&mut Source::new(&mut text.as_bytes())).map(|h| h.len());
    assert_eq!(head("a: 1\r\nb: 2\r\n\r\n"), Ok(2));
    for bad in ["a b: 1", "a(: 1", ": 1", "a\u{e9}: 1", "a"] {
        assert_eq!(head(&format!("{bad}\r\n\r\n")), Err(MALFORMED), "{bad}");
    }
    let many = |lines: usize| (0..lines).map(|n| format!("a{n}: 1\r\n")).collect::<String>() + "\r\n";
    assert_eq!((head(&many(LINES)), head(&many(LINES + 1))), (Ok(LINES), Err(MALFORMED)));
    let count = |text: &str| fields(text).map(|f| f.len()).map_err(|r| r.0);
    assert_eq!((count("a=1&&&b=2&"), count("")), (Ok(2), Ok(0)));
    for bad in ["a=b c", "a=\u{e9}", "a=#", "a=\n", "a=1&a=2"] {
        assert_eq!(count(bad), Err(400), "{bad:?}");
    }
    let many = |n: usize| (0..n).map(|n| format!("a{n}=1&")).collect::<String>();
    assert_eq!((count(&many(FIELDS)), count(&many(FIELDS + 1))), (Ok(FIELDS), Err(413)));
    let long = |n: usize| format!("a={}", "x".repeat(n));
    assert_eq!((count(&long(limits::TEXT)), count(&long(limits::TEXT + 1))), (Ok(1), Err(413)));
    for bad in ["/a b", "/a#b", "/\u{e9}", "a"] {
        assert_eq!(parts(bad), Err(MALFORMED), "{bad:?}");
    }
}
