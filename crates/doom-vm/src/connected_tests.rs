//! Attacks on routes with JSON, on tools and on texts for a model, written directly in bytecode.

use crate::doom::Doom;
use crate::login::SESSION;
use crate::machine::{machine, Config, Machine};
use crate::serve::{Answer, Next};
use crate::tests::Dir;
use doom_judge::{judge, Judged, Trust};
use serde_json::{json, Value};

fn c(i: usize) -> Value {
    json!(["CONST", i, 0])
}

fn call(name: &str, argc: usize) -> Value {
    json!(["CALLB", name, argc])
}

fn load(i: usize) -> Value {
    json!(["LOAD", i, 0])
}

/// Constants: 1 is an empty text, 2 `["Str"]`, 3 "x-user", 4 "cookie", 5 0, 6 201, 7 303, 8 a query with a value,
/// 9 a table, 10 "K", 11 `["1", "a:Str"]`, 12 `["T", "", "<b>"]`, 13 `["", ""]`, 14 a query for the value that it is
/// given, 15 999, 16 4, 17 true, 18 false, 19 a query for the numbers of records.
fn consts() -> Value {
    json!([
        null,
        "",
        ["Str"],
        "x-user",
        "cookie",
        0,
        201,
        303,
        "INSERT INTO t VALUES (?)",
        "CREATE TABLE IF NOT EXISTS t (a)",
        "K",
        ["1", "a:Str"],
        ["T", "", "<b>"],
        ["", ""],
        "SELECT ?",
        999,
        4,
        true,
        false,
        "SELECT rowid FROM t"
    ])
}

/// A guard that lets in whoever has a text in this header, under that text as a name. 0 is the header of `c(field)`.
fn guard(field: usize) -> Value {
    // req.headers is the field with the number 4.
    json!([load(0), c(16), json!(["INDEX", 0, 0]), c(field), json!(["INDEX", 0, 0]), json!(["RET", 0, 0])])
}

/// A server with the tool `t`, whose arguments are `takes`, and a route that takes the same as JSON. `access` is
/// the tool without the rest, and `code` its function, of which local 0 is who is calling.
fn server(access: Value, takes: &str, guard_code: Value, code: &[Value]) -> Judged {
    let text = json!([code, guard_code]).to_string();
    let mut manifest = json!({ "http.serve": ["8080"] });
    for (cap, params, used) in [("db", json!([]), "\"db."), ("secrets", json!(["K"]), "\"secret\"")] {
        if text.contains(used) {
            manifest[cap] = params;
        }
    }
    let count = takes.split(',').filter(|t| !t.is_empty()).count();
    let open = access.get("public").is_some();
    let mut tool = access;
    (tool["name"], tool["about"], tool["handler"]) = (json!("t"), json!("Does it."), json!("m.act"));
    tool["takes"] = json!(["1", takes]);
    tool["notes"] = json!(vec![""; count + 2]);
    let params = count + usize::from(!open);
    let body = json!({
        "magic": "DOOMED", "version": doom_code::VERSION_CONNECTED, "module": "m", "verdict": {}, "consts": consts(),
        "tools": { "server": "m", "path": "/mcp", "list": [tool] },
        "modules": { "m": { "manifest": manifest, "functions": {
            "main": { "params": 0, "nlocals": 0, "public": false, "code": [["CONST", 0, 0], ["RET", 0, 0]] },
            "who": { "params": 1, "nlocals": 1, "public": false, "code": guard_code },
            "act": { "params": params, "nlocals": params + 1, "public": false, "code": code },
        } } }
    });
    judge(doom_code::seal_artifact(body, None).unwrap().as_bytes(), Trust::default()).unwrap()
}

fn with<T>(judged: &Judged, work: impl FnOnce(&mut Machine) -> T) -> (T, String) {
    let dir = Dir::new(&format!("connected-{:?}", std::thread::current().id()));
    let config = Config {
        root: dir.0.clone(),
        audit: true,
        secrets: [("K".to_string(), "hunter2".to_string())].into(),
        ..Config::default()
    };
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let mut m = machine(judged, config, &mut out, &mut log);
    m.prepare().unwrap();
    let done = work(&mut m);
    m.report().unwrap();
    drop(m);
    (done, String::from_utf8(log).unwrap())
}

const ANN: &str = "Authorization: Bearer 1\r\nX-User: ann\r\n";

fn message(method: &str, arguments: &Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": {
        "name": "t", "arguments": arguments,
        "_meta": { "io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {} },
    } })
}

fn raw(method: &str, headers: &str, body: &str) -> Vec<u8> {
    let head = format!(
        "POST /mcp HTTP/1.1\r\nHost: localhost:8080\r\nContent-Type: application/json\r\n{headers}\
         MCP-Protocol-Version: 2026-07-28\r\nMcp-Method: {method}\r\nMcp-Name: t\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    (head + body).into_bytes()
}

fn answer(m: &mut Machine, raw: &[u8]) -> Answer {
    let request = m.gate.clone().read(&mut &raw[..]).unwrap();
    match m.answer(&request).unwrap() {
        Next::Answer(answer) => answer,
        Next::Check(_) => panic!("no password"),
    }
}

/// What the tool answers, as `(whether it failed, its text)`, and the record.
fn used(judged: &Judged, headers: &str, arguments: &Value) -> ((Value, String), String) {
    with(judged, |m| {
        let raw = raw("tools/call", headers, &message("tools/call", arguments).to_string());
        let answer = answer(m, &raw);
        let said: Value = serde_json::from_str(&answer.body).unwrap_or_default();
        let result = &said["result"];
        (result["isError"].clone(), result["content"][0]["text"].as_str().unwrap_or(&answer.body).to_string())
    })
}

fn guarded() -> Value {
    json!({ "guard": "m.who" })
}

fn stopped_with(judged: &Judged, arguments: &Value, code: &str) {
    let ((failed, text), log) = used(judged, ANN, arguments);
    assert_eq!(failed, true, "{code}: {text}");
    assert!(text.starts_with("The tool was stopped"), "{code}: {text}");
    assert!(log.contains(&format!("DOOMED[{code}]")), "{code}: {log}");
    assert!(log.contains("\"outcome\":\"stopped\""), "{log}");
    assert!(!log.contains("hunter2"), "{log}");
}

#[test]
fn a_tool_gets_its_arguments_and_who_is_calling() {
    let code = [load(0), load(1), json!(["CONCAT", 2, 0]), json!(["RET", 0, 0])];
    let judged = server(guarded(), "a:Str", guard(3), &code);
    let ((failed, text), log) = used(&judged, ANN, &json!({ "a": "<b>" }));
    assert_eq!((failed, text.as_str()), (json!(false), "ann<b>"));
    assert!(log.contains(r#"{"event":"tool.call","outcome":"done","tool":"t","user":"ann"}"#), "{log}");
    // The arguments are on no record.
    assert!(!log.contains("<b>"), "{log}");
}

#[test]
fn arguments_that_do_not_fit_run_nothing() {
    let code = [c(9), json!(["MKLIST", 0, 0]), call("db.exec", 2), json!(["RET", 0, 0])];
    let judged = server(guarded(), "a:Str,b:Option[Int]", guard(3), &code);
    for (arguments, field) in [
        (json!({}), "a: expected a string, and it is missing."),
        (json!({ "a": 1 }), "a: expected a string."),
        (json!({ "a": "x", "b": "1" }), "b: expected a whole number or null."),
        (json!({ "a": "x", "b": 1.0 }), "b: expected a whole number or null."),
        (json!({ "a": "zq9x", "zq9": 1 }), "The arguments: expected no other fields than a, b."),
        (json!({ "a": "\u{0}" }), "a: expected a string without control characters."),
    ] {
        let ((failed, text), log) = used(&judged, ANN, &arguments);
        assert_eq!((failed, text.as_str()), (json!(true), field), "{arguments}");
        assert!(!log.contains("db.exec") && !log.contains("zq9"), "{log}");
    }
}

#[test]
fn nobody_without_a_token_gets_in() {
    let code = [load(1), json!(["RET", 0, 0])];
    // The first guard looks at a header, the second at a cookie, and the third lets everybody in.
    let all = json!([
        load(0),
        json!(["MKLIST", 1, 0]),
        json!(["POP", 0, 0]),
        c(10),
        json!(["MKLIST", 1, 0]),
        json!(["RET", 0, 0])
    ]);
    for (guard, headers, status) in [
        (guard(3), ANN.to_string(), 200),
        (guard(3), String::new(), 401),
        (guard(3), "X-User: ann\r\n".into(), 401),
        (guard(3), "X-User: ann\r\nCookie: authorization=1\r\n".into(), 401),
        (guard(4), format!("{ANN}Cookie: a=b\r\n"), 401),
        (guard(4), format!("{ANN}Cookie: {SESSION}=b\r\n"), 401),
        (all.clone(), String::new(), 401),
        (all.clone(), "Cookie: a=b\r\n".into(), 401),
        (all, ANN.into(), 200),
    ] {
        let judged = server(guarded(), "a:Str", guard, &code);
        for method in ["tools/call", "tools/list", "server/discover"] {
            let (found, _) = with(&judged, |m| {
                let body = message(method, &json!({ "a": "x" })).to_string();
                answer(m, &raw(method, &headers, &body)).status
            });
            assert_eq!(found, status, "{method} {headers:?}");
        }
    }
}

#[test]
fn what_only_reads_changes_nothing() {
    let store = [
        c(9),
        json!(["MKLIST", 0, 0]),
        call("db.exec", 2),
        json!(["POP", 0, 0]),
        load(1),
        json!(["RET", 0, 0]),
    ];
    let mut reads = guarded();
    reads["reads"] = json!(true);
    stopped_with(&server(reads, "a:Str", guard(3), &store), &json!({ "a": "x" }), "R020");
    let ((failed, _), _) = used(&server(guarded(), "a:Str", guard(3), &store), ANN, &json!({ "a": "x" }));
    assert_eq!(failed, false);
    // Neither does the guard, which is asked for every list.
    let mut changes = vec![c(9), json!(["MKLIST", 0, 0]), call("db.exec", 2), json!(["POP", 0, 0])];
    changes.extend(guard(3).as_array().unwrap().clone());
    let judged = server(guarded(), "a:Str", json!(changes), &store);
    let (status, log) = with(&judged, |m| {
        answer(m, &raw("tools/call", ANN, &message("tools/call", &json!({ "a": "x" })).to_string())).status
    });
    assert!(status == 500 && log.contains("DOOMED[R020]"), "{status} {log}");
}

#[test]
fn arguments_have_the_labels_of_a_request() {
    let bind = [
        c(8),
        load(1),
        json!(["MKLIST", 1, 0]),
        call("db.exec", 2),
        json!(["POP", 0, 0]),
        load(0),
        json!(["RET", 0, 0]),
    ];
    let of_somebody = server(guarded(), "a:Str", guard(3), &bind);
    stopped_with(&of_somebody, &json!({ "a": "x" }), "R037");
    // An argument that is named like a password is one, also deep inside.
    let back = [load(1), json!(["RET", 0, 0])];
    stopped_with(&server(guarded(), "password:Str", guard(3), &back), &json!({ "password": "x" }), "R030");
    let inner = [load(1), c(2), call("json.build", 2), json!(["RET", 0, 0])];
    stopped_with(&server(guarded(), "a_token:Str", guard(3), &inner), &json!({ "a_token": "x" }), "R030");
    // It is no code either.
    let code = [load(1), json!(["MKLIST", 0, 0]), call("db.query", 2), json!(["RET", 0, 0])];
    stopped_with(&server(guarded(), "a:Str", guard(3), &code), &json!({ "a": "SELECT 1" }), "R031");
}

#[test]
fn a_tool_answers_with_text_or_json_only() {
    let secret = [c(10), call("secret", 1), json!(["RET", 0, 0])];
    stopped_with(&server(guarded(), "", guard(3), &secret), &json!({}), "R030");
    let page = [c(13), load(0), json!(["MKLIST", 1, 0]), call("html", 2), json!(["RET", 0, 0])];
    stopped_with(&server(guarded(), "", guard(3), &page), &json!({}), "R004");
    let to = [c(7), load(0), json!(["MKLIST", 2, 0]), json!(["RET", 0, 0])];
    stopped_with(&server(guarded(), "", guard(3), &to), &json!({}), "R020");
    stopped_with(&server(guarded(), "", guard(3), &[c(5), json!(["RET", 0, 0])]), &json!({}), "R004");
}

/// Runs `code` as the function of a tool of `ann` and gives the code of the doom.
fn doomed(code: &[Value]) -> Option<Doom> {
    let judged = server(guarded(), "a:Str", guard(3), code);
    let (_, log) = used(&judged, ANN, &json!({ "a": "x" }));
    let codes = ["R004", "R030", "R031", "R044", "R099"];
    let found = codes.into_iter().find(|code| log.contains(&format!("DOOMED[{code}]")));
    found.map(|code| Doom { code, msg: "" })
}

#[test]
fn a_status_stands_in_the_program_and_in_the_list() {
    let answer = |status: &[Value]| {
        let json = [load(1), c(2), call("json.build", 2), call("json.answer", 2), json!(["RET", 0, 0])];
        doomed(&[status, &json].concat()).map(|d| d.code)
    };
    assert_eq!(answer(&[c(6)]), None);
    for other in [5, 7, 15, 0, 1] {
        assert_eq!(answer(&[c(other)]), Some("R004"), "{other}");
    }
    // A status from outside is none, whatever it says.
    assert_eq!(answer(&[load(1)]), Some("R031"));
    let text = [c(6), load(1), call("json.answer", 2), json!(["RET", 0, 0])];
    assert_eq!(doomed(&text).map(|d| d.code), Some("R004"));
    // Nor can a list that looks like an answer have another one.
    let made = [c(7), load(1), c(2), call("json.build", 2), json!(["MKLIST", 2, 0]), json!(["RET", 0, 0])];
    assert_eq!(doomed(&made).map(|d| d.code), Some("R004"));
}

#[test]
fn schemas_are_checked_again() {
    let schema = |shape: Value, about: Value| {
        doomed(&[shape, about, call("json.schema", 2), json!(["RET", 0, 0])]).map(|d| d.code)
    };
    assert_eq!(schema(c(11), c(12)), None);
    assert_eq!(schema(c(11), c(13)), Some("R004"));
    assert_eq!(schema(c(1), c(12)), Some("R004"));
    assert_eq!(schema(load(1), c(12)), Some("R031"));
    let judged = server(
        guarded(),
        "",
        guard(3),
        &[
            c(11),
            c(12),
            call("json.schema", 2),
            json!(["STORE", 1, 0]),
            c(13),
            load(1),
            json!(["MKLIST", 1, 0]),
            call("html", 2),
            json!(["RET", 0, 0]),
        ],
    );
    // What the author says about a field becomes no markup where somebody puts a schema into a page.
    let (_, log) = used(&judged, ANN, &json!({}));
    assert!(log.contains("DOOMED[R004]"), "{log}");
}

#[test]
fn a_text_about_somebody_goes_to_no_model() {
    let refuse = |text: &[Value]| {
        doomed(&[text, &[call("personal.refuse", 1), json!(["RET", 0, 0])]].concat()).map(|d| d.code)
    };
    assert_eq!(refuse(&[c(1)]), None);
    assert_eq!(refuse(&[load(1)]), Some("R044"));
    assert_eq!(refuse(&[load(0)]), Some("R044"));
    let share = call("personal.share", 1);
    assert_eq!(refuse(&[load(1), share.clone()]), None);
    // To share one part says nothing about the other.
    assert_eq!(refuse(&[load(1), share.clone(), load(0), json!(["ADD", 0, 0])]), Some("R044"));
    assert_eq!(refuse(&[load(1), call("hash", 1)]), Some("R044"));
    assert_eq!(refuse(&[load(1), call("text.trim", 1)]), Some("R044"));
    assert_eq!(refuse(&[load(1), c(5), json!(["POP", 0, 0]), call("str", 1)]), Some("R044"));
    // A secret stays one.
    let secret = [c(10), call("secret", 1), share, call("personal.refuse", 1), json!(["RET", 0, 0])];
    assert_eq!(doomed(&secret).map(|d| d.code), Some("R030"));
    assert_eq!(refuse(&[c(5)]), Some("R004"));
}

#[test]
fn rows_about_somebody_are_about_them() {
    let asked = |value: Value| {
        let first = [c(5), json!(["INDEX", 0, 0]), c(5), json!(["INDEX", 0, 0])];
        let ask = [c(14), value, json!(["MKLIST", 1, 0]), call("db.query", 2)];
        let end = [call("personal.refuse", 1), json!(["RET", 0, 0])];
        doomed(&[&ask[..], &first, &end].concat()).map(|d| d.code)
    };
    assert_eq!(asked(load(0)), Some("R044"));
    assert_eq!(asked(c(1)), None);
}

/// Whatever a forged function says about the promises of a type, only `true` lets the arguments through, and it
/// can do no more than the tool itself.
#[test]
fn only_true_keeps_a_promise() {
    let ret = json!(["RET", 0, 0]);
    let judged = |keeps: Value| {
        let access = json!({ "public": true, "reads": true, "keeps": "m.who" });
        server(access, "a:Str", keeps, &[load(0), ret.clone()])
    };
    let arguments = json!({ "a": "hello" });
    assert_eq!(used(&judged(json!([c(17), ret])), "", &arguments).0, (json!(false), "hello".into()));
    let ((failed, text), _) = used(&judged(json!([c(18), ret])), "", &arguments);
    assert!(failed == json!(true) && text.contains("promises") && !text.contains("hello"), "{text}");
    for other in [c(0), c(1), c(5), load(0)] {
        stopped_with(&judged(json!([other, ret])), &arguments, "R004");
    }
    let writes = json!([c(9), c(2), call("db.exec", 2), ret]);
    stopped_with(&judged(writes), &arguments, "R020");
}

/// Whoever compiled it, what runs aside changes nothing here, and may ask others.
#[test]
fn what_runs_aside_changes_nothing_here() {
    let ret = json!(["RET", 0, 0]);
    let list = json!(["MKLIST", 0, 0]);
    let mut aside = guarded();
    aside["aside"] = json!(true);
    let judged = |code: &[Value]| server(aside.clone(), "a:Str", guard(3), code);
    let arguments = json!({ "a": "x" });
    let store = judged(&[c(9), list.clone(), call("db.exec", 2), ret.clone()]);
    stopped_with(&store, &arguments, "R020");
    assert_eq!(used(&judged(&[load(1), ret.clone()]), ANN, &arguments).0, (json!(false), "x".into()));
    // Its guard asks nobody, because it is asked for every list.
    let mut changes = vec![c(9), list, call("db.exec", 2), json!(["POP", 0, 0])];
    changes.extend(guard(3).as_array().unwrap().clone());
    let forged = server(aside.clone(), "a:Str", json!(changes), &[load(1), ret]);
    let (status, log) = with(&forged, |m| {
        answer(m, &raw("tools/call", ANN, &message("tools/call", &arguments).to_string())).status
    });
    assert!(status == 500 && log.contains("DOOMED[R020]"), "{status} {log}");
}

/// What an agent did wrong is on record, and so is that nothing came of it.
#[test]
fn the_record_says_why_an_agent_was_refused() {
    let judged = server(guarded(), "a:Str", guard(3), &[load(1), json!(["RET", 0, 0])]);
    let (_, log) = with(&judged, |m| {
        assert_eq!(answer(m, &raw("tools/call", ANN, "no json")).status, 400);
        let mut other = message("tools/call", &json!({ "a": "x" }));
        other["params"]["name"] = json!("other");
        let raw = String::from_utf8(raw("tools/call", ANN, &other.to_string())).unwrap();
        let said = answer(m, raw.replace("Mcp-Name: t", "Mcp-Name: other").as_bytes());
        assert!(said.body.contains("there is no such tool"), "{}", said.body);
    });
    for reason in ["no proper message for the tools", "no such tool"] {
        assert_eq!(log.matches(&format!("\"reason\":\"{reason}\"")).count(), 1, "{reason}\n{log}");
    }
}

/// The number of a record is no answer of a tool either, whoever compiled it.
#[test]
fn no_tool_answers_with_the_number_of_a_record() {
    use crate::value::{Label, Value as Held};
    let judged = server(guarded(), "a:Str", guard(3), &[load(1), json!(["RET", 0, 0])]);
    with(&judged, |m| {
        let answer = |m: &Machine, l| {
            m.reply(&Held::new(crate::value::Data::Json(m.heap.text("1".into()).unwrap()), l))
        };
        assert!(answer(m, Label::NONE).is_ok());
        assert_eq!(answer(m, Label::NUMBER).unwrap_err().code, "R041");
    });
    // As a text, it does not go through what makes JSON.
    let (list, zero) = (json!(["MKLIST", 0, 0]), json!(["INDEX", 0, 0]));
    let mut code = vec![c(9), list.clone(), call("db.exec", 2), json!(["POP", 0, 0])];
    code.extend([c(8), load(0), json!(["MKLIST", 1, 0]), call("db.exec", 2), json!(["POP", 0, 0])]);
    code.extend([c(19), list, call("db.query", 2), c(5), zero.clone(), c(5), zero, call("str", 1)]);
    code.push(json!(["RET", 0, 0]));
    stopped_with(&server(guarded(), "a:Str", guard(3), &code), &json!({ "a": "x" }), "R041");
}

/// A guard that lets in somebody without a name lets in nobody.
#[test]
fn nobody_has_an_empty_name() {
    let code = [load(1), json!(["RET", 0, 0])];
    let empty = json!([c(1), json!(["MKLIST", 1, 0]), json!(["RET", 0, 0])]);
    let (status, _) = with(&server(guarded(), "a:Str", empty, &code), |m| {
        answer(m, &raw("tools/call", ANN, &message("tools/call", &json!({ "a": "x" })).to_string())).status
    });
    assert_eq!(status, 401);
}

/// Long arguments and long schemas cost more.
#[test]
fn long_arguments_cost_more() {
    use crate::value::Label;
    use doom_code::shape::Shape;
    let judged = server(guarded(), "a:Str", guard(3), &[load(1), json!(["RET", 0, 0])]);
    with(&judged, |m| {
        let shape = Shape::parse(&["1", "a:Str"]).unwrap();
        let text = json!({ "a": "x".repeat(6_400) }).to_string();
        m.fuel = 1_000;
        let given = m.typed(&text, &shape, Label::NONE).unwrap();
        assert_eq!(1_000 - m.fuel, 101);
        // It is from a visitor, whatever else is known about it.
        assert_eq!(given.map(|v| v.deep()).unwrap_or(Label::NONE), Label::VISITOR);
        let h = m.heap.clone();
        let list = |all: Vec<String>| {
            h.list(all.into_iter().map(|t| h.str(t, Label::NONE).unwrap()).collect(), Label::NONE).unwrap()
        };
        let fields: Vec<String> = (0..200).map(|n| format!("f{n}:Str")).collect();
        let about =
            ["T".to_string(), String::new()].into_iter().chain((0..200).map(|_| String::new())).collect();
        m.fuel = 10_000;
        let made = m.builtin(
            doom_code::Builtin::JsonSchema,
            vec![list(vec!["1".into(), fields.join(",")]), list(about)],
        );
        let size = made.unwrap().as_text().unwrap().as_str().len();
        assert_eq!(10_000 - m.fuel, size as u64 / 64 + 1);
    });
}

/// A test of a package opens no port, and a database file belongs to a server only if the program can use it.
#[test]
fn what_a_server_takes() {
    let judged = server(guarded(), "a:Str", guard(3), &[load(1), json!(["RET", 0, 0])]);
    let dir = Dir::new("server-takes");
    with(&judged, |m| {
        m.config.db = Some(dir.0.join("app.db"));
        assert!(m.take_database().unwrap().is_none());
        m.config.isolated = true;
        assert_eq!(m.take_database().map(drop).unwrap_err().code, "R050");
    });
}
