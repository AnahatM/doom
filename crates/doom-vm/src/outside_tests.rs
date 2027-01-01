//! Attacks with what expects less of other servers: `http.try_get`, `http.try_post` and `json.read`.

use super::{
    c, call, code_of, config, forge, forge_log, forge_with, list, pop, recorded, secret, secret_at, seq,
};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener};
use std::thread;

/// Asks a server that gives `answer`, whatever it was sent, and prints what the program got. The address
/// may say `https`, which this server cannot do.
fn asked(scheme: &str, name: &str, answer: Vec<u8>) -> (Option<&'static str>, String, String) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("{scheme}://{}", server.local_addr().unwrap());
    let answering = thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]);
        let _ = stream.write_all(&answer);
        // Closing with something unread would take the answer away again.
        let _ = stream.shutdown(Shutdown::Write);
        let _ = std::io::copy(&mut stream, &mut std::io::sink());
    });
    let found = ask(&origin, name);
    answering.join().unwrap();
    found
}

fn ask(origin: &str, name: &str) -> (Option<&'static str>, String, String) {
    let body = [c(2)];
    let body = if name.ends_with("post") { &body[..] } else { &[] };
    let code = seq(&[&[c(1), list(0)], body, &[call(name, 2 + body.len()), call("print", 1), pop()]]);
    let consts = json!([[format!("{origin}/")], "x"]);
    let (outcome, out) = forge_with(json!({ "net": [origin] }), consts, code, config());
    (outcome.doom.map(|d| d.code), out, outcome.audit.concat())
}

#[test]
fn a_server_that_fails_is_none() {
    let ok = "HTTP/1.1 200 OK\r\n";
    let failures: [(&str, &str, Vec<u8>); 7] = [
        ("http", "not valid HTTP", b"<html>\r\n\r\n".to_vec()),
        ("http", "not valid HTTP", format!("{ok}Content-Length: 1\r\nContent-Length: 2\r\n\r\nab").into()),
        ("http", "broke off", format!("{ok}Content-Length: 9\r\n\r\nab").into()),
        ("http", "broke off", Vec::new()),
        ("http", "compressed", format!("{ok}Content-Encoding: gzip\r\n\r\n").into()),
        ("http", "UTF-8", [ok.as_bytes(), b"\r\n\xff"].concat()),
        ("https", "", format!("{ok}\r\nhi").into()),
    ];
    for (scheme, reason, answer) in failures {
        for name in ["http.try_get", "http.try_post"] {
            let (doom, out, audit) = asked(scheme, name, answer.clone());
            assert_eq!((doom, out.as_str()), (None, "[]\n"), "{name} {reason}");
            // The operator learns why, and the program does not.
            assert!(audit.contains("\"event\":\"http.failed\"") && audit.contains(reason), "{audit}");
            assert!(!audit.contains("http.reply"), "{audit}");
        }
        let strict = asked(scheme, "http.get", answer);
        assert_eq!((strict.0, strict.1.as_str()), (Some("R050"), ""), "{reason}");
        assert!(!strict.2.contains("http.failed"), "{}", strict.2);
    }
    // Nothing listens there any more.
    let gone = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    assert_eq!(ask(&format!("http://{gone}"), "http.try_get").1, "[]\n");
    let (doom, out, _) = asked("http", "http.try_get", format!("{ok}Content-Length: 2\r\n\r\nhi").into());
    assert_eq!((doom, out.as_str()), (None, "[[200, hi]]\n"));
}

#[test]
fn limits_and_refusals_are_not_none() {
    let long = format!("HTTP/1.1 200 OK\r\n\r\n{}", "a".repeat(doom_code::limits::TEXT + 1));
    assert_eq!(asked("http", "http.try_get", long.into()).0, Some("R012"));
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    assert_eq!(ask(&format!("http://localhost:{port}"), "http.try_get").0, Some("R020"));
}

/// The checks of `http.get`, for artifacts that no compiler made.
#[test]
fn tried_requests_are_checked_again() {
    let consts = json!(["q", ["http://127.0.0.1:1/", ""], "K", "x", ["http://127.0.0.2:1/", ""]]);
    let input = [c(1), call("input", 1)];
    let run = |net: &str, url: &[Value], values: &[Value], body: &[Value]| {
        let name = if body.is_empty() { "http.try_get" } else { "http.try_post" };
        let argc = if body.is_empty() { 2 } else { 3 };
        let used = [secret_at(3).to_vec(), vec![pop()]].concat();
        let code = seq(&[&used, url, values, &[list(1)], body, &[call(name, argc), pop()]]);
        let manifest = json!({ "net": [net], "secrets": ["K"] });
        let (outcome, _, log) = forge_log(manifest, consts.clone(), code, config());
        let sent = recorded(&outcome, &log).contains("http.send");
        (outcome.doom.map_or("ok", |d| d.code), sent)
    };
    let ours = "http://127.0.0.1:1";
    let made = [c(4), call("input", 1), c(4), list(2)];
    for body in [&[][..], &[c(4)]] {
        assert_eq!(run(ours, &[c(2)], &input, body), ("ok", true));
        assert_eq!(run(ours, &[c(5)], &input, body), ("R020", false));
        assert_eq!(run("127.0.0.1", &[c(2)], &input, body), ("R020", false));
        assert_eq!(run(ours, &made, &input, body), ("R031", false));
        assert_eq!(run(ours, &[c(2)], &secret_at(3), body), ("R030", false));
        assert_eq!(run(ours, &[c(1)], &input, body), ("R004", false));
    }
    assert_eq!(run(ours, &[c(2)], &input, &secret_at(3)), ("R030", false));
    assert_eq!(run(ours, &[c(2)], &input, &[list(0)]), ("R004", false));
}

/// Neither what a server says nor that it says nothing may choose where the program connects next.
#[test]
fn an_answer_and_no_answer_are_untrusted() {
    let consts = |origin: &str| json!([[format!("{origin}/")], 0, 1, "x"]);
    let index = json!(["INDEX", 0, 0]);
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", server.local_addr().unwrap());
    let answering = thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]).unwrap();
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\na.example").unwrap();
    });
    let get = [c(1), list(0), call("http.try_get", 2)];
    let send = [c(4), call("net.send", 2), pop()];
    let body = [c(2), index.clone(), c(3), index];
    let needs = |origin: &str| json!({ "net": [origin, "a.example"] });
    let code = seq(&[&get, &body, &send]);
    assert_eq!(forge_with(needs(&origin), consts(&origin), code, config()).0.doom.unwrap().code, "R032");
    answering.join().unwrap();
    let gone = "http://127.0.0.1:1";
    let code = seq(&[&get, &send]);
    assert_eq!(forge_with(needs(gone), consts(gone), code, config()).0.doom.unwrap().code, "R032");
}

#[test]
fn json_that_is_read_is_untrusted_and_its_shape_constant() {
    let consts = json!(["q", "SELECT 1", ["Str"], ["Set[Int]"], "{", 0, "Str", "\"a\""]);
    let read = |text: usize, shape: &[Value]| [&[c(text)], shape, &[call("json.read", 2)]].concat();
    let query = [list(0), call("db.query", 2), pop()];
    let item = [c(6), json!(["INDEX", 0, 0])];
    // `none`, `some` and what is in it, of a text that was a constant.
    for made in [read(5, &[c(3)]), read(8, &[c(3)]), [read(8, &[c(3)]), item.to_vec()].concat()] {
        assert_eq!(code_of(consts.clone(), seq(&[&made, &query])), "R031");
    }
    let run = |code: Vec<Value>| code_of(consts.clone(), seq(&[&code, &[pop()]]));
    assert_eq!(run(read(8, &[c(3)])), "ok");
    assert_eq!(run(read(8, &[c(4)])), "R004");
    assert_eq!(run(read(8, &[c(7)])), "R004");
    assert_eq!(run(read(6, &[c(3)])), "R004");
    // A shape with a text from outside in it.
    assert_eq!(run(read(8, &[c(1), call("input", 1), list(1)])), "R031");
    let hidden = seq(&[&secret(), &[c(2), call("json.read", 2), pop()]]);
    assert_eq!(code_of(json!(["K", ["Str"]]), hidden), "R038");
}

/// Gives the text and whether it was read as the type.
fn read(shape: Value, text: &str) -> (&'static str, String) {
    let mut config = config();
    config.inputs = [("q".to_string(), text.to_string())].into();
    let code = json!([c(1), call("input", 1), c(2), call("json.read", 2), call("print", 1), pop()]);
    let (outcome, out) = forge(json!(["q", shape]), code, config);
    (outcome.doom.map_or("ok", |d| d.code), out.trim_end().to_string())
}

/// What is JSON is decided by the grammar, so a library that knows it has to agree.
#[test]
fn it_reads_json_and_nothing_else() {
    for text in [
        "0",
        "-0",
        "-",
        "00",
        "01",
        "-01",
        "1.",
        ".5",
        "1.5",
        "1.5e",
        "1e5",
        "1E+5",
        "1e-05",
        "1e+",
        "+1",
        "0x1",
        "1 ",
        " 1",
        "1 2",
        "\u{feff}1",
        "\u{a0}1",
        "",
        " ",
        "null",
        "nul",
        "nullx",
        "true",
        "True",
        "false,",
        "NaN",
        "Infinity",
        "[]",
        "[1,2]",
        "[1,]",
        "[,]",
        "[1 2]",
        "[",
        "]",
        "[1",
        "[[]",
        "{}",
        "{\"a\":1}",
        "{\"a\":1,}",
        "{\"a\"}",
        "{\"a\":}",
        "{a:1}",
        "{1:1}",
        "{\"a\":1 \"b\":2}",
        "{,}",
        "{",
        "{\"a\"",
        "{\"a\":1",
        "'a'",
        "\"a\"",
        "\"a",
        "\"\\\"",
        "\"\\",
        "\"\\x\"",
        "\"\\u12\"",
        "\"\\u00e9\"",
        "\"\\ud83d\\ude00\"",
        "\"\\ud83d\"",
        "\"\\é\"",
        "\"é\"",
        "\"\n\"",
        "\"\\n\"",
        "\"\0\"",
        "[\"]\"]",
        "{\"}\":\"{\"}",
        "\t[ 1 ,\r\n{ \"a\" : [ ] } ] ",
        "1//",
        "/**/1",
        "[1]]",
        "[}",
        "{]",
    ] {
        let known = serde_json::from_str::<Value>(text).is_ok();
        let struct_of_nothing = read(json!(["1", ""]), &format!("{{\"x\":{text}}}"));
        // `false,` and the like end the object early or leave something behind it.
        assert_eq!(struct_of_nothing, ("ok", if known { "[[]]" } else { "[]" }.into()), "{text:?}");
    }
}

#[test]
fn numbers_keep_their_form() {
    for n in ["52.5", "-0", "0.10", "1e400", "-1.50E+02", "123456789012345678901234567890"] {
        assert_eq!(read(json!(["Str"]), n), ("ok", format!("[{n}]")));
        assert_eq!(read(json!(["List[Str]"]), &format!("[{n} ,\"a\"]")), ("ok", format!("[[{n}, a]]")));
    }
    for (n, found) in [
        ("0", "[0]"),
        ("-0", "[0]"),
        ("9223372036854775807", "[9223372036854775807]"),
        ("-9223372036854775808", "[-9223372036854775808]"),
        ("9223372036854775808", "[]"),
        ("1.0", "[]"),
        ("1e2", "[]"),
        ("\"1\"", "[]"),
    ] {
        assert_eq!(read(json!(["Int"]), n), ("ok", found.into()), "{n}");
    }
    assert_eq!(read(json!(["Bool"]), "1").1, "[]");
    assert_eq!(read(json!(["Str"]), "true").1, "[]");
    assert_eq!(read(json!(["Id"]), "5").1, "[]");
    assert_eq!(read(json!(["Option[Int]"]), "null").1, "[[]]");
    assert_eq!(read(json!(["Option[Int]"]), "5").1, "[[5]]");
}

#[test]
fn limits_count_for_what_nobody_asked_for() {
    let deep = |n: usize| format!("{{\"x\":{}1{}}}", "[".repeat(n), "]".repeat(n));
    let nothing = || json!(["1", ""]);
    assert_eq!(read(nothing(), &deep(126)), ("ok", "[[]]".into()));
    assert_eq!(read(nothing(), &deep(127)).0, "R012");
    // The same depth that `json.parse` allows.
    assert!(serde_json::from_str::<Value>(&deep(126)).is_ok());
    assert!(serde_json::from_str::<Value>(&deep(127)).is_err());
    let most = doom_code::limits::LIST;
    let long = |n: usize| format!("{{\"x\":[{}1]}}", "1,".repeat(n - 1));
    assert_eq!(read(nothing(), &long(most)), ("ok", "[[]]".into()));
    assert_eq!(read(nothing(), &long(most + 1)).0, "R012");
    // Also a key that nobody asked for may be there only once, however it is written.
    assert_eq!(read(nothing(), "{\"a\":1,\"\\u0061\":2}").1, "[]");
    assert_eq!(read(nothing(), "{\"x\":{\"a\":1,\"a\":2}}").1, "[]");
}
