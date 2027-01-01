//! Icons in Explorer: a kind of file ("ProgID") for each picture, and the endings that name it, for this user only.
//!
//! A kind has a name and an icon and no command, so nothing changes about what opens a file. An ending that is
//! registered already, by whatever program, is left alone.

use super::{put, take, Done};
use crate::keys::{printed, windows_program};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::{env, fs};

const CLASSES: &str = r"HKCU\Software\Classes";
/// Where programs are registered that every user has. Only read.
const COMPUTER: &str = r"HKLM\Software\Classes";

pub(super) const SHOWN: &str =
    "files of Doom have their icons now. If Explorer still shows the old ones, sign out of Windows and in again";

struct Kind {
    id: &'static str,
    /// Explorer shows it in the column "Type".
    title: &'static str,
    file: &'static str,
    icon: &'static [u8],
    endings: &'static [&'static str],
}

/// Windows goes by the last ending alone. So `Doomfile` cannot have an icon, and `.doomkey.pub` belongs to `.pub`.
const KINDS: [Kind; 3] = [
    Kind {
        id: "DoomLang.source",
        title: "Doom source file",
        file: "source.ico",
        icon: include_bytes!("../../../../docs/assets/icons/source.ico"),
        endings: &[".doom"],
    },
    Kind {
        id: "DoomLang.sealed",
        title: "Sealed Doom program",
        file: "sealed.ico",
        icon: include_bytes!("../../../../docs/assets/icons/sealed.ico"),
        endings: &[".doomed", ".deployed", ".doompack"],
    },
    Kind {
        id: "DoomLang.key",
        title: "Doom key",
        file: "key.ico",
        icon: include_bytes!("../../../../docs/assets/icons/key.ico"),
        endings: &[".doomkey"],
    },
];

pub(super) fn add() -> Result<Done, String> {
    add_to(CLASSES, &folder()?)
}

pub(super) fn remove() -> Result<Done, String> {
    remove_from(CLASSES, &folder()?)
}

fn folder() -> Result<PathBuf, String> {
    let data = env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|p| p.is_absolute());
    Ok(data.ok_or("LOCALAPPDATA does not name a folder")?.join("doom-lang").join("icons"))
}

/// `classes` is another key in tests, so that they never touch the real one.
///
/// Every question comes before the first change. If one of them has no answer, nothing is written, because something
/// of another program could be there.
fn add_to(classes: &str, folder: &Path) -> Result<Done, String> {
    let here = Classes::of(classes)?;
    let mut done = Done::default();
    let left_alone = |ending: &str| format!("{ending} belongs to another program and was left alone");
    let mut missing: Vec<(String, String)> = Vec::new();
    let mut free: Vec<(&str, &str)> = Vec::new();
    for kind in &KINDS {
        let file = folder.join(kind.file);
        let icon =
            format!("{},0", file.to_str().ok_or("the folder for the icons has a name that is no text")?);
        let id = here.path(kind.id);
        let there = here.read(kind.id)?.unwrap_or_default();
        if there.get(1) != Some(&is(kind.title)) || !there.contains(&is(&icon)) {
            missing.push((id.clone(), kind.title.into()));
            missing.push((format!(r"{id}\DefaultIcon"), icon));
        }
        for ending in kind.endings {
            match here.read(ending)? {
                Some(there) if names(&there, kind.id) => {}
                Some(_) => done.notes.push(left_alone(ending)),
                None => free.push((ending, kind.id)),
            }
        }
    }
    // This list is long, so it is only asked for if there is something to find in it.
    let everywhere = if free.is_empty() { None } else { Some(Classes::of(COMPUTER)?) };
    for (ending, id) in free {
        match &everywhere {
            Some(everywhere) if !everywhere.has(ending) => missing.push((here.path(ending), id.into())),
            _ => done.notes.push(left_alone(ending)),
        }
    }
    for kind in &KINDS {
        done.changed |= put(&folder.join(kind.file), kind.icon)?;
    }
    for (key, value) in &missing {
        set(key, value)?;
        done.changed = true;
    }
    Ok(done)
}

/// Like `add_to`, all questions come first.
fn remove_from(classes: &str, folder: &Path) -> Result<Done, String> {
    let here = Classes::of(classes)?;
    let mut ours: Vec<Vec<String>> = Vec::new();
    for kind in &KINDS {
        for ending in kind.endings {
            if let Some(there) = here.read(ending)?.filter(|there| names(there, kind.id)) {
                let mut delete = vec!["delete".into(), here.path(ending), "/f".into()];
                // What another program has added since stays.
                if there.len() > 2 {
                    delete.push("/ve".into());
                }
                ours.push(delete);
            }
        }
        if here.has(kind.id) {
            ours.push(vec!["delete".into(), here.path(kind.id), "/f".into()]);
        }
    }
    let mut done = Done::default();
    for delete in &ours {
        reg(delete)?;
        done.changed = true;
    }
    for kind in &KINDS {
        done.changed |= take(&folder.join(kind.file))?;
    }
    Ok(done)
}

/// Whether the key of an ending names this kind.
fn names(there: &[String], id: &str) -> bool {
    there.get(1) == Some(&is(id))
}

/// The line of an export that gives a key its unnamed value.
fn is(value: &str) -> String {
    format!("@=\"{}\"", value.replace('\\', r"\\").replace('"', "\\\""))
}

/// Changes the registry.
fn reg(args: &[impl AsRef<std::ffi::OsStr>]) -> Result<(), String> {
    let done = printed(windows_program("reg.exe").args(args));
    done.map(drop).map_err(|e| format!("cannot change the registry: {e}"))
}

fn set(key: &str, value: &str) -> Result<(), String> {
    reg(&["add", key, "/ve", "/t", "REG_SZ", "/d", value, "/f"])
}

/// A key with kinds and endings, and the names of all that are in it.
struct Classes<'a> {
    key: &'a str,
    names: HashSet<String>,
}

impl Classes<'_> {
    /// Asks for the whole list. A question for one name would not do: `reg.exe` answers in the same way if there is no such
    /// key and if it could not look.
    fn of(key: &str) -> Result<Classes<'_>, String> {
        let list = printed(windows_program("reg.exe").args(["query", key]))
            .map_err(|e| format!("cannot read {key} in the registry, so nothing was changed: {e}"))?;
        // A line such as HKEY_CURRENT_USER\Software\Classes\.txt for each. The lines of values begin with blanks.
        let start = format!(r"{}\", below(key).to_ascii_lowercase());
        let list = String::from_utf8_lossy(&list).to_ascii_lowercase();
        let names = list.lines().filter(|line| line.starts_with("hkey_"));
        let names = names.filter_map(|line| below(line.trim_end()).strip_prefix(&start)).map(String::from);
        Ok(Classes { key, names: names.collect() })
    }

    fn path(&self, name: &str) -> String {
        format!(r"{}\{name}", self.key)
    }

    fn has(&self, name: &str) -> bool {
        self.names.contains(&name.to_ascii_lowercase())
    }

    /// The lines of an export of a key with all that is below it, or `None` if there is no such key. `reg query` would lose
    /// letters that the code page of the console does not have, and it translates "(Default)".
    fn read(&self, name: &str) -> Result<Option<Vec<String>>, String> {
        if !self.has(name) {
            return Ok(None);
        }
        let key = self.path(name);
        exported(&key)
            .map(Some)
            .map_err(|e| format!("cannot read {key} in the registry, so nothing was changed: {e}"))
    }
}

fn exported(key: &str) -> std::io::Result<Vec<String>> {
    let folder = env::temp_dir().join(crate::temporary("doom-icons")?);
    fs::create_dir(&folder)?;
    let file = folder.join("key.reg");
    // `reg export` first writes to a file in %TEMP% that it names after the clock, and two that run at the same time take
    // the same one: they fail, or one gets the key of the other. So each has a %TEMP% of its own.
    let mut export = windows_program("reg.exe");
    export.args(["export", key]).arg(&file).arg("/y").env("TEMP", &folder).env("TMP", &folder);
    let bytes = printed(&mut export).and_then(|_| fs::read(&file));
    let _ = fs::remove_dir_all(&folder);
    lines(key, &bytes?).ok_or_else(|| std::io::Error::other("reg.exe gave no answer to the question"))
}

/// The lines of an export, of which the first names the key. `None` if it is not the export of this key.
fn lines(key: &str, export: &[u8]) -> Option<Vec<String>> {
    let units: Vec<u16> = export.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    let text = String::from_utf16_lossy(&units);
    let lines: Vec<String> = text.lines().skip(1).filter(|line| !line.is_empty()).map(String::from).collect();
    let named = below(lines.first()?.strip_suffix(']')?);
    named.eq_ignore_ascii_case(below(key)).then_some(lines)
}

/// A key without its first part, which `reg.exe` takes as HKCU and writes as HKEY_CURRENT_USER.
fn below(key: &str) -> &str {
    key.split_once('\\').map_or("", |(_, below)| below)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key and a folder of a test, which both go away with it.
    struct Scratch {
        key: String,
        folder: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Scratch {
            // Not the process id: a test that was stopped leaves its key, and the system gives numbers out again.
            let name = crate::temporary(&format!("DoomIconTest-{name}")).unwrap();
            // Letters that no code page has together.
            let folder = env::temp_dir().join(&name).join("Jörg 中, 1").join("icons");
            let made = Scratch { key: format!(r"HKCU\Software\{name}"), folder };
            // The real one is always there.
            reg(&["add", &made.classes(), "/f"]).unwrap();
            made
        }

        fn classes(&self) -> String {
            format!(r"{}\Classes", self.key)
        }

        fn add(&self) -> (bool, Vec<String>) {
            let done = add_to(&self.classes(), &self.folder).unwrap();
            (done.changed, done.notes)
        }

        fn remove(&self) -> bool {
            remove_from(&self.classes(), &self.folder).unwrap().changed
        }

        fn read(&self, key: &str) -> Option<Vec<String>> {
            Classes::of(&self.classes()).unwrap().read(key).unwrap()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            assert!(self.key.starts_with(r"HKCU\Software\DoomIconTest-"));
            let _ = reg(&["delete", &self.key, "/f"]);
            let _ = fs::remove_dir_all(self.folder.ancestors().nth(2).unwrap());
        }
    }

    #[test]
    fn icons_are_added_once_and_leave_nothing_behind() {
        let s = Scratch::new("add");
        assert_eq!(s.add(), (true, vec![]));
        for (ending, id) in [(".doom", "source"), (".deployed", "sealed"), (".doomkey", "key")] {
            assert_eq!(s.read(ending).unwrap()[1..], [format!("@=\"DoomLang.{id}\"")]);
        }
        let source = s.read("DoomLang.source").unwrap();
        assert_eq!((source.len(), &*source[1]), (4, "@=\"Doom source file\""));
        assert!(source[3].ends_with("Jörg 中, 1\\\\icons\\\\source.ico,0\""), "{}", source[3]);
        assert_eq!(fs::read(s.folder.join("source.ico")).unwrap(), KINDS[0].icon);
        assert_eq!(s.add(), (false, vec![]));

        assert!(s.remove());
        assert_eq!(Classes::of(&s.classes()).unwrap().names.len(), 0);
        assert!(!s.folder.exists());
        assert!(!s.remove());
    }

    #[test]
    fn what_belongs_to_another_program_stays() {
        let s = Scratch::new("other");
        let key = |ending: &str| format!(r"{}\{ending}", s.classes());
        set(&key(".doom"), "Other.Game").unwrap();
        // A program can offer itself for an ending without a claim to it.
        reg(&["add", &format!(r"{}\OpenWithProgids", key(".doomed")), "/v", "Other.View", "/f"]).unwrap();
        let before = (s.read(".doom"), s.read(".doomed"));
        let (changed, notes) = s.add();
        assert!(changed);
        let left = |ending| format!("{ending} belongs to another program and was left alone");
        assert_eq!(notes, [left(".doom"), left(".doomed")]);
        assert_eq!((s.read(".doom"), s.read(".doomed")), before);

        // Added by somebody else to an ending of ours, or put in our place.
        reg(&["add", &format!(r"{}\OpenWithProgids", key(".doompack")), "/v", "Other.View", "/f"]).unwrap();
        set(&key(".doomkey"), "Other.Keys").unwrap();
        assert!(s.remove());
        assert_eq!((s.read(".doom"), s.read(".doomed")), before);
        assert_eq!(s.read(".doomkey").unwrap()[1], "@=\"Other.Keys\"");
        let pack = s.read(".doompack").unwrap();
        assert!(
            pack.len() == 3 && pack[1].ends_with("OpenWithProgids]") && pack[2].contains("Other.View"),
            "{pack:?}"
        );
        assert_eq!(s.read(".deployed"), None);
    }

    #[test]
    fn a_damaged_registration_is_repaired() {
        let s = Scratch::new("repair");
        s.add();
        set(&format!(r"{}\DoomLang.key\DefaultIcon", s.classes()), "gone.ico").unwrap();
        fs::write(s.folder.join("key.ico"), "").unwrap();
        assert_eq!(s.add(), (true, vec![]));
        assert_eq!(s.add(), (false, vec![]));
    }

    #[test]
    fn a_question_without_an_answer_changes_nothing() {
        let s = Scratch::new("silent");
        reg(&["delete", &s.classes(), "/f"]).unwrap();
        for done in [add_to(&s.classes(), &s.folder), remove_from(&s.classes(), &s.folder)] {
            assert!(done.is_err_and(|why| why.contains("so nothing was changed")));
        }
        assert!(!s.folder.exists());
        assert!(Classes::of(&s.classes()).is_err());

        let export = |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        let answer = export("\u{feff}Windows\r\n\r\n[HKEY_CURRENT_USER\\A\\.doom]\r\n@=\"x\"\r\n\r\n");
        assert_eq!(lines(r"HKCU\A\.doom", &answer).unwrap()[1..], ["@=\"x\""]);
        assert_eq!(lines(r"HKCU\B\.doom", &answer), None);
        assert_eq!(lines(r"HKCU\A\.doom", &answer[..60]), None);
        assert_eq!(lines(r"HKCU\A\.doom", &[]), None);
    }

    #[test]
    fn questions_at_the_same_time_get_their_own_answers() {
        let s = Scratch::new("many");
        let classes = s.classes();
        std::thread::scope(|scope| {
            for n in 0..4 {
                let key = format!(r"{classes}\.kind{n}");
                scope.spawn(move || {
                    set(&key, &format!("Kind.{n}")).unwrap();
                    for _ in 0..25 {
                        assert_eq!(exported(&key).unwrap()[1..], [is(&format!("Kind.{n}"))]);
                    }
                });
            }
        });
    }

    #[test]
    fn no_kind_says_what_opens_a_file() {
        let s = Scratch::new("open");
        s.add();
        for kind in &KINDS {
            let all = s.read(kind.id).unwrap().join("\n").to_lowercase();
            assert!(!all.contains("shell") && !all.contains("command") && !all.contains("clsid"), "{all}");
        }
    }
}
