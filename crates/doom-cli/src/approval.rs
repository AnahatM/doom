//! Who approved the rules of the Doomfile (SPEC.md section 12.4), or those of a Deployfile (section 13.5).
//!
//! Someone who writes code, such as an agent, can usually also write the Doomfile next to it. An approval
//! is a signature on the rules: what `[grants]`, `[limits]` and `[trust]` say. It counts for as long as the
//! rules stay the same. It binds a writer who can change every file here only if the key of the approver is
//! named from outside, with `--approver` or `DOOM_APPROVER`.

use crate::{deployfile, doomfile, keys, read_up_to};
use doom_code::{hex, key_id, unhex, ED25519};
use doom_judge::PublicKey;
use ed25519_dalek::Signer as _;
use serde_json::Value;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) const NAMES: [&str; 2] = [Of::Package.name(), Of::Server.name()];
const APPROVER: &str = "DOOM_APPROVER";
const MAX_SIZE: usize = 1024;

/// Whose rules. An approval of one kind is never one of the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Of {
    Package,
    Server,
}

impl Of {
    /// The file with the rules.
    const fn file(self) -> &'static str {
        match self {
            Of::Package => doomfile::NAME,
            Of::Server => deployfile::NAME,
        }
    }

    /// The file with the approval.
    pub const fn name(self) -> &'static str {
        match self {
            Of::Package => "Doomfile.approval",
            Of::Server => "Deployfile.approval",
        }
    }

    const fn kind(self) -> &'static str {
        match self {
            Of::Package => "doom-approval",
            Of::Server => "doom-server-approval",
        }
    }

    /// What is signed. No artifact begins like this, so a signature on one is never one on the other.
    fn text(self, rules: &Value) -> Result<String, String> {
        let rules = doom_code::canonical(rules).ok_or("the rules cannot be written down")?;
        Ok(format!("{} 1\n{rules}", self.kind()))
    }

    /// Signs the rules as they are now, and returns the id of the key.
    pub fn approve(self, rules: &Value, key: &Path) -> Result<String, String> {
        let key = keys::private(key)?;
        let public = key.verifying_key().to_bytes();
        let sig = key.sign(self.text(rules)?.as_bytes()).to_bytes();
        let line = format!("{} {ED25519} {} {}\n", self.kind(), hex(&public), hex(&sig));
        std::fs::write(self.name(), line).map_err(|e| format!("cannot write {}: {e}", self.name()))?;
        Ok(key_id(&public))
    }

    /// What is in the file, or `None` if there is no approval.
    fn read(self) -> Result<Option<Approval>, String> {
        let name = self.name();
        let bytes = match read_up_to(Path::new(name), MAX_SIZE) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("cannot read {name}: {e}")),
            Ok(bytes) => bytes.unwrap_or_default(),
        };
        let text = String::from_utf8(bytes).unwrap_or_default();
        let line = text.strip_suffix('\n').map_or(text.as_str(), |l| l.strip_suffix('\r').unwrap_or(l));
        let found = match line.split(' ').collect::<Vec<_>>().as_slice() {
            [kind, ED25519, key, sig] if *kind == self.kind() => unhex(key).zip(unhex(sig)),
            _ => None,
        };
        found.map(Some).ok_or_else(|| format!("{name} is malformed"))
    }

    /// Who approved the rules here, if anybody did. An error says why they may not be used. `asked` is the
    /// key given on the command line, and `rules` is `None` if there is no file with rules.
    pub fn check(
        self,
        rules: Option<&dyn Fn() -> Result<Value, String>>,
        asked: Option<&Path>,
    ) -> Result<Option<String>, String> {
        let (file, name) = (self.file(), self.name());
        let outside = approver_outside();
        // Neither replaces the other: whoever can choose the options may not be the one who set the variable.
        let approvers = outside.as_deref().into_iter().chain(asked).map(keys::public);
        let approvers = approvers.collect::<Result<Vec<_>, _>>()?;
        let Some(rules) = rules else {
            return match approvers.first() {
                Some(_) => Err(format!("there is no {file} here whose rules key could have approved")),
                None => Ok(None),
            };
        };
        let Some((key, sig)) = self.read()? else {
            return match approvers.first() {
                Some(a) => Err(format!("the key {} has not approved the rules of the {file}", a.id())),
                None => Ok(None),
            };
        };
        let key = PublicKey::new(&key).ok_or_else(|| format!("{name} has an unsafe key"))?;
        if let Some(other) = approvers.iter().find(|a| **a != key) {
            return Err(format!("the key {} approved the rules, and not {}", key.id(), other.id()));
        }
        if !key.verifies(self.text(&rules()?)?.as_bytes(), &sig) {
            let why = format!("the rules of the {file} are not the ones that were approved");
            return Err(format!("{why}; whoever holds the key {} can run doom approve", key.id()));
        }
        Ok(Some(key.id().into()))
    }
}

/// A public key and its signature.
type Approval = ([u8; 32], [u8; 64]);

/// The key file that the environment names, if it names one.
pub(crate) fn approver_outside() -> Option<PathBuf> {
    std::env::var_os(APPROVER).filter(|k| !k.is_empty()).map(PathBuf::from)
}

/// Why the rules of the Doomfile here may not be used.
pub(crate) fn refuses(rules: Option<&doomfile::Doomfile>, asked: Option<&Path>) -> Option<String> {
    let value = || rules.map_or(Ok(Value::Null), doomfile::Doomfile::rules);
    Of::Package.check(rules.is_some().then_some(&value), asked).err()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn an_approval_of_one_kind_is_never_one_of_the_other() {
        let rules = serde_json::json!({ "grants": {} });
        assert_eq!(Of::Package.text(&rules).unwrap(), "doom-approval 1\n{\"grants\":{}}");
        assert_eq!(Of::Server.text(&rules).unwrap(), "doom-server-approval 1\n{\"grants\":{}}");
    }
}
