//! What `doom run` is told about mail (SPEC.md section 14.13).

use crate::shown::Shown;
use clap::Args;
use std::path::{Path, PathBuf};

#[derive(Args)]
pub(crate) struct Mailing {
    /// Write each mail into this folder instead of sending it, to try things out on this computer
    #[arg(long, value_name = "FOLDER", conflicts_with = "mail_roots")]
    mail_folder: Option<PathBuf>,
    /// Believe only the authorities in this file who the mail server is, and not the usual ones
    #[arg(long, value_name = "CERTIFICATES")]
    mail_roots: Option<PathBuf>,
}

impl Mailing {
    pub fn given(&self) -> bool {
        self.mail_folder.is_some() || self.mail_roots.is_some()
    }

    /// The folder, and who may say who the mail server is.
    pub fn read(self) -> Result<(Option<PathBuf>, Option<doom_vm::Roots>), String> {
        let roots = self.mail_roots.map(|path| authorities(&path)).transpose()?;
        Ok((self.mail_folder, roots))
    }
}

fn authorities(path: &Path) -> Result<doom_vm::Roots, String> {
    const MOST: usize = 1024 * 1024;
    let read = crate::read_up_to(path, MOST).map_err(|e| format!("cannot read {}: {e}", path.shown()))?;
    let bytes = read.ok_or_else(|| format!("{} is too large", path.shown()))?;
    doom_vm::Roots::read(&bytes).map_err(|why| format!("{}: {why}", path.shown()))
}
