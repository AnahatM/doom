//! Which files a tool may touch: those below the folder that the server was started for, and nothing that a link
//! leads to.

use crate::confined::{follow, regular, Stopped, OUTSIDE};
use crate::doomfile::{self, Doomfile};
use crate::finding::Finding;
use crate::{deploy, is_source, package};
use std::path::{Path, PathBuf};

/// Something that a tool looks at, and the folder whose rules count for it.
#[derive(Debug)]
pub(super) struct Place {
    /// The package, or the folder of the file, without links.
    pub home: PathBuf,
    /// The file, relative to `home`. Nothing if this is about the whole package.
    pub file: Option<PathBuf>,
    /// `home` as the client knows it.
    pub folder: String,
}

/// The place that a client names. `root` has no links.
pub(super) fn find(root: &Path, path: Option<&str>) -> Result<Place, String> {
    let named = path.unwrap_or(".");
    let found = follow(root, Path::new(named)).map_err(|why| match why {
        Stopped::Outside => OUTSIDE.into(),
        Stopped::Nothing => format!("there is nothing at {named:?}"),
    })?;
    if found.is_dir() {
        if !regular(&found.join(doomfile::NAME)) {
            return Err(format!(
                "there is no Doomfile in {named:?}; give a folder that has one, or a .doom file"
            ));
        }
        return placed(root, found, None);
    }
    let known = is_source(&found)
        || deploy::has_extension(&found, "doomed")
        || deploy::has_extension(&found, deploy::PACKAGE);
    if !known {
        return Err("a tool takes a folder with a Doomfile, a .doom file, or for review an artifact".into());
    }
    let own = found.parent().unwrap_or(root);
    let inside = own.ancestors().take_while(|d| d.starts_with(root));
    let package = inside.into_iter().find(|d| is_source(&found) && regular(&d.join(doomfile::NAME)));
    let home = package.unwrap_or(own).to_path_buf();
    let file = found.strip_prefix(&home).map_err(|_| OUTSIDE)?.to_path_buf();
    placed(root, home, Some(file))
}

fn placed(root: &Path, home: PathBuf, file: Option<PathBuf>) -> Result<Place, String> {
    let folder = home.strip_prefix(root).map_err(|_| OUTSIDE)?.to_string_lossy().replace('\\', "/");
    let folder = if folder.is_empty() { ".".into() } else { folder };
    Ok(Place { home, file, folder })
}

impl Place {
    /// Goes to the folder, and gives its rules. All that will be read from there was looked at: a package can name
    /// other folders, and each could be a link.
    pub fn enter(&self, root: &Path) -> Result<Option<Doomfile>, Vec<Finding>> {
        let error = |msg: &str| vec![Finding::error(msg)];
        std::env::set_current_dir(&self.home).map_err(|e| error(&e.to_string()))?;
        for name in [doomfile::NAME, crate::approval::NAMES[0]] {
            if std::fs::symlink_metadata(name).is_ok_and(|m| !m.is_file()) {
                return Err(error(&format!("{name} is not a regular file")));
            }
        }
        let rules = doomfile::here().map_err(crate::in_doomfile)?;
        let Some(found) = &rules else { return Ok(None) };
        let below = |p: &Path| follow(root, &self.home.join(p)).is_ok();
        let folders = found.dependencies.iter().map(|d| d.path.as_path());
        let folder = found.entry.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        if !below(&found.entry) || !regular(&found.entry) || !folders.chain([folder]).all(below) {
            let what = "the entry or a dependency of the Doomfile is missing or leads out of the folder that this server may use";
            return Err(error(what));
        }
        Ok(rules)
    }

    /// The file to check, or nothing for the whole package. A module of a package has no `main`, and only the
    /// package says whether it is right.
    pub fn entry(&self, rules: Option<&Doomfile>) -> Option<PathBuf> {
        let file = self.file.clone()?;
        let module = rules.is_some_and(|r| r.entry.parent() == file.parent())
            && !crate::testing::is_test(&file)
            && rules.is_some_and(|r| {
                package::load(&r.entry, Some(r), package::Sources::Disk)
                    .map_or(true, |p| p.files.iter().any(|f| f.path == file))
            });
        (!module).then_some(file)
    }
}
