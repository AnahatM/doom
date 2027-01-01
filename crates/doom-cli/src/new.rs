//! `doom new` (SPEC.md section 2.6): a small package to begin with.

use crate::dependencies;
use crate::library::Library;
use std::io::Write;
use std::path::Path;

/// What the package is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Plain,
    /// Pages, a form and a database.
    Web,
    /// Accounts and private records.
    Login,
    /// JSON, and tokens for its clients.
    Api,
    /// Reads files and writes a report.
    Tool,
}

type File = (&'static str, &'static str);

macro_rules! files {
    ($kind:literal: $($name:literal),*) => {
        &[$(($name, include_str!(concat!("../templates/", $kind, "/", $name)))),*]
    };
}

/// In every package.
const COMMON: [File; 2] = [
    ("AGENTS.md", include_str!("../templates/AGENTS.md")),
    // A private key does not belong into a repository.
    (".gitignore", include_str!("../templates/gitignore")),
];

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Plain, Kind::Web, Kind::Login, Kind::Api, Kind::Tool];

    fn files(self) -> &'static [File] {
        match self {
            Kind::Plain => files!("plain": "Doomfile", "src/main.doom", "src/main_test.doom", "README.md"),
            Kind::Web => {
                files!("web": "Doomfile", "src/main.doom", "src/board.doom", "src/main_test.doom", "README.md")
            }
            Kind::Login => {
                files!("login": "Doomfile", "src/main.doom", "src/notes.doom",
                "src/main_test.doom", "README.md")
            }
            Kind::Api => files!("api": "Doomfile", "src/main.doom", "src/clients.doom", "src/tasks.doom",
                "src/main_test.doom", "README.md"),
            Kind::Tool => files!("tool": "Doomfile", "src/main.doom", "src/sales.doom", "src/main_test.doom",
                "data/sales.csv", "README.md"),
        }
    }

    /// The library for its pages, if it has any.
    fn library(self) -> Option<&'static Library> {
        matches!(self, Kind::Web | Kind::Login).then(|| Library::named(Path::new("ui"))).flatten()
    }

    /// What to run first.
    pub fn next(self, name: &str) -> String {
        match self {
            Kind::Plain => "doom dev --input name=Ann".into(),
            Kind::Web => "doom dev --db board.sqlite".into(),
            Kind::Login => "doom dev --db notes.sqlite --sessions notes.sessions --mail-folder mail".into(),
            Kind::Api => {
                format!("doom test\n    doom build\nand set DOOM_SECRET_TOKEN_KEY, as {name}/README.md says")
            }
            Kind::Tool => "doom test\n    doom dev --input file=sales".into(),
        }
    }
}

/// Writes the files into a new directory and gives their names.
pub(crate) fn create(name: &str, kind: Kind) -> Result<Vec<String>, String> {
    // It becomes a directory, a file and an entry of the Doomfile.
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
    if !name.starts_with(|c: char| c.is_ascii_alphabetic()) || !name.bytes().all(plain) || name.len() > 64 {
        return Err(
            "a package has a name of at most 64 letters, digits, '-' and '_' that begins with a letter"
                .into(),
        );
    }
    let dir = Path::new(name);
    let failed = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::AlreadyExists => format!("'{name}' is already here; nothing was changed"),
        _ => format!("cannot create '{name}': {e}"),
    };
    // Fails if there is anything of this name, also a link.
    std::fs::create_dir(dir).map_err(failed)?;
    let mut made = Vec::new();
    let (library, pinned) = kind.library().map(dependencies::beforehand).unwrap_or_default();
    // The same ends of lines, however the source of Doom was checked out.
    let plain = |text: &str| text.replace("\r\n", "\n");
    let own = kind.files().iter().chain(&COMMON).map(|(file, text)| {
        // The Doomfile comes first, and it says what the library may do.
        let more =
            if *file == "Doomfile" && !pinned.is_empty() { format!("\n{pinned}") } else { String::new() };
        ((*file).to_string(), plain(text).replace("NAME", name) + &more)
    });
    let library = library.into_iter().map(|(file, text)| (file, plain(text)));
    for (file, text) in own.chain(library) {
        let path = dir.join(&file);
        path.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(failed)?;
        std::fs::File::create_new(path).and_then(|mut f| f.write_all(text.as_bytes())).map_err(failed)?;
        made.push(file);
    }
    if kind == Kind::Tool {
        std::fs::create_dir(dir.join("out")).map_err(failed)?;
    }
    Ok(made)
}
