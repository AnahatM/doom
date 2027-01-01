//! Icons in the file managers of Linux and its relatives, by the rules of freedesktop.org: a description of the kinds of
//! files, and a picture for each kind in the theme that every other theme falls back to.

use super::{put, take, Done};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;
use std::{env, io};

/// Stands in the description, so that it can be told from one of another program.
const OURS: &str = "Written by doom icons.";

/// Every kind is a sort of plain text, so what opened these files before still does.
const DESCRIPTION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!-- Written by doom icons. The same command takes it away with the option remove. -->
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="text/x-doom-lang">
    <comment>Doom source file</comment>
    <sub-class-of type="text/plain"/>
    <icon name="doom-lang-source"/>
    <glob pattern="*.doom"/>
  </mime-type>
  <mime-type type="application/x-doom-lang-sealed">
    <comment>Sealed Doom program</comment>
    <sub-class-of type="text/plain"/>
    <icon name="doom-lang-sealed"/>
    <glob pattern="*.doomed"/>
    <glob pattern="*.deployed"/>
    <glob pattern="*.doompack"/>
  </mime-type>
  <mime-type type="text/x-doom-lang-project">
    <comment>Doom project file</comment>
    <sub-class-of type="text/plain"/>
    <icon name="doom-lang-project"/>
    <glob pattern="Doomfile"/>
    <glob pattern="Deployfile"/>
  </mime-type>
  <mime-type type="text/x-doom-lang-key">
    <comment>Doom key</comment>
    <sub-class-of type="text/plain"/>
    <icon name="doom-lang-key"/>
    <glob pattern="*.doomkey"/>
    <glob pattern="*.doomkey.pub"/>
  </mime-type>
</mime-info>
"#;

/// The pictures of one kind: the size as the theme names it, the ending of the file, and the file.
macro_rules! pictures {
    ($kind:literal) => {
        [
            ("16x16", "png", include_bytes!(concat!("../../../../docs/assets/icons/", $kind, "-16.png"))),
            ("24x24", "png", include_bytes!(concat!("../../../../docs/assets/icons/", $kind, "-24.png"))),
            ("32x32", "png", include_bytes!(concat!("../../../../docs/assets/icons/", $kind, "-32.png"))),
            ("48x48", "png", include_bytes!(concat!("../../../../docs/assets/icons/", $kind, "-48.png"))),
            ("64x64", "png", include_bytes!(concat!("../../../../docs/assets/icons/", $kind, "-64.png"))),
            ("128x128", "png", include_bytes!(concat!("../../../../docs/assets/icons/", $kind, "-128.png"))),
            ("scalable", "svg", include_bytes!(concat!("../../../../docs/assets/icons/", $kind, ".svg"))),
        ]
    };
}

type Picture = (&'static str, &'static str, &'static [u8]);

const KINDS: [(&str, [Picture; 7]); 4] = [
    ("source", pictures!("source")),
    ("sealed", pictures!("sealed")),
    ("project", pictures!("project")),
    ("key", pictures!("key")),
];

pub(super) const SHOWN: &str =
    "files of Doom have their icons now. A file manager that is open shows them after a restart";

pub(super) fn add() -> Result<Done, String> {
    let data = data()?;
    let description = description(&data);
    if ours(&description)? == Some(false) {
        return Err(format!("{} belongs to another program, so nothing was changed", description.display()));
    }
    let mut done = Done::default();
    for (path, content) in icons(&data) {
        done.changed |= put(&path, content)?;
    }
    if put(&description, DESCRIPTION.as_bytes())? {
        done.changed = true;
    }
    if done.changed && !refresh(&data) {
        done.notes.push("update-mime-database is not here. File managers see the icons once shared-mime-info is installed and doom icons runs again".into());
    }
    Ok(done)
}

pub(super) fn remove() -> Result<Done, String> {
    let data = data()?;
    let description = description(&data);
    let ours = ours(&description)?;
    let mut done = Done::default();
    for (path, _) in icons(&data) {
        done.changed |= take(&path)?;
    }
    if ours == Some(true) {
        fs::remove_file(&description).map_err(|e| format!("cannot remove {}: {e}", description.display()))?;
        done.changed = true;
    }
    if done.changed {
        refresh(&data);
    }
    Ok(done)
}

/// The folder for the data of this user.
fn data() -> Result<PathBuf, String> {
    // The rules say that a path which is not absolute counts as none.
    let named = |name| env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let home = || named("HOME").map(|home| home.join(".local/share"));
    named("XDG_DATA_HOME").or_else(home).ok_or_else(|| "HOME does not name a folder".into())
}

fn description(data: &Path) -> PathBuf {
    data.join("mime/packages/doom.xml")
}

/// Whether the description is ours, or `None` if there is none. One that cannot be read is neither.
fn ours(description: &Path) -> Result<Option<bool>, String> {
    match fs::read(description) {
        Ok(text) => Ok(Some(text.windows(OURS.len()).any(|part| part == OURS.as_bytes()))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {}, so nothing was changed: {e}", description.display())),
    }
}

fn theme(data: &Path) -> PathBuf {
    data.join("icons/hicolor")
}

fn icons(data: &Path) -> impl Iterator<Item = (PathBuf, &'static [u8])> {
    let theme = theme(data);
    KINDS
        .into_iter()
        .flat_map(|(kind, pictures)| pictures.map(|(size, ending, picture)| (kind, size, ending, picture)))
        .map(move |(kind, size, ending, picture)| {
            (theme.join(size).join("mimetypes").join(format!("doom-lang-{kind}.{ending}")), picture)
        })
}

/// Tells the programs that read these folders. Answers whether the kinds of files are known now.
fn refresh(data: &Path) -> bool {
    let theme = theme(data);
    // Without a cache, the time of the folder says that something is new. A cache is only renewed, because one that we
    // made would hide icons that other programs add later.
    if theme.join("icon-theme.cache").exists() {
        ran(Command::new("gtk-update-icon-cache").args(["-q", "-f", "-t"]).arg(&theme));
    } else {
        let _ = File::open(&theme).and_then(|folder| folder.set_modified(SystemTime::now()));
    }
    ran(Command::new("update-mime-database").arg(data.join("mime")))
}

fn ran(command: &mut Command) -> bool {
    let done: io::Result<_> =
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    done.is_ok_and(|status| status.success())
}
