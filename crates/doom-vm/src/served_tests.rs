//! `file()` written directly in bytecode (SPEC.md section 14.3).

use super::*;
use crate::machine::{machine, Machine};
use crate::serve::Answer;
use doom_code::limits;

/// Runs `code` as the body of a handler that is given nothing, and returns its answer or the code of a doom.
fn answers(dir: &Dir, consts: Value, code: Value) -> Result<Answer, &'static str> {
    with(dir, consts, code, |m, main| {
        let answer = m.call(main, Vec::new()).map_err(|d| d.code)?;
        m.reply(&answer).map_err(|d| d.code)
    })
}

fn with<T>(dir: &Dir, consts: Value, code: Value, work: impl FnOnce(&mut Machine, usize) -> T) -> T {
    let mut code = code.as_array().unwrap().clone();
    code.push(json!(["RET", 0, 0]));
    let mut all = vec![Value::Null];
    all.extend(consts.as_array().unwrap().iter().cloned());
    let main = json!({ "params": 0, "nlocals": 2, "public": false, "code": code });
    let text = json!(code).to_string();
    let manifest = |(cap, at): (&str, &str)| text.contains(at).then(|| (cap.to_string(), json!([])));
    let mut manifest: serde_json::Map<String, Value> =
        [("fs.read", "\"file\""), ("secrets", "\"secret\"")].into_iter().filter_map(manifest).collect();
    manifest.get_mut("fs.read").into_iter().for_each(|v| *v = json!(["data/"]));
    manifest.get_mut("secrets").into_iter().for_each(|v| *v = json!(["K"]));
    let body = json!({
        "magic": "DOOMED", "version": doom_code::VERSION_FILES, "module": "forged", "verdict": {}, "consts": all,
        "modules": { "forged": { "manifest": manifest, "functions": { "main": main } } },
    });
    let judged = judge(seal_artifact(body, None).unwrap().as_bytes(), Trust::default()).unwrap();
    let config = Config { root: dir.0.clone(), ..config() };
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let mut m = machine(&judged, config, &mut out, &mut log);
    m.prepare().unwrap();
    work(&mut m, judged.program().main().unwrap())
}

fn file(path: &str) -> (Value, Value) {
    (json!([path]), json!([c(1), call("file", 1)]))
}

#[test]
fn a_file_is_sent_as_it_is() {
    let dir = Dir::new("served");
    let bytes = [0, 0xff, b'\r', b'\n', 0x80, b'<'];
    fs::write(dir.0.join("data/a.png"), bytes).unwrap();
    let (consts, code) = file("data/a.png");
    let answer = answers(&dir, consts, code).unwrap();
    assert_eq!((answer.status, answer.kind, answer.attachment), (200, "image/png", false));
    assert_eq!(answer.file.unwrap().as_slice(), bytes);
    let (consts, code) = file("data/notes.txt");
    let answer = answers(&dir, consts, code).unwrap();
    let head = String::from_utf8(answer.bytes(false, false)).unwrap();
    assert!(
        head.contains("\r\nContent-Disposition: attachment; filename=\"notes.txt\"\r\nContent-Type: text/plain; charset=utf-8\r\n")
    );
    assert!(head.ends_with("\r\nContent-Length: 5\r\n\r\n"), "{head}");
}

/// The runtime repeats every check of the compiler, because nothing says a compiler was involved.
#[test]
fn a_forged_call_reaches_nothing_more() {
    let dir = Dir::new("served-forged");
    let outside = dir.0.join("outside");
    fs::create_dir_all(&outside).unwrap();
    for name in ["outside/s.png", "data/a.png", "data/a.html", "data/.b.png"] {
        fs::write(dir.0.join(name), "private").unwrap();
    }
    fs::create_dir_all(dir.0.join("data/folder.png")).unwrap();
    link_dir(&outside, &dir.0.join("data/link"));
    let status = |path: &str| {
        let (consts, code) = file(path);
        answers(&dir, consts, code).map(|a| a.status)
    };
    assert_eq!(status("data/a.png"), Ok(200));
    for missing in [
        "data/a.html",
        "data/.b.png",
        "data/none.png",
        "data/folder.png",
        "data",
        "data/con.png",
        "data/a.png ",
        "data/a.png.",
        "data/a.png/b.png",
        "data/link",
    ] {
        assert_eq!(status(missing), Ok(404), "{missing:?}");
    }
    let absolute = outside.join("s.png");
    for bad in [
        "",
        "outside/s.png",
        "data/../outside/s.png",
        "data/link/s.png",
        "data/\0.png",
        "data/a.png\0",
        "data/a.png:s.png",
        "data\\..\\outside\\s.png",
        "/etc/a.png",
        absolute.to_str().unwrap(),
    ] {
        assert_eq!(status(bad), Err("R021"), "{bad:?}");
    }
    let hidden = json!([c(1), call("secret", 1), call("file", 1)]);
    assert_eq!(answers(&dir, json!(["K"]), hidden).err(), Some("R030"));
    let part = json!([c(2), c(1), call("secret", 1), c(3), ["CONCAT", 3, 0], call("file", 1)]);
    assert_eq!(answers(&dir, json!(["K", "data/", ".png"]), part).err(), Some("R030"));
}

/// Whatever a program does with the answer, it learns nothing that is in the file.
#[test]
fn nothing_takes_the_content_out() {
    let dir = Dir::new("served-content");
    fs::write(dir.0.join("data/a.png"), "private").unwrap();
    let (consts, code) = file("data/a.png");
    let inside = [code.as_array().unwrap().clone(), vec![c(2), json!(["INDEX", 0, 0])]].concat();
    let consts = json!([consts[0], 1]);
    for b in ["print", "respond", "str", "hash", "len", "int", "keys", "input", "file"] {
        let all = [inside.clone(), vec![call(b, 1)]].concat();
        assert_eq!(answers(&dir, consts.clone(), json!(all)).err(), Some("R004"), "{b}");
    }
    let next = inside.len() + 1;
    for more in
        [json!(["CONCAT", 1, 0]), json!(["NOT", 0, 0]), json!(["NEG", 0, 0]), json!(["JMPF", next, 0])]
    {
        let mut all = [inside.clone(), vec![more.clone()]].concat();
        if more[0] == "JMPF" {
            all.push(c(0));
        }
        assert_eq!(answers(&dir, consts.clone(), json!(all)).err(), Some("R004"), "{more}");
    }
    // A handler that answers with another status is not one that the compiler made.
    let wrong = [vec![c(3)], inside.clone(), vec![list(2)]].concat();
    assert_eq!(answers(&dir, json!([consts[0], 1, 404]), json!(wrong)).err(), Some("R004"));
}

/// Slow visitors must not fill the memory with files.
#[test]
fn files_on_their_way_are_limited() {
    let dir = Dir::new("served-many");
    fs::File::create(dir.0.join("data/a.zip")).unwrap().set_len(limits::FILE as u64).unwrap();
    let (consts, code) = file("data/a.zip");
    with(&dir, consts, code, |m, main| {
        let mut next = || {
            m.heap = crate::value::Heap::new();
            m.fuel = limits::FUEL;
            let answer = m.call(main, Vec::new()).unwrap();
            let answer = m.reply(&answer).unwrap();
            m.with_room(answer).unwrap()
        };
        let mut taken: Vec<Answer> = (0..16).map(|_| next()).collect();
        assert!(taken.iter().all(|a| a.status == 200));
        let refused = next();
        assert_eq!((refused.status, refused.file), (503, None));
        taken.pop();
        assert_eq!(next().status, 200);
    });
}

#[test]
fn a_file_over_a_limit_is_refused() {
    let dir = Dir::new("served-large");
    let zeros = fs::File::create(dir.0.join("data/a.zip")).unwrap();
    let (consts, code) = file("data/a.zip");
    for (size, end) in [(limits::FILE as u64, None), (limits::FILE as u64 + 1, Some("R012"))] {
        zeros.set_len(size).unwrap();
        assert_eq!(answers(&dir, consts.clone(), code.clone()).err(), end, "{size}");
    }
}

#[test]
fn a_file_that_has_to_wait_is_on_record() {
    let dir = Dir::new("served-record");
    fs::File::create(dir.0.join("data/a.zip")).unwrap().set_len(limits::FILE as u64).unwrap();
    let (consts, code) = file("data/a.zip");
    with(&dir, consts, code, |m, main| {
        let answers: Vec<Answer> = (0..17)
            .map(|_| {
                m.heap = crate::value::Heap::new();
                m.fuel = limits::FUEL;
                let answer = m.call(main, Vec::new()).unwrap();
                let answer = m.reply(&answer).unwrap();
                m.with_room(answer).unwrap()
            })
            .collect();
        assert_eq!(answers.last().unwrap().status, 503);
        let events = m.recorded().concat();
        assert_eq!(events.matches("too many files at once").count(), 1, "{events}");
    });
}
