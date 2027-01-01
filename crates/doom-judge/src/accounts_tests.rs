//! Artifacts with accounts of the runtime, with `fresh` and with mail.

use super::*;

/// A server whose accounts the runtime keeps, with everything that a log-in can have.
fn with_accounts(edit: impl FnOnce(&mut Value)) -> &'static str {
    with_login(|b| {
        b["version"] = json!(10);
        b["login"] = json!({
            "path": "/sign-in", "accounts": true, "second_factor": "required",
            "mail": "https://notes.example.com", "open": true, "page": "lib.page",
        });
        b["routes"][0]["fresh"] = json!("5m");
        let page =
            json!({ "params": 2, "nlocals": 2, "public": true, "code": [["CONST", 0, 0], ["RET", 0, 0]] });
        b["modules"]["lib"]["functions"]["page"] = page;
        b["modules"]["app"]["manifest"]["db"] = json!([]);
        b["modules"]["app"]["manifest"]["mail"] = json!(["smtp.example.com"]);
        edit(b);
    })
}

fn without(key: &'static str) -> impl FnOnce(&mut Value) {
    move |b| drop(b["login"].as_object_mut().unwrap().remove(key))
}

#[test]
fn accounts_are_checked() {
    assert_eq!(with_accounts(|_| {}), "ok");
    assert_eq!(with_accounts(without("second_factor")), "ok");
    assert_eq!(with_accounts(without("open")), "ok");
    assert_eq!(with_accounts(|b| b["login"]["second_factor"] = json!("allowed")), "ok");
    // An older runtime would let people in without what they need here.
    for version in 4..10 {
        assert_eq!(with_accounts(|b| b["version"] = json!(version)), "J001", "{version}");
    }
    type Edit = fn(&mut Value);
    let refused: [(&str, Edit); 30] = [
        ("J001", |b| b["login"]["accounts"] = json!(false)),
        ("J001", |b| b["login"]["accounts"] = json!("true")),
        ("J001", |b| b["login"]["accounts"] = json!(null)),
        // Either the program keeps them or the runtime does.
        ("J001", |b| b["login"]["account"] = json!("app.who")),
        ("J001", |b| b["login"]["note"] = json!(1)),
        ("J001", |b| b["login"]["second_factor"] = json!("none")),
        ("J001", |b| b["login"]["second_factor"] = json!("Required")),
        ("J001", |b| b["login"]["second_factor"] = json!(true)),
        ("J001", |b| b["login"]["second_factor"] = json!(null)),
        ("J001", |b| b["login"]["open"] = json!(false)),
        ("J001", |b| drop(b["login"].as_object_mut().unwrap().remove("mail"))),
        ("J001", |b| b["login"]["mail"] = json!("http://notes.example.com")),
        ("J001", |b| b["login"]["mail"] = json!("https://notes.example.com/")),
        ("J001", |b| b["login"]["mail"] = json!("https://NOTES.example.com")),
        ("J001", |b| b["login"]["mail"] = json!(true)),
        ("J004", |b| b["login"]["page"] = json!("lib.open")),
        ("J004", |b| b["login"]["page"] = json!("lib.nothing")),
        // The pages of the runtime are not for routes of the program.
        ("J001", |b| b["routes"][1]["path"] = json!("/sign-in/new")),
        ("J001", |b| b["routes"][1]["path"] = json!("/sign-in/{x}")),
        ("J001", |b| b["routes"][1]["path"] = json!("/{x}/account")),
        ("J001", |b| b["routes"][0]["fresh"] = json!("300s")),
        ("J001", |b| b["routes"][0]["fresh"] = json!("1s")),
        ("J001", |b| b["routes"][0]["fresh"] = json!("9h")),
        ("J001", |b| b["routes"][0]["fresh"] = json!(300)),
        ("J001", |b| b["routes"][0]["fresh"] = json!(null)),
        ("J001", |b| b["routes"][1]["fresh"] = json!("5m")),
        ("J006", |b| drop(b["modules"]["app"]["manifest"].as_object_mut().unwrap().remove("db"))),
        ("J006", |b| drop(b["modules"]["app"]["manifest"].as_object_mut().unwrap().remove("mail"))),
        ("J009", |b| {
            drop(
                b["login"]
                    .as_object_mut()
                    .unwrap()
                    .remove("mail")
                    .and(b["login"].as_object_mut().unwrap().remove("open")),
            )
        }),
        ("J009", |b| {
            b["routes"][0] = json!({ "method": "GET", "path": "/b", "handler": "lib.open", "public": true })
        }),
    ];
    for (n, (code, edit)) in refused.into_iter().enumerate() {
        assert_eq!(with_accounts(edit), code, "{n}");
    }
}

/// In a log-in of the program itself, only the page that `fresh` needs belongs to the runtime.
#[test]
fn fresh_alone() {
    let fresh = |path: &'static str, version: u64| {
        with_login(|b| {
            b["version"] = json!(version);
            b["routes"][0]["fresh"] = json!("5m");
            b["routes"][1]["path"] = json!(path);
        })
    };
    assert_eq!((fresh("/x", 10), fresh("/x", 9)), ("ok", "J001"));
    assert_eq!((fresh("/sign-in/again", 10), fresh("/sign-in/account", 10)), ("J001", "ok"));
}

#[test]
fn mail_and_accounts_need_version_10_and_a_capability() {
    let grants = json!({ "mail": ["smtp.example.com"] });
    for (name, needs) in [
        ("mail.send", grants),
        ("account.create", json!({ "db": [] })),
        ("account.invite", json!({ "db": [] })),
        ("account.remove", json!({ "db": [] })),
    ] {
        let n = doom_code::Builtin::from_name(name).unwrap().runtime_arity();
        let code =
            [vec![json!(["CONST", 1, 0]); n], vec![json!(["CALLB", name, n]), json!(["RET", 0, 0])]].concat();
        let main = json!({ "params": 0, "nlocals": 0, "public": false, "code": code });
        let mut body = json!({
            "magic": "DOOMED", "version": 10, "module": "app", "verdict": {}, "consts": [null, "a"],
            "modules": { "app": { "manifest": needs, "functions": { "main": main } } },
        });
        assert_eq!(verdict_on(body.clone()).err(), None, "{name}");
        body["version"] = json!(9);
        assert_eq!(verdict_on(body.clone()).err(), Some("J004"), "{name}");
        body["version"] = json!(10);
        for grant in [
            json!([]),
            json!(["a.example", "b.example"]),
            json!(["smtp.example.com:25"]),
            json!(["*"]),
            json!(["smtp://a.example"]),
        ] {
            let mut other = body.clone();
            if name.starts_with("mail.") {
                other["modules"]["app"]["manifest"]["mail"] = grant;
                assert_eq!(verdict_on(other).err(), Some("J004"), "{name}");
            }
        }
        body["modules"]["app"]["manifest"] = json!({});
        assert_eq!(verdict_on(body).err(), Some("J006"), "{name}");
    }
}

/// The pages of the runtime are not for agents either.
#[test]
fn tools_leave_the_pages_of_accounts_alone() {
    let at = |path: &str, fresh: bool| {
        with_accounts(|b| {
            let word = json!({ "params": 0, "nlocals": 0, "public": true, "code": [["CONST", 0, 0], ["RET", 0, 0]] });
            b["modules"]["lib"]["functions"]["word"] = word;
            b["tools"] = json!({ "server": "app", "path": path, "list": [
                { "name": "word", "about": "Says a word.", "handler": "lib.word", "public": true, "takes": ["1", ""], "notes": ["", ""] },
            ] });
            if !fresh {
                drop(b["routes"][0].as_object_mut().unwrap().remove("fresh"));
            }
        })
    };
    assert_eq!((at("/mcp", true), at("/sign-in/mcp", true)), ("ok", "ok"));
    for page in ["/sign-in", "/logout", "/sign-in/account", "/sign-in/password", "/sign-in/new"] {
        assert_eq!(at(page, false), "J001", "{page}");
    }
}

/// A runtime of that version would look for a function that finds the passwords, and there is none.
#[test]
fn an_older_version_knows_no_accounts_at_all() {
    let plain = |version: u64| {
        with_accounts(|b| {
            b["version"] = json!(version);
            b["login"] = json!({ "path": "/sign-in", "accounts": true, "page": "lib.page" });
            drop(b["routes"][0].as_object_mut().unwrap().remove("fresh"));
            drop(b["modules"]["app"]["manifest"].as_object_mut().unwrap().remove("mail"));
        })
    };
    assert_eq!((plain(10), plain(9)), ("ok", "J001"));
}
