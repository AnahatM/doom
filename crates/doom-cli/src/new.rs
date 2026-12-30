//! `doom new` (SPEC.md section 2.6): a small package to begin with.

use std::io::Write;
use std::path::Path;

const DOOMFILE: &str = r#"[package]
name = "NAME"
version = "0.1.0"
entry = "src/main.doom"

# What this package may do, whatever its source says. Each of its modules also has to say 'needs'.
[grants]
"#;

const MAIN: &str = r#"module main

// 'pub', so that the tests in main_test.doom can call it.
pub fn greeting(name: Str) -> Str {
    let name = text.trim(name)
    if name == "" { return "Hello!" }
    return "Hello, {name}!"
}

fn main() {
    print(greeting(input("name")))
}
"#;

const TEST: &str = r#"module main_test
import main

fn test_it_greets_by_name() -> Bool {
    return main.greeting(" Ann ") == "Hello, Ann!"
}

fn test_it_greets_somebody_without_a_name() -> Bool {
    return main.greeting("") == "Hello!"
}

// A test with parameters runs a hundred times, each time with other values.
fn test_everybody_is_greeted(name: Str) -> Bool {
    return text.starts_with(main.greeting(name), "Hello")
}
"#;

const IGNORED: &str = "*.doomed\n*.doomkey\n*.doompack\n*.deployed\n";

const FILES: [(&str, &str); 4] = [
    ("Doomfile", DOOMFILE),
    ("src/main.doom", MAIN),
    ("src/main_test.doom", TEST),
    // A private key does not belong into a repository.
    (".gitignore", IGNORED),
];

/// Writes the files into a new directory and gives their names.
pub(crate) fn create(name: &str) -> Result<Vec<&'static str>, String> {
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
    std::fs::create_dir(dir.join("src")).map_err(failed)?;
    for (file, text) in FILES {
        let made = std::fs::File::create_new(dir.join(file));
        made.and_then(|mut f| f.write_all(text.replace("NAME", name).as_bytes())).map_err(failed)?;
    }
    Ok(FILES.iter().map(|(file, _)| *file).collect())
}
