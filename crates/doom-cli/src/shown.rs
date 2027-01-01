//! How paths are written in messages: with `/` on every system, so that they look the same everywhere and as in a
//! `Doomfile`, and can be copied into any shell.

use std::path::Path;

pub(crate) trait Shown {
    fn shown(&self) -> String;
}

impl Shown for Path {
    fn shown(&self) -> String {
        let text = self.to_string_lossy();
        if !cfg!(windows) {
            // There a file can have a `\` in its name.
            return text.into_owned();
        }
        // What the system puts before a path that it has looked up itself.
        text.strip_prefix(r"\\?\").filter(|t| !t.starts_with("UNC")).unwrap_or(&text).replace('\\', "/")
    }
}
