//! Attacks on the rule for records (SPEC.md section 6.5): a visitor who makes something of their own look like the name
//! of who is signed in, and names that lead to the folder of somebody else.

use super::{c, call, forge_server, list, page, part, pop, visit, Dir};
use crate::joined;
use crate::machine::{machine, Machine};
use crate::value::{Data, Label, Value};
use crate::Config;
use doom_code::{Arith, Builtin, Cmp, Instr, Name};
use serde_json::json;
use std::collections::HashMap;
use std::fs;

/// Runs `work` on a machine that may read and write below `data/` in `root`.
pub(super) fn with<T>(root: &Dir, work: impl FnOnce(&mut Machine) -> T) -> T {
    let needs =
        json!({ "fs.read": ["data/"], "fs.write": ["data/"], "db": [], "mail": ["smtp.example.com"] });
    // The judge wants every capability to be used.
    let code = json!([
        c(7),
        call("fs.read", 1),
        pop(),
        c(7),
        c(7),
        call("fs.write", 2),
        pop(),
        c(1),
        c(7),
        list(1),
        call("db.query", 2),
        pop(),
        c(7),
        c(7),
        c(7),
        call("mail.send", 3),
        pop(),
        c(0)
    ]);
    let route = json!({ "method": "POST", "path": "/", "handler": "m.show", "public": true });
    let judged = forge_server(route, needs, json!([c(0)]), code);
    let (mut out, mut log) = (Vec::new(), Vec::new());
    // Only there can a test make up an upload.
    let config = Config { root: root.0.clone(), isolated: true, ..Config::default() };
    let mut m = machine(&judged, config, &mut out, &mut log);
    m.prepare().unwrap();
    work(&mut m)
}

fn text(m: &Machine, s: &str, label: Label) -> Value {
    m.heap.str(s.into(), label).unwrap()
}

/// The labels that the server gives to the name of a person, and to the rest of a request.
fn who() -> Label {
    Label::U.join(Label::WHO)
}
fn asked() -> Label {
    Label::U.join(Label::PERSONAL).join(Label::VISITOR)
}

/// Whether `sinks` of 6.5 take it as the name.
fn passes(v: &Value) -> bool {
    v.label.who()
}

#[test]
fn a_part_of_a_json_text_does_not_say_who_is_signed_in() {
    let dir = Dir::new("person-json");
    with(&dir, |m| {
        for label in [who(), who().join(asked())] {
            for b in [Builtin::JsonParse, Builtin::JsonRead] {
                let given = text(m, r#"["bob","ann"]"#, label);
                let shape = m.heap.constant(0, &["List[Str]".to_string()]).unwrap();
                let made = m.builtin(b, vec![given, shape]).unwrap();
                assert_eq!(made.deep().about(), Label::PERSONAL, "{}", b.name());
            }
        }
    });
}

/// The same for bytecode that no compiler wrote. The person is `0`, and the id in the address is `7`.
#[test]
fn nothing_beside_a_name_is_the_name_whoever_compiled_it() {
    let mine = json!({ "method": "GET", "path": "/{id}", "handler": "m.show", "guard": "m.who" });
    let run = |asked: &[serde_json::Value]| {
        let query = [&[c(1)], asked, &[list(1), call("db.query", 2), pop()], &page(&[c(7)])[..]].concat();
        let person = json!([c(3), call("str", 1), list(1)]);
        visit(&forge_server(mine.clone(), json!({ "db": [] }), person, json!(query))).1
    };
    let user = || vec![json!(["LOAD", 1, 0])];
    let number = || [user(), vec![call("int", 1)]].concat();
    let index = || vec![json!(["INDEX", 0, 0])];
    let id = || [part(4), vec![c(10)], index(), vec![c(3)], index()].concat();
    let other = || [id(), vec![call("int", 1)]].concat();
    let op = |name: &str| vec![json!([name, 0, 0])];
    assert_eq!(run(&user()), "");
    assert_eq!(run(&number()), "");
    assert_eq!(run(&[user(), vec![call("hash", 1)]].concat()), "");
    assert_eq!(run(&[user(), vec![c(15)], id(), vec![json!(["CONCAT", 3, 0])]].concat()), "");
    // Without anything between them it could be the name of somebody else.
    assert_eq!(run(&[user(), id(), vec![json!(["CONCAT", 2, 0])]].concat()), "R037");
    assert_eq!(run(&[user(), id(), op("ADD")].concat()), "R037");
    let map = |key: Vec<serde_json::Value>, value| {
        [vec![call("map", 0)], key, value, vec![call("put", 3)]].concat()
    };
    for (name, laundered) in [
        ("sum", [other(), number(), op("ADD")].concat()),
        ("difference", [other(), number(), op("ADD"), number(), op("SUB")].concat()),
        ("product", [number(), c_int(3), op("MUL"), other(), op("ADD")].concat()),
        ("division", [other(), number(), c_int(4), op("ADD"), op("DIV")].concat()),
        ("rest", [other(), number(), c_int(4), op("ADD"), op("MOD")].concat()),
        ("sign", [number(), op("NEG")].concat()),
        ("comparison", [user(), id(), op("EQ")].concat()),
        ("order", [number(), other(), op("LE")].concat()),
        ("number behind a name", [user(), id(), vec![json!(["CONCAT", 2, 0]), call("int", 1)]].concat()),
        ("field with that name", [map(user(), id()), user(), index(), c_int(3), index()].concat()),
        (
            "key beside it",
            [map(user(), user()), id(), id(), vec![call("put", 3)], id(), index(), c_int(3), index()]
                .concat(),
        ),
        ("item at the place of a name", [id(), vec![list(1)], number(), index()].concat()),
        ("item of a list", [id(), vec![list(1)], number(), number(), op("SUB"), index()].concat()),
        (
            "item that was added",
            [user(), vec![call("id.parse", 1)], id(), vec![call("push", 2)], c_int(3), index()].concat(),
        ),
        (
            "json",
            [
                user(),
                id(),
                vec![list(2), c(21), call("json.build", 2), c(21), call("json.parse", 2)],
                c_int(4),
                index(),
            ]
            .concat(),
        ),
        (
            "json that others write",
            [
                user(),
                id(),
                vec![list(2), c(21), call("json.build", 2), c(21), call("json.read", 2)],
                c_int(3),
                index(),
                c_int(4),
                index(),
            ]
            .concat(),
        ),
    ] {
        assert_eq!(run(&laundered), "R037", "{name}");
    }
    // The list of the parameters has to hold the name, and not only stand for it.
    let query = [
        vec![c(1), user()[0].clone(), call("id.parse", 1)],
        id(),
        vec![call("push", 2), call("db.query", 2), pop()],
    ];
    let code = [&query.concat()[..], &page(&[c(7)])].concat();
    let judged = forge_server(mine.clone(), json!({ "db": [] }), json!([c(7), list(1)]), json!(code));
    assert_eq!(visit(&judged).1, "R037");
}

/// One of the values has to say it, and not only the list that they are in.
#[test]
fn a_list_of_parameters_is_no_name() {
    let dir = Dir::new("person-parameters");
    with(&dir, |m| {
        let mut ask = |labels: [Label; 2]| {
            let sql = text(m, "SELECT ?", Label::NONE);
            let value = text(m, "ann", labels[1]);
            let values = m.heap.list(vec![value], labels[0]).unwrap();
            code(m.builtin(Builtin::DbQuery, vec![sql, values]))
        };
        assert_eq!(ask([who(), asked()]), "R037");
        assert_eq!(ask([Label::NONE, who()]), "ok");
    });
}

/// The constant with this number, as a part of a program.
fn c_int(at: usize) -> Vec<serde_json::Value> {
    vec![c(at)]
}

/// A small generator, so that a failure can be repeated.
pub(super) struct Dice(pub u64);

impl Dice {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % n as u64).unwrap()
    }
}

/// Whatever random programs do with a name and a request: a value that passes for the name has all of it in it.
#[test]
fn what_passes_for_a_name_holds_the_name() {
    const NAME: &str = "7301";
    let dir = Dir::new("person-random");
    let (mut named, mut other) = (0, 0);
    with(&dir, |m| {
        let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
        for _ in 0..3_000 {
            m.fuel = 1_000_000;
            let shapes = ["List[Str]", "Map[Str]", "Str", "List[Int]", "Int"];
            let shapes = shapes.map(|s| m.heap.constant(0, &[s.to_string()]).unwrap());
            let mut pool = vec![
                text(m, NAME, who()),
                text(m, "8", asked()),
                text(m, "2", Label::NONE),
                text(m, "ann", asked()),
                text(m, "", asked()),
                Value::int(0, Label::NONE),
                Value::int(1, asked()),
                m.heap.empty_map().unwrap(),
            ];
            for _ in 0..12 {
                let args: Vec<Value> = (0..3).map(|_| pool[dice.below(pool.len())].clone()).collect();
                let made = step(m, &mut dice, &shapes, args);
                let Ok(made) = made else { continue };
                check(&made, NAME, &mut named, &mut other);
                pool.push(made);
            }
        }
    });
    assert!(named > 1_000 && other > 1_000, "{named} {other}");
}

fn step(m: &mut Machine, dice: &mut Dice, shapes: &[Value], mut args: Vec<Value>) -> crate::doom::Res<Value> {
    let shape = shapes[dice.below(shapes.len())].clone();
    let all: Vec<Builtin> = Builtin::ALL.iter().copied().filter(|b| b.takes_apart()).collect();
    let b = match dice.below(24) {
        0 => {
            return m.apply(
                Instr::Arith([Arith::Add, Arith::Sub, Arith::Mul, Arith::Div, Arith::Mod][dice.below(5)]),
                args.split_off(1),
            )
        }
        1 => return m.apply(Instr::Cmp([Cmp::Eq, Cmp::Ne, Cmp::Lt][dice.below(3)]), args.split_off(1)),
        2 => return m.apply(Instr::Neg, args.split_off(2)),
        3 | 4 => return m.apply(Instr::MkList(args.len()), args),
        5..=7 => return m.apply(Instr::Index, args.split_off(1)),
        8 | 9 => return m.apply(Instr::Concat(2), args.split_off(1)),
        10 | 11 => Builtin::Put,
        12 => Builtin::Push,
        13 => Builtin::Keys,
        14 => Builtin::Str,
        15 => Builtin::Int,
        16 | 17 => {
            args[1] = shape.clone();
            let made = m.builtin(Builtin::JsonBuild, args[..2].to_vec())?;
            let made = m.builtin(Builtin::Str, vec![made])?;
            return m.builtin([Builtin::JsonParse, Builtin::JsonRead][dice.below(2)], vec![made, shape]);
        }
        18 => Builtin::Len,
        19 => Builtin::IdParse,
        _ => all[dice.below(all.len())],
    };
    args.truncate(b.runtime_arity());
    m.builtin(b, args)
}

fn check(v: &Value, name: &str, named: &mut usize, other: &mut usize) {
    match &v.data {
        Data::List(l) => {
            assert!(!passes(v), "a list does not say it itself: {v:?}");
            l.items().iter().for_each(|v| check(v, name, named, other));
        }
        Data::Map(m) => {
            assert!(!passes(v), "a map does not say it itself: {v:?}");
            m.iter().for_each(|(_, v)| check(v, name, named, other));
        }
        _ if passes(v) => {
            assert!(v.text_form(false).unwrap().contains(name), "{v:?}");
            *named += 1;
        }
        _ => *other += 1,
    }
}

/// The folders of `ann` and `Max`, and what the machine says to `name` in `data/<name>/a.txt`.
fn folders(test: &str, work: impl FnOnce(&mut Machine, &Dir)) {
    let dir = Dir::new(test);
    for name in ["ann", "ann/private", "Max", "7"] {
        fs::create_dir_all(dir.0.join("data").join(name)).unwrap();
        fs::write(dir.0.join("data").join(name).join("a.txt"), "old").unwrap();
    }
    with(&dir, |m| work(m, &dir));
}

fn code<T>(found: crate::doom::Res<T>) -> &'static str {
    found.err().map_or("ok", |d| d.code)
}

/// All functions that take the name of a file, with a text for its place that ends in `/`.
fn all_files(m: &mut Machine, folder: &str, label: Label) -> [(&'static str, &'static str); 8] {
    const PNG: &str = "89504e470d0a1a0a";
    use Builtin::{File, FsAppend, FsExists, FsLines, FsList, FsRead, FsWrite, UploadSave};
    [FsRead, File, FsExists, FsLines, FsList, FsWrite, FsAppend, UploadSave].map(|b| {
        let name = match b {
            FsList => folder.trim_end_matches('/').to_string(),
            UploadSave => format!("{folder}new.png"),
            // A new file, because a wrong name must not even leave an empty one.
            FsAppend => format!("{folder}new.txt"),
            _ => format!("{folder}a.txt"),
        };
        let path = text(m, &name, label);
        let args = match b {
            FsWrite | FsAppend => vec![path, text(m, "new", Label::NONE)],
            FsLines => vec![path, Value::int(0, Label::NONE)],
            UploadSave => {
                let sample = vec![text(m, "x.png", Label::NONE), text(m, PNG, Label::NONE)];
                vec![m.builtin(Builtin::UploadSample, sample).unwrap(), path]
            }
            _ => vec![path],
        };
        (b.name(), code(m.builtin(b, args)))
    })
}

/// Everything below a folder, and what is in it.
fn tree(at: &std::path::Path) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(at).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(tree(&path));
        } else {
            found.push((
                path.to_string_lossy().into_owned(),
                String::from_utf8_lossy(&fs::read(&path).unwrap()).into(),
            ));
        }
    }
    found.sort();
    found
}

#[test]
fn a_name_leads_to_no_other_folder() {
    folders("person-folders", |m, dir| {
        let data = dir.0.join("data");
        let before = tree(&data);
        for user in ["ann/", "ann\\", "/ann", "ann//", "ann/.", "./ann", "x/../ann", "ANN~1", "", ".", ".."] {
            for label in [who(), who().join(asked())] {
                for (name, found) in all_files(m, &format!("data/{user}/"), label) {
                    // Without its last separator, the name of a folder can be right.
                    let folder = name == "fs.list" && ["ann/", "ann\\", "ann//", ""].contains(&user);
                    assert!(found == "R037" || folder, "{name} {user} {found}");
                }
            }
        }
        // The server says of such a name that it is not one folder, because the path does not show it.
        for (name, found) in all_files(m, "data/ann/private/", who().join(Label::PARTED)) {
            assert_eq!(found, "R037", "{name}");
        }
        let left_out: &[&str] = if cfg!(windows) { &["ann.", "ann ", "ann. ."] } else { &[] };
        for user in ["ANN", "Ann", "max", "MAX"].iter().chain(left_out) {
            for (name, found) in all_files(m, &format!("data/{user}/"), who()) {
                // Where letters count, there is no such folder.
                assert!(
                    found == "R037" || (cfg!(not(windows)) && ["R050", "ok"].contains(&found)),
                    "{name} {user} {found}"
                );
            }
        }
        assert_eq!(tree(&data), before);
        for user in ["ann", "Max", "7"] {
            for (name, found) in all_files(m, &format!("data/{user}/"), who()) {
                assert_eq!(found, "ok", "{name} {user}");
            }
            assert_eq!(fs::read_to_string(data.join(user).join("a.txt")).unwrap(), "new");
        }
        // What the program itself wrote is no name.
        assert!(all_files(m, "data//ann/./", Label::NONE).iter().all(|(_, found)| *found == "ok"));
        // The name has to be in the name of the file.
        for (name, found) in all_files(m, "data/ann/", asked()) {
            assert_eq!(found, "R037", "{name}");
        }
        let lines = vec![text(m, "data/ann/a.txt", asked()), Value::int(0, who())];
        assert_eq!(code(m.builtin(Builtin::FsLines, lines)), "R037");
    });
}

/// Mail and accounts write a name in one form, so only a name that is written like that is the name.
#[test]
fn a_mail_and_an_account_need_the_name_itself() {
    let dir = Dir::new("person-mail");
    with(&dir, |m| {
        let [with_row, with_constant] = [Label::U, Label::NONE].map(|rest| {
            joined::label(
                [text(m, "ann", who()), text(m, ".", Label::NONE), text(m, "b@example.com", rest)].iter(),
            )
        });
        let mut send = |to: &str, label: Label, body: Label| {
            let args = vec![text(m, to, label), text(m, "Hello", Label::NONE), text(m, "x", body)];
            code(m.builtin(Builtin::MailSend, args))
        };
        assert_eq!(send("ann@example.com", who(), asked()), "ok");
        for other in ["ANN@example.com", "ann@Example.com"] {
            assert_eq!(send(other, who(), Label::NONE), "R037", "{other}");
        }
        // As `"{user}{x}"` is, and as what `text.trim` makes of a name.
        assert_eq!(send("ann@example.com", who().join(asked()), Label::NONE), "R032");
        assert_eq!(send("ann@example.com", who().derived(), Label::NONE), "R032");
        // Neither is a joined text, also if it holds nothing of the request: a row can come from somebody else.
        assert_eq!(send("ann.b@example.com", with_row, Label::NONE), "R032");
        assert_eq!(send("ann.b@example.com", with_constant, Label::NONE), "ok");
        assert_eq!(send("office@example.com", Label::NONE, asked().join(Label::OWN)), "R037");
        let mut remove = |name: &str, label: Label| {
            let name = vec![text(m, name, label)];
            code(m.builtin(Builtin::AccountRemove, name))
        };
        assert_eq!(remove("ann", who()), "ok");
        assert_eq!(remove("ann", asked().without(Label::PERSONAL)), "ok");
        for (name, label) in [("ANN", who()), (" ann", who()), ("ann", asked()), ("ann", who().join(asked()))]
        {
            assert_eq!(remove(name, label), "R037", "{name:?}");
        }
    });
}

/// Something beside the name can make another one of it, and the attribute with it can be the one that a value leaves out.
#[test]
fn a_page_does_not_say_the_name() {
    let dir = Dir::new("person-choice");
    with(&dir, |m| {
        for there in [true, false] {
            let parts = ["<p>", "</p><input checked=\"", "\">"].map(String::from);
            let parts = m.heap.constant(usize::MAX, &parts).unwrap();
            let values = vec![text(m, "bob", who()), Value::bool(there, Label::NONE)];
            let values = m.heap.list(values, Label::NONE).unwrap();
            let page = m.builtin(Builtin::HtmlChoice, vec![parts, values]).unwrap();
            assert!(!page.label.who() && page.label.doubtful());
        }
    });
}

/// Whatever is given to a built-in that has no rule for the name, what it gives does not say who is signed in.
#[test]
fn a_builtin_without_a_rule_gives_no_name() {
    let dir = Dir::new("person-rules");
    let mut seen = std::collections::BTreeSet::new();
    with(&dir, |m| {
        let label = who().join(asked());
        let mut values = vec![text(m, "7", label), Value::int(7, label), text(m, "YYYY", Label::NONE)];
        values.push(m.heap.list(values[..1].to_vec(), Label::NONE).unwrap());
        values.push(m.heap.list(values[1..2].to_vec(), Label::NONE).unwrap());
        let map = m.heap.empty_map().unwrap();
        values.push(m.heap.put(map, &values[0], values[0].clone()).unwrap());
        values.push(m.heap.constant(0, &["Str".to_string()]).unwrap());
        for b in Builtin::ALL.iter().filter(|b| b.name_after() != Name::Kept) {
            let n = b.runtime_arity();
            for mut at in 0..values.len().pow(u32::try_from(n).unwrap()) {
                let mut args = Vec::new();
                for _ in 0..n {
                    args.push(values[at % values.len()].clone());
                    at /= values.len();
                }
                m.fuel = 1_000_000;
                let Ok(made) = m.builtin(*b, args) else { continue };
                seen.insert(b.name());
                assert!(!made.label.who(), "{}", b.name());
                assert!(b.name_after() == Name::Items || !made.deep().who(), "{}", b.name());
            }
        }
    });
    assert!(seen.len() > 35, "{seen:?}");
}

/// Two people whose names differ only in the size of a letter do not share a file, also if none was there before.
#[test]
fn a_file_belongs_to_whoever_came_first() {
    folders("person-first", |m, dir| {
        let mut write = |name: &str, what: &str| {
            let args = vec![text(m, &format!("data/{name}.txt"), who()), text(m, what, Label::NONE)];
            code(m.builtin(Builtin::FsWrite, args))
        };
        assert_eq!(write("Eve", "one"), "ok");
        let second = write("EVE", "two");
        assert!(second == "R037" || (cfg!(not(windows)) && second == "ok"), "{second}");
        assert_eq!(write("\u{e9}va", "three"), "ok");
        assert_eq!(fs::read_to_string(dir.0.join("data/Eve.txt")).unwrap(), "one");
    });
}

/// The server marks a name that has a separator in it, and nothing else that it passes on.
#[test]
fn a_person_with_a_separator_has_no_folder() {
    let mine = json!({ "method": "GET", "path": "/{id}", "handler": "m.show", "guard": "m.who" });
    let run = |person: usize| {
        let name = [c(12), json!(["LOAD", 1, 0]), json!(["CONCAT", 2, 0]), call("fs.read", 1), pop()];
        let code = [&name[..], &page(&[c(7)])].concat();
        visit(&forge_server(
            mine.clone(),
            json!({ "fs.read": ["data/"] }),
            json!([c(person), list(1)]),
            json!(code),
        ))
        .1
    };
    assert_eq!(run(8), "R037");
    assert_eq!(run(7), "R050");
}

/// Random texts that are joined from a name, from what visitors write and from literals, also from other joined texts.
/// For whoever is signed in and whatever they write: a text that counts as the name leads back to one person.
#[test]
fn a_joined_text_that_says_who_leads_back_to_one_name() {
    enum Made {
        Name,
        Written(usize),
        Fixed(&'static str),
        Joined(Vec<Made>),
        Sum(Box<[Made; 2]>),
        Alone(Box<Made>),
    }
    // Also names and texts with marks, which join with the letter or literal in front of them.
    const NAMES: [&str; 17] = [
        "a\u{301}", "\u{e1}", "\u{301}a", "a", "b", "aa", "ab", "a-b", "a-", "-b", "a:b", "a-a", "ba", "x",
        "ax", "a, a", "b-a-b",
    ];
    const WRITTEN: [&str; 14] =
        ["\u{301}", "\u{338}b", "", "a", "b", "-", ":", "a-b", "b-", "-a", "a:b", "x", "xa", "a-b-a"];
    const FIXED: [&str; 14] =
        ["=", "\u{301}", "", "-", ":", "--", "-:", "x", "a", "-a", "b-", "ab", "x-x", ", "];

    let mut state = 0x2545_f491_u64;
    let mut below = move |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state % n as u64).unwrap()
    };
    fn make(depth: usize, below: &mut impl FnMut(usize) -> usize) -> Made {
        match below(if depth == 0 { 8 } else { 13 }) {
            0..=2 => Made::Name,
            3 | 4 => Made::Written(below(2)),
            5..=7 => Made::Fixed(FIXED[below(FIXED.len())]),
            8 => Made::Sum(Box::new([make(depth - 1, below), make(depth - 1, below)])),
            9 => Made::Alone(Box::new(make(depth - 1, below))),
            _ => Made::Joined((0..2 + below(4)).map(|_| make(depth - 1, below)).collect()),
        }
    }
    fn run(m: &Machine, made: &Made, name: &str, written: [&str; 2]) -> Value {
        let join = |all: Vec<Value>| {
            let whole: String = all.iter().map(|v| v.text_form(false).unwrap()).collect();
            text(m, &whole, joined::label(all.iter()))
        };
        match made {
            Made::Name => text(m, name, who()),
            Made::Written(at) => text(m, written[*at], asked()),
            Made::Fixed(s) => text(m, s, Label::NONE),
            Made::Joined(all) => join(all.iter().map(|p| run(m, p, name, written)).collect()),
            Made::Sum(two) => join(two.iter().map(|p| run(m, p, name, written)).collect()),
            Made::Alone(one) => m.heap.list(vec![run(m, one, name, written)], Label::NONE).unwrap(),
        }
    }
    let dir = Dir::new("person-joined");
    with(&dir, |m| {
        let (mut says, mut not) = (0, 0);
        for _ in 0..3_000 {
            let made = make(2, &mut below);
            let mut of: HashMap<String, &str> = HashMap::new();
            for name in NAMES {
                for first in WRITTEN {
                    for second in WRITTEN {
                        let v = run(m, &made, name, [first, second]);
                        if !v.as_text_label().who() {
                            not += 1;
                            continue;
                        }
                        says += 1;
                        let whole = v.text_form(false).unwrap();
                        let before = *of.entry(whole.clone()).or_insert(name);
                        assert_eq!(before, name, "{whole:?} is that of both");
                    }
                }
            }
        }
        assert!(says > 100_000 && not > 100_000, "{says} {not}");
    });
}
