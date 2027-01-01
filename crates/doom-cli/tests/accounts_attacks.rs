//! Attacks on the accounts that Doom keeps and on their mail (SPEC.md sections 14.13 and 14.14), against the real
//! server.

mod common;

use common::server::{Answer, Server};
use common::{until, Bench};
use std::thread::sleep;
use std::time::{Duration, Instant};

const PASSWORD: &str = "the+long+password+of+all";
const ANN: &str = "ann@example.com";
const EVE: &str = "eve@example.com";

const NOTES: &str = r#"module notes
needs db, http.serve("$PORT"), mail("smtp.example.com")
login "/login" accounts second_factor mail "https://notes.example.com" => frame
route GET "/" login => home
route POST "/invite" public => invite
fn main() {
    account.create("ann@example.com", input("a_password"))
    account.create("eve@example.com", input("a_password"))
}
fn frame(title: Str, form: Html) -> Html {
    return html("<h1>{title}</h1>{form}")
}
fn home(req: Request, user: Str) -> Html { return html("hello {user}") }
fn invite(req: Request) -> Html {
    let sent = account.invite(req.form["to"] ?? "")
    return html("ok")
}
"#;

const ARGS: &[&str] =
    &["--db", "t.db", "--mail-folder", "mail", "--input", "a_password=the long password of all"];

fn serve(name: &str) -> (Bench, Server) {
    let bench = Bench::new(name);
    let server = Server::start(&bench, NOTES, ARGS);
    (bench, server)
}

/// All mails, once there are as many as have to come, and nothing more came for a moment.
fn mails(bench: &Bench, least: usize) -> Vec<String> {
    until("a mail is missing", || written(bench).len() >= least);
    sleep(Duration::from_millis(500));
    written(bench)
}

fn written(bench: &Bench) -> Vec<String> {
    let files = (1..).map(|n| format!("mail/{n}.eml")).take_while(|f| bench.exists(f));
    files.map(|f| bench.read(&f).replace("=\r\n", "").replace("=3D", "=")).collect()
}

fn link(bench: &Bench, to: &str) -> String {
    let has_it = |m: &String| m.contains(&format!("To: {to}\r\n")) && m.contains("?token=");
    until("no mail with a link", || written(bench).iter().any(has_it));
    let mail = written(bench).into_iter().rfind(has_it).unwrap();
    let token = mail.split_once("?token=").unwrap().1;
    token.chars().take_while(char::is_ascii_hexdigit).collect()
}

fn session(server: &Server, name: &str) -> String {
    server.sign_in(name, PASSWORD).unwrap().0
}

fn cookie(answer: &Answer, name: &str) -> String {
    format!("{name}={}", answer.cookie(name).unwrap())
}

#[test]
fn nobody_uses_up_the_links_of_somebody_else() {
    let (bench, server) = serve("links-of-one");
    // None of these has an account, so Ann gets no mail and hears nothing of it.
    for other in ["a.nn", "ann%2B1", "ann%2B2"] {
        server.post("/login/mail", &format!("name={other}@example.com"));
    }
    server.post("/login/mail", &format!("name={ANN}"));
    assert_eq!(mails(&bench, 1).len(), 1);
}

#[test]
fn a_stranger_does_not_end_the_links_of_everybody() {
    let (bench, server) = serve("links-of-all");
    for n in 0..200 {
        server.post("/login/mail", &format!("name=x{n}@example.org"));
    }
    server.post("/login/mail", &format!("name={ANN}"));
    server.post("/invite", "to=new@example.com");
    assert_eq!(mails(&bench, 2).len(), 2);
}

#[test]
fn one_person_gets_five_mails_in_an_hour() {
    let (bench, server) = serve("notices");
    let mut session = session(&server, EVE);
    for _ in 0..20 {
        let body = format!("password={PASSWORD}&new_password={PASSWORD}&again_password={PASSWORD}");
        let answer = server.send("POST", "/login/password", &session, &body);
        assert_eq!(answer.0, 303);
        session = cookie(&answer, "__Host-doom");
    }
    let count = mails(&bench, 1).len();
    assert!(count <= 5, "{count} mails to one person");
}

/// A browser ignores a form that begins inside of another one, and a choice sends the text in it. So with this frame
/// the button of the runtime would send everything to the program.
#[test]
fn no_program_gets_what_is_typed_into_a_page_of_the_runtime() {
    let caught = "<form method=\\\"post\\\" action=\\\"/taken\\\"><select name=\\\"note\\\"><option>{form}</option></select></form>";
    let direct = NOTES.replace("{form}\")", &format!("{caught}\")"));
    let bench = Bench::new("frame");
    bench.write("t.doom", direct.replace("$PORT", "9873"));
    let built = bench.doom(&["build", "t.doom"]);
    assert!(built.stderr.contains("B021"), "it was built: {}", built.stdout);
    // The compiler does not follow the form through other functions. The machine looks at the whole page.
    let hidden = direct.replace("{form}", "{inner}").replace(
        "fn frame(title: Str, form: Html) -> Html {",
        "fn same(x: Html) -> Html { return html(\"{x}\") }\nfn frame(title: Str, form: Html) -> Html {\n    let inner = same(form)",
    );
    let server = Server::start(&bench, &hidden, ARGS);
    for path in ["/login", "/login/mail"] {
        let answer = server.get(path);
        assert_eq!((answer.0, answer.body().contains("<form")), (500, false), "{path}");
    }
}

/// Even if a program got what somebody typed into such a page, it could not let it out.
#[test]
fn what_is_typed_into_a_page_of_the_runtime_is_a_secret() {
    let (bench, server) = serve("typed");
    let sent = |session: &str, path: &str, body: &str| server.send("POST", path, session, body);
    let begun = session(&server, ANN);
    let pages =
        ["/login", "/login/password", "/login/again"].map(|path| server.send("GET", path, &begun, ""));
    let set = sent(&begun, "/login/factor", "do=begin");
    // Nothing that a style finds in the page with the key can be sent away with an address of a picture.
    let policy = |page: &Answer| page.1.contains("default-src 'none'") && !page.1.contains("img-src");
    assert!(policy(&set) && !policy(&pages[0]) && !set.body().contains("otpauth:"));
    server.post("/login/mail", &format!("name={EVE}"));
    let linked = format!("__Host-doom-link={}", link(&bench, EVE));
    let new = server.send("GET", "/login/new", &linked, "");
    let mut fields = std::collections::BTreeSet::new();
    for page in pages.iter().chain([&set, &new]) {
        assert!(page.body().contains("<form"), "{}", page.body());
        fields.extend(page.body().split("name=\"").skip(1).map(|f| f.split('"').next().unwrap().to_string()));
    }
    // These three are no secrets: who somebody says they are, where they go next, and which button they pressed.
    let open = ["do", "name", "next"];
    assert_eq!(fields.len(), 8, "{fields:?}");
    for field in fields.iter().filter(|field| !open.contains(&field.as_str())) {
        let home =
            format!("{{\n    let typed = req.form[\"{field}\"] ?? \"\"\n    return html(\"{{typed}}\")\n}}");
        let shows = NOTES.replace("{ return html(\"hello {user}\") }", &home);
        assert!(shows.contains(&home));
        bench.write("s.doom", shows.replace("$PORT", "9873"));
        let built = bench.doom(&["build", "s.doom"]);
        assert!(built.stderr.contains("B030"), "{field} is no secret: {}", built.stderr);
    }
}

#[test]
fn whoever_shows_that_the_mailbox_is_theirs_is_not_locked_out() {
    let (bench, server) = serve("locked");
    for _ in 0..5 {
        server.post("/login", &format!("name={ANN}&password=wrong"));
    }
    server.post("/login/mail", &format!("name={ANN}"));
    let token = link(&bench, ANN);
    let begun = cookie(&server.get(&format!("/login/new?token={token}")), "__Host-doom-link");
    let page = server.send("GET", "/login/new", &begun, "");
    let new = "another+long+password";
    let set = server.send(
        "POST",
        "/login/new",
        &begun,
        &format!("new_password={new}&again_password={new}{}", hidden(&page)),
    );
    assert_eq!(set.0, 303);
    let known = set.cookie("__Host-doom-known").map(|k| format!("__Host-doom-known={k}")).unwrap_or_default();
    let answer = server.send("POST", "/login", &known, &format!("name={ANN}&password={new}"));
    assert_eq!(answer.0, 303);
}

/// What the page sends besides what somebody types, whatever it is.
fn hidden(page: &Answer) -> String {
    let fields = page.body().split("<input type=\"hidden\" name=\"").skip(1).map(|field| {
        let (name, rest) = field.split_once("\" value=\"").unwrap();
        format!("&{name}={}", rest.split('"').next().unwrap())
    });
    fields.collect()
}

/// Another site can open this address in the browser of Ann while she types.
#[test]
fn a_password_is_for_the_account_that_the_page_named() {
    let (bench, server) = serve("planted");
    for name in [ANN, EVE] {
        server.post("/login/mail", &format!("name={name}"));
    }
    let open = |token: &str| cookie(&server.get(&format!("/login/new?token={token}")), "__Host-doom-link");
    let page = server.send("GET", "/login/new", &open(&link(&bench, ANN)), "");
    assert!(page.body().contains("<b>ann@example.com</b>"));
    let new = "what+ann+typed+just+now";
    let planted = open(&link(&bench, EVE));
    server.send(
        "POST",
        "/login/new",
        &planted,
        &format!("new_password={new}&again_password={new}{}", hidden(&page)),
    );
    assert!(server.sign_in(EVE, new).is_none(), "the password of Ann opens the account of Eve");
}

/// The same time for a name with and without an account, also after a restart.
#[test]
fn a_restart_does_not_tell_who_has_an_account() {
    let bench = Bench::new("restart-tells");
    let args = [ARGS, &["--sessions", "s.ses"]].concat();
    let mut server = Server::start(&bench, NOTES, &args);
    let nobodies = ["nobody@example.com", "noone@example.com", "none@example.com"];
    for name in [ANN].iter().chain(&nobodies) {
        for _ in 0..5 {
            server.post("/login", &format!("name={name}&password=wrong"));
        }
    }
    server.kill();
    let server = Server::again(&bench, server.port, &args).unwrap();
    let time = |name: &str| {
        let begun = Instant::now();
        assert_eq!(server.post("/login", &format!("name={name}&password=wrong")).0, 403);
        begun.elapsed()
    };
    // Each name is asked for once, because the second time is another one. A busy computer is not late with all three.
    let (ann, nobody) = (time(ANN), nobodies.map(time).into_iter().min().unwrap());
    assert!(ann * 3 > nobody, "{ann:?} with an account and {nobody:?} without one");
}

/// Codes with which somebody can sign in later without the app are as much a change as another app.
#[test]
fn new_recovery_codes_are_told_to_the_owner() {
    let bench = Bench::new("codes-told");
    let server = Server::start(&bench, NOTES, ARGS);
    let begun = session(&server, ANN);
    let page = server.send("POST", "/login/factor", &begun, "do=begin");
    let key = page.body().split_once("Key: <code>").unwrap().1.split('<').next().unwrap().to_string();
    let set = server.send("POST", "/login/factor", &begun, &format!("do=confirm&passcode={}", app(&key)));
    assert_eq!(set.0, 200, "{}", set.1);
    let before = mails(&bench, 1).len();
    let codes = server.send("POST", "/login/factor", &cookie(&set, "__Host-doom"), "do=codes");
    assert!(codes.body().contains("Recovery codes"));
    assert_eq!(mails(&bench, before + 1).len(), before + 1);
}

/// What an app shows for this key now. Python has the digest that it needs.
fn app(key: &str) -> String {
    let script = "import sys,hmac,base64,struct,time,hashlib;m=hmac.new(base64.b32decode(sys.argv[1]),struct.pack('>Q',\
                  int(time.time())//30),hashlib.sha1).digest();a=m[-1]&15;print('%06d'%((struct.unpack('>I',m[a:a+4])[0]\
                  &0x7fffffff)%1000000))";
    let run = |python: &str| std::process::Command::new(python).args(["-c", script, key]).output().ok();
    let out = run("python3").filter(|o| o.status.success()).or_else(|| run("python")).expect("Python");
    String::from_utf8(out.stdout).unwrap().trim().into()
}

/// The page around the forms of the runtime gets the address of the person and the times of their sessions.
#[test]
fn a_form_about_a_person_is_not_a_question_for_a_model() {
    let bench = Bench::new("frame-label");
    let asks = NOTES.replace(
        "    return html(\"<h1>{title}",
        "    let question = personal.refuse(str(form))\n    let long = len(question)\n    return html(\"<h1>{title}{long}",
    );
    bench.write("t.doom", asks.replace("$PORT", "9872"));
    let built = bench.doom(&["build", "t.doom"]);
    assert!(built.stderr.contains("B045"), "it was built: {}", built.stdout);
}
