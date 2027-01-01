//! Attacks on the rule for who is signed in with other spellings of a name, refused writes, and searches that nobody
//! pays for.

use super::{c, call, forge_server, link_dir, list, pop, Dir};
use crate::machine::{machine, Machine};
use crate::value::{Label, Value};
use crate::Config;
use doom_code::Builtin;
use serde_json::json;
use std::fs;

fn with<T>(root: &Dir, work: impl FnOnce(&mut Machine) -> T) -> T {
    let needs = json!({ "fs.read": ["data/"], "fs.write": ["data/"], "db": [] });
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
        c(0)
    ]);
    let route = json!({ "method": "POST", "path": "/", "handler": "m.show", "public": true });
    let judged = forge_server(route, needs, json!([c(0)]), code);
    let (mut out, mut log) = (Vec::new(), Vec::new());
    let config = Config { root: root.0.clone(), ..Config::default() };
    let mut m = machine(&judged, config, &mut out, &mut log);
    m.prepare().unwrap();
    work(&mut m)
}

fn text(m: &Machine, s: &str, label: Label) -> Value {
    m.heap.str(s.into(), label).unwrap()
}

fn who() -> Label {
    Label::U.join(Label::WHO)
}

/// Two people, `7` and `07`, have the same number.
#[test]
fn another_spelling_of_a_number_is_not_the_name() {
    let dir = Dir::new("alias-number");
    with(&dir, |m| {
        for name in ["07", "0000007", "-0"] {
            let name = text(m, name, who());
            assert!(!m.builtin(Builtin::Int, vec![name]).unwrap().label.who());
        }
        let name = text(m, "7", who());
        assert!(m.builtin(Builtin::Int, vec![name]).unwrap().label.who());
    });
}

/// A write that is refused leaves an empty file in the folder of somebody else.
#[test]
fn a_refused_write_makes_no_file() {
    let dir = Dir::new("alias-write");
    fs::create_dir_all(dir.0.join("data/ann")).unwrap();
    with(&dir, |m| {
        let path = text(m, "data/ANN/new.txt", who());
        let new = text(m, "x", Label::NONE);
        assert!(m.builtin(Builtin::FsWrite, vec![path, new]).is_err());
    });
    assert!(!dir.0.join("data/ann/new.txt").exists());
}

/// Whoever spells a name as it is pays the same in a folder of any size. Only another spelling lets the folder be
/// searched, and that is paid for.
#[test]
fn a_search_in_a_folder_is_paid_for() {
    let dir = Dir::new("alias-fuel");
    for i in 0..3_000 {
        fs::write(dir.0.join(format!("data/f{i}")), "").unwrap();
    }
    with(&dir, |m| {
        let mut cost = |name: &str| {
            let before = m.fuel;
            let path = text(m, name, who());
            let found = m.builtin(Builtin::FsRead, vec![path]).map(|_| ()).map_err(|d| d.code);
            (found, before - m.fuel)
        };
        let (found, fuel) = cost("data/f999");
        assert!(found.is_ok() && fuel < 50, "{found:?} {fuel}");
        // A name in a script without large letters.
        fs::write(dir.0.join("data/\u{939}\u{93f}\u{902}\u{926}\u{940}"), "").unwrap();
        let (found, fuel) = cost("data/\u{939}\u{93f}\u{902}\u{926}\u{940}");
        assert!(found.is_ok() && (cfg!(not(windows)) || fuel < 50), "{found:?} {fuel}");
        let (found, fuel) = cost("data/F999");
        assert!(cfg!(not(windows)) || found == Err("R037") && fuel > 2_000, "{found:?} {fuel}");
    });
}

/// A link that leads nowhere is replaced as a whole, and the name in it is gone.
#[test]
fn a_page_without_the_name_does_not_say_it() {
    let dir = Dir::new("alias-link");
    with(&dir, |m| {
        let asked = Label::U.join(Label::PERSONAL).join(Label::VISITOR);
        let parts = ["<a href=\"/u/", "/", "\">x</a>", ""].map(String::from);
        let parts = m.heap.constant(usize::MAX, &parts).unwrap();
        let values = vec![text(m, "bob", who()), text(m, "..", asked), text(m, "ann", asked)];
        let values = m.heap.list(values, Label::NONE).unwrap();
        let page = m.builtin(Builtin::Html, vec![parts, values]).unwrap();
        let page = m.builtin(Builtin::Str, vec![page]).unwrap();
        let shown = page.text_form(false).unwrap();
        assert!(shown.contains("bob") || !page.label.who(), "{shown}");
    });
}

/// The same for an id, which is written in small letters.
#[test]
fn an_id_in_large_letters_is_not_the_name() {
    let dir = Dir::new("alias-id");
    with(&dir, |m| {
        let mut parsed = |name: &str| {
            let name = text(m, name, who());
            let found = m.builtin(Builtin::IdParse, vec![name]).unwrap();
            assert!(!found.label.who());
            found.as_list().unwrap().items()[0].label.who()
        };
        assert!(parsed("9b2c1f0e-7d3a-4f56-a1b2-c3d4e5f60718"));
        assert!(!parsed("9B2C1F0E-7D3A-4F56-A1B2-C3D4E5F60718"));
    });
}

/// A file that this request made is found, also after another one was refused.
#[test]
fn a_listing_is_never_too_old() {
    let dir = Dir::new("alias-kept");
    fs::write(dir.0.join("data/first"), "x").unwrap();
    with(&dir, |m| {
        let mut run = |b: Builtin, name: &str| {
            let more = (b == Builtin::FsWrite).then(|| text(m, "new", Label::NONE));
            let args = [text(m, name, who())].into_iter().chain(more).collect();
            m.builtin(b, args).is_ok()
        };
        assert!(!run(Builtin::FsRead, "data/FIRST"));
        // One name has letters to spell in another way, and one has none.
        for name in ["data/later", "data/\u{65e5}\u{672c}"] {
            assert!(run(Builtin::FsWrite, name) && run(Builtin::FsRead, name) && run(Builtin::FsWrite, name));
        }
        assert!(run(Builtin::FsRead, "data/first"));
    });
}

/// Whatever the disk takes for the same name, one person never gets the file of another.
#[test]
fn no_other_spelling_leads_to_a_file() {
    const SAME: [&[&str]; 18] = [
        &["ann", "ANN", "aNn", "\u{ff41}nn", "a\u{200b}nn", "a\u{ad}nn", "ann\u{200d}"],
        &["\u{e9}va", "\u{c9}va", "e\u{301}va", "E\u{301}va", "\u{e9}VA"],
        &["stra\u{df}e", "STRASSE", "stra\u{1e9e}e", "strasse"],
        &["kim", "\u{212a}im", "KIM"],
        &["sam", "\u{17f}am", "SAM"],
        &["ivan", "\u{131}van", "\u{130}van", "i\u{307}van", "IVAN"],
        &["\u{3c3}", "\u{3c2}", "\u{3a3}"],
        &["\u{e5}sa", "\u{212b}sa", "a\u{30a}sa", "\u{c5}sa"],
        &["\u{1c6}", "\u{1c5}", "\u{1c4}", "d\u{17e}"],
        &["\u{434}\u{430}", "\u{414}\u{430}", "\u{414}\u{410}"],
        &["\u{10428}", "\u{10400}"],
        &["\u{fb01}n", "fin", "FIN"],
        &["7", "\u{ff17}", "\u{b2}", "2"],
        &["a b", "a\u{a0}b", "a  b", "A B"],
        // Marks that combine: one letter, or a letter and its marks, also in another order.
        &["\u{958}\u{93f}\u{932}\u{93e}", "\u{915}\u{93c}\u{93f}\u{932}\u{93e}"],
        &["\u{928}\u{93c}", "\u{929}", "\u{928}"],
        &["\u{1ebf}", "\u{ea}\u{301}", "e\u{302}\u{301}", "\u{1ebe}", "\u{e9}\u{302}"],
        &["a\u{323}\u{307}", "a\u{307}\u{323}", "\u{1ea1}\u{307}", "\u{227}\u{323}"],
    ];
    for (n, same) in SAME.iter().enumerate() {
        for owner in *same {
            let dir = Dir::new(&format!("alias-names-{n}"));
            let _ = fs::remove_dir_all(dir.0.join("data"));
            fs::create_dir_all(dir.0.join("data").join(owner)).unwrap();
            fs::write(dir.0.join("data").join(owner).join("a.txt"), "private").unwrap();
            fs::write(dir.0.join("data").join(format!("{owner}.txt")), "private").unwrap();
            with(&dir, |m| {
                for user in *same {
                    for path in [format!("data/{user}/a.txt"), format!("data/{user}.txt")] {
                        for b in [Builtin::FsRead, Builtin::File] {
                            let asked = text(m, &path, who());
                            let found = m.builtin(b, vec![asked]);
                            let sent = found.is_ok_and(|v| {
                                v.as_list().is_none_or(|l| {
                                    l.items().len() == 2 && l.items()[0].text_form(false).unwrap() == "200"
                                })
                            });
                            assert_eq!(sent, user == owner, "{user:?} at the file of {owner:?}: {path:?}");
                        }
                        let (asked, new) = (text(m, &path, who()), text(m, "stolen", Label::NONE));
                        if user != owner {
                            let _ = m.builtin(Builtin::FsWrite, vec![asked, new]);
                        }
                        let kept = dir.0.join("data").join(owner);
                        assert_eq!(fs::read_to_string(kept.join("a.txt")).unwrap(), "private", "{user:?}");
                    }
                    let kept = dir.0.join("data").join(format!("{owner}.txt"));
                    assert_eq!(fs::read_to_string(kept).unwrap(), "private", "{user:?} {owner:?}");
                    // What this one wrote for itself, where the disk tells the two apart.
                    if user != owner {
                        let own = dir.0.join("data").join(format!("{user}.txt"));
                        let apart = fs::read_to_string(&own).is_ok_and(|t| t == "stolen");
                        apart.then(|| fs::remove_file(own).unwrap());
                    }
                }
            });
        }
    }
}

/// A visitor who makes many files in a folder that all share takes the budget of everybody else who reads there.
#[test]
fn a_full_folder_stops_nobody_else() {
    let dir = Dir::new("alias-full");
    fs::write(dir.0.join("data/ann-a.txt"), "mine").unwrap();
    with(&dir, |m| {
        let limit = 5_000;
        for i in 0..6_000 {
            // Each of these could be a request of its own.
            m.fuel = limit;
            m.files.forget();
            let args = vec![text(m, &format!("data/bob-{i}.txt"), who()), text(m, "", Label::NONE)];
            m.builtin(Builtin::FsWrite, args).unwrap();
        }
        m.fuel = limit;
        m.files.forget();
        let asked = text(m, "data/ann-a.txt", who());
        assert_eq!(m.builtin(Builtin::FsRead, vec![asked]).map(|_| ()).map_err(|d| d.code), Ok(()));
    });
}

/// A literal and a mark behind it can be the letter with which the name of somebody else's file begins.
#[test]
fn a_mark_behind_a_literal_leads_to_no_file() {
    for (kept, literal, user) in [
        // `e` and the mark, `é`, and the other way round.
        ("\u{e9}n", "e", "\u{301}n"),
        ("e\u{301}n", "", "\u{e9}n"),
        ("\u{226e}n", "<", "\u{338}n"),
        ("\u{929}", "\u{928}", "\u{93c}"),
    ] {
        let dir = Dir::new("alias-marks");
        // Windows has no `<` in the name of a file.
        if fs::write(dir.0.join(format!("data/{kept}.txt")), "private").is_err() {
            continue;
        }
        with(&dir, |m| {
            let parts =
                [("data/", Label::NONE), (literal, Label::NONE), (user, who()), (".txt", Label::NONE)];
            let parts = parts.map(|(t, l)| text(m, t, l));
            let whole: String = parts.iter().map(|p| p.text_form(false).unwrap()).collect();
            let label = crate::joined::label(parts.iter());
            assert!(label.who());
            let asked = text(m, &whole, label);
            assert!(m.builtin(Builtin::FsRead, vec![asked]).is_err(), "{whole:?} reads {kept:?}");
            let args = vec![text(m, &whole, label), text(m, "stolen", Label::NONE)];
            let _ = m.builtin(Builtin::FsWrite, args);
        });
        assert_eq!(fs::read_to_string(dir.0.join(format!("data/{kept}.txt"))).unwrap(), "private");
    }
}

/// Links are followed inside the granted folder only, and count by their own names.
#[test]
fn a_link_is_spelled_like_everything_else() {
    let dir = Dir::new("alias-link-names");
    fs::create_dir_all(dir.0.join("data/ann")).unwrap();
    fs::create_dir_all(dir.0.join("outside")).unwrap();
    fs::write(dir.0.join("data/ann/a.txt"), "x").unwrap();
    fs::write(dir.0.join("outside/a.txt"), "private").unwrap();
    link_dir(&dir.0.join("data").join("ann"), &dir.0.join("data").join("work"));
    link_dir(&dir.0.join("outside"), &dir.0.join("data").join("away"));
    with(&dir, |m| {
        let mut ask = |b: Builtin, path: &str| {
            let more = (b == Builtin::FsWrite).then(|| text(m, "new", Label::NONE));
            let args = [text(m, path, who())].into_iter().chain(more).collect();
            m.builtin(b, args).err().map_or("ok", |d| d.code)
        };
        for b in [Builtin::FsRead, Builtin::FsWrite] {
            for path in ["data/WORK/a.txt", "data/work/A.txt", "data/ANN/a.txt"] {
                let found = ask(b, path);
                // Links of Windows name the whole way, and those are never followed.
                assert!(["R037", "R021"].contains(&found) || cfg!(not(windows)), "{path} {found}");
            }
            for path in ["data/away/a.txt", "data/AWAY/a.txt", "data/away/new.txt"] {
                let found = ask(b, path);
                // Where letters are told apart, `AWAY` is another folder, and none is there.
                let another = cfg!(not(windows)) && path.contains("AWAY");
                assert!(["R021", "R037"].contains(&found) || another, "{path} {found}");
            }
        }
    });
    assert_eq!(fs::read_to_string(dir.0.join("outside/a.txt")).unwrap(), "private");
    assert_eq!(fs::read_dir(dir.0.join("outside")).unwrap().count(), 1);
}

/// One number has one text, and nothing but this text is the name.
#[test]
fn a_number_is_the_name_in_one_spelling_only() {
    let dir = Dir::new("alias-numbers");
    with(&dir, |m| {
        let mut asked = |name: &str| {
            let name = text(m, name, who());
            m.builtin(Builtin::Int, vec![name]).map(|v| v.label.who()).map_err(|d| d.code)
        };
        for name in ["0", "7", "-7", "9223372036854775807", "-9223372036854775808", "1000000000000000000"] {
            assert_eq!(asked(name), Ok(true), "{name}");
        }
        for name in ["-0", "00", "-07", "0000000000000000007", "0999999999999999999"] {
            assert_eq!(asked(name), Ok(false), "{name}");
        }
        for name in [
            "+7",
            " 7",
            "7 ",
            "7.0",
            "7e0",
            "0x7",
            "\u{ff17}",
            "\u{667}",
            "\u{2212}7",
            "",
            "-",
            "--7",
            "7\n",
            "00000000000000000007",
        ] {
            assert_eq!(asked(name), Err("R040"), "{name:?}");
        }
        for name in ["9223372036854775808", "-9223372036854775809", "9999999999999999999"] {
            assert_eq!(asked(name), Err("R001"), "{name}");
        }
    });
}
