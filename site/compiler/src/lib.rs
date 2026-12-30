//! The checks of `doom build` for one file, in a browser. Nothing is run and nothing leaves the page.
//!
//! Text crosses the border byte by byte through two buffers, so that no code here touches raw memory: the page calls
//! `begin`, `put` for each byte of the source, `check`, and then `get` for each byte of the answer, which is JSON.

use doom_check::{Checked, Note};
use serde_json::{json, Value};
use std::cell::RefCell;

/// More than anybody writes into a page, and little enough to check at every key.
const MOST: usize = 64 * 1024;

thread_local! {
    static SOURCE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static ANSWER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn begin() {
    SOURCE.with_borrow_mut(Vec::clear);
}

#[no_mangle]
pub extern "C" fn put(byte: u32) {
    SOURCE.with_borrow_mut(|s| {
        // One more than allowed is kept, so that `check` notices.
        if s.len() <= MOST {
            s.push(byte as u8);
        }
    });
}

/// Checks the source and gives the length of the answer.
#[no_mangle]
pub extern "C" fn check() -> u32 {
    let source = SOURCE.with_borrow(|s| String::from_utf8_lossy(s).into_owned());
    let answer = if source.len() > MOST {
        refused(vec![finding(1, "B001", "this page takes programs of up to 64 KiB")])
    } else {
        checked(&source)
    };
    let bytes = answer.to_string().into_bytes();
    let len = bytes.len() as u32;
    ANSWER.set(bytes);
    len
}

#[no_mangle]
pub extern "C" fn get(at: u32) -> u32 {
    ANSWER.with_borrow(|a| a.get(at as usize).copied().unwrap_or_default().into())
}

fn finding(line: u32, code: &str, msg: &str) -> Value {
    json!({ "line": line, "code": code, "message": msg })
}

fn refused(findings: Vec<Value>) -> Value {
    json!({ "ok": false, "findings": findings })
}

fn checked(source: &str) -> Value {
    let module = match doom_syntax::parse(source) {
        Ok(module) => module,
        Err(e) => return refused(vec![finding(e.line, "B001", &e.msg)]),
    };
    let Checked { package, notes, .. } = match doom_check::check(std::slice::from_ref(&module)) {
        Ok(checked) => checked,
        Err(found) => return refused(found.iter().map(|f| finding(f.line, f.code, &f.msg)).collect()),
    };
    let program = match doom_code::generate(&package) {
        Ok(program) => program,
        Err(e) => return refused(vec![finding(1, "B003", &e)]),
    };
    let note = |n: &Note| json!({ "line": n.line, "message": n.msg });
    let needs = program.modules.iter().flat_map(|m| &m.manifest);
    let needs = needs.map(|(cap, params)| json!({ "name": cap.name(), "params": params }));
    json!({
        "ok": true,
        "hardened": notes.iter().map(note).collect::<Vec<_>>(),
        "needs": needs.collect::<Vec<_>>(),
        "instructions": program.functions.iter().map(|f| f.code.len()).sum::<usize>(),
    })
}
