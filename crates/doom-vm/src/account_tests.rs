#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use crate::accounts::Proof;
use crate::machine::{machine, Config};
use crate::password::{hash, hashes};
use crate::request::To;
use serde_json::Value as Json;

const PASSWORD: &str = "correct horse battery";
const OTHER: &str = "another long password";
const ANN: &str = "ann@example.com";

fn c(n: usize) -> Json {
    json!(["CONST", n, 0])
}
fn call(name: &str, argc: usize) -> Json {
    json!(["CALLB", name, argc])
}
fn list(n: usize) -> Json {
    json!(["MKLIST", n, 0])
}
/// `req.<field>`: a constant that holds its number.
fn part(field: usize) -> Vec<Json> {
    vec![json!(["LOAD", 0, 0]), c(field), json!(["INDEX", 0, 0])]
}
fn user() -> Vec<Json> {
    vec![json!(["LOAD", 1, 0])]
}

/// A program with accounts and links whose one handler is given as bytecode, and a machine that runs it. Ann has
/// an account. Returns what came of `test`, and the log.
fn with_accounts<T>(route: Json, code: Vec<Json>, test: impl FnOnce(&mut Machine) -> T) -> (T, String) {
    with_frame(vec![json!(["LOAD", 1, 0])], route, code, test)
}

/// The same with the function that makes the pages of the runtime. Its variable 1 is a form.
fn with_frame<T>(
    frame: Vec<Json>,
    route: Json,
    code: Vec<Json>,
    test: impl FnOnce(&mut Machine) -> T,
) -> (T, String) {
    let end = |code: Vec<Json>| [code, vec![json!(["RET", 0, 0])]].concat();
    let text = code.iter().map(Json::to_string).collect::<String>();
    let mut manifest = json!({ "db": [], "http.serve": ["8080"], "mail": ["smtp.example.com"] });
    if text.contains("\"secret\"") {
        manifest["secrets"] = json!(["K"]);
    }
    let mut route = route;
    route["path"] = json!("/x/{id}");
    route["handler"] = json!("m.show");
    let params = if route["public"].is_null() { 2 } else { 1 };
    let mine = json!({ "method": "GET", "path": "/", "handler": "m.mine", "login": true, "fresh": "5m" });
    let body = json!({
        "magic": "DOOMED", "version": doom_code::VERSION_ACCOUNTS, "module": "m", "verdict": {},
        "login": { "path": "/login", "accounts": true, "second_factor": "allowed", "mail": "https://notes.example.com", "page": "m.page" },
        "routes": [route, mine],
        "consts": [null, "office@example.com", "Hello", 5, 4, "K", ["", ""], "[a-z@.]+", "SELECT ? || 'x'", "a\r\nBcc: b@example.com",
            "a@example.com, b@example.com", 0, "SELECT name FROM _doom_accounts"],
        "modules": { "m": { "manifest": manifest, "functions": {
            "main": { "params": 0, "nlocals": 0, "public": false, "code": end(vec![c(0)]) },
            "page": { "params": 2, "nlocals": 2, "public": false, "code": end(frame) },
            "mine": { "params": 2, "nlocals": 2, "public": false, "code": end(page()) },
            "show": { "params": params, "nlocals": 2, "public": false, "code": end([code, vec![json!(["POP", 0, 0])], page()].concat()) },
        } } }
    });
    let sealed = doom_code::seal_artifact(body, None).unwrap();
    let judged = doom_judge::judge(sealed.as_bytes(), doom_judge::Trust::default()).expect("a good artifact");
    let secrets = [("K".to_string(), "hunter2".to_string())].into();
    let config = Config { secrets, audit: true, ..Config::default() };
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let mut m = machine(&judged, config, &mut out, &mut log);
    m.prepare().unwrap();
    m.open_accounts().unwrap();
    assert!(m.accounts_db().unwrap().add_account(ANN, &hash(PASSWORD).unwrap(), 1).unwrap());
    let found = test(&mut m);
    m.report().unwrap();
    drop(m);
    (found, String::from_utf8(log).unwrap())
}

/// `html("")`
fn page() -> Vec<Json> {
    vec![c(6), c(2), list(1), call("html", 2)]
}

fn request(to: To, session: Option<&str>, form: &[(&str, &str)]) -> Request {
    let method = if to == To::Route(1) { "GET" } else { "POST" };
    Request {
        to,
        method: method.into(),
        target: "/".into(),
        session: session.map(String::from),
        known: None,
        link: None,
        live: None,
        path: [("id".to_string(), "7".to_string())].into(),
        query: [].into(),
        form: form.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        files: Vec::new(),
        headers: [].into(),
        body: "eve@example.com".into(),
        message: None,
        network: None,
    }
}

fn answered(next: Next) -> Answer {
    match next {
        Next::Answer(answer) => answer,
        Next::Check(_) => panic!("a password has to be checked first"),
    }
}

fn wanted(m: &mut Machine, r: &Request, now: Instant) -> Guess {
    let next = match r.to {
        To::Own(page) => m.own_page(page, r, now),
        _ => m.try_login(r, now),
    };
    match next.unwrap() {
        Next::Check(guess) => guess,
        Next::Answer(answer) => panic!("answered with {}", answer.status),
    }
}

fn finish(m: &mut Machine, guess: &Guess, now: Instant) -> Answer {
    let right = guess.check();
    m.stage(true, |m| m.checked(guess, right, now)).unwrap().unwrap()
}

fn cookie(answer: &Answer, name: &str) -> String {
    let begin = format!("{name}=");
    let found = answer.cookies.iter().find_map(|c| c.strip_prefix(&begin)).expect("a cookie");
    found.split(';').next().unwrap().into()
}

fn sign_in(m: &mut Machine, code: &str, now: Instant) -> Option<String> {
    let form = [("name", ANN), ("password", PASSWORD), ("passcode", code)];
    let guess = wanted(m, &request(To::Login, None, &form), now);
    let answer = finish(m, &guess, now);
    (answer.status == 303).then(|| cookie(&answer, SESSION))
}

/// The code of the doom that a request to the handler ends with, and how many mails it wrote.
fn visit(route: Json, code: Vec<Json>) -> (String, usize) {
    let (mails, log) = with_accounts(route, code, |m| {
        let session = sign_in(m, "", Instant::now()).unwrap();
        let request = request(To::Route(0), Some(&session), &[("password", "hunter2")]);
        let done = m.stage(false, |m| {
            let route = m.program.routes.first().unwrap();
            m.handle(&request, route)?;
            Ok(m.outbox.len())
        });
        done.unwrap().unwrap_or(0)
    });
    (log.split_once("DOOMED[").map_or("", |(_, rest)| rest.split(']').next().unwrap()).into(), mails)
}

/// `mail.send(to, subject, body)`, or the other one.
fn mail(name: &str, parts: [&[Json]; 3]) -> Vec<Json> {
    [&parts.concat()[..], &[call(name, 3)]].concat()
}

#[test]
fn who_gets_what_is_checked_again_whoever_compiled_it() {
    let mine = || json!({ "method": "POST", "login": true });
    let shared = || json!({ "method": "POST", "login": true, "shared": true });
    let public = || json!({ "method": "POST", "public": true });
    let (office, hello) = ([c(1)], [c(2)]);
    let typed = part(3);
    let checked = [typed.clone(), vec![c(7), call("expect", 2)]].concat();
    let secret = vec![c(5), call("secret", 1)];
    // The first cell of the first row that was found with who is signed in.
    let row = [vec![c(8)], user(), vec![list(1), call("db.query", 2)], vec![c(11), json!(["INDEX", 0, 0])]]
        .concat();
    let row = [row, vec![c(11), json!(["INDEX", 0, 0])]].concat();
    let sent = |route: Json, code: Vec<Json>| visit(route, code) == (String::new(), 1);
    let stopped = |route: Json, code: Vec<Json>| visit(route, code).0;
    assert!(sent(mine(), mail("mail.send", [&user(), &hello, &typed])));
    assert!(sent(mine(), mail("mail.send", [&office, &hello, &hello])));
    assert!(sent(public(), mail("mail.send", [&office, &hello, &typed])));
    assert!(sent(shared(), mail("mail.send", [&office, &hello, &typed])));
    // The word of the author changes nothing but whose eyes a text is for.
    let shared_by_author = |code: &[Json]| [code, &[call("personal.share", 1)]].concat();
    for word in [false, true] {
        let name = "mail.send";
        // Nobody from outside picks who gets a mail, whatever form the address has.
        for to in [&typed, &checked, &row, &[user(), vec![call("text.lower", 1)]].concat()] {
            let to = &if word { shared_by_author(to) } else { to.clone() };
            assert_eq!(stopped(mine(), mail(name, [to, &hello, &hello])), "R032", "{name} {to:?}");
        }
        assert_eq!(stopped(public(), mail(name, [&typed, &hello, &hello])), "R032");
        assert_eq!(stopped(public(), mail(name, [&checked, &hello, &hello])), "R032");
        for parts in [[&secret[..], &hello, &hello], [&office, &secret, &hello], [&office, &hello, &secret]] {
            assert_eq!(stopped(mine(), mail(name, parts)), "R030");
        }
        for parts in [[&[c(10)][..], &hello, &hello], [&office, &[c(9)], &hello], [&hello, &hello, &hello]] {
            assert_eq!(stopped(mine(), mail(name, parts)), "R040");
        }
        assert_eq!(stopped(mine(), mail(name, [&[c(3)], &hello, &hello])), "R004");
    }
    // What belongs to a person does not go to somebody else, unless the author says so.
    for own in [&typed, &row, &user(), &checked] {
        assert_eq!(stopped(mine(), mail("mail.send", [&office, &hello, own])), "R037", "{own:?}");
        assert!(sent(mine(), mail("mail.send", [&office, &hello, &shared_by_author(own)])), "{own:?}");
    }
    // On a route that is shared, everybody may see the data. A text that was made from the name of who is asking is
    // still about them.
    let changed = [user(), vec![call("text.lower", 1)]].concat();
    for own in [&changed, &[changed.clone(), vec![call("text.trim", 1)]].concat()] {
        assert_eq!(stopped(shared(), mail("mail.send", [&office, &hello, own])), "R037", "{own:?}");
        assert_eq!(stopped(shared(), mail("mail.send", [&office, own, &hello])), "R037", "{own:?}");
        assert!(sent(shared(), mail("mail.send", [&office, &hello, &shared_by_author(own)])), "{own:?}");
    }
    let early = [shared_by_author(&user()), vec![call("text.lower", 1)]].concat();
    assert!(sent(shared(), mail("mail.send", [&office, &hello, &early])));
    // What the author shared says no more who is signed in: it picks nobody and finds nothing.
    assert_eq!(stopped(shared(), mail("mail.send", [&shared_by_author(&user()), &hello, &hello])), "R032");
    let asks = [vec![c(8)], shared_by_author(&user()), vec![list(1), call("db.query", 2)]].concat();
    assert_eq!(stopped(shared(), asks), "R037");
    assert!(sent(shared(), mail("mail.send", [&office, &hello, &row])));
    let get = json!({ "method": "GET", "login": true });
    assert_eq!(visit_get(get, mail("mail.send", [&user(), &hello, &hello])), "R020");
}

/// The same for a request that must change nothing.
fn visit_get(route: Json, code: Vec<Json>) -> String {
    let (_, log) = with_accounts(route, code, |m| {
        let session = sign_in(m, "", Instant::now()).unwrap();
        let request = request(To::Route(0), Some(&session), &[]);
        m.stage(true, |m| m.handle(&request, m.program.routes.first().unwrap())).unwrap().unwrap_err();
    });
    log.split_once("DOOMED[").unwrap().1.split(']').next().unwrap().into()
}

#[test]
fn accounts_are_checked_again_whoever_compiled_it() {
    let mine = || json!({ "method": "POST", "login": true });
    let typed = part(3);
    let secret = vec![c(5), call("secret", 1)];
    let one = |name: &str, x: &[Json]| [x, &[call(name, 1)]].concat();
    assert_eq!(visit(mine(), one("account.remove", &typed)).0, "R037");
    assert_eq!(visit(mine(), one("account.remove", &user())).0, "");
    for name in ["account.remove", "account.invite"] {
        assert_eq!(visit(mine(), one(name, &secret)).0, "R030");
    }
    let made =
        |name: &[Json], word: &[Json]| visit(mine(), [name, word, &[call("account.create", 2)]].concat()).0;
    assert_eq!(made(&secret, &typed), "R030");
    assert_eq!(made(&typed, &[c(2)]), "R040");
    // The tables are out of reach, also for a statement that no compiler has seen.
    assert_eq!(visit(mine(), vec![c(12), list(0), call("db.query", 2)]).0, "R050");
}

const NOTHING: fn() -> (Json, Vec<Json>) = || (json!({ "method": "POST", "login": true }), vec![c(0)]);

/// Sets up the second factor for Ann, and returns its secret and recovery codes.
fn enrol(m: &mut Machine, step: u64) -> (String, Vec<String>) {
    let secret = totp::secret().unwrap();
    let codes = m.begin_factor(ANN, &secret, step).unwrap();
    m.drop_mail();
    (secret, codes)
}

/// Two requests with the same code that were both let in before either was checked.
#[test]
fn a_code_that_two_requests_have_counts_for_one() {
    let (route, code) = NOTHING();
    with_accounts(route, code, |m| {
        let (_, codes) = enrol(m, 1);
        let now = Instant::now();
        let form = [("name", ANN), ("password", PASSWORD), ("passcode", codes[0].as_str())];
        let both = [0, 1].map(|_| wanted(m, &request(To::Login, None, &form), now));
        let statuses = both.map(|guess| finish(m, &guess, now).status);
        assert_eq!(statuses, [303, 403]);
        assert_eq!(m.accounts_db().unwrap().codes_left(ANN).unwrap(), 9);
        // A right code with a wrong password is not used up.
        let form = [("name", ANN), ("password", "wrong"), ("passcode", codes[1].as_str())];
        let guess = wanted(m, &request(To::Login, None, &form), now);
        assert_eq!(finish(m, &guess, now).status, 403);
        assert_eq!(m.accounts_db().unwrap().codes_left(ANN).unwrap(), 9);
    });
}

/// The password is changed while another request with the old one waits for its check.
#[test]
fn what_was_right_before_a_change_is_wrong_after_it() {
    let (route, code) = NOTHING();
    with_accounts(route, code, |m| {
        let now = Instant::now();
        let form = [("name", ANN), ("password", PASSWORD)];
        let late = wanted(m, &request(To::Login, None, &form), now);
        let session = sign_in(m, "", now).unwrap();
        let form = [("password", PASSWORD), ("new_password", OTHER), ("again_password", OTHER)];
        let change = wanted(m, &request(To::Own(Page::Password), Some(&session), &form), now);
        let answer = finish(m, &change, now);
        assert_eq!(answer.location.as_deref(), Some("/login/account"));
        assert_eq!(finish(m, &late, now).status, 403);
        // The old session is over, and the new one goes on.
        let who = |m: &mut Machine, s: &str| m.person(&request(To::Route(1), Some(s), &[]), now).unwrap();
        assert_eq!(who(m, &session), None);
        assert_eq!(who(m, &cookie(&answer, SESSION)).as_deref(), Some(ANN));
    });
}

fn asked(name: &str) -> Asked {
    Asked { name: name.into(), network: None, known: false }
}

/// The link was good when the new password was hashed, and is not any more when it should be stored.
#[test]
fn a_link_is_looked_at_again_when_it_counts() {
    let (route, code) = NOTHING();
    with_accounts(route, code, |m| {
        let now = Instant::now();
        m.send_asked(&asked(ANN)).unwrap();
        let body = m.outbox.pop().unwrap().body;
        let token = body.split_once("?token=").unwrap().1.split('\n').next().unwrap().to_string();
        let page = page_digest(&token);
        let form = [("new_password", OTHER), ("again_password", OTHER), ("link_token", page.as_str())];
        let mut ask = request(To::Own(Page::New), None, &form);
        ask.link = Some(token);
        let both = [0, 1].map(|_| wanted(m, &ask, now));
        assert_eq!(both.map(|guess| finish(m, &guess, now).status), [303, 403]);
        assert_eq!(answered(m.own_page(Page::New, &ask, now).unwrap()).status, 403);
    });
}

/// Otherwise the time of the next answer would show who has an account.
#[test]
fn asking_for_a_link_is_the_same_work_for_every_address() {
    let (route, code) = NOTHING();
    with_accounts(route, code, |m| {
        for (n, (name, mails)) in [(ANN, 1), ("nobody@example.com", 0)].into_iter().enumerate() {
            let ask = request(To::Own(Page::Mail), None, &[("name", name)]);
            assert_eq!(hashes(|| drop(m.own_page(Page::Mail, &ask, Instant::now()).unwrap())), 0);
            let who = m.asked.take().unwrap();
            assert_eq!((who.name.as_str(), who.known), (name, false));
            m.send_asked(&who).unwrap();
            assert_eq!(m.accounts_db().unwrap().links().unwrap(), n + 1);
            assert_eq!(std::mem::take(&mut m.outbox).len(), mails, "{name}");
        }
        // Also when there were too many for one of them.
        for n in 0..6 {
            for name in [ANN, "nobody@example.com"] {
                m.send_asked(&asked(name)).unwrap();
            }
            assert_eq!(m.accounts_db().unwrap().links().unwrap(), 4 + 2 * n);
        }
        assert_eq!(std::mem::take(&mut m.outbox).len(), 2);
        // The own browser of Ann still gets one.
        m.send_asked(&Asked { known: true, ..asked(ANN) }).unwrap();
        assert_eq!(std::mem::take(&mut m.outbox).len(), 1);
        // And so is a try to sign in, with and without an account, and with and without a second factor.
        enrol(m, 1);
        for name in [ANN, "nobody@example.com", "no address"] {
            let form = [("name", name), ("password", "wrong"), ("passcode", "123456")];
            let guess = wanted(m, &request(To::Login, None, &form), Instant::now());
            assert_eq!(hashes(|| assert_eq!(guess.check(), Ok(false))), 1, "{name}");
            assert_eq!(finish(m, &guess, Instant::now()).status, 403);
        }
    });
}

#[test]
fn a_password_is_asked_for_again() {
    let (route, code) = NOTHING();
    with_accounts(route, code, |m| {
        let now = Instant::now();
        let session = sign_in(m, "", now).unwrap();
        let minute = Duration::from_secs(60);
        let fresh = |m: &mut Machine, now| {
            let route = m.program.routes.get(1).unwrap();
            let r = request(To::Route(1), Some(&session), &[]);
            m.held_up(&r, route, ANN, now).unwrap().and_then(|a| a.location)
        };
        assert_eq!(fresh(m, now + minute * 4), None);
        assert_eq!(fresh(m, now + minute * 5).as_deref(), Some("/login/again?next=%2F"));
        // An open browser that somebody finds later cannot change the second factor either.
        let factor = |m: &mut Machine, now| {
            let r = request(To::Own(Page::Factor), Some(&session), &[("do", "begin")]);
            answered(m.own_page(Page::Factor, &r, now).unwrap()).status
        };
        assert_eq!((factor(m, now + minute * 4), factor(m, now + minute * 6)), (200, 303));
        // Setting it up gives the session a new token and no new age: the password was not given again.
        let secret = held(&m.shared.logins).unwrap().offered(&session, now + minute * 4).unwrap();
        let wall = crate::builtins::clock().unwrap().as_secs();
        // The code of the next step, which is good for a minute: looking for it takes a moment.
        let next = |c: &String| totp::step(&secret, c, wall, None) == Some(wall / 30 + 1);
        let code = (0..1_000_000).map(|n| format!("{n:06}")).find(next);
        let form = [("do", "confirm"), ("passcode", &code.unwrap())];
        let confirm = request(To::Own(Page::Factor), Some(&session), &form);
        let answer = answered(m.own_page(Page::Factor, &confirm, now + minute * 4).unwrap());
        assert_eq!(answer.status, 200);
        let session = cookie(&answer, SESSION);
        let since = held(&m.shared.logins).unwrap().since_password(&session, now + minute * 4);
        assert_eq!(since, Some(minute * 4));
        m.end_factor(ANN).unwrap();
        let session = sign_in(m, "", now).unwrap();
        // The answer to the question is a new session.
        let again = request(To::Own(Page::Again), Some(&session), &[("password", PASSWORD)]);
        let guess = wanted(m, &again, now + minute * 6);
        let answer = finish(m, &guess, now + minute * 6);
        let new = cookie(&answer, SESSION);
        let r = request(To::Route(1), Some(&new), &[]);
        assert!(m.held_up(&r, m.program.routes.get(1).unwrap(), ANN, now + minute * 7).unwrap().is_none());
    });
}

/// Whoever has a session and no code must not learn from the time that a password was the right one.
#[test]
fn a_right_password_with_a_wrong_code_is_the_same_work_as_a_wrong_one() {
    let (route, code) = NOTHING();
    with_accounts(route, code, |m| {
        let now = Instant::now();
        let work = |m: &mut Machine, session: &str, password: &str| {
            let form = [
                ("password", password),
                ("passcode", "wrong"),
                ("new_password", OTHER),
                ("again_password", OTHER),
            ];
            let change = wanted(m, &request(To::Own(Page::Password), Some(session), &form), now);
            let work = hashes(|| assert_eq!(change.check(), Ok(password == PASSWORD)));
            assert_eq!(finish(m, &change, now).status, 403);
            work
        };
        enrol(m, 1);
        let mark = m.kept(ANN).unwrap().unwrap().mark();
        let session = held(&m.shared.logins).unwrap().start(ANN, &mark, now).unwrap();
        assert_eq!((work(m, &session, PASSWORD), work(m, &session, "wrong")), (2, 2));
        // One that comes too soon costs as much as the others, and is wrong with the right password too.
        for _ in 0..3 {
            work(m, &session, "wrong");
        }
        let slowed = work(m, &session, PASSWORD);
        let form = [("name", ANN), ("password", PASSWORD), ("passcode", "wrong")];
        let guess = wanted(m, &request(To::Login, None, &form), now);
        assert!(guess.slowed && slowed == 2);
        assert_eq!(hashes(|| assert_eq!(guess.check(), Ok(true))), 1);
        assert_eq!(finish(m, &guess, now).status, 403);
    });
}

/// The operator sees in the record why somebody was sent away or refused, and what changed in an account.
#[test]
fn the_record_says_what_happened_to_accounts() {
    let (route, code) = NOTHING();
    let (_, log) = with_accounts(route, code, |m| {
        let now = Instant::now();
        let session = sign_in(m, "", now).unwrap();
        let r = request(To::Route(1), Some(&session), &[]);
        let route = m.program.routes.get(1).unwrap();
        assert!(m.held_up(&r, route, ANN, now + Duration::from_secs(300)).unwrap().is_some());
        // Without the fields of a form, and without a session.
        assert_eq!(answered(m.try_login(&request(To::Login, None, &[]), now).unwrap()).status, 400);
        let no_password = request(To::Login, None, &[("name", ANN)]);
        assert_eq!(answered(m.try_login(&no_password, now).unwrap()).status, 400);
        let account = request(To::Own(Page::Account), None, &[]);
        assert_eq!(answered(m.own_page(Page::Account, &account, now).unwrap()).status, 303);
        enrol(m, 1);
        for _ in 0..7 {
            m.send_asked(&asked(ANN)).unwrap();
        }
        m.drop_mail();
    });
    for (event, times) in [
        (r#""event":"http.refused","reason":"the password is asked for again","status":303"#, 1),
        (r#""event":"http.refused","reason":"malformed","status":400"#, 2),
        (r#""event":"http.refused","reason":"not signed in","status":303"#, 1),
        (r#"{"event":"account.codes","name":"ann@example.com"}"#, 1),
        (r#"{"event":"account.link","refused":"too many"}"#, 4),
    ] {
        assert_eq!(log.matches(event).count(), times, "{event}\n{log}");
    }
    // Each mail is on record before it leaves, and never to whom.
    assert!(log.contains(r#""event":"mail.send","host":"smtp.example.com""#), "{log}");
}

/// Whoever signs in without a code later cannot use a code of before, and no link of before works.
#[test]
fn nothing_of_before_is_left_after_a_change() {
    let (route, code) = NOTHING();
    with_accounts(route, code, |m| {
        enrol(m, 1);
        assert_eq!(m.accounts_db().unwrap().codes_left(ANN).unwrap(), 10);
        m.end_factor(ANN).unwrap();
        assert_eq!(m.accounts_db().unwrap().codes_left(ANN).unwrap(), 0);
        m.drop_mail();
        m.send_asked(&asked(ANN)).unwrap();
        m.drop_mail();
        assert_eq!(m.accounts_db().unwrap().links().unwrap(), 1);
        m.new_password(ANN, "hash").unwrap();
        assert_eq!(m.accounts_db().unwrap().links().unwrap(), 0);
        // Ann is told, and somebody who is new here has nothing to be told about.
        assert_eq!(std::mem::take(&mut m.outbox).len(), 1);
        m.new_password("new@example.com", "hash").unwrap();
        assert_eq!(std::mem::take(&mut m.outbox).len(), 0);
        // A proof that is none counts for nothing, whoever asks for it.
        for wrong in [Proof::Wrong, Proof::Recovery("nothing".into())] {
            assert_eq!(m.use_proof(ANN, &wrong).unwrap_err().code, "R099");
        }
    });
}

/// Where nobody else can read the mail, its links lead to this computer.
#[test]
fn a_link_in_a_folder_leads_to_this_computer() {
    let (route, code) = NOTHING();
    with_accounts(route, code, |m| {
        let link = |m: &mut Machine| {
            m.send_asked(&Asked { known: true, ..asked(ANN) }).unwrap();
            let body = m.outbox.pop().unwrap().body;
            body.lines().find(|l| l.contains("?token=")).unwrap().split_once('?').unwrap().0.to_string()
        };
        assert_eq!(link(m), "https://notes.example.com/login/new");
        m.config.mail_folder = Some("mail".into());
        assert_eq!(link(m), "http://localhost:8080/login/new");
    });
}

/// A session that is over is not counted, also if nobody has looked at it since.
#[test]
fn only_open_sessions_are_counted() {
    let (route, code) = NOTHING();
    with_accounts(route, code, |m| {
        let now = Instant::now();
        sign_in(m, "", now).unwrap();
        let open = |m: &Machine, now| held(&m.shared.logins).unwrap().open_sessions(now);
        assert_eq!((open(m, now), open(m, now + Duration::from_secs(1_801))), (1, 0));
    });
}

/// The runtime asks for its permissions before it does anything for an account.
#[test]
fn accounts_need_their_permissions() {
    for cap in [doom_code::Cap::Db, doom_code::Cap::Mail] {
        let (route, code) = NOTHING();
        with_accounts(route, code, |m| {
            assert_eq!(m.open_accounts(), Ok(()));
            m.grants[0].remove(&cap);
            assert_eq!(m.open_accounts().unwrap_err().code, "R020", "{}", cap.name());
        });
    }
}

/// A mail cannot be called back, so none leaves that is not on record.
#[test]
fn a_mail_is_on_record_before_it_leaves() {
    let send =
        json!([["CONST", 1, 0], ["CONST", 2, 0], ["CONST", 2, 0], ["CALLB", "mail.send", 3], ["RET", 0, 0]]);
    let body = json!({
        "magic": "DOOMED", "version": doom_code::VERSION_ACCOUNTS, "module": "m", "verdict": {},
        "consts": [null, "office@example.com", "Hello"],
        "modules": { "m": { "manifest": { "mail": ["smtp.example.com"] }, "functions": {
            "main": { "params": 0, "nlocals": 0, "public": false, "code": send } } } }
    });
    let sealed = doom_code::seal_artifact(body, None).unwrap();
    let judged = doom_judge::judge(sealed.as_bytes(), doom_judge::Trust::default()).unwrap();
    for full in [false, true] {
        let dir = crate::tests::Dir::new(&format!("mail-order-{full}"));
        let folder = dir.0.join("mails");
        let config = Config { audit: true, mail_folder: Some(folder.clone()), ..Config::default() };
        let (mut out, mut log) = (Vec::new(), Vec::new());
        let log: &mut (dyn std::io::Write + Send) = if full { &mut crate::tests::Full } else { &mut log };
        let outcome = crate::run(&judged, config, &mut out, log);
        assert_eq!(
            (outcome.doom.map(|d| d.code), folder.join("1.eml").exists()),
            (full.then_some("R050"), !full)
        );
    }
}

/// A long mail costs more.
#[test]
fn a_mail_costs_its_size() {
    let (route, code) = NOTHING();
    with_accounts(route, code, |m| {
        let h = m.heap.clone();
        let mut cost = |chars: usize| {
            let text = |t: &str| h.str(t.into(), Label::NONE).unwrap();
            m.fuel = 1_000_000;
            let sent = [text("office@example.com"), text("Hello"), text(&"x".repeat(chars))];
            m.builtin(doom_code::Builtin::MailSend, sent.into()).unwrap();
            1_000_000 - m.fuel
        };
        assert_eq!(cost(6_400) - cost(0), 100);
    });
}

/// What the runtime gives to the function that makes its pages is about somebody, also before they are signed in.
#[test]
fn a_form_is_about_somebody() {
    let form = json!(["LOAD", 1, 0]);
    let frame = vec![form.clone(), call("personal.refuse", 1), json!(["POP", 0, 0]), form];
    let (route, code) = NOTHING();
    let (_, log) = with_frame(frame, route, code, |m| {
        let ask = request(To::Own(Page::Mail), None, &[("name", ANN)]);
        assert_eq!(m.own_page(Page::Mail, &ask, Instant::now()).err().map(|d| d.code), Some("R044"));
    });
    assert!(!log.contains(ANN), "{log}");
}

/// Whoever has to give the password again comes back to a page and not to what only does something.
#[test]
fn nobody_is_sent_back_to_what_is_no_page() {
    let (route, code) = NOTHING();
    with_accounts(route, code, |m| {
        let now = Instant::now();
        let session = sign_in(m, "", now).unwrap();
        let mut back = |from: &str| {
            let mut r = request(To::Own(Page::Factor), Some(&session), &[("do", "begin")]);
            r.headers =
                [("host", "localhost:8080"), ("referer", from)].map(|(k, v)| (k.into(), v.into())).into();
            answered(m.own_page(Page::Factor, &r, now + Duration::from_secs(360)).unwrap())
                .location
                .unwrap()
                .to_string()
        };
        assert_eq!(back("https://localhost:8080/login/factor"), "/login/again?next=%2Flogin%2Ffactor");
        for other in ["/login/new", "/logout", "/nowhere", "//evil.example/", "/x/7"] {
            assert_eq!(back(&format!("https://localhost:8080{other}")), "/login/again", "{other}");
        }
        assert_eq!(back("https://evil.example/"), "/login/again");
    });
}

/// The operator can see that a link was not sent, and nothing leaves.
#[test]
fn a_link_without_a_place_is_on_record() {
    let (route, code) = NOTHING();
    let ((), log) = with_accounts(route, code, |m| {
        while m.shared.post.link_place() {}
        for name in ["nobody@example.com", ANN] {
            m.send_asked(&asked(name)).unwrap();
        }
        assert!(m.outbox.is_empty());
        m.shared.post.leave(crate::letter::Kind::Link);
        assert!(m.shared.post.link_place() && !m.shared.post.link_place());
    });
    assert_eq!(log.matches("\"refused\":\"too many\"").count(), 1, "{log}");
}

/// Without an address of the site there is no link that an invitation could have, whoever compiled the program.
#[test]
fn nobody_is_invited_without_mail() {
    let code = |code: &[Json]| json!({ "params": 0, "nlocals": 0, "public": false, "code": code });
    let page = json!({ "params": 2, "nlocals": 2, "public": false, "code": [["LOAD", 1, 0], ["RET", 0, 0]] });
    let body = json!({
        "magic": "DOOMED", "version": doom_code::VERSION_ACCOUNTS, "module": "m", "verdict": {},
        "consts": [null, "bob@example.com"],
        "login": { "path": "/login", "accounts": true, "page": "m.page" },
        "routes": [{ "method": "GET", "path": "/", "handler": "m.page", "login": true }],
        "modules": { "m": { "manifest": { "db": [], "http.serve": ["8080"] }, "functions": {
            "main": code(&[c(1), call("account.invite", 1), json!(["RET", 0, 0])]), "page": page } } }
    });
    let sealed = doom_code::seal_artifact(body, None).unwrap();
    let judged = doom_judge::judge(sealed.as_bytes(), doom_judge::Trust::default()).unwrap();
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let mut m = machine(&judged, Config::default(), &mut out, &mut log);
    m.prepare().unwrap();
    m.open_accounts().unwrap();
    let why = m.call(judged.program().main().unwrap(), Vec::new()).unwrap_err();
    assert!(why.code == "R020" && why.msg.contains("no accounts"), "{why:?}");
}

/// Mail in a folder is for a server that only this computer reaches, and each of these says that others do.
#[test]
fn a_folder_takes_no_mail_once_others_are_there() {
    let (route, code) = NOTHING();
    with_accounts(route, code, |m| {
        assert_eq!(m.mail_stays_here(), Ok(()));
        m.config.mail_folder = Some(std::env::temp_dir().join("doom-no-such-folder"));
        assert_eq!(m.mail_stays_here(), Ok(()));
        let plain = m.config.site.clone();
        m.config.site.https = true;
        assert_eq!(m.mail_stays_here().unwrap_err().code, "R020");
        m.config.site = plain.clone();
        m.config.site.hosts = vec!["notes.example.com".into()];
        assert_eq!(m.mail_stays_here().unwrap_err().code, "R020");
        m.config.site = plain;
        m.config.site.listen = std::net::Ipv4Addr::UNSPECIFIED.into();
        assert_eq!(m.mail_stays_here().unwrap_err().code, "R020");
    });
}
