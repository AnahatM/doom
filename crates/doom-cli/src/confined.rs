//! Keeps a process that works for a coding agent inside of one folder (SPEC.md section 2.11).
//!
//! A folder can hold links, and a Doomfile names files. So each path is followed one step after the other, and
//! the first step that leads out ends it. What is there was never touched, so no answer can tell anything
//! about it.

use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

/// Links that lead to links, before this is a circle.
const MOST_LINKS: usize = 40;

struct Limits {
    /// Without links.
    root: PathBuf,
    /// Files elsewhere that the operator named, and no client.
    named: Vec<PathBuf>,
}

static LIMITS: OnceLock<Limits> = OnceLock::new();

/// From now on this process reads only below `root`, which has no links, and these files.
pub(crate) fn begin(root: &Path, named: impl IntoIterator<Item = PathBuf>) {
    let _ = LIMITS.set(Limits { root: root.into(), named: named.into_iter().collect() });
}

/// Why a path is not followed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Stopped {
    Outside,
    /// Nothing has this name, and it would be inside.
    Nothing,
}

pub(crate) const OUTSIDE: &str = "this path leads out of the folder that this server may use";

/// How Windows writes a path that was looked up, and drives in small and large letters.
fn plain(path: &str) -> String {
    if let Some(shared) = path.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{shared}");
    }
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    match path.split_once(':') {
        Some((drive, rest)) if drive.len() == 1 => format!("{}:{rest}", drive.to_uppercase()),
        _ => path.into(),
    }
}

/// The path from `root`, if it does not lead out from `from`, which is a path below it. This looks at the text
/// alone.
fn relative(root: &Path, from: &Path, path: &Path) -> Result<PathBuf, Stopped> {
    let (text, root) = (plain(&path.to_string_lossy()), plain(&root.to_string_lossy()));
    // Asking for the name of another computer already tells it something.
    if (text.starts_with("\\\\") || text.starts_with("//")) && !Path::new(&text).starts_with(&root) {
        return Err(Stopped::Outside);
    }
    let path = Path::new(&text);
    let (mut out, rest) = if path.is_absolute() {
        (PathBuf::new(), path.strip_prefix(root).map_err(|_| Stopped::Outside)?)
    } else {
        (from.to_path_buf(), path)
    };
    for part in rest.components() {
        match part {
            Component::CurDir => {}
            // A colon names a drive or a hidden part of a file on Windows.
            Component::Normal(name) if !(cfg!(windows) && name.to_string_lossy().contains(':')) => {
                out.push(name);
            }
            Component::ParentDir if out.pop() => {}
            _ => return Err(Stopped::Outside),
        }
    }
    Ok(out)
}

/// The file or folder at `path`, without links. `root` has none, and a path that is not absolute begins there.
pub(crate) fn follow(root: &Path, path: &Path) -> Result<PathBuf, Stopped> {
    let mut left = relative(root, Path::new(""), path)?;
    'again: for _ in 0..=MOST_LINKS {
        let mut done = PathBuf::new();
        let parts: Vec<OsString> = left.iter().map(OsString::from).collect();
        for (nth, part) in parts.iter().enumerate() {
            let here = root.join(&done).join(part);
            let found = std::fs::symlink_metadata(&here).map_err(|_| Stopped::Nothing)?;
            if found.file_type().is_symlink() {
                let to = std::fs::read_link(&here).map_err(|_| Stopped::Outside)?;
                left = relative(root, &done, &to)?;
                left.extend(parts.iter().skip(nth + 1));
                continue 'again;
            }
            done.push(part);
        }
        return Ok(root.join(done));
    }
    Err(Stopped::Outside)
}

/// Where to read this file. Only a process with limits has to look.
pub(crate) fn file(path: &Path) -> io::Result<PathBuf> {
    let Some(limits) = LIMITS.get() else { return Ok(path.into()) };
    if limits.named.iter().any(|named| named == path) {
        return Ok(path.into());
    }
    let here = std::env::current_dir()?.join(path);
    let found = follow(&limits.root, &here).map_err(|why| match why {
        Stopped::Outside => io::Error::new(ErrorKind::PermissionDenied, OUTSIDE),
        Stopped::Nothing => io::Error::new(ErrorKind::NotFound, "there is nothing of this name"),
    })?;
    if std::fs::symlink_metadata(&found)?.is_file() {
        Ok(found)
    } else {
        Err(io::Error::new(ErrorKind::PermissionDenied, "this is not a regular file"))
    }
}

/// Whether this process may look into a folder, which has no links.
pub(crate) fn allows(folder: &Path) -> bool {
    LIMITS.get().is_none_or(|limits| folder.starts_with(&limits.root))
}

/// Whether there is a regular file. A link is none, wherever it leads.
pub(crate) fn regular(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn no_text_leads_out() {
        let root = std::env::temp_dir().canonicalize().unwrap();
        let relative = |path: &str| relative(&root, Path::new(""), Path::new(path));
        for bad in ["..", "../x", "a/../../x", "/", "//server/share", "\\\\server\\share", "/etc/passwd"] {
            assert!(relative(bad).is_err(), "{bad}");
        }
        if cfg!(windows) {
            for bad in ["C:x", "C:\\Windows", "a.doom:hidden.doom", "\\Windows"] {
                assert!(relative(bad).is_err(), "{bad}");
            }
        }
        assert_eq!(relative("a/./b/../c.doom").unwrap(), Path::new("a").join("c.doom"));
        let whole = root.join("a.doom");
        assert_eq!(relative(whole.to_str().unwrap()).unwrap(), Path::new("a.doom"));
        assert_eq!(follow(&root, Path::new("surely/not/there")), Err(Stopped::Nothing));
    }
}
