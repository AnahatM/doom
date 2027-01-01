#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use crate::machine::{machine, Config};
use crate::request::To;
use serde_json::Value as Json;

const MINUTE: Duration = Duration::from_secs(60);

/// How many of the tries that come one after the other, each `every` later, are checked.
fn checked(logins: &mut Logins, keys: &[Digest], from: Instant, every: Duration, tries: u32) -> u32 {
    let mut found = 0;
    for n in 0..tries {
        let now = from + every * n;
        if !logins.slowed(keys, now) {
            logins.count(keys, now);
            found += 1;
        }
    }
    found
}

#[test]
fn guesses_become_slower() {
    let (mut logins, now) = (Logins::default(), Instant::now());
    let (keys, known) = logins.counted("ann", Some("hash"), None);
    assert!(!known);
    // Many at once: one that is being checked counts already.
    assert_eq!(checked(&mut logins, &keys, now, Duration::ZERO, 20), 5);
    // 5 at once, after 1, 2, 4, 8, 16 and 32 minutes, and then one each hour.
    for minutes in [1, 3, 7, 15, 31, 63, 123, 183] {
        let at = now + MINUTE * minutes;
        assert!(logins.slowed(&keys, at - Duration::from_secs(1)), "{minutes}");
        assert!(!logins.slowed(&keys, at), "{minutes}");
        logins.count(&keys, at);
    }
    let mut logins = Logins::default();
    let day = checked(&mut logins, &keys, now, Duration::from_secs(10), 24 * 360);
    assert!((30..=36).contains(&day), "{day}");
    // It never ends in a lock.
    assert!(!logins.slowed(&keys, now + Duration::from_secs(25 * 3600)));
    // Waiting for the count to be forgotten gives fewer guesses than going on.
    let later = now + Duration::from_secs(49 * 3600);
    assert_eq!(checked(&mut logins, &keys, later, Duration::ZERO, 20), 5);
}

#[test]
fn every_spelling_of_a_name_has_one_count() {
    let (mut logins, now) = (Logins::default(), Instant::now());
    let (keys, _) = logins.counted("Ann", Some("hash"), None);
    checked(&mut logins, &keys, now, Duration::ZERO, 5);
    // The last one is found by the program under another name.
    for (name, stored) in [("ann", None), (" ANN ", None), ("a%", Some("hash"))] {
        let (keys, _) = logins.counted(name, stored, None);
        assert!(logins.slowed(&keys, now), "{name}");
    }
    let (keys, _) = logins.counted("bob", Some("other"), None);
    assert!(!logins.slowed(&keys, now));
    // A name without an account becomes slow as well.
    let (keys, _) = logins.counted("nobody", None, None);
    assert_eq!(checked(&mut logins, &keys, now, Duration::ZERO, 20), 5);
}

#[test]
fn a_known_browser_has_a_count_of_its_own() {
    let (mut logins, now) = (Logins::default(), Instant::now());
    let cookie = logins.remember("ann", now).unwrap();
    let (strange, _) = logins.counted("ann", Some("hash"), None);
    checked(&mut logins, &strange, now, Duration::ZERO, 20);
    let (own, known) = logins.counted("ann", Some("hash"), Some(&cookie));
    assert!(known && !logins.slowed(&own, now));
    assert_eq!(checked(&mut logins, &own, now, Duration::ZERO, 20), 5);
    // It is known for one name only, and a made-up cookie is not known.
    assert_eq!(
        logins.counted("bob", Some("hash"), Some(&cookie)),
        (vec![digest("name", "bob"), digest("account", "hash")], false)
    );
    assert!(logins.slowed(&logins.counted("bob", Some("hash"), Some(&cookie)).0, now));
    assert_eq!(logins.counted("ann", Some("hash"), Some("x")).0, strange);
    // The newest browsers stay known.
    for n in 1..=10 {
        logins.remember("ann", now + MINUTE * n).unwrap();
    }
    logins.remember("bob", now).unwrap();
    assert!(!logins.counted("ann", None, Some(&cookie)).1);
    assert_eq!(logins.known.len(), 11);
}

#[test]
fn a_right_password_does_not_free_the_guesses_of_others() {
    let (mut logins, now) = (Logins::default(), Instant::now());
    let (keys, _) = logins.counted("ann", Some("hash"), None);
    checked(&mut logins, &keys, now, Duration::ZERO, 4);
    logins.count(&keys, now);
    logins.uncount(&keys);
    assert_eq!(checked(&mut logins, &keys, now, Duration::ZERO, 20), 1);
    let (bob, _) = logins.counted("bob", None, None);
    logins.count(&bob, now);
    logins.uncount(&bob);
    logins.uncount(&bob);
    assert_eq!(logins.counts.len(), 2);
}

/// Otherwise a crowd at the door would keep out people who made no mistake.
#[test]
fn a_try_that_was_never_checked_does_not_count() {
    with_login(account(), heading(0), heading(1), |m| {
        let now = Instant::now();
        let form = [("name", "ann"), ("password", PASSWORD)];
        for _ in 0..TRIES * 2 {
            let Next::Check(guess) = m.try_login(&request(To::Login, None, &form), now).unwrap() else {
                panic!("not checked")
            };
            assert_eq!(m.too_busy(&guess).unwrap().status, 503);
        }
        sign_in(m, "ann", None, now);
    });
}

#[test]
fn a_flood_of_names_does_not_wash_out_a_count() {
    let (mut logins, now) = (Logins::default(), Instant::now());
    let (keys, _) = logins.counted("ann", None, None);
    checked(&mut logins, &keys, now, Duration::ZERO, 5);
    for n in 0..COUNTS + 20 {
        logins.count(&[n.to_string()], now + MINUTE / 2);
    }
    assert_eq!(logins.counts.len(), COUNTS);
    assert!(logins.slowed(&keys, now + MINUTE / 2));
    // Room is made by forgetting what is old.
    logins.count(&["x".into()], now + FORGET + MINUTE / 4);
    assert_eq!(logins.counts.len(), COUNTS);
    logins.count(&["y".into()], now + FORGET + MINUTE);
    assert_eq!(logins.counts.len(), 2);
}

#[test]
fn a_person_has_ten_sessions() {
    let (mut logins, now) = (Logins::default(), Instant::now());
    logins.start("bob", "h", now).unwrap();
    let tokens: Vec<String> =
        (0..12).map(|n| logins.start("ann", "h", now + Duration::from_secs(n)).unwrap()).collect();
    let open = |t: &String| logins.sessions.contains_key(&digest(SESSION, t));
    assert_eq!(tokens.iter().map(open).collect::<Vec<_>>(), [vec![false; 2], vec![true; 10]].concat());
    assert_eq!(logins.sessions.len(), 11);
    assert!(tokens.iter().all(|t| t.len() == 64 && !logins.sessions.contains_key(t)));
    // Sessions that are over do not pile up.
    logins.start("eve", "h", now + IDLE + MINUTE).unwrap();
    assert_eq!(logins.sessions.len(), 1);
}

fn field(name: &str, value: &str) -> (String, String) {
    (name.into(), value.into())
}

fn request(to: To, session: Option<&str>, form: &[(&str, &str)]) -> Request {
    Request {
        to,
        method: if to == To::Login { "POST" } else { "GET" }.into(),
        target: "/mine?x=1".into(),
        session: session.map(String::from),
        known: None,
        link: None,
        live: None,
        path: [].into(),
        query: [].into(),
        form: form.iter().map(|(k, v)| field(k, v)).collect(),
        files: Vec::new(),
        headers: [].into(),
        body: String::new(),
        message: None,
        network: None,
    }
}

const PASSWORD: &str = "correct horse battery";

/// A server whose functions are given as bytecode, with the constants `consts`. The input `h` is the
/// password hash of `PASSWORD`. Returns the log.
fn with_login(account: Json, page: Json, show: Json, test: impl FnOnce(&mut Machine)) -> String {
    let end = |code: Json| {
        let mut code = code.as_array().unwrap().clone();
        code.push(json!(["RET", 0, 0]));
        json!(code)
    };
    let sends = show.to_string().contains("net.send");
    let asks = json!([account, page]).to_string().contains("personal.");
    let mut body = json!({
        "magic": "DOOMED", "version": 4, "module": "m", "verdict": {},
        "consts": [null, "h", "K", ["<h1>", "</h1>"], "CREATE TABLE t (n INT)", "https://evil.example", 303, 500, "/x"],
        "login": { "path": "/login", "account": "m.account", "page": "m.page" },
        "routes": [
            { "method": "GET", "path": "/mine", "handler": "m.show", "login": true },
            { "method": "POST", "path": "/mine", "handler": "m.show", "login": true },
            { "method": "GET", "path": "/open", "handler": "m.open", "public": true },
        ],
        "modules": { "m": {
            "manifest": { "http.serve": ["8080"], "secrets": ["K"], "db": [] },
            "functions": {
                "main": { "params": 0, "nlocals": 0, "public": false, "code": end(json!([
                    ["CONST", 2, 0], ["CALLB", "secret", 1], ["POP", 0, 0],
                    ["CONST", 4, 0], ["MKLIST", 0, 0], ["CALLB", "db.query", 2]
                ])) },
                "account": { "params": 1, "nlocals": 1, "public": false, "code": end(account) },
                "page": { "params": 1, "nlocals": 1, "public": false, "code": end(page) },
                "show": { "params": 2, "nlocals": 2, "public": false, "code": end(show) },
                "open": { "params": 1, "nlocals": 1, "public": false, "code": end(json!([["CONST", 0, 0]])) },
            }
        } }
    });
    if asks {
        body["version"] = json!(doom_code::VERSION_CONNECTED);
    }
    // The judge refuses a capability that nothing uses.
    if sends {
        body["modules"]["m"]["manifest"]["net"] = json!(["ann.example"]);
    }
    let sealed = doom_code::seal_artifact(body, None).unwrap();
    let judged = doom_judge::judge(sealed.as_bytes(), doom_judge::Trust::default()).expect("a good artifact");
    let config = Config {
        inputs: [field("h", &crate::password::hash(PASSWORD).unwrap())].into(),
        secrets: [field("K", "hunter2")].into(),
        audit: true,
        ..Config::default()
    };
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let mut m = machine(&judged, config, &mut out, &mut log);
    m.prepare().unwrap();
    test(&mut m);
    drop(m);
    String::from_utf8(log).unwrap()
}

/// Everyone has the account whose hash is the input `h`.
fn account() -> Json {
    json!([["CONST", 1, 0], ["CALLB", "input", 1], ["MKLIST", 1, 0]])
}

/// `html("<h1>{x}</h1>")`, where `x` is parameter `at`.
fn heading(at: usize) -> Json {
    json!([["CONST", 3, 0], ["LOAD", at, 0], ["MKLIST", 1, 0], ["CALLB", "html", 2]])
}

/// Signs in and returns what the session cookie holds.
fn sign_in(m: &mut Machine, name: &str, session: Option<&str>, now: Instant) -> String {
    let form = [("name", name), ("password", PASSWORD), ("next", "/mine?x=1")];
    let Next::Check(guess) = m.try_login(&request(To::Login, session, &form), now).unwrap() else {
        panic!("not checked")
    };
    let right = guess.check();
    let answer = m.checked(&guess, right, now).unwrap();
    assert_eq!(answer.status, 303);
    let cookie = answer.cookies[0].strip_prefix("__Host-doom=").unwrap();
    let (value, rest) = cookie.split_once(';').unwrap();
    assert_eq!(rest, " Path=/; Secure; HttpOnly; SameSite=Lax");
    value.into()
}

#[test]
fn a_session_ends() {
    with_login(account(), heading(0), heading(1), |m| {
        let now = Instant::now();
        let who = |m: &mut Machine, session: &str, after: Duration| {
            m.person(&request(To::Route(0), Some(session), &[]), now + after).unwrap()
        };
        let ann = || Some("ann".to_string());
        let s = sign_in(m, "ann", None, now);
        assert_eq!(who(m, &s, IDLE - MINUTE), ann());
        // It is over for good after 30 minutes without a request.
        assert_eq!(who(m, &s, IDLE * 2 - MINUTE), None);
        assert_eq!(who(m, &s, IDLE), None);
        // Requests keep it open for 8 hours and no longer.
        let s = sign_in(m, "ann", None, now);
        for n in 1..=23 {
            assert_eq!(who(m, &s, MINUTE * 20 * n), ann(), "{n}");
        }
        assert_eq!(who(m, &s, TOTAL - MINUTE), ann());
        assert_eq!(who(m, &s, TOTAL), None);
        // An operator can shorten both.
        (m.config.site.idle, m.config.site.total) = (MINUTE, MINUTE * 3 / 2);
        let s = sign_in(m, "ann", None, now);
        assert_eq!(who(m, &s, MINUTE), None);
        let s = sign_in(m, "ann", None, now);
        assert_eq!(who(m, &s, MINUTE - Duration::from_secs(1)), ann());
        assert_eq!(who(m, &s, MINUTE * 3 / 2), None);
        // Longer times have no effect, whoever starts the machine.
        (m.config.site.idle, m.config.site.total) = (IDLE * 9, TOTAL * 9);
        m.config.site.shorten();
        assert_eq!((m.config.site.idle, m.config.site.total), (IDLE, TOTAL));
        // A new password or no account any more, a new log-in in the same browser, and signing out.
        let s = sign_in(m, "ann", None, now);
        let old = m.config.inputs.insert("h".into(), "another".into()).unwrap();
        assert_eq!(who(m, &s, MINUTE), None);
        m.config.inputs.insert("h".into(), old);
        assert_eq!(who(m, &s, MINUTE), None);
        let first = sign_in(m, "ann", None, now);
        let second = sign_in(m, "bob", Some(&first), now);
        assert_eq!((who(m, &first, MINUTE), who(m, &second, MINUTE)), (None, Some("bob".into())));
        m.logout(&request(To::Logout, Some(&second), &[])).unwrap();
        assert_eq!(who(m, &second, MINUTE), None);
        // Values that the server did not make, among them what it keeps.
        let s = sign_in(m, "ann", None, now);
        for made_up in ["", "x", &digest(SESSION, &s), &s.to_uppercase(), &format!("{s} ")] {
            assert_eq!(who(m, made_up, MINUTE), None);
        }
        assert_eq!(who(m, &s, MINUTE), ann());
        m.report().unwrap();
    });
}

/// The status, the code of a doom, and the body or target of an answer.
fn visit(m: &mut Machine, r: &Request) -> (u16, String, String) {
    m.report().unwrap();
    let Next::Answer(answer) = m.answer(r).unwrap() else { panic!("not answered") };
    let events = m.recorded().join("\n");
    let code = events.split_once("\"code\":\"").map_or("", |(_, rest)| rest.split('"').next().unwrap());
    let head = String::from_utf8(answer.bytes(true, false)).unwrap();
    let to = head.lines().find_map(|l| l.strip_prefix("Location: ")).map(String::from);
    (answer.status, code.into(), to.unwrap_or(answer.body))
}

#[test]
fn pages_behind_the_log_in() {
    with_login(account(), heading(0), heading(1), |m| {
        let s = sign_in(m, "<ann>", None, Instant::now());
        let (status, _, body) = visit(m, &request(To::Route(0), Some(&s), &[]));
        assert_eq!((status, body.as_str()), (200, "<h1>&lt;ann&gt;</h1>"));
        // Nobody else gets in, and a visitor comes back to the page they wanted.
        let (status, _, to) = visit(m, &request(To::Route(0), Some("x"), &[]));
        assert_eq!((status, to.as_str()), (303, "/login?next=%2Fmine%3Fx%3D1"));
        let (status, _, to) = visit(m, &request(To::Route(1), None, &[]));
        assert_eq!((status, to.as_str()), (303, "/login"));
    });
}

/// People choose their own names, so a name is no more trusted than anything else they send.
#[test]
fn the_name_of_the_person_is_untrusted() {
    let send = json!([["LOAD", 1, 0], ["LOAD", 1, 0], ["CALLB", "net.send", 2]]);
    with_login(account(), heading(0), send, |m| {
        // The program may send to this host, but only when it is the program that chooses it.
        let s = sign_in(m, "ann.example", None, Instant::now());
        let post = Request { method: "POST".into(), ..request(To::Route(1), Some(&s), &[]) };
        let (status, code, _) = visit(m, &post);
        assert_eq!((status, code.as_str()), (500, "R032"));
    });
}

#[test]
fn the_page_and_its_form() {
    with_login(account(), heading(0), heading(1), |m| {
        let mut page = |next: Option<&str>, failed| {
            let answer = m.login_page(next.map(String::from).as_ref(), failed).unwrap();
            (answer.status, answer.body)
        };
        let (status, body) = page(Some("/mine?a=%22%3E&b='"), false);
        assert_eq!(status, 200);
        assert!(body.starts_with("<h1><form method=\"post\" action=\"/login\">"), "{body}");
        assert!(body.contains("name=\"next\" value=\"/mine?a=%22%3E&amp;b=&#x27;\""), "{body}");
        assert!(!body.contains("too many"));
        for elsewhere in [None, Some("https://evil.example"), Some("//evil.example/mine"), Some("/login")] {
            let (status, body) = page(elsewhere, true);
            assert_eq!(status, 403);
            // The first page that has no values and that people sign in for.
            assert!(body.contains("name=\"next\" value=\"/mine\"") && body.contains("too many"), "{body}");
        }
    });
}

/// What a compiler refuses to write is refused again here.
#[test]
fn functions_of_the_log_in_are_checked_again() {
    let secret = || json!([["CONST", 2, 0], ["CALLB", "secret", 1], ["MKLIST", 1, 0]]);
    let form = [("name", "ann"), ("password", PASSWORD)];
    let stopped = |account: Json, page: Json, to: To| {
        let mut found = (0, String::new(), String::new());
        with_login(account, page, heading(1), |m| found = visit(m, &request(to, None, &form)));
        assert_eq!((found.0, found.2.as_str()), (500, "500 Internal Server Error\n"));
        found.1
    };
    let change =
        json!([["CONST", 4, 0], ["MKLIST", 0, 0], ["CALLB", "db.exec", 2], ["POP", 0, 0], ["MKLIST", 0, 0]]);
    let number = json!([["CONST", 7, 0], ["MKLIST", 1, 0]]);
    assert_eq!(stopped(secret(), heading(0), To::Login), "R030");
    assert_eq!(stopped(change.clone(), heading(0), To::Login), "R020");
    assert_eq!(stopped(number, heading(0), To::Login), "R004");
    assert_eq!(stopped(json!([["CONST", 0, 0]]), heading(0), To::Login), "R004");
    // The name comes from outside, also as the text of a query.
    let query = json!([["LOAD", 0, 0], ["MKLIST", 0, 0], ["CALLB", "db.query", 2]]);
    assert_eq!(stopped(query, heading(0), To::Login), "R031");
    assert_eq!(stopped(account(), secret(), To::LoginPage), "R030");
    assert_eq!(stopped(account(), change, To::LoginPage), "R020");
    assert_eq!(stopped(account(), json!([["CONST", 1, 0]]), To::LoginPage), "R004");
    // An answer that would be good on another route.
    let elsewhere = json!([["CONST", 6, 0], ["CONST", 8, 0], ["MKLIST", 2, 0]]);
    assert_eq!(stopped(account(), elsewhere, To::LoginPage), "R004");
}

/// A name that somebody typed is about a person, also before they are signed in, and so are the forms.
#[test]
fn nothing_of_the_log_in_goes_to_a_model() {
    let refused = |at: usize| json!([["LOAD", at, 0], ["CALLB", "personal.refuse", 1], ["POP", 0, 0]]);
    let then = |code: Json, more: Json| {
        json!([code.as_array().unwrap().clone(), more.as_array().unwrap().clone()].concat())
    };
    let form = [("name", "ann"), ("password", PASSWORD)];
    let log = with_login(then(refused(0), account()), heading(0), heading(1), |m| {
        assert_eq!(visit(m, &request(To::Login, None, &form)).0, 500);
        m.report().unwrap();
    });
    assert!(log.contains("DOOMED[R044]"), "{log}");
    let log = with_login(account(), then(refused(0), heading(0)), heading(1), |m| {
        assert_eq!(visit(m, &request(To::LoginPage, None, &[])).0, 500);
        m.report().unwrap();
    });
    assert!(log.contains("DOOMED[R044]"), "{log}");
}

#[test]
fn answers_are_checked_again() {
    let listed =
        |status: usize, what: usize| json!([["CONST", status, 0], ["CONST", what, 0], ["MKLIST", 2, 0]]);
    let shown = |show: Json| {
        let mut found = (0, String::new(), String::new());
        with_login(account(), heading(0), show, |m| {
            let s = sign_in(m, "ann", None, Instant::now());
            found = visit(m, &request(To::Route(0), Some(&s), &[]));
        });
        found
    };
    assert_eq!(shown(listed(6, 8)), (303, String::new(), "/x".into()));
    // Another site, a status that no built-in makes, a target that is not text, and no list of two.
    for (show, code) in [
        (listed(6, 5), "R020"),
        (listed(7, 8), "R004"),
        (listed(6, 6), "R004"),
        (
            json!([
                ["CONST", 7, 0],
                heading(1)[0],
                heading(1)[1],
                heading(1)[2],
                heading(1)[3],
                ["MKLIST", 2, 0]
            ]),
            "R004",
        ),
        (json!([["CONST", 6, 0], ["MKLIST", 1, 0]]), "R004"),
        (json!([["CONST", 6, 0], ["CONST", 2, 0], ["CALLB", "secret", 1], ["MKLIST", 2, 0]]), "R030"),
    ] {
        assert_eq!(shown(show), (500, code.into(), "500 Internal Server Error\n".into()));
    }
}

/// Neither the answer nor the record says whether there is such an account.
#[test]
fn a_wrong_name_and_a_wrong_password_look_the_same() {
    with_login(account(), heading(0), heading(1), |m| {
        let now = Instant::now();
        let fails = |m: &mut Machine, name: &str, password: &str| {
            let form = [("name", name), ("password", password)];
            let Next::Check(guess) = m.try_login(&request(To::Login, None, &form), now).unwrap() else {
                panic!("not checked")
            };
            let mut right = Ok(false);
            assert_eq!(crate::password::hashes(|| right = guess.check()), 1, "the same work");
            let answer = m.checked(&guess, right, now).unwrap();
            (answer, m.recorded().concat())
        };
        m.report().unwrap();
        let (wrong, log) = fails(m, "ann", "correct horse batterx");
        assert!(log.contains("\"login.failed\"") && log.contains("\"ann\"") && !log.contains("batterx"));
        assert!(wrong.cookies.is_empty());
        // No name, and texts longer than a name or a password can be.
        let long = "a".repeat(1_025);
        for (name, password) in
            [("", PASSWORD), (long.as_str(), PASSWORD), ("bob", long.as_str()), ("eve", "")]
        {
            m.report().unwrap();
            let (other, log) = fails(m, name, password);
            assert_eq!(other, wrong);
            assert_eq!(log.contains("\"name\""), name == "eve", "{log}");
        }
        // A stored text that is no password hash lets nobody in, and only the operator hears of it.
        m.config.inputs.insert("h".into(), PASSWORD.into());
        let (other, log) = fails(m, "mia", PASSWORD);
        assert_eq!(other, wrong);
        assert!(log.contains("R040"), "{log}");
    });
}

const LIMITS: (Duration, Duration) = (IDLE, TOTAL);

/// Saved at one time by the clock on the wall and read at another, by a process that began just now.
fn restarted(logins: &Logins, now: Instant, saved: u64, read: u64) -> Logins {
    let text = doom_code::canonical(&logins.saved(now, saved)).unwrap();
    Logins::again(&[serde_json::from_str(&text).unwrap()], Instant::now(), read, LIMITS).unwrap()
}

/// Some day in 2026, in milliseconds.
const DAY: u64 = 1_790_000_000_000;

fn millis(d: Duration) -> u64 {
    d.as_millis() as u64
}

#[test]
fn a_restart_makes_no_session_longer() {
    let (mut logins, begun) = (Logins::default(), Instant::now());
    let key = digest(SESSION, &logins.start("ann", "hash", begun).unwrap());
    let now = begun + MINUTE * 20;
    logins.touch(&key, now, MINUTE);
    let open = |away: Duration, more: Duration| {
        let mut again = restarted(&logins, now + MINUTE, DAY, DAY + millis(away));
        let at = Instant::now() + more;
        let found = again.open(&key, at, IDLE, TOTAL);
        matches!(found, Some(Ok(_))) && again.touch(&key, at, MINUTE).0
    };
    // More than this test can need on a busy computer.
    let little = Duration::from_secs(45);
    assert!(open(Duration::ZERO, Duration::ZERO));
    // The time in which the server was not there counts as well.
    assert!(open(IDLE - MINUTE - little, Duration::ZERO));
    assert!(!open(IDLE - MINUTE, Duration::ZERO));
    assert!(open(MINUTE * 9, MINUTE * 20 - little));
    assert!(!open(MINUTE * 9, MINUTE * 20));
    // After a restart the whole time still counts from the log-in.
    let mut again = restarted(&logins, now, DAY, DAY);
    let from = Instant::now();
    let left = TOTAL - MINUTE * 20;
    for n in 1..=(left.as_secs() / 60 / 25) as u32 {
        assert!(again.touch(&key, from + MINUTE * 25 * n, MINUTE).0);
    }
    assert!(matches!(again.open(&key, from + left - little, IDLE * 2, TOTAL), Some(Ok(_))));
    assert!(matches!(
        again.open(&key, from + left + little, IDLE * 2, TOTAL),
        Some(Err("open for too long"))
    ));
}

/// A clock that was set back says that less time passed than did. So nobody knows how much it was.
#[test]
fn a_clock_that_goes_back_ends_every_session() {
    let (mut logins, now) = (Logins::default(), Instant::now());
    logins.start("ann", "hash", now).unwrap();
    let cookie = logins.remember("ann", now).unwrap();
    let (keys, _) = logins.admit("ann", Some("hash"), None, now).unwrap();
    checked(&mut logins, &keys, now, Duration::ZERO, 20);
    assert_eq!(restarted(&logins, now, DAY, DAY).sessions.len(), 1);
    for back in [1, 60_000, DAY] {
        let mut again = restarted(&logins, now, DAY, DAY - back);
        assert!(again.sessions.is_empty(), "{back}");
        // The browser stays known, and whoever guesses waits at least as long as before.
        assert!(again.counted("ann", Some("hash"), Some(&cookie)).1);
        assert!(again.admit("ann", Some("hash"), None, Instant::now()).is_none());
    }
    // One that is set back while the server runs changes nothing: what is saved is how long ago something was.
    let later = now + MINUTE * 29;
    assert!(restarted(&logins, later, DAY - 99_999, DAY - 99_999 + 120_000).sessions.is_empty());
}

#[test]
fn a_restart_gives_no_new_tries() {
    let (mut logins, now) = (Logins::default(), Instant::now());
    let mut admitted = 0;
    // A restart after each try.
    for _ in 0..20 {
        admitted += u32::from(logins.admit("ann", Some("hash"), None, now).is_some());
        logins = restarted(&logins, now, DAY, DAY);
    }
    assert_eq!(admitted, TRIES);
    // The same for a browser that is known.
    let cookie = logins.remember("ann", now).unwrap();
    for _ in 0..20 {
        admitted += u32::from(logins.admit("ann", Some("hash"), Some(&cookie), now).is_some());
        logins = restarted(&logins, now, DAY, DAY);
    }
    assert_eq!(admitted, TRIES * 2);
    // After the wait there is one more, as without a restart.
    let mut later = restarted(&logins, now, DAY, DAY + 61_000);
    assert!(later.admit("ann", Some("hash"), None, Instant::now()).is_some());
    assert!(later.admit("ann", Some("hash"), None, Instant::now()).is_none());
}

#[test]
fn the_file_holds_nothing_that_opens_a_door() {
    let (mut logins, now) = (Logins::default(), Instant::now());
    let session = logins.start("ann", "$argon2id$stored", now).unwrap();
    let known = logins.remember("ann", now).unwrap();
    logins.admit("ann", Some("$argon2id$stored"), None, now).unwrap();
    // Somebody typed a password where the name belongs. Not even its digest is kept.
    logins.admit("correct horse battery", None, None, now).unwrap();
    let text = logins.saved(now, DAY).to_string();
    assert_eq!((logins.counts.len(), logins.saved(now, DAY)["counts"].as_array().unwrap().len()), (3, 2));
    let typed = digest("name", "correct horse battery");
    for secret in [session.as_str(), &known, "argon2id", "correct horse", &typed] {
        assert!(!text.contains(secret), "{secret}");
    }
    assert!(
        text.contains(&digest(SESSION, &session)) && text.contains(&digest("account", "$argon2id$stored"))
    );
}

#[test]
fn a_file_of_another_form_is_not_taken() {
    let (mut logins, now) = (Logins::default(), Instant::now());
    logins.start("ann", "hash", now).unwrap();
    logins.remember("ann", now).unwrap();
    logins.admit("ann", Some("hash"), None, now).unwrap();
    let good = logins.saved(now, DAY);
    let again = |from: &Json| Logins::again(std::slice::from_ref(from), now, DAY, LIMITS).is_some();
    assert!(again(&good));
    for key in ["saved", "sessions", "known", "counts"] {
        for bad in [Json::Null, json!(-1), json!("x"), json!([1]), json!([[]]), json!([[1, 2, 3]])] {
            let mut other = good.clone();
            other[key] = bad;
            assert!(!again(&other), "{key} {other}");
        }
    }
    // A time after the one at which it was saved, and something that is no digest.
    for (key, at, bad) in [
        ("sessions", 3, json!(DAY + 1)),
        ("sessions", 4, json!(DAY + 1)),
        ("sessions", 0, json!("x")),
        ("sessions", 2, json!("g".repeat(64))),
        ("known", 2, json!(DAY + 1)),
        ("counts", 1, json!(1u64 << 32)),
    ] {
        let mut other = good.clone();
        other[key][0][at] = bad;
        assert!(!again(&other), "{key} {at}");
    }
}

/// Several machines read beside the first one, and one that breaks down is replaced.
#[test]
fn a_machine_that_breaks_down_is_replaced() {
    use crate::queue::{self, Lanes, Queue};
    use crate::serve::{read, Task, Visitor};
    use std::sync::mpsc;
    let dir = crate::tests::Dir::new("replaced");
    let log = with_login(account(), heading(0), heading(1), |m| {
        m.config.db = Some(dir.0.join("app.db"));
        assert!(m.db().unwrap().beside_readers().unwrap());
        let (double, reads, changes) = (m.double(), Lanes::new(2, 1), Queue::default());
        let ask = |r: Request| {
            let (send, receive) = mpsc::channel();
            assert!(reads.push(Task::Read(Ok(r), Visitor::new(send, None))));
            receive
        };
        let broken = || Request { target: "/broken".into(), ..request(To::Route(2), None, &[]) };
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| read(&double, 1, &reads, &changes));
            }
            for _ in 0..10 {
                let (bad, good) = (ask(broken()), ask(request(To::LoginPage, None, &[])));
                assert_eq!((bad.recv().unwrap().status, good.recv().unwrap().status), (500, 200));
            }
            // A request that could change something never belongs here, and ends the server.
            let post = ask(Request { method: "POST".into(), ..request(To::Route(1), None, &[]) });
            assert!(post.recv().is_err());
            assert!(matches!(changes.pop(None), queue::Next::One(Task::Stop(FAULT))));
            reads.close();
        });
    });
    assert_eq!(log.matches("DOOMED[R099]").count(), 10, "{log}");
}

impl Logins {
    /// Ten log-ins of one person on ten browsers that are not known.
    pub(crate) fn each_browser_of(&mut self, name: &str, now: Instant) {
        for _ in 0..EACH {
            self.start(name, "hash", now).unwrap();
            self.remember(name, now).unwrap();
        }
    }
}

/// What is written after each change leads to the same state as all of it written at once.
#[test]
fn changes_add_up_to_the_whole_state() {
    let (mut logins, now) = (Logins::default(), Instant::now());
    let mut states = vec![logins.saved(now, DAY)];
    let (mut sessions, mut browsers) = (Vec::new(), Vec::new());
    let names = ["ann", "bob", "eve"];
    for n in 0..600u32 {
        // Numbers that look like chance, and are the same each time.
        let chance = |of: u32, step: u32| usize::try_from(n.wrapping_mul(step) / 7 % of).unwrap();
        let (name, at) = (names[chance(3, 2_654_435_761)], now + Duration::from_secs(n.into()));
        match chance(9, 1_640_531_527) {
            0..3 => sessions.push(logins.start(name, "hash", at).unwrap()),
            3 => browsers.push(logins.remember(name, at).unwrap()),
            4 => drop(logins.close_all(name)),
            5 => logins.forget_browsers(name),
            6 => drop(sessions.pop().and_then(|s| logins.close(&digest(SESSION, &s)))),
            7 => {
                logins.touch(&digest(SESSION, sessions.first().map_or("", String::as_str)), at, MINUTE);
            }
            _ => {
                let stored = (chance(2, 40_503) == 0).then_some("hash");
                let (keys, _) = logins.counted(name, stored, browsers.last().map(String::as_str));
                logins.count(&keys, at);
                if stored.is_some() {
                    logins.admit(name, stored, None, at);
                }
            }
        }
        // Several of them can be written together.
        if chance(4, 77_777) != 0 {
            states.push(logins.changes(at, DAY + u64::from(n) * 1_000));
        }
    }
    let end = now + Duration::from_secs(600);
    states.push(logins.changes(end, DAY + 600_000));
    let read = |states: &[Json]| Logins::again(states, end, DAY + 600_000, LIMITS).unwrap();
    let (one, all) = (read(&states), read(&[logins.saved(end, DAY + 600_000)]));
    let seen = |l: &Logins| l.saved(end, DAY + 600_000);
    let sorted = |mut found: Json| {
        for key in ["sessions", "known", "counts"] {
            found[key].as_array_mut().unwrap().sort_by_key(Json::to_string);
        }
        found
    };
    assert!(!all.sessions.is_empty() && !all.known.is_empty() && !all.counts.is_empty());
    assert_eq!(sorted(seen(&one)), sorted(seen(&all)));
}

/// Whether a try is written, and how much, does not tell who has an account.
#[test]
fn a_try_without_an_account_is_written_like_one_with_it() {
    let (mut logins, now) = (Logins::default(), Instant::now());
    let mut length = |name: &str, stored: Option<&str>| {
        logins.admit(name, stored, None, now);
        assert!(!logins.firm());
        let text = logins.changes(now, DAY).to_string();
        assert!(!text.contains(name) && !text.contains(&digest("name", name)) || stored.is_some());
        text.len()
    };
    for _ in 0..8 {
        let (ann, nobody) = (length("ann", Some("hash")), length("correct horse", None));
        assert!(ann.abs_diff(nobody) < 200, "{ann} {nobody}");
    }
}

/// Nobody is refused because of many people who signed in before: their browsers are forgotten first.
#[test]
fn a_full_state_becomes_smaller() {
    let (mut logins, now) = (Logins::default(), Instant::now());
    for n in 0..200 {
        logins.each_browser_of(&format!("person {n}"), now + Duration::from_secs(n));
    }
    let (keys, _) = logins.counted("ann", Some("hash"), None);
    logins.count(&keys, now);
    let long = |l: &Logins| l.saved(now, DAY).to_string().len();
    let whole = long(&logins);
    logins.fit(whole * 2);
    assert_eq!(logins.known.len(), 2_000);
    logins.fit(whole * 3 / 4);
    assert!(long(&logins) <= whole * 3 / 4);
    assert_eq!((logins.sessions.len(), logins.counts.len()), (2_000, 2));
    let last = saved::who("person 199");
    assert_eq!(logins.known.values().filter(|(who, _)| *who == last).count(), EACH);
    logins.fit(100_000);
    assert!(long(&logins) <= 100_000 && logins.known.is_empty() && logins.counts.len() == 2);
    assert!(!logins.sessions.is_empty() && logins.sessions.values().all(|s| s.name != "person 0"));
}
