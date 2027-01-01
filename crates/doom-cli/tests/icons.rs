//! `doom icons` (SPEC.md section 2.13) for the file managers of Linux. The tests for Windows are beside its code, because
//! only code can choose another place in the registry, and never the command.
#![cfg(target_os = "linux")]

mod common;

use common::Bench;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// A bench whose data folder is below it, so that nothing of the user is touched.
fn bench(name: &str) -> Bench {
    let b = Bench::new(name);
    let data = b.dir.join("data").to_str().unwrap().to_string();
    b.env("XDG_DATA_HOME", &data)
}

/// Every file of ours below a folder.
fn ours(folder: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().into_string().unwrap();
        if entry.path().is_dir() {
            found.extend(ours(&entry.path()));
        } else if name.starts_with("doom") {
            found.insert(entry.path().to_str().unwrap().to_string());
        }
    }
    found
}

#[test]
fn icons_are_added_once_and_taken_away() {
    let b = bench("icons");
    let data = b.dir.join("data");
    let r = b.doom(&["icons"]);
    r.is(0, "");
    assert!(r.stdout.starts_with("files of Doom have their icons now"), "{}", r.stdout);
    // Four kinds in seven sizes, and their description.
    assert_eq!(ours(&data).len(), 29);
    let svg = b.read("data/icons/hicolor/scalable/mimetypes/doom-lang-source.svg");
    assert_eq!(svg, include_str!("../../../docs/assets/icons/source.svg"));
    let description = data.join("mime/packages/doom.xml");
    // A comment with two hyphens in it would make the whole description unreadable.
    let text = b.read("data/mime/packages/doom.xml");
    assert_eq!(text.matches("--").count(), 2);
    // Made of it by update-mime-database, where that is installed.
    if b.exists("data/mime/globs2") {
        assert!(b.read("data/mime/globs2").contains("application/x-doom-lang-sealed:*.doompack"));
    }
    let written = fs::metadata(&description).unwrap().modified().unwrap();

    let again = b.doom(&["icons"]);
    assert_eq!((again.exit, &*again.stdout), (0, "the icons of Doom are there already\n"));
    assert_eq!(fs::metadata(&description).unwrap().modified().unwrap(), written);

    // The icon of another program shares a folder with ours.
    b.write("data/icons/hicolor/32x32/mimetypes/other.png", "other");
    let r = b.doom(&["icons", "--remove"]);
    assert_eq!((r.exit, &*r.stdout), (0, "the icons of Doom are removed\n"));
    assert_eq!(ours(&data), BTreeSet::new());
    assert!(b.exists("data/icons/hicolor/32x32/mimetypes/other.png"));
    assert!(!b.exists("data/icons/hicolor/16x16"));
    assert_eq!(b.doom(&["icons", "--remove"]).stdout, "there were no icons of Doom to remove\n");
}

#[test]
fn the_description_of_another_program_stays() {
    let b = bench("icons-other");
    fs::create_dir_all(b.dir.join("data/mime/packages")).unwrap();
    b.write("data/mime/packages/doom.xml", "<mime-info/>");
    b.doom(&["icons"]).is(1, "belongs to another program, so nothing was changed");
    b.doom(&["icons", "--remove"]).is(0, "");
    assert_eq!(b.read("data/mime/packages/doom.xml"), "<mime-info/>");
    assert!(!b.exists("data/icons"));
}

#[test]
fn nothing_changes_if_the_description_cannot_be_read() {
    let b = bench("icons-unread");
    // Not even an administrator can read a folder as a file.
    fs::create_dir_all(b.dir.join("data/mime/packages/doom.xml")).unwrap();
    b.doom(&["icons"]).is(1, "so nothing was changed");
    b.doom(&["icons", "--remove"]).is(1, "so nothing was changed");
    assert!(!b.exists("data/icons"));
}
