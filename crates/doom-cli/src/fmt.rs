//! `doom fmt` (SPEC.md section 2.4).

use crate::finding::Finding;
use crate::{is_source, package, temporary};
use std::io;
use std::path::{Path, PathBuf};

/// Gives these files the usual layout and returns those that had another one. With `check`, only says
/// which they are. If one of them cannot be read or parsed, none is changed.
pub(crate) fn format(files: &[PathBuf], check: bool) -> Result<Vec<PathBuf>, Vec<Finding>> {
    let mut changed = Vec::new();
    let mut problems = Vec::new();
    for file in files {
        match read(file) {
            Ok((before, after)) if before != after => changed.push((file, after)),
            Ok(_) => {}
            Err(problem) => problems.push(problem),
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    if !check {
        for (file, text) in &changed {
            let failed = |e| vec![Finding::error(format!("cannot write {}: {e}", file.display()))];
            replace(file, text).map_err(failed)?;
        }
    }
    Ok(changed.into_iter().map(|(file, _)| file.clone()).collect())
}

fn read(file: &Path) -> Result<(String, String), Finding> {
    if !is_source(file) {
        return Err(Finding::error(format!("{} is not a .doom file", file.display())));
    }
    if std::fs::symlink_metadata(file).is_ok_and(|m| !m.is_file()) {
        return Err(Finding::error(format!("{} is not a regular file", file.display())));
    }
    let text = package::text(file, &mut package::MAX_SOURCE.clone())?;
    let after = doom_syntax::format(&text).map_err(|e| Finding::new(file, e.line, "B001", &e.msg))?;
    Ok((text, after))
}

/// Puts a complete new file in the place of the old one, so that nothing is lost if this is interrupted.
pub(crate) fn replace(file: &Path, text: &str) -> io::Result<()> {
    let new = file.with_file_name(temporary("doom-fmt")?);
    let written = std::fs::File::create_new(&new)
        .and_then(|mut f| io::Write::write_all(&mut f, text.as_bytes()))
        .and_then(|()| std::fs::set_permissions(&new, std::fs::metadata(file)?.permissions()))
        .and_then(|()| std::fs::rename(&new, file));
    if written.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    written
}
