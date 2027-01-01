use super::*;
use doom_code::{seal_artifact, VERSION_LIVE};
use serde_json::json;

fn main_with(code: Value) -> Value {
    json!({
        "magic": "DOOMED", "version": 1, "module": "t", "manifest": {"db": []}, "verdict": {},
        "consts": [null, 1, "s", ["a", "b"]],
        "functions": {
            "main": {"params": 0, "nlocals": 1, "code": code},
            "two": {"params": 2, "nlocals": 2, "code": [["CONST", 0, 0], ["RET", 0, 0]]},
            // A permission that nothing uses is J009.
            "all": {"params": 0, "nlocals": 0, "code": store()},
        },
    })
}

/// Code that uses `db`.
fn store() -> Value {
    json!([["CONST", 0, 0], ["MKLIST", 0, 0], ["CALLB", "db.query", 2], ["RET", 0, 0]])
}

fn verdict_on(body: Value) -> Result<Judged, &'static str> {
    let file = seal_artifact(body, None).unwrap();
    judge(file.as_bytes(), Trust::default()).map_err(|r| r.code)
}

fn code(c: Value) -> &'static str {
    verdict_on(main_with(c)).err().unwrap_or("ok")
}

/// `main_with` a working program, then changed by `edit`.
fn edited(edit: impl FnOnce(&mut Value)) -> &'static str {
    let mut body = main_with(json!([["CONST", 0, 0], ["RET", 0, 0]]));
    edit(&mut body);
    verdict_on(body).err().unwrap_or("ok")
}

#[test]
fn sound_code_is_accepted() {
    assert_eq!(code(json!([["CONST", 0, 0], ["RET", 0, 0]])), "ok");
    assert_eq!(code(json!([["CONST", 1, 0], ["CONST", 1, 0], ["CALL", "two", 2], ["RET", 0, 0]])), "ok");
    assert_eq!(
        code(json!([["CONST", 2, 0], ["MKLIST", 0, 0], ["CALLB", "db.query", 2], ["RET", 0, 0]])),
        "ok"
    );
}

#[test]
fn bad_operands_are_j004() {
    let end = |i: Value| json!([i, ["CONST", 0, 0], ["RET", 0, 0]]);
    for i in [
        json!(["SYSCALL", 0, 0]),
        json!(["CONST", 4, 0]),
        json!(["CONST", -1, 0]),
        json!(["CONST", "0", 0]),
        json!(["CONST", true, 0]),
        json!(["LOAD", 1, 0]),
        json!(["STORE", 1, 0]),
        json!(["JMP", 3, 0]),
        json!(["JMPF", 3, 0]),
        json!(["MKLIST", 100_001, 0]),
        json!(["CONCAT", 100_001, 0]),
        json!(["POP", 0, -1]),
        json!(["POP", 0]),
        json!(["POP", 0, 0, 0]),
        json!("POP"),
        json!([0, 0, 0]),
        json!(["CALL", "nope", 0]),
        json!(["CALL", "two", 1]),
        json!(["CALL", 0, 0]),
        json!(["CALLB", "eval", 1]),
        json!(["CALLB", "html", 1]),
        json!(["CALLB", "input", 0]),
    ] {
        assert_eq!(code(end(i.clone())), "J004", "{i}");
    }
}

#[test]
fn ungranted_builtins_are_j006() {
    for (b, n) in [("secret", 1), ("fs.read", 1), ("fs.write", 2), ("exec", 2), ("net.send", 2)] {
        assert_eq!(code(json!([["CALLB", b, n], ["RET", 0, 0]])), "J006", "{b}");
    }
}

#[test]
fn broken_stack_discipline_is_j005() {
    for c in [
        json!([["POP", 0, 0], ["CONST", 0, 0], ["RET", 0, 0]]),
        json!([["RET", 0, 0]]),
        json!([["CONST", 0, 0]]),
        json!([["CONST", 0, 0], ["CONST", 0, 0], ["RET", 0, 0]]),
        json!([["CONST", 0, 0], ["JMPF", 0, 0]]),
        json!([["CONST", 1, 0], ["JMP", 0, 0]]),
        json!([["CONST", 1, 0], ["CONST", 1, 0], ["JMPF", 4, 0], ["CONST", 1, 0], ["RET", 0, 0]]),
        json!([["MKLIST", 1, 0], ["RET", 0, 0]]),
    ] {
        assert_eq!(code(c.clone()), "J005", "{c}");
    }
    let deep = |n: usize| {
        let mut c = vec![json!(["CONST", 0, 0]); n];
        c.extend([json!(["MKLIST", n, 0]), json!(["RET", 0, 0])]);
        code(json!(c))
    };
    assert_eq!(deep(1_024), "ok");
    assert_eq!(deep(1_025), "J005");
}

#[test]
fn malformed_bodies() {
    assert_eq!(edited(|b| b["magic"] = json!("WAT")), "J007");
    assert_eq!(edited(|b| b["version"] = json!(2)), "ok");
    // Version 3 has another shape.
    assert_eq!(edited(|b| b["version"] = json!(3)), "J001");
    // So have versions 4 to 10.
    assert_eq!(edited(|b| b["version"] = json!(4)), "J001");
    assert_eq!(edited(|b| b["version"] = json!(5)), "J001");
    assert_eq!(edited(|b| b["version"] = json!(6)), "J001");
    assert_eq!(edited(|b| b["version"] = json!(7)), "J001");
    assert_eq!(edited(|b| b["version"] = json!(8)), "J001");
    assert_eq!(edited(|b| b["version"] = json!(9)), "J001");
    assert_eq!(edited(|b| b["version"] = json!(10)), "J001");
    assert_eq!(edited(|b| b["version"] = json!(11)), "J007");
    assert_eq!(edited(|b| b["version"] = json!(0)), "J007");
    assert_eq!(edited(|b| b["version"] = json!("1")), "J007");
    for (key, bad) in [
        ("module", json!(1)),
        ("manifest", json!([])),
        ("manifest", json!({"db": 1})),
        ("manifest", json!({"db": [1]})),
        ("consts", json!({})),
        ("functions", json!([])),
        ("functions", json!({})),
        ("functions", json!({"main": 1})),
    ] {
        assert_eq!(edited(|b| b[key] = bad.clone()), "J001", "{key} {bad}");
    }
    assert_eq!(edited(|b| b["manifest"] = json!({"root": []})), "J004");
    for c in [
        json!([[1]]),
        json!([{}]),
        json!([u64::MAX]),
        json!(["x".repeat(1_000_001)]),
        json!([vec![""; 100_001]]),
    ] {
        assert_eq!(edited(|b| b["consts"] = c), "J004");
    }
    assert_eq!(edited(|b| b["functions"]["main"]["params"] = json!(1)), "J001");
    for (key, bad) in [
        ("code", json!([])),
        ("code", json!(1)),
        ("nlocals", json!(4_097)),
        ("nlocals", json!(-1)),
        ("nlocals", json!(null)),
    ] {
        assert_eq!(edited(|b| b["functions"]["main"][key] = bad.clone()), "J004", "{key} {bad}");
    }
    assert_eq!(edited(|b| b["functions"]["two"]["nlocals"] = json!(1)), "J004");
}

#[test]
fn malformed_files_are_j001() {
    let deep = "[".repeat(1_000_000);
    for file in [
        "",
        "x",
        "[]",
        "{}",
        "{\"body\":1}",
        "{\"body\":{\"a\":1.5}}",
        "{\"body\":{\"a\":\"\\ud800\"}}",
        deep.as_str(),
        "{\"body\":{},\"body\":{}}",
        "{\"body\":{\"a\":1,\"a\":1}}",
        "{\"body\":{}} x",
        "{\"body\":{\"a\":99999999999999999999}}",
    ] {
        assert_eq!(judge(file.as_bytes(), Trust::default()).unwrap_err().code, "J001", "{:.40}", file);
    }
    assert_eq!(judge(&[0xff, 0xfe], Trust::default()).unwrap_err().code, "J001");
}

#[test]
fn seals_and_signatures() {
    let body = main_with(json!([["CONST", 0, 0], ["RET", 0, 0]]));
    let unsigned = seal_artifact(body.clone(), None).unwrap();
    let signed = seal_artifact(body, Some(b"k")).unwrap();
    let run = |file: &str, key: Option<&[u8]>, require_signature| {
        judge(file.as_bytes(), Trust { build_key: key, require_signature, ..Trust::default() })
            .map(|j| j.signer().is_some())
            .map_err(|r| r.code)
    };
    assert_eq!(run(&unsigned, None, false), Ok(false));
    assert_eq!(run(&unsigned, Some(b"k"), false), Ok(false));
    assert_eq!(run(&unsigned, Some(b"k"), true), Err("J003"));
    assert_eq!(run(&signed, None, false), Ok(false));
    assert_eq!(run(&signed, None, true), Err("J003"));
    assert_eq!(run(&signed, Some(b"k"), true), Ok(true));
    assert_eq!(run(&signed, Some(b"other"), true), Err("J003"));
    assert_eq!(run(&signed, Some(b"other"), false), Err("J003"));
    let edit = |f: &dyn Fn(&mut Value)| {
        let mut v: Value = serde_json::from_str(&signed).unwrap();
        f(&mut v);
        v.to_string()
    };
    assert_eq!(run(&edit(&|v| v["body"]["module"] = json!("x")), Some(b"k"), true), Err("J002"));
    assert_eq!(run(&edit(&|v| v["seal"] = json!(null)), None, false), Err("J002"));
    assert_eq!(run(&edit(&|v| v["signature"] = json!(1)), Some(b"k"), false), Err("J003"));
    assert_eq!(run(&edit(&|v| v["signature"] = json!("")), Some(b"k"), true), Err("J003"));
}

#[test]
fn part_b_built_ins_need_version_2() {
    let typed = json!([
        ["CONST", 2, 0],
        ["CONST", 3, 0],
        ["CONST", 3, 0],
        ["CALLB", "db.query_typed", 3],
        ["RET", 0, 0]
    ]);
    let map = json!([["CALLB", "map", 0], ["RET", 0, 0]]);
    for c in [&typed, &map] {
        let mut body = main_with(c.clone());
        assert_eq!(verdict_on(body.clone()).err(), Some("J004"), "{c}");
        body["version"] = json!(2);
        assert_eq!(verdict_on(body.clone()).err(), None, "{c}");
    }
    let mut body = main_with(typed);
    body["version"] = json!(2);
    body["manifest"] = json!({});
    assert_eq!(verdict_on(body).err(), Some("J006"));
}

#[test]
fn library_built_ins_need_version_4() {
    let code = json!([["CALLB", "time.now", 0], ["RET", 0, 0]]);
    let mut single = main_with(code.clone());
    for version in [1, 2] {
        single["version"] = json!(version);
        assert_eq!(verdict_on(single.clone()).err(), Some("J004"), "{version}");
    }
    // Version 4 has the form of a package, also for one module.
    single["version"] = json!(4);
    assert_eq!(verdict_on(single).err(), Some("J001"));
    let main = json!({ "params": 0, "nlocals": 0, "public": false, "code": code });
    let mut body = json!({
        "magic": "DOOMED", "version": 4, "module": "app", "verdict": {}, "consts": [null],
        "modules": { "app": { "manifest": {}, "functions": { "main": main } } },
    });
    assert_eq!(verdict_on(body.clone()).err(), None);
    for (version, code) in [(3, "J001"), (11, "J007"), (0, "J007")] {
        body["version"] = json!(version);
        assert_eq!(verdict_on(body.clone()).err(), Some(code), "{version}");
    }
    body["modules"]["app"]["functions"]["main"]["code"][0][1] = json!("id.new");
    for (version, code) in [(4, Some("J004")), (5, None)] {
        body["version"] = json!(version);
        assert_eq!(verdict_on(body.clone()).err(), code, "{version}");
    }
    // An older runtime would not know what to do with it.
    body["consts"] = json!([null, "a"]);
    body["modules"]["app"]["functions"]["main"]["code"] =
        json!([["CONST", 1, 0], ["CONST", 1, 0], ["CALLB", "secret.equals", 2], ["RET", 0, 0]]);
    for (version, code) in [(5, Some("J004")), (6, None)] {
        body["version"] = json!(version);
        assert_eq!(verdict_on(body.clone()).err(), code, "{version}");
    }
    body["modules"]["app"]["functions"]["main"]["code"][2][1] = json!("text.split");
    for (version, code) in [(6, Some("J004")), (7, None)] {
        body["version"] = json!(version);
        assert_eq!(verdict_on(body.clone()).err(), code, "{version}");
    }
    // A file is read, so the module has to declare that.
    body["modules"]["app"]["functions"]["main"]["code"] =
        json!([["CONST", 1, 0], ["CALLB", "file", 1], ["RET", 0, 0]]);
    for (version, code) in [(8, Some("J004")), (9, Some("J006"))] {
        body["version"] = json!(version);
        assert_eq!(verdict_on(body.clone()).err(), code, "{version}");
    }
    body["modules"]["app"]["manifest"] = json!({ "fs.read": ["data/"] });
    assert_eq!(verdict_on(body.clone()).err(), None);
    for name in ["fs.exists", "fs.list", "upload.kind", "time.text", "list.sum"] {
        body["modules"]["app"]["functions"]["main"]["code"][1][1] = json!(name);
        // What needs no permission leaves the one above without a use.
        let newest = if name.starts_with("fs.") { None } else { Some("J009") };
        for (version, code) in [(9, Some("J004")), (10, newest)] {
            body["version"] = json!(version);
            assert_eq!(verdict_on(body.clone()).err(), code, "{name} {version}");
        }
    }
    for name in ["html.choice", "text.url"] {
        body["modules"]["app"]["manifest"] = json!({});
        body["modules"]["app"]["functions"]["main"]["code"] =
            json!([["CONST", 1, 0], ["CONST", 1, 0], ["CALLB", name, 2], ["RET", 0, 0]]);
        for (version, code) in [(9, Some("J004")), (10, None)] {
            body["version"] = json!(version);
            assert_eq!(verdict_on(body.clone()).err(), code, "{name} {version}");
        }
    }
    for (name, cap) in [("fs.append", "fs.write"), ("upload.save", "fs.write"), ("fs.lines", "fs.read")] {
        body["modules"]["app"]["functions"]["main"]["code"] =
            json!([["CONST", 1, 0], ["CONST", 1, 0], ["CALLB", name, 2], ["RET", 0, 0]]);
        for given in ["fs.read", "fs.write"] {
            body["modules"]["app"]["manifest"] = json!({ given: ["data/"] });
            let code = if given == cap { None } else { Some("J006") };
            assert_eq!(verdict_on(body.clone()).err(), code, "{name} {given}");
        }
    }
    body["version"] = json!(4);
    body["modules"] = json!({});
    assert_eq!(verdict_on(body).err(), Some("J001"));
}

/// A package whose `app.main` calls `util.send`, changed by `edit`.
fn package(edit: impl FnOnce(&mut Value)) -> &'static str {
    let ret = json!([["CONST", 0, 0], ["RET", 0, 0]]);
    let send = json!([["CONST", 1, 0], ["CONST", 1, 0], ["CALLB", "net.send", 2], ["RET", 0, 0]]);
    let mut body = json!({
        "magic": "DOOMED", "version": 3, "module": "app", "verdict": {}, "consts": [null, "a.example"],
        "modules": {
            "app": { "manifest": {"db": []}, "functions": {
                "main": {"params": 0, "nlocals": 0, "public": false, "code": [["CALL", "util.send", 0], ["RET", 0, 0]]},
                "own": {"params": 0, "nlocals": 0, "public": false, "code": ret},
                "all": {"params": 0, "nlocals": 0, "public": false, "code": store()},
            }},
            "util": { "manifest": {"net": ["a.example"]}, "functions": {
                "hidden": {"params": 0, "nlocals": 0, "public": false, "code": ret},
                "one": {"params": 1, "nlocals": 1, "public": true, "code": ret},
                "send": {"params": 0, "nlocals": 0, "public": true, "code": send},
            }},
        },
    });
    edit(&mut body);
    verdict_on(body).err().unwrap_or("ok")
}

#[test]
fn a_function_is_judged_against_the_manifest_of_its_module() {
    assert_eq!(package(|_| ()), "ok");
    // What the importer declares does not help the library, and the reverse.
    let send = |b: &Value| b["modules"]["util"]["functions"]["send"]["code"].clone();
    assert_eq!(
        package(|b| {
            b["modules"]["util"]["manifest"] = json!({});
            b["modules"]["app"]["manifest"] = json!({"db": [], "net": ["a.example"]});
        }),
        "J006"
    );
    assert_eq!(package(|b| b["modules"]["app"]["functions"]["own"]["code"] = send(b)), "J006");
    // A manifest outside the modules is not silently ignored.
    assert_eq!(package(|b| b["manifest"] = json!({"net": ["a.example"]})), "J001");
}

#[test]
fn calls_between_modules() {
    let main = |target: &'static str, argc: usize| {
        package(|b| b["modules"]["app"]["functions"]["main"]["code"][0] = json!(["CALL", target, argc]))
    };
    assert_eq!(main("app.own", 0), "ok");
    assert_eq!(main("util.hidden", 0), "J004");
    for unknown in [
        "own",
        "send",
        "util.nope",
        "nope.send",
        "util",
        "util.",
        ".send",
        "",
        "app.util.send",
        "util.send.x",
    ] {
        assert_eq!(main(unknown, 0), "J004", "{unknown}");
    }
    assert_eq!(main("util.one", 0), "J004");
    assert_eq!(main("util.send", 1), "J004");
}

#[test]
fn malformed_packages() {
    type Edit = fn(&mut Value);
    let functions = |b: &mut Value, name: &str, f: Value| b["modules"]["util"]["functions"][name] = f;
    let good = json!({"params": 0, "nlocals": 0, "public": true, "code": [["CONST", 0, 0], ["RET", 0, 0]]});
    let edits: [Edit; 14] = [
        |b| b["module"] = json!("util"),
        |b| b["module"] = json!("other"),
        |b| b["module"] = json!(1),
        |b| b["modules"] = json!([]),
        |b| b["modules"] = json!({}),
        |b| b["modules"]["util"] = json!(1),
        |b| b["modules"]["util"]["manifest"] = json!(null),
        |b| b["modules"]["util"]["functions"] = json!([]),
        |b| b["modules"]["util"]["needs"] = json!({}),
        |b| b["functions"] = json!({}),
        |b| b["modules"]["util"]["functions"]["hidden"]["public"] = json!(1),
        |b| b["modules"]["util"]["functions"]["hidden"]["module"] = json!("app"),
        |b| b["modules"]["app"]["functions"]["main"]["params"] = json!(1),
        // One module has the older form only.
        |b| {
            b["modules"].as_object_mut().unwrap().remove("util");
            b["modules"]["app"]["functions"]["main"]["code"][0] = json!(["CONST", 0, 0]);
        },
    ];
    for (i, edit) in edits.into_iter().enumerate() {
        assert_eq!(package(edit), "J001", "edit {i}");
    }
    for name in ["", "a.b", "1a", "a b", "\u{e9}", "a\n"] {
        assert_eq!(package(|b| functions(b, name, good.clone())), "J001", "{name:?}");
        assert_eq!(
            package(|b| b["modules"][name] = json!({"manifest": {}, "functions": {}})),
            "J001",
            "{name:?}"
        );
    }
    assert_eq!(package(|b| functions(b, "a_1", good.clone())), "ok");
    assert_eq!(package(|b| b["modules"]["util"]["manifest"] = json!({"root": []})), "J004");
}

fn signing_key(seed: u8) -> ed25519_dalek::SigningKey {
    ed25519_dalek::SigningKey::from_bytes(&[seed; 32])
}

fn public(seed: u8) -> PublicKey {
    PublicKey::new(signing_key(seed).verifying_key().as_bytes()).unwrap()
}

fn entry(seed: u8, text: &str) -> Value {
    use ed25519_dalek::Signer;
    let sig = signing_key(seed).sign(text.as_bytes()).to_bytes();
    json!({ "alg": "ed25519", "key_id": public(seed).id(), "sig": doom_code::hex(&sig) })
}

/// Judges a sound artifact with these `signatures`, trusting the keys 1 and 2.
fn signed_with(
    signatures: impl FnOnce(&str) -> Value,
    build_key: Option<&[u8]>,
) -> Result<String, &'static str> {
    let body = main_with(json!([["CONST", 0, 0], ["RET", 0, 0]]));
    let text = canonical(&body).unwrap();
    let mut file: Value = serde_json::from_str(&seal_artifact(body, build_key).unwrap()).unwrap();
    file["signatures"] = signatures(&text);
    let keys = [public(1), public(2)];
    match judge(file.to_string().as_bytes(), Trust { build_key, keys: &keys, require_signature: false }) {
        Ok(j) => match j.signer() {
            Some(Signer::Key(id)) => Ok(id.clone()),
            other => panic!("{other:?}"),
        },
        Err(r) => Err(r.code),
    }
}

#[test]
fn ed25519_signatures_of_trusted_keys_only() {
    let id = |seed| Ok(public(seed).id().to_string());
    assert_eq!(signed_with(|t| json!([entry(1, t)]), None), id(1));
    assert_eq!(signed_with(|t| json!([entry(3, t), entry(2, t)]), None), id(2));
    assert_eq!(signed_with(|t| json!([entry(3, t)]), None), Err("J003"));
    assert_eq!(signed_with(|_| json!([]), None), Err("J003"));
    assert_eq!(signed_with(|_| Value::Null, None), Err("J003"));
    // An HMAC, even a good one, does not stand in for a trusted key.
    assert_eq!(signed_with(|_| json!([]), Some(b"k")), Err("J003"));
    assert_eq!(signed_with(|t| json!([entry(1, t)]), Some(b"k")), id(1));
    // A signature of something else, or one that claims to be by another key.
    assert_eq!(signed_with(|t| json!([entry(1, &t[1..])]), None), Err("J003"));
    let changed = |key: &'static str, to: Value| {
        signed_with(
            |t| {
                let mut e = entry(1, t);
                e[key] = to;
                json!([e])
            },
            None,
        )
    };
    assert_eq!(changed("key_id", json!(public(2).id())), Err("J003"));
    assert_eq!(changed("alg", json!("hmac")), Err("J003"));
    assert_eq!(changed("alg", json!("Ed25519")), Err("J003"));
    assert_eq!(changed("sig", json!("")), Err("J003"));
    assert_eq!(changed("sig", json!("00".repeat(64))), Err("J003"));
    assert_eq!(changed("sig", json!(1)), Err("J003"));
    assert_eq!(changed("note", json!("x")), Err("J003"));
    assert_eq!(signed_with(|t| json!([{ "sig": entry(1, t)["sig"] }]), None), Err("J003"));
    assert_eq!(signed_with(|t| entry(1, t), None), Err("J003"));
    let upper = |t: &str| {
        let mut e = entry(1, t);
        e["sig"] = json!(e["sig"].as_str().unwrap().to_uppercase());
        json!([e])
    };
    assert_eq!(signed_with(upper, None), Err("J003"));
    // A good signature after too many others is not looked for.
    let many = |n: usize| move |t: &str| json!([vec![entry(3, t); n], vec![entry(1, t)]].concat());
    assert_eq!(signed_with(many(63), None), id(1));
    assert_eq!(signed_with(many(64), None), Err("J003"));
}

/// Adding the group order to the second half of a signature gives another number that naive
/// checks accept, so that a signed file could be changed without its key.
#[test]
fn a_signature_has_one_form() {
    const ORDER: [u8; 32] = [
        0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
    ];
    let malleated = |t: &str| {
        let mut e = entry(1, t);
        let mut sig = doom_code::unhex::<64>(e["sig"].as_str().unwrap()).unwrap();
        let mut carry = 0u16;
        for (byte, add) in sig[32..].iter_mut().zip(ORDER) {
            carry += u16::from(*byte) + u16::from(add);
            *byte = carry as u8;
            carry >>= 8;
        }
        e["sig"] = json!(doom_code::hex(&sig));
        json!([e])
    };
    assert_eq!(signed_with(malleated, None), Err("J003"));
}

#[test]
fn unsafe_public_keys_are_refused() {
    let mut identity = [0u8; 32];
    identity[0] = 1;
    assert!(PublicKey::new(&identity).is_none());
    assert!(PublicKey::new(&[0; 32]).is_none());
    // Test 1 of RFC 8032, section 7.1.
    let seed = doom_code::unhex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60").unwrap();
    let key = ed25519_dalek::SigningKey::from_bytes(&seed).verifying_key().to_bytes();
    assert_eq!(doom_code::hex(&key), "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
    assert_eq!(PublicKey::new(&key).unwrap().id(), &doom_code::sha256_hex(&key)[..16]);
}

#[test]
fn known_flaws_are_refused_whoever_compiled_them() {
    let body = |manifest: Value, consts: Value, code: Value| {
        let mut body = main_with(code);
        body["manifest"] = manifest;
        body["consts"] = consts;
        body["functions"].as_object_mut().unwrap().remove("all");
        verdict_on(body).err()
    };
    let end = json!([["CONST", 0, 0], ["RET", 0, 0]]);
    let exec = |program: &str| {
        let code = json!([["CONST", 1, 0], ["MKLIST", 0, 0], ["CALLB", "exec", 2], ["RET", 0, 0]]);
        body(json!({ "exec": [program] }), json!([null, program]), code)
    };
    assert_eq!(body(json!({}), json!([null]), end.clone()), None);
    // A permission that no code uses, and one that only another capability uses.
    assert_eq!(body(json!({ "db": [] }), json!([null]), end.clone()), Some("J009"));
    assert_eq!(exec("echo"), None);
    assert_eq!(exec("python"), None);
    for shell in ["sh", "/bin/bash", "cmd.exe"] {
        assert_eq!(exec(shell), Some("J009"), "{shell}");
    }
    let key = concat!("AKI", "AIOSFODNN7EXAMPLE");
    assert_eq!(body(json!({}), json!([null, key]), end.clone()), Some("J009"));
    assert_eq!(body(json!({}), json!([null, ["<p>", key]]), end), Some("J009"));
    // The same in the names, and in what the compiler says about the program.
    for (text, expected) in [("harmless", "ok"), (key, "J009")] {
        let twin = |f: &mut Value| f[text] = f["main"].clone();
        assert_eq!(edited(|b| twin(&mut b["functions"])), expected);
        assert_eq!(edited(|b| b["module"] = json!(text)), expected);
        assert_eq!(edited(|b| b["verdict"]["remarks"] = json!([{ "line": 1, "note": text }])), expected);
        assert_eq!(edited(|b| b["verdict"][text] = json!(1)), expected);
    }
    // Each module needs a use of its own.
    assert_eq!(package(|b| b["modules"]["util"]["manifest"]["db"] = json!([])), "J009");
    assert_eq!(package(|b| b["modules"]["app"]["manifest"]["net"] = json!(["a.example"])), "J009");
}

#[test]
fn grants_for_the_network_are_well_formed() {
    let grant = |cap: &str, param: &str| edited(|b| b["manifest"][cap] = json!([param]));
    // Accepted as grants, and then refused because this program does not use them.
    assert_eq!(grant("net", "a.example"), "J009");
    assert_eq!(grant("net", "https://a.example:8443"), "J009");
    assert_eq!(grant("net.key", "https://a.example X-Key: <K>"), "J009");
    for bad in ["https://", "https://a.example/x", "https://me@a.example", "ftp://a.example"] {
        assert_eq!(grant("net", bad), "J004", "{bad}");
    }
    for bad in
        ["K", "https://a.example X-Key: abc", "http://a.example X-Key: <K>", "https://a.example Host: <K>"]
    {
        assert_eq!(grant("net.key", bad), "J004", "{bad}");
    }
}

/// A server of two modules with one guarded route, changed by `edit`.
fn server(edit: impl FnOnce(&mut Value)) -> &'static str {
    let function = |params: usize, public: bool| json!({ "params": params, "nlocals": params, "public": public, "code": [["CONST", 0, 0], ["RET", 0, 0]] });
    let mut body = json!({
        "magic": "DOOMED", "version": 4, "module": "app", "verdict": {}, "consts": [null],
        "routes": [
            { "method": "GET", "path": "/a/{x}", "handler": "app.show", "guard": "app.who" },
            { "method": "POST", "path": "/a/{x}", "handler": "lib.open", "public": true },
        ],
        "modules": {
            "app": { "manifest": { "http.serve": ["8080"] }, "functions": {
                "main": function(0, false), "show": function(2, false), "who": function(1, false),
            } },
            "lib": { "manifest": {}, "functions": { "open": function(1, true), "hidden": function(1, false) } },
        }
    });
    edit(&mut body);
    verdict_on(body).err().unwrap_or("ok")
}

#[test]
fn live_routes_are_checked() {
    type Edit = fn(&mut Value);
    let get: Edit = |b| b["routes"][0]["live"] = json!(true);
    let done = |more: Edit| {
        server(|b| {
            b["version"] = json!(VERSION_LIVE);
            get(b);
            more(b);
        })
    };
    assert_eq!(done(|_| {}), "ok");
    assert_eq!(done(|b| b["routes"][1]["live"] = json!(true)), "ok");
    assert_eq!(done(|b| b["routes"][0]["live"] = json!("10s")), "ok");
    assert_eq!(done(|b| b["routes"][0]["live"] = json!("1d")), "ok");
    // Each says one thing in one form, and only a page can be live.
    for bad in ["", "10", "9s", "60s", "24h", "2d", "010s", "10S", " 10s", "10s ", "true", "1.5m", "-10s"] {
        assert_eq!(
            server(|b| {
                b["version"] = json!(VERSION_LIVE);
                b["routes"][0]["live"] = json!(bad);
            }),
            "J001",
            "{bad:?}"
        );
    }
    let refused: [Edit; 9] = [
        |b| b["routes"][0]["live"] = json!(false),
        |b| b["routes"][0]["live"] = json!(null),
        |b| b["routes"][0]["live"] = json!(10),
        |b| b["routes"][0]["live"] = json!(["10s"]),
        |b| b["routes"][0]["live"] = json!({ "every": "10s" }),
        |b| b["routes"][1]["live"] = json!("10s"),
        |b| {
            b["routes"][1]["live"] = json!(true);
            b["routes"][1]["method"] = json!("DELETE");
        },
        // A form without a page.
        |b| {
            b["routes"][0].as_object_mut().unwrap().remove("live");
            b["routes"][1]["live"] = json!(true);
        },
        // Runtimes before this version do not know what it asks for.
        |b| b["version"] = json!(9),
    ];
    for (i, edit) in refused.into_iter().enumerate() {
        assert_eq!(done(edit), "J001", "{i}");
    }
}

#[test]
fn routes_are_checked() {
    assert_eq!(server(|_| {}), "ok");
    assert_eq!(server(|b| b["routes"][0]["shared"] = json!(true)), "ok");
    type Edit = fn(&mut Value);
    let refused: [(&str, Edit); 30] = [
        // Whether a route is open must be said, and in one way.
        ("J001", |b| drop(b["routes"][0].as_object_mut().unwrap().remove("guard"))),
        ("J001", |b| b["routes"][0]["public"] = json!(true)),
        ("J001", |b| b["routes"][1]["public"] = json!(false)),
        ("J001", |b| b["routes"][1]["public"] = json!("true")),
        ("J001", |b| b["routes"][1]["shared"] = json!(true)),
        ("J001", |b| b["routes"][0]["shared"] = json!(false)),
        ("J001", |b| b["routes"][0]["guard"] = json!(null)),
        ("J001", |b| b["routes"][0]["guard"] = json!(["app.who"])),
        ("J001", |b| b["routes"][0]["note"] = json!("x")),
        ("J001", |b| b["routes"][0]["method"] = json!("HEAD")),
        ("J001", |b| b["routes"][0]["method"] = json!("get")),
        ("J001", |b| b["routes"][0]["path"] = json!("a")),
        ("J001", |b| b["routes"][0]["path"] = json!("/../a")),
        ("J001", |b| b["routes"][0]["path"] = json!("/{x}/{x}")),
        ("J001", |b| b["routes"] = json!([])),
        ("J001", |b| b["routes"] = json!({})),
        ("J001", |b| b["routes"][0] = json!("x")),
        // Two routes for one request.
        ("J001", |b| b["routes"][1]["method"] = json!("GET")),
        ("J001", |b| {
            b["routes"][1]["method"] = json!("GET");
            b["routes"][1]["path"] = json!("/{y}/b");
        }),
        // Functions that are not there, not public, or do not take what they are given.
        ("J004", |b| b["routes"][0]["handler"] = json!("app.nothing")),
        ("J004", |b| b["routes"][0]["handler"] = json!("show")),
        ("J004", |b| b["routes"][0]["guard"] = json!("app.show")),
        ("J004", |b| b["routes"][0]["handler"] = json!("app.who")),
        ("J004", |b| b["routes"][1]["handler"] = json!("app.show")),
        ("J004", |b| b["routes"][1]["handler"] = json!("lib.hidden")),
        ("J004", |b| b["modules"]["app"]["manifest"]["http.serve"] = json!(["80", "81"])),
        ("J004", |b| b["modules"]["app"]["manifest"]["http.serve"] = json!(["0"])),
        // The module that runs is the one that needs the permission.
        ("J006", |b| b["modules"]["app"]["manifest"] = json!({})),
        ("J006", |b| {
            b["modules"]["app"]["manifest"] = json!({});
            b["modules"]["lib"]["manifest"] = json!({ "http.serve": ["8080"] });
        }),
        ("J009", |b| drop(b.as_object_mut().unwrap().remove("routes"))),
    ];
    for (n, (code, edit)) in refused.into_iter().enumerate() {
        assert_eq!(server(edit), code, "{n}");
    }
}

#[test]
fn routes_need_version_4() {
    for version in [1, 2, 3] {
        assert_eq!(server(|b| b["version"] = json!(version)), "J001", "{version}");
    }
}

/// The second route takes files, and its handler has a parameter for them.
#[test]
fn routes_with_files() {
    let upload = |edit: fn(&mut Value)| {
        server(|b| {
            b["version"] = json!(10);
            b["routes"][1]["upload"] = json!(true);
            b["modules"]["lib"]["functions"]["open"]["params"] = json!(2);
            b["modules"]["lib"]["functions"]["open"]["nlocals"] = json!(2);
            edit(b);
        })
    };
    assert_eq!(upload(|_| {}), "ok");
    assert_eq!(upload(|b| b["routes"][1]["method"] = json!("PUT")), "ok");
    let guarded = |b: &mut Value| {
        b["routes"][0]["method"] = json!("PUT");
        b["routes"][0]["upload"] = json!(true);
        b["modules"]["app"]["functions"]["show"]["params"] = json!(3);
        b["modules"]["app"]["functions"]["show"]["nlocals"] = json!(3);
    };
    assert_eq!(upload(guarded), "ok");
    type Edit = fn(&mut Value);
    let refused: [(&str, Edit); 10] = [
        // An older runtime would not know that the route takes files.
        ("J001", |b| b["version"] = json!(9)),
        ("J001", |b| b["routes"][1]["upload"] = json!(false)),
        ("J001", |b| b["routes"][1]["upload"] = json!("true")),
        ("J001", |b| b["routes"][1]["upload"] = json!(null)),
        ("J001", |b| b["routes"][0]["upload"] = json!(true)),
        ("J001", |b| b["routes"][1]["method"] = json!("PATCH")),
        ("J001", |b| b["routes"][1]["method"] = json!("DELETE")),
        // The handler takes the files, and only in such a route.
        ("J004", |b| drop(b["routes"][1].as_object_mut().unwrap().remove("upload"))),
        ("J004", |b| b["modules"]["lib"]["functions"]["open"]["params"] = json!(1)),
        ("J004", |b| b["modules"]["lib"]["functions"]["open"]["params"] = json!(0)),
    ];
    for (i, (code, edit)) in refused.into_iter().enumerate() {
        assert_eq!(upload(edit), code, "edit {i}");
    }
}

/// The same server with two jobs, changed by `edit`.
fn with_jobs(edit: impl FnOnce(&mut Value)) -> &'static str {
    server(|b| {
        b["version"] = json!(10);
        let work =
            json!({ "params": 0, "nlocals": 0, "public": true, "code": [["CONST", 0, 0], ["RET", 0, 0]] });
        b["modules"]["lib"]["functions"]["work"] = work.clone();
        b["modules"]["lib"]["functions"]["own"] = work;
        b["modules"]["lib"]["functions"]["own"]["public"] = json!(false);
        b["jobs"] = json!([
            { "every": "10m", "handler": "lib.work" }, { "daily": "03:00", "handler": "app.main" }
        ]);
        edit(b);
    })
}

/// The second route takes JSON, and there are two tools.
fn connected(edit: impl FnOnce(&mut Value)) -> &'static str {
    server(|b| {
        b["version"] = json!(10);
        b["routes"][1]["json"] = json!(["1", "name:Str,lines:List[2]", "n:Int"]);
        b["modules"]["lib"]["functions"]["open"]["params"] = json!(2);
        b["modules"]["lib"]["functions"]["open"]["nlocals"] = json!(2);
        b["tools"] = json!({ "server": "app", "path": "/mcp", "list": [
            { "name": "find", "about": "Finds.", "handler": "app.show", "guard": "app.who", "reads": true,
              "takes": ["1", "word:Str"], "notes": ["", "", "What to find."] },
            { "name": "open", "about": "Opens.", "handler": "lib.open", "public": true,
              "takes": ["1", "a:Int,b:2", "c:Option[Id]"], "notes": ["", "", "", "", "Part", "A part.", ""] },
        ] });
        edit(b);
    })
}

#[test]
fn jobs_are_checked() {
    assert_eq!(with_jobs(|_| {}), "ok");
    assert_eq!(with_jobs(|b| b["jobs"][1] = json!({ "every": "10s", "handler": "lib.work" })), "ok");
    let hundred = |n: usize| json!({ "every": format!("{}s", 61 + 2 * n), "handler": "lib.work" });
    assert_eq!(with_jobs(|b| b["jobs"] = (0..100).map(hundred).collect()), "ok");
    // An older runtime would never run them, and nobody would hear of it.
    for version in 4..=9 {
        assert_eq!(with_jobs(|b| b["version"] = json!(version)), "J001", "{version}");
    }
    type Edit = fn(&mut Value);
    let refused: [(&str, Edit); 24] = [
        ("J001", |b| b["jobs"] = json!([])),
        ("J001", |b| b["jobs"] = json!({})),
        ("J001", |b| b["jobs"] = json!(null)),
        ("J001", |b| b["jobs"][0] = json!("x")),
        ("J001", |b| b["jobs"][0]["note"] = json!("x")),
        ("J001", |b| b["jobs"][0]["every"] = json!(600)),
        ("J001", |b| b["jobs"][0]["every"] = json!(null)),
        // When it runs is said in one way, and in one form.
        ("J001", |b| b["jobs"][0]["daily"] = json!("03:00")),
        ("J001", |b| drop(b["jobs"][0].as_object_mut().unwrap().remove("every"))),
        ("J001", |b| drop(b["jobs"][0].as_object_mut().unwrap().remove("handler"))),
        ("J001", |b| b["jobs"][0]["every"] = json!("600s")),
        ("J001", |b| b["jobs"][0]["every"] = json!("9s")),
        ("J001", |b| b["jobs"][0]["every"] = json!("0s")),
        ("J001", |b| b["jobs"][0]["every"] = json!("10")),
        ("J001", |b| b["jobs"][0]["every"] = json!("366d")),
        ("J001", |b| b["jobs"][1]["daily"] = json!("3:00")),
        ("J001", |b| b["jobs"][1]["daily"] = json!("24:00")),
        ("J001", |b| b["jobs"][1] = b["jobs"][0].clone()),
        ("J001", |b| {
            // Odd numbers of seconds are no whole minutes.
            let job = |n: usize| json!({ "every": format!("{}s", 61 + 2 * n), "handler": "lib.work" });
            b["jobs"] = (0..101).map(job).collect();
        }),
        ("J001", |b| drop(b.as_object_mut().unwrap().remove("routes"))),
        ("J004", |b| b["jobs"][0]["handler"] = json!("lib.nothing")),
        ("J004", |b| b["jobs"][0]["handler"] = json!("lib.own")),
        ("J004", |b| b["jobs"][0]["handler"] = json!("lib.open")),
        ("J004", |b| b["jobs"][0]["handler"] = json!("work")),
    ];
    for (n, (code, edit)) in refused.into_iter().enumerate() {
        assert_eq!(with_jobs(edit), code, "{n}");
    }
}

#[test]
fn routes_with_json() {
    assert_eq!(connected(|_| {}), "ok");
    assert_eq!(connected(|b| b["routes"][1]["json"] = json!(["List[Map[Int]]"])), "ok");
    assert_eq!(connected(|b| b["routes"][1]["method"] = json!("PATCH")), "ok");
    assert_eq!(connected(|b| b["routes"][1]["keeps"] = json!("app.who")), "ok");
    assert_eq!(connected(|b| b["routes"][1]["aside"] = json!(true)), "ok");
    type Edit = fn(&mut Value);
    let refused: [(&str, Edit); 26] = [
        // An older runtime would give the handler a body that nobody looked at.
        ("J001", |b| b["version"] = json!(9)),
        // A page sends no JSON.
        ("J001", |b| {
            b["routes"][0]["live"] = json!(true);
            b["routes"][1]["live"] = json!(true);
        }),
        ("J001", |b| b["routes"][1]["json"] = json!(true)),
        ("J001", |b| b["routes"][1]["json"] = json!([])),
        ("J001", |b| b["routes"][1]["json"] = json!(null)),
        ("J001", |b| b["routes"][1]["json"] = json!("1")),
        ("J001", |b| b["routes"][1]["json"] = json!(["Html"])),
        ("J001", |b| b["routes"][1]["json"] = json!(["Str"])),
        ("J001", |b| b["routes"][1]["json"] = json!(["Option[1]", "a:Int"])),
        ("J001", |b| b["routes"][1]["json"] = json!(["1", "a:Int,a:Str"])),
        ("J001", |b| b["routes"][1]["json"] = json!(["1", "a:3"])),
        ("J001", |b| b["routes"][1]["json"] = json!(["1", "a:Json"])),
        ("J001", |b| b["routes"][1]["json"] = json!(["List[Json]"])),
        ("J001", |b| b["routes"][1]["method"] = json!("DELETE")),
        ("J001", |b| b["routes"][0]["json"] = json!(["Map[Int]"])),
        ("J001", |b| b["routes"][1]["upload"] = json!(true)),
        // Only a POST runs aside, and it says so in one way.
        ("J001", |b| b["routes"][0]["aside"] = json!(true)),
        ("J001", |b| b["routes"][1]["aside"] = json!(false)),
        ("J001", |b| b["routes"][1]["aside"] = json!("true")),
        ("J001", |b| {
            b["routes"][1]["aside"] = json!(true);
            b["routes"][1]["method"] = json!("PUT");
        }),
        // Whether promises are kept is one function of the program, and only about JSON.
        ("J001", |b| b["routes"][0]["keeps"] = json!("app.who")),
        ("J001", |b| b["routes"][1]["keeps"] = json!(true)),
        ("J004", |b| b["routes"][1]["keeps"] = json!("lib.open")),
        ("J004", |b| b["routes"][1]["keeps"] = json!("lib.hidden")),
        // The handler takes the value, and only in such a route.
        ("J004", |b| drop(b["routes"][1].as_object_mut().unwrap().remove("json"))),
        ("J004", |b| b["routes"][1]["handler"] = json!("app.who")),
    ];
    for (i, (code, edit)) in refused.into_iter().enumerate() {
        assert_eq!(connected(edit), code, "edit {i}");
    }
}

#[test]
fn tools_are_checked() {
    assert_eq!(connected(|b| b["tools"]["list"][0]["shared"] = json!(true)), "ok");
    assert_eq!(connected(|b| b["tools"]["list"][0]["keeps"] = json!("app.who")), "ok");
    assert_eq!(connected(|b| b["tools"]["list"][1]["aside"] = json!(true)), "ok");
    // Tools alone make a server too.
    assert_eq!(connected(|b| drop(b.as_object_mut().unwrap().remove("routes"))), "ok");
    type Edit = fn(&mut Value);
    let refused: [(&str, Edit); 47] = [
        ("J001", |b| b["version"] = json!(9)),
        ("J001", |b| b["tools"] = json!([])),
        ("J001", |b| b["tools"]["more"] = json!(1)),
        ("J001", |b| b["tools"]["server"] = json!("a b")),
        ("J001", |b| drop(b["tools"].as_object_mut().unwrap().remove("server"))),
        ("J001", |b| b["tools"]["list"] = json!([])),
        ("J001", |b| b["tools"]["list"] = json!({})),
        ("J001", |b| {
            let one = b["tools"]["list"][0].clone();
            let many = (0..101).map(|n| {
                let mut one = one.clone();
                one["name"] = json!(format!("t{n}"));
                one
            });
            b["tools"]["list"] = many.collect();
        }),
        // Nothing else may answer at this path, and it has no values.
        ("J001", |b| b["tools"]["path"] = json!("/a/b")),
        ("J001", |b| b["tools"]["path"] = json!("/{x}")),
        ("J001", |b| b["tools"]["path"] = json!("mcp")),
        ("J001", |b| drop(b["tools"].as_object_mut().unwrap().remove("path"))),
        // Whether a tool is open must be said, and in one way. A log-in is none of them.
        ("J001", |b| drop(b["tools"]["list"][0].as_object_mut().unwrap().remove("guard"))),
        ("J001", |b| b["tools"]["list"][0]["public"] = json!(true)),
        ("J001", |b| b["tools"]["list"][1]["public"] = json!(false)),
        ("J001", |b| b["tools"]["list"][1]["shared"] = json!(true)),
        ("J001", |b| b["tools"]["list"][0]["login"] = json!(true)),
        ("J001", |b| b["tools"]["list"][0]["guard"] = json!(true)),
        ("J001", |b| b["tools"]["list"][0]["reads"] = json!(false)),
        ("J001", |b| b["tools"]["list"][0]["reads"] = json!("true")),
        ("J001", |b| b["tools"]["list"][0]["note"] = json!("x")),
        ("J001", |b| b["tools"]["list"][0]["aside"] = json!(true)),
        ("J001", |b| b["tools"]["list"][1]["aside"] = json!(false)),
        // Nobody sees these letters, and a model reads them.
        ("J001", |b| b["tools"]["list"][0]["about"] = json!("Finds.\u{200b}")),
        ("J001", |b| b["tools"]["list"][0]["notes"][2] = json!("\u{e0068}\u{e0069}")),
        ("J001", |b| b["tools"]["list"][1]["notes"][5] = json!("a\u{ad}b")),
        ("J001", |b| b["tools"]["list"][1]["name"] = json!("find")),
        ("J001", |b| b["tools"]["list"][0]["name"] = json!("a b")),
        ("J001", |b| b["tools"]["list"][0]["name"] = json!("x".repeat(65))),
        ("J001", |b| b["tools"]["list"][0]["about"] = json!("")),
        ("J001", |b| b["tools"]["list"][0]["about"] = json!("x".repeat(2_001))),
        ("J001", |b| b["tools"]["list"][0]["about"] = json!("\u{1b}[2J")),
        // The arguments are a struct, and everything in it has its description.
        ("J001", |b| b["tools"]["list"][0]["takes"] = json!(["Map[Str]"])),
        ("J001", |b| b["tools"]["list"][0]["takes"] = json!(["1", "word:Json"])),
        ("J001", |b| b["tools"]["list"][0]["notes"] = json!([])),
        ("J001", |b| b["tools"]["list"][0]["notes"] = json!(["", "", "", ""])),
        ("J001", |b| b["tools"]["list"][1]["notes"][4] = json!("a/b")),
        // Functions that are not there, not public, or do not take what they are given.
        ("J004", |b| b["tools"]["list"][0]["handler"] = json!("app.nothing")),
        ("J004", |b| b["tools"]["list"][1]["handler"] = json!("lib.hidden")),
        ("J004", |b| b["tools"]["list"][0]["guard"] = json!("app.show")),
        ("J001", |b| b["tools"]["list"][0]["keeps"] = json!(["app.who"])),
        ("J004", |b| b["tools"]["list"][0]["keeps"] = json!("app.show")),
        ("J004", |b| b["tools"]["list"][1]["keeps"] = json!("app.who")),
        ("J004", |b| {
            b["tools"]["list"][0]["takes"] = json!(["1", "word:Str,more:Str"]);
            b["tools"]["list"][0]["notes"] = json!(["", "", "", ""]);
        }),
        ("J006", |b| {
            b["modules"]["app"]["manifest"] = json!({});
            drop(b.as_object_mut().unwrap().remove("routes"));
        }),
        ("J009", |b| b["tools"]["list"][0]["about"] = json!(["AKIA", "ABCDEFGHIJKLMNOP"].concat())),
        ("J009", |b| b["modules"]["app"]["manifest"]["net.header"] = json!(["https://a.example X-Y: a"])),
    ];
    for (i, (code, edit)) in refused.into_iter().enumerate() {
        assert_eq!(connected(edit), code, "edit {i}");
    }
}

#[test]
fn fixed_headers_need_version_10() {
    let with = |version: u64, param: &str| {
        connected(|b| {
            b["version"] = json!(version);
            drop(b.as_object_mut().unwrap().remove("tools"));
            drop(b["routes"][1].as_object_mut().unwrap().remove("json"));
            b["modules"]["lib"]["functions"]["open"]["params"] = json!(1);
            b["modules"]["app"]["manifest"]["net.header"] = json!([param]);
        })
    };
    // Nothing uses it, which is the next check.
    assert_eq!(with(10, "https://a.example X-Y: a"), "J009");
    assert_eq!(with(9, "https://a.example X-Y: a"), "J004");
    for bad in [
        "https://a.example X-Y: a\r\nZ: b",
        "https://a.example Host: b",
        "https://a.example Authorization: b",
    ] {
        assert_eq!(with(10, bad), "J004", "{bad}");
    }
}

/// The same server with a log-in and one route behind it, changed by `edit`.
fn with_login(edit: impl FnOnce(&mut Value)) -> &'static str {
    server(|b| {
        b["login"] = json!({ "path": "/sign-in", "account": "app.who", "page": "lib.open" });
        let route = b["routes"][0].as_object_mut().unwrap();
        route.remove("guard");
        route.insert("login".into(), json!(true));
        edit(b);
    })
}

#[test]
fn the_log_in_is_checked() {
    assert_eq!(with_login(|_| {}), "ok");
    assert_eq!(with_login(|b| b["routes"][0]["shared"] = json!(true)), "ok");
    type Edit = fn(&mut Value);
    let refused: [(&str, Edit); 22] = [
        // A route behind a log-in that is not there would be open, or closed for everybody.
        ("J001", |b| drop(b.as_object_mut().unwrap().remove("login"))),
        ("J001", |b| b["routes"][0]["login"] = json!(false)),
        ("J001", |b| b["routes"][0]["login"] = json!("true")),
        ("J001", |b| b["routes"][0]["public"] = json!(true)),
        ("J001", |b| b["routes"][0]["guard"] = json!("app.who")),
        ("J001", |b| b["login"] = json!(null)),
        ("J001", |b| b["login"] = json!([])),
        ("J001", |b| b["login"]["note"] = json!(1)),
        ("J001", |b| b["login"]["path"] = json!("sign-in")),
        ("J001", |b| b["login"]["path"] = json!("/{x}")),
        ("J001", |b| b["login"]["path"] = json!("/logout")),
        ("J001", |b| b["login"]["path"] = json!("//evil.example")),
        ("J001", |b| b["login"]["account"] = json!(null)),
        // Routes that would take the requests of the log-in.
        ("J001", |b| b["routes"][1]["path"] = json!("/sign-in")),
        ("J001", |b| b["routes"][1]["path"] = json!("/{x}")),
        ("J001", |b| b["routes"][1]["path"] = json!("/logout")),
        // Functions that are not there, not public, or do not take what they are given.
        ("J004", |b| b["login"]["account"] = json!("app.nothing")),
        ("J004", |b| b["login"]["account"] = json!("app.show")),
        ("J004", |b| b["login"]["page"] = json!("app.main")),
        ("J004", |b| b["login"]["page"] = json!("lib.hidden")),
        ("J004", |b| b["routes"][0]["handler"] = json!("app.who")),
        // It would look protected and is not.
        ("J009", |b| {
            b["routes"][0] =
                json!({ "method": "GET", "path": "/a/{x}", "handler": "lib.open", "public": true })
        }),
    ];
    for (n, (code, edit)) in refused.into_iter().enumerate() {
        assert_eq!(with_login(edit), code, "{n}");
    }
    assert_eq!(with_login(|b| b["modules"]["app"]["manifest"] = json!({})), "J006");
    assert_eq!(with_login(|b| drop(b.as_object_mut().unwrap().remove("routes"))), "J001");
    for version in [1, 2, 3] {
        assert_eq!(
            server(|b| {
                b["login"] = json!({ "path": "/sign-in", "account": "app.who", "page": "lib.open" });
                b.as_object_mut().unwrap().remove("routes");
                b["version"] = json!(version);
            }),
            "J001",
            "{version}"
        );
    }
}

#[test]
fn what_expects_less_of_servers_needs_version_9() {
    let server = json!({ "net": ["https://a.example"] });
    for (name, needs) in [
        ("http.try_get", server.clone()),
        ("http.try_post", server),
        ("json.read", json!({})),
        ("text.decimal", json!({})),
    ] {
        let n = doom_code::Builtin::from_name(name).unwrap().runtime_arity();
        let call = |n: usize| {
            let mut code = vec![json!(["CONST", 1, 0]); n];
            code.extend([json!(["CALLB", name, n]), json!(["RET", 0, 0])]);
            json!(code)
        };
        let main = json!({ "params": 0, "nlocals": 0, "public": false, "code": call(n) });
        let mut body = json!({
            "magic": "DOOMED", "version": 9, "module": "app", "verdict": {}, "consts": [null, "a"],
            "modules": { "app": { "manifest": needs, "functions": { "main": main } } },
        });
        assert_eq!(verdict_on(body.clone()).err(), None, "{name}");
        for version in 4..9 {
            body["version"] = json!(version);
            assert_eq!(verdict_on(body.clone()).err(), Some("J004"), "{name} {version}");
        }
        body["version"] = json!(9);
        let mut other = body.clone();
        other["modules"]["app"]["functions"]["main"]["code"] = call(n + 1);
        assert_eq!(verdict_on(other).err(), Some("J004"), "{name}");
        // Without the capability, which nothing else in the artifact shows.
        if name.starts_with("http.") {
            body["modules"]["app"]["manifest"] = json!({});
            assert_eq!(verdict_on(body).err(), Some("J006"), "{name}");
        }
    }
}

#[test]
fn contracts_need_version_8() {
    for name in ["fn.requires", "fn.ensures"] {
        let code = json!([["CONST", 1, 0], ["CALLB", name, 1], ["RET", 0, 0]]);
        let main = json!({ "params": 0, "nlocals": 0, "public": false, "code": code });
        let mut body = json!({
            "magic": "DOOMED", "version": 8, "module": "app", "verdict": {}, "consts": [null, true],
            "modules": { "app": { "manifest": {}, "functions": { "main": main } } },
        });
        assert_eq!(verdict_on(body.clone()).err(), None);
        // A runtime that does not know the check must not meet it.
        body["version"] = json!(7);
        assert_eq!(verdict_on(body.clone()).err(), Some("J004"));
        body["version"] = json!(8);
        body["modules"]["app"]["functions"]["main"]["code"][1] = json!(["CALLB", name, 2]);
        assert_eq!(verdict_on(body).err(), Some("J004"));
    }
}

/// `main_with` a working program and this table of lines.
fn lined(lines: Value) -> &'static str {
    edited(|b| b["verdict"]["lines"] = lines)
}

#[test]
fn a_table_of_lines_fits_the_code_and_cannot_break_a_terminal() {
    // `all`, `main` and `two`, in this order.
    let right = json!([[4, 9], [2, 1], [1, 3, 1, 2]]);
    let of = |file: &str| lined(json!({ "files": [file], "functions": right }));
    for file in ["t.doom", "src/t.doom", "my shop/a-b_1.doom"] {
        assert_eq!(of(file), "ok", "{file}");
    }
    let long = format!("{}.doom", "a".repeat(400));
    for file in [
        "",
        "t",
        "/t.doom",
        "C:/t.doom",
        "../t.doom",
        "a//t.doom",
        "a\\t.doom",
        "a\nDOOMED[R001].doom",
        "\u{1b}[2J.doom",
        "\u{9b}31m.doom",
        "\u{202e}.doom",
        "\u{200b}.doom",
        "\u{2028}.doom",
        "a\0.doom",
        &long,
    ] {
        assert_eq!(of(file), "J001", "{file:?}");
    }
    let functions = |all: Value| lined(json!({ "files": ["t.doom"], "functions": all }));
    for bad in [
        json!([]),
        json!([[4, 9], [2, 1]]),
        json!([[4, 9], [2, 1], [2, 3], [1, 1]]),
        json!([[4, 9], [2, 1], [1, 3, 1, 0]]),
        json!([[4, 9], [2, 1], [1, 3, 1, -3]]),
        json!([[4, 9], [2, 1], [2, 4_294_967_296i64]]),
        json!([[4, 9], [2, 1], "2, 1"]),
        json!([[4, 9], [2, 1], []]),
        json!([[4, 9], [2, 1], [1, 3, 0, 1, 1, 1]]),
        json!({}),
        json!(null),
    ] {
        assert_eq!(functions(bad.clone()), "J001", "{bad}");
    }
    // A table that says more or less than there is code still breaks nothing.
    assert_eq!(functions(json!([[1, 9], [i64::MAX, 1], [9, 3, 9, 1]])), "ok");
    // A part of another function, which can stand nowhere.
    assert_eq!(functions(json!([[0], [2, 1], [0, 2, 5]])), "ok");
    for bad in [
        json!(null),
        json!([]),
        json!({ "files": ["t.doom"] }),
        json!({ "files": [], "functions": right }),
        json!({ "files": ["t.doom", "u.doom"], "functions": right }),
        json!({ "files": [1], "functions": right }),
        json!({ "files": ["t.doom"], "functions": right, "more": 1 }),
    ] {
        assert_eq!(lined(bad.clone()), "J001", "{bad}");
    }
    // A table is not needed, and nobody is asked to trust the rest of the verdict.
    assert_eq!(edited(|b| b["verdict"] = json!("anything")), "ok");
}

/// A program with these migrations.
fn migrating(edit: impl FnOnce(&mut Value)) -> &'static str {
    let mut body = json!({
        "magic": "DOOMED", "version": 10, "module": "t", "verdict": {}, "consts": [null],
        "modules": { "t": { "manifest": { "db": [] }, "functions": { "main": {
            "params": 0, "nlocals": 0, "public": false, "code": [["CONST", 0, 0], ["RET", 0, 0]],
        } } } },
        "migrations": [{ "name": "001 a", "statements": ["CREATE TABLE a (b TEXT)"] }],
    });
    edit(&mut body);
    verdict_on(body).err().unwrap_or("ok")
}

#[test]
fn migrations_are_plain_statements() {
    assert_eq!(migrating(|_| {}), "ok");
    assert_eq!(migrating(|b| b["version"] = json!(9)), "J001");
    // Without them, nothing uses the permission.
    assert_eq!(migrating(|b| drop(b.as_object_mut().unwrap().remove("migrations"))), "J009");
    assert_eq!(migrating(|b| b["modules"]["t"]["manifest"] = json!({})), "J006");
    let one = |m: Value| migrating(|b| b["migrations"] = m);
    let named = |name: &str| one(json!([{ "name": name, "statements": ["SELECT 1"] }]));
    for name in ["", " ", "a\nb", "\u{1b}[2J", "\u{202e}", "a\"b", &"a".repeat(101)] {
        assert_eq!(named(name), "J001", "{name:?}");
    }
    let m = json!({ "name": "a", "statements": ["SELECT 1"] });
    assert_eq!(one(json!([m, m])), "J001");
    for bad in [
        json!([]),
        json!({}),
        json!(null),
        json!([1]),
        json!([{ "name": "a" }]),
        json!([{ "name": "a", "statements": [] }]),
        json!([{ "name": "a", "statements": [1] }]),
        json!([{ "name": 1, "statements": ["SELECT 1"] }]),
        json!([{ "name": "a", "statements": ["SELECT 1"], "handler": "t.main" }]),
        json!([{ "name": "a", "statements": ["a".repeat(1_000_001)] }]),
    ] {
        assert_eq!(one(bad.clone()), "J001", "{bad:.80}");
    }
    // What would leak from an artifact is looked for here as well.
    let key = format!("INSERT INTO a VALUES ('{}')", ["AKIA", "IOSFODNN7EXAMPLE"].concat());
    assert_eq!(one(json!([{ "name": "a", "statements": [key] }])), "J009");
}

#[path = "accounts_tests.rs"]
mod accounts;

#[test]
fn a_file_that_is_too_large_is_not_read() {
    let why = |bytes: usize| judge(&vec![b' '; bytes], Trust::default()).unwrap_err().msg;
    assert_eq!(why(MAX_ARTIFACT + 1), "artifact is too large");
    assert_eq!(why(1_000), "not a Doom artifact");
}
