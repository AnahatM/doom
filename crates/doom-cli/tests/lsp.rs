//! `doom lsp` (SPEC.md section 2.7), driven as an editor does it.

mod common;

use common::Bench;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

struct Editor {
    child: Child,
    to: Option<ChildStdin>,
    from: Receiver<Value>,
    id: u64,
}

impl Editor {
    fn new(b: &Bench) -> Editor {
        let mut child = Command::new(env!("CARGO_BIN_EXE_doom"))
            .args(["lsp", "--stdio"])
            .current_dir(&b.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let (send, from) = channel();
        std::thread::spawn(move || loop {
            let mut length = 0;
            loop {
                let mut line = String::new();
                if out.read_line(&mut line).unwrap_or(0) == 0 {
                    return;
                }
                match line.trim_end().strip_prefix("Content-Length: ") {
                    Some(n) => length = n.parse().unwrap(),
                    None => break,
                }
            }
            let mut body = vec![0; length];
            out.read_exact(&mut body).unwrap();
            if send.send(serde_json::from_slice(&body).unwrap()).is_err() {
                return;
            }
        });
        let to = child.stdin.take();
        Editor { child, to, from, id: 0 }
    }

    fn started(b: &Bench) -> Editor {
        let mut e = Editor::new(b);
        let r = e.ask("initialize", json!({ "capabilities": {} }));
        assert_eq!(r["result"]["capabilities"]["textDocumentSync"]["change"], 1);
        e.tell("initialized", json!({}));
        e
    }

    fn raw(&mut self, bytes: &[u8]) {
        let to = self.to.as_mut().unwrap();
        to.write_all(bytes).unwrap();
        to.flush().unwrap();
    }

    fn send(&mut self, message: Value) {
        let body = message.to_string();
        self.raw(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
    }

    fn tell(&mut self, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    fn next(&self) -> Value {
        self.from.recv_timeout(Duration::from_secs(60)).expect("the server is silent")
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let id = self.id;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let m = self.next();
            if m["id"] == id {
                return m;
            }
        }
    }

    fn at(&mut self, method: &str, uri: &str, line: u32, character: u32) -> Value {
        let params =
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } });
        self.ask(method, params)["result"].clone()
    }

    fn open(&mut self, uri: &str, text: &str) {
        self.tell(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri, "languageId": "doom", "version": 1, "text": text } }),
        );
    }

    fn change(&mut self, uri: &str, text: &str) {
        self.tell(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": text }] }),
        );
    }

    /// The next findings about this file, as lines from 1 with codes. A repair has no code.
    fn found(&mut self, uri: &str) -> Vec<(u64, String)> {
        loop {
            let m = self.next();
            if m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == uri {
                let all = m["params"]["diagnostics"].as_array().unwrap();
                let one = |d: &Value| {
                    (
                        d["range"]["start"]["line"].as_u64().unwrap() + 1,
                        d["code"].as_str().unwrap_or("repaired").to_string(),
                    )
                };
                return all.iter().map(one).collect();
            }
        }
    }

    fn end(mut self) -> i32 {
        self.ask("shutdown", Value::Null);
        self.tell("exit", Value::Null);
        self.child.wait().unwrap().code().unwrap()
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn uri(b: &Bench, name: &str) -> String {
    let path = b.dir.join(name).to_string_lossy().replace('\\', "/");
    format!("file://{}{}", if path.starts_with('/') { "" } else { "/" }, path.replace(' ', "%20"))
}

fn codes(found: &[(u64, String)]) -> Vec<(u64, &str)> {
    found.iter().map(|(line, code)| (*line, code.as_str())).collect()
}

const APP: &str = "module app\nneeds db\n\n// Finds a person.\nfn find(name: Str) -> Int {\n    return len(db.query(\"SELECT 1 WHERE 'a' = {name}\"))\n}\n\nstruct Row { a: Int, b: Str }\n\nfn main() {\n    let who = input(\"who\")\n    print(find(who))\n}\n";

#[test]
fn errors_follow_what_is_typed() {
    let b = Bench::new("lsp errors");
    let mut e = Editor::started(&b);
    let app = uri(&b, "app.doom");
    e.open(&app, APP);
    assert_eq!(codes(&e.found(&app)), [(6, "repaired")]);
    e.change(&app, &APP.replace("needs db\n", ""));
    assert_eq!(codes(&e.found(&app)), [(5, "B010")]);
    e.change(&app, &APP.replace("fn main() {", "fn main( {"));
    assert_eq!(codes(&e.found(&app)), [(11, "B001")]);
    // Many changes at once: only the last one has to be right.
    for _ in 0..50 {
        e.change(&app, "module app\nfn main() { nothing() }");
    }
    e.change(&app, "module app\nfn main() { }\n");
    while !e.found(&app).is_empty() {}
    // Another file that this one uses, first as it is on the disk, and then as it is in the editor.
    b.write("util.doom", "module util\npub fn one() -> Int { return 1 }\n");
    e.change(&app, "module app\nimport util\nfn main() { print(util.one()) }\n");
    assert!(e.found(&app).is_empty());
    let util = uri(&b, "util.doom");
    e.open(&util, "module util\npub fn two() -> Int { return 2 }\n");
    assert_eq!(codes(&e.found(&app)), [(3, "B003")]);
    assert!(e.found(&util).is_empty(), "a module needs no main");
    e.tell("textDocument/didClose", json!({ "textDocument": { "uri": util } }));
    assert!(e.found(&app).is_empty());
    assert!(!b.exists("app.doom"), "the server wrote a file");
    assert_eq!(e.end(), 0);
}

#[test]
fn a_package_is_checked_as_a_whole() {
    let b = Bench::new("lsp-package");
    b.doom(&["new", "p"]).is(0, "");
    let mut e = Editor::started(&b);
    let (main, test, doomfile) =
        (uri(&b, "p/src/main.doom"), uri(&b, "p/src/main_test.doom"), uri(&b, "p/Doomfile"));
    b.write("p/src/util.doom", "module util\nneeds db\npub fn f() { db.exec(\"DELETE FROM t\") }\n");
    let source = b
        .read("p/src/main.doom")
        .replace("module main\n", "module main\nimport util\n")
        .replace("fn main() {\n", "fn main() {\n    util.f()\n");
    e.open(&main, &source);
    // The Doomfile grants nothing, and the finding stands in a file that is not open.
    assert_eq!(codes(&e.found(&uri(&b, "p/src/util.doom"))), [(2, "B010")]);
    e.open(&test, "module main_test\nimport main\nfn test_a() -> Bool { return main.greeting(\"\") }\n");
    assert_eq!(codes(&e.found(&test)), [(3, "B040")]);
    b.write("p/Doomfile", b.read("p/Doomfile") + "db = true\n");
    e.open(&doomfile, "");
    while !e.found(&uri(&b, "p/src/util.doom")).is_empty() {}
    b.write("p/Doomfile", "[package]\nname = 1\n");
    e.tell("textDocument/didSave", json!({ "textDocument": { "uri": doomfile } }));
    assert_eq!(codes(&e.found(&doomfile)), [(2, "B001")]);
    assert_eq!(e.end(), 0);
}

#[test]
fn questions_about_names() {
    let b = Bench::new("lsp-names");
    b.write(
        "util.doom",
        "module util\n\n// Counts.\npub fn count(l: List[Int]) -> Int { return len(l) }\nfn hidden() { }\n",
    );
    let mut e = Editor::started(&b);
    let app = uri(&b, "app.doom");
    let text =
        APP.replace("needs db\n", "import util\nneeds db\n") + "fn more() { print(util.count([1])) }\n";
    e.open(&app, &text);
    let hover = |e: &mut Editor, line, character| {
        e.at("textDocument/hover", &app, line, character)["contents"]["value"]
            .as_str()
            .unwrap_or("")
            .to_string()
    };
    assert!(hover(&mut e, 6, 20).contains("db.query[Row]"));
    assert!(hover(&mut e, 2, 7).contains("One SQLite database"));
    let find = hover(&mut e, 13, 12);
    assert!(find.contains("fn find(name: Str) -> Int\n") && find.contains("Finds a person."), "{find}");
    assert!(hover(&mut e, 15, 24).contains("Counts."));
    let place = |e: &mut Editor, line, character| {
        let r = e.at("textDocument/definition", &app, line, character);
        let start = &r["range"]["start"];
        (
            r["uri"].as_str().unwrap_or("").rsplit('/').next().unwrap().to_string(),
            start["line"].as_u64(),
            start["character"].as_u64(),
        )
    };
    assert_eq!(place(&mut e, 13, 12), ("app.doom".into(), Some(5), Some(3)));
    assert_eq!(place(&mut e, 13, 16), ("app.doom".into(), Some(12), Some(8)));
    assert_eq!(place(&mut e, 15, 24), ("util.doom".into(), Some(3), Some(7)));
    assert_eq!(place(&mut e, 0, 0), (String::new(), None, None));
    let labels = |r: Value| -> Vec<String> {
        r.as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap().into()).collect()
    };
    let r = e.ask("textDocument/documentSymbol", json!({ "textDocument": { "uri": app } }))["result"].clone();
    let names: Vec<_> = r.as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!((names, &r[1]["children"][1]["name"]), (vec!["find", "Row", "main", "more"], &json!("b")));
    // In the middle of a line that does not parse yet.
    e.change(&app, &text.replace("    print(find(who))", "    util.\n    wh\n    text.sp"));
    assert_eq!(labels(e.at("textDocument/completion", &app, 13, 9)), ["util.count"]);
    assert_eq!(labels(e.at("textDocument/completion", &app, 14, 6)), ["who", "while"]);
    let split = e.at("textDocument/completion", &app, 15, 11);
    assert_eq!(
        (&split[0]["label"], &split[0]["textEdit"]["range"]["start"]["character"]),
        (&json!("text.split"), &json!(4))
    );
    assert_eq!(labels(e.at("textDocument/completion", &app, 2, 6)).len(), 11);
    // Layout, and none for what does not parse.
    let layout = |e: &mut Editor| {
        e.ask("textDocument/formatting", json!({ "textDocument": { "uri": app }, "options": {} }))["result"]
            .clone()
    };
    e.change(&app, "module app\nfn main( {\n");
    assert_eq!(layout(&mut e), Value::Null);
    e.change(&app, "module app\nfn main(){print(1)}");
    assert_eq!(layout(&mut e)[0]["newText"], "module app\nfn main() { print(1) }\n");
    // What a line did wrong.
    e.change(&app, "module app\nfn main() { nothing() }\n");
    while codes(&e.found(&app)) != [(2, "B003")] {}
    assert!(hover(&mut e, 1, 1).contains("**B003:"));
    assert_eq!(e.end(), 0);
}

#[test]
fn enums_and_constants_have_places_and_names() {
    let b = Bench::new("lsp enums");
    b.write("shop.doom", "module shop\npub enum Kind { New, Old }\nenum Own { A }\npub const TOP = 9\n");
    let mut e = Editor::started(&b);
    let app = uri(&b, "app.doom");
    let text = "module app\nimport shop\n\nconst LIMIT = 3\n// Where an order is.\nenum State { Open, Paid(Int) }\n\nfn main() {\n    match State.Paid(LIMIT) {\n        Open => {}\n        Paid(day) => {\n            print(day)\n        }\n    }\n    print(shop.TOP)\n}\n";
    e.open(&app, text);
    let r = e.ask("textDocument/documentSymbol", json!({ "textDocument": { "uri": app } }))["result"].clone();
    let names: Vec<_> = r.as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["LIMIT", "State", "main"]);
    assert_eq!(r[1]["children"][1]["detail"], "Paid(Int)");
    let line = |v: Value| v["range"]["start"]["line"].as_u64();
    assert_eq!(line(e.at("textDocument/definition", &app, 8, 12)), Some(5));
    assert_eq!(line(e.at("textDocument/definition", &app, 8, 22)), Some(3));
    assert_eq!(line(e.at("textDocument/definition", &app, 11, 19)), Some(10));
    assert_eq!(line(e.at("textDocument/definition", &app, 14, 17)), Some(3));
    let hover = e.at("textDocument/hover", &app, 8, 12);
    assert!(hover["contents"]["value"].as_str().unwrap().contains("Where an order is."));
    let labels = |v: Value| -> Vec<String> {
        v.as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap().into()).collect()
    };
    e.change(&app, &text.replace("shop.TOP", "shop.").replace("print(day)", "State."));
    assert_eq!(labels(e.at("textDocument/completion", &app, 11, 18)), ["State.Open", "State.Paid"]);
    let shop = [
        "shop.Kind",
        "shop.Kind.New",
        "shop.Kind.Old",
        "shop.Kind.name",
        "shop.Kind.parse",
        "shop.Kind.all",
        "shop.TOP",
    ];
    assert_eq!(labels(e.at("textDocument/completion", &app, 14, 15)), shop);
    // A module offers what it passes on as its own.
    b.write("shop.doom", "module shop\npub import goods\nimport other\n");
    b.write("goods.doom", "module goods\npub import shop\n// What there is.\npub fn all() { }\nfn own() { }\npub const TOP = 9\n");
    b.write("other.doom", "module other\npub fn hidden() { }\n");
    assert_eq!(labels(e.at("textDocument/completion", &app, 14, 15)), ["shop.all", "shop.TOP"]);
    e.change(&app, text);
    let place = e.at("textDocument/definition", &app, 14, 17);
    assert_eq!((place["uri"].clone(), line(place)), (uri(&b, "goods.doom").into(), Some(5)));
    assert_eq!(e.end(), 0);
}

#[test]
fn nonsense_gets_an_error_and_the_next_message_an_answer() {
    let b = Bench::new("lsp-nonsense");
    let mut e = Editor::new(&b);
    assert_eq!(e.ask("textDocument/hover", json!({}))["error"]["code"], -32002);
    drop(e);
    let mut e = Editor::started(&b);
    e.raw(b"Content-Length: 4\r\n\r\n{\"a\"");
    assert_eq!(e.next()["error"]["code"], -32700);
    assert_eq!(e.ask("no/such", json!(1))["error"]["code"], -32601);
    for message in [json!([]), json!(1), json!({ "id": 5 }), json!({ "id": "x", "method": 3 })] {
        e.send(message);
        assert_eq!(e.next()["error"]["code"], -32600);
    }
    let app = uri(&b, "app.doom");
    e.open(&app, APP);
    assert_eq!(e.found(&app).len(), 1);
    let odd = [
        json!(null),
        json!(-1),
        json!(1.5),
        json!(1u64 << 60),
        json!("x"),
        json!([]),
        json!({}),
        json!({ "uri": "file:///%zz" }),
        json!({ "uri": 7 }),
        json!({ "uri": "untitled:1", "text": "module" }),
        json!({ "line": -4, "character": "a" }),
        json!({ "line": u32::MAX, "character": u32::MAX }),
    ];
    for method in [
        "hover",
        "definition",
        "completion",
        "formatting",
        "documentSymbol",
        "didOpen",
        "didChange",
        "didSave",
        "didClose",
    ] {
        for a in &odd {
            for c in &odd {
                let method = format!("textDocument/{method}");
                let params = json!({ "textDocument": a, "position": c, "contentChanges": [c], "options": a });
                e.tell(&method, params.clone());
                if !method.contains("/did") {
                    assert!(e.ask(&method, params)["error"].is_null());
                }
                let mut near =
                    json!({ "textDocument": { "uri": app }, "position": { "line": a, "character": c } });
                assert!(e.ask("textDocument/hover", near.take())["error"].is_null());
            }
        }
    }
    // Deep nesting, invalid text and a program at a limit of the parser.
    let deep = "[".repeat(100_000);
    e.raw(format!("Content-Length: {}\r\n\r\n{deep}", deep.len()).as_bytes());
    while e.next()["error"]["code"] != -32700 {}
    e.change(&app, &format!("module a\nfn main() {{ print({}1{}) }}", "(".repeat(5000), ")".repeat(5000)));
    while codes(&e.found(&app)) != [(2, "B001")] {}
    assert_eq!(e.end(), 0);

    // After a header without a length nothing can be understood any more.
    let mut e = Editor::started(&b);
    e.raw(b"Content-Length: 99999999999\r\n\r\n");
    assert_eq!(e.child.wait().unwrap().code(), Some(1));
    // An editor that goes away without a word leaves no process behind.
    let mut e = Editor::started(&b);
    e.to = None;
    assert_eq!(e.child.wait().unwrap().code(), Some(1));
    assert_eq!(fs::read_dir(&b.dir).unwrap().count(), 0);
}

#[test]
fn contracts_are_explained_and_judged() {
    let b = Bench::new("lsp contracts");
    let mut e = Editor::started(&b);
    let app = uri(&b, "app.doom");
    let text = "module app\n\nfn less(have: Int, n: Int) -> Int\n    requires n > 0 && n <= have\n    ensures result >= 0\n{\n    return have - n\n}\n\nfn main() {\n    let have = int(input(\"have\"))\n    print(less(have, 5))\n}\n";
    e.open(&app, text);
    // Hints say what is proved, as they do for repairs.
    let m = loop {
        let m = e.next();
        if m["method"] == "textDocument/publishDiagnostics" {
            break m;
        }
    };
    let shown = m["params"]["diagnostics"].as_array().unwrap();
    let one = |d: &Value| {
        let line = d["range"]["start"]["line"].as_u64().unwrap() + 1;
        (line, d["severity"].as_u64().unwrap(), d["message"].as_str().unwrap().to_string())
    };
    assert_eq!(
        shown.iter().map(one).collect::<Vec<_>>(),
        [
            (4, 4, "not proved: the machine checks this 'requires' for every call".to_string()),
            (5, 4, "proved: this 'ensures' always holds".to_string()),
        ]
    );
    let hover = |e: &mut Editor, line, character| {
        e.at("textDocument/hover", &app, line, character)["contents"]["value"]
            .as_str()
            .unwrap_or("")
            .to_string()
    };
    assert!(hover(&mut e, 3, 6).contains("R042"));
    assert!(hover(&mut e, 4, 6).contains("R043"));
    assert!(hover(&mut e, 4, 14).contains("gives back"));
    // Who calls the function sees what it asks for.
    let less = hover(&mut e, 11, 12);
    assert!(less.contains("-> Int\n    requires n > 0 && n <= have\n    ensures result >= 0\n```"), "{less}");
    let labels = |v: Value| -> Vec<String> {
        v.as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap().into()).collect()
    };
    let typed = text.replace("ensures result >= 0", "ensures res");
    e.change(&app, &typed.replace("    requires n > 0 && n <= have\n", "    req\n"));
    assert_eq!(labels(e.at("textDocument/completion", &app, 3, 7)), ["requires"]);
    assert_eq!(labels(e.at("textDocument/completion", &app, 4, 15)), ["result", "respond"]);
    // In the body `result` is a name like any other.
    e.change(&app, &text.replace("return have - n", "res"));
    assert_eq!(labels(e.at("textDocument/completion", &app, 6, 7)), ["respond"]);
    // The words of loops, lists and structs, in the places where they mean something.
    let inside = "module app\n\nstruct R { a: Int }\n    keeps a > 0\n\nfn main() {\n    let n = 0\n    for x in [1]\n        invariant n <= done\n    {\n        n = n + 1\n    }\n    check all x in [n]: x > 0\n    print(R { a: n }.a)\n}\n";
    e.change(&app, inside);
    for (line, character, what) in [
        (3, 6, "R043"),
        (8, 10, "after each one"),
        (8, 24, "rounds are over"),
        (12, 6, "holds at this place"),
        (12, 11, "every item"),
    ] {
        let said = hover(&mut e, line, character);
        assert!(said.contains(what), "{line}:{character}: {said}");
    }
    assert!(hover(&mut e, 13, 10).contains("keeps a > 0"));
    e.change(&app, &inside.replace("n <= done", "n <= do"));
    assert_eq!(labels(e.at("textDocument/completion", &app, 8, 25)), ["done"]);
    // Both errors have a page to read.
    let wrong = text.replace("print(less(have, 5))", "print(less(3, 5))");
    for (text, line, code) in
        [(wrong, 12, "B043"), (text.replace("ensures result >= 0", "ensures less(have, n) >= 0"), 5, "B044")]
    {
        e.change(&app, &text);
        let d = loop {
            let m = e.next();
            let first = &m["params"]["diagnostics"][0];
            if first["code"] == code {
                break first.clone();
            }
        };
        assert_eq!(d["range"]["start"]["line"], line - 1);
        let page = d["codeDescription"]["href"].as_str().unwrap();
        assert!(page.ends_with(&format!("docs/errors.md#{}", code.to_lowercase())), "{page}");
    }
    assert_eq!(e.end(), 0);
}

#[test]
fn a_repair_is_offered_where_it_is_shown() {
    let b = Bench::new("lsp-repair");
    let mut e = Editor::started(&b);
    let uri = "file:///nowhere/a.doom";
    let uri = if cfg!(windows) { uri.replace("///", "///c:/") } else { uri.into() };
    let folder = b.dir.to_string_lossy().replace('\\', "/");
    let here = format!("file://{}{folder}/a.doom", if cfg!(windows) { "/" } else { "" });
    let text = "module a\nfn main() {\n    let n = input(\"\u{1f600}\") respond(html(\"<p>\" + n))\n}\n";
    let ask = |e: &mut Editor, uri: &str, line: u32| {
        let range =
            json!({ "start": { "line": line, "character": 0 }, "end": { "line": line, "character": 0 } });
        let params =
            json!({ "textDocument": { "uri": uri }, "range": range, "context": { "diagnostics": [] } });
        e.ask("textDocument/codeAction", params)["result"].clone()
    };
    e.open(&here, text);
    assert_eq!(e.found(&here), [(3, "B020".to_string())]);
    let offered = ask(&mut e, &here, 2);
    let edit = &offered[0]["edit"]["changes"][&here][0];
    assert_eq!(edit["newText"], "\"<p>{n}\"", "{offered}");
    // Columns count as editors do: the picture is two units.
    assert_eq!(edit["range"]["start"], json!({ "line": 2, "character": 37 }), "{offered}");
    assert_eq!((offered[0]["kind"].as_str(), ask(&mut e, &here, 0)), (Some("quickfix"), json!([])));
    assert_eq!(ask(&mut e, &uri, 2), json!([]));
}

/// What `///` says is there wherever somebody looks at a name.
#[test]
fn descriptions_are_shown() {
    let b = Bench::new("lsp-descriptions");
    let mut e = Editor::started(&b);
    let app = uri(&b, "app.doom");
    let text = "module app\n/// What was ordered.\nstruct Order {\n    /// In cents.\n    total: Int\n}\n\
                /// Adds up.\nfn sum(o: Order) -> Int { return o.total }\nfn main() { print(sum(Order { total: 1 })) }\n";
    e.open(&app, text);
    let hover = |e: &mut Editor, line, character| {
        e.at("textDocument/hover", &app, line, character)["contents"]["value"].as_str().unwrap().to_string()
    };
    assert!(hover(&mut e, 7, 11).contains("What was ordered."));
    assert!(hover(&mut e, 7, 36).contains("Order.total: Int"));
    assert!(hover(&mut e, 7, 36).contains("In cents."));
    assert!(hover(&mut e, 8, 19).contains("Adds up."));
}
