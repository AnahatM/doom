//! Ed25519 key files (SPEC.md section 13): one line of text that says which half of a key it holds.

use crate::read_up_to;
use crate::shown::Shown;
use doom_code::{hex, key_id, unhex, ED25519};
use doom_judge::PublicKey;
use ed25519_dalek::SigningKey;
#[cfg(windows)]
use std::ffi::OsStr;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const PRIVATE: &str = "doomkey-private";
const PUBLIC: &str = "doomkey-public";
const MAX_SIZE: usize = 1024;

/// Whether a path has the name of a key file, which nothing but `keygen` may write.
pub(crate) fn is_key(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    name.ends_with(".doomkey") || name.ends_with(".doomkey.pub")
}

/// Creates `<name>.doomkey` and `<name>.doomkey.pub`, and returns their paths and the key id.
pub(crate) fn generate(name: &Path) -> Result<(PathBuf, PathBuf, String), String> {
    if name.file_name().is_none() || is_key(name) {
        return Err("give the name of the key without an extension".into());
    }
    let with = |extension: &str| {
        let mut path = OsString::from(name);
        path.push(extension);
        PathBuf::from(path)
    };
    let (private, public) = (with(".doomkey"), with(".doomkey.pub"));
    let cannot = |path: &Path, e: io::Error| format!("cannot create {}: {e}", path.shown());

    let mut seed = [0; 32];
    getrandom::fill(&mut seed).map_err(|e| format!("the system gave no random numbers: {e}"))?;
    let key = SigningKey::from_bytes(&seed).verifying_key().to_bytes();

    // An existing file is never replaced: artifacts signed with that key could no longer be checked.
    let mut private_file = create_private(&private).map_err(|e| cannot(&private, e))?;
    let written = write_line(&mut private_file, PRIVATE, &seed).map_err(|e| cannot(&private, e));
    drop(private_file);
    let written = written.and_then(|()| {
        let file = OpenOptions::new().write(true).create_new(true).open(&public);
        let mut file = file.map_err(|e| cannot(&public, e))?;
        write_line(&mut file, PUBLIC, &key).map_err(|e| {
            let _ = fs::remove_file(&public);
            cannot(&public, e)
        })
    });
    if let Err(e) = written {
        let _ = fs::remove_file(&private);
        return Err(e);
    }
    Ok((private, public, key_id(&key)))
}

fn write_line(file: &mut File, kind: &str, key: &[u8; 32]) -> io::Result<()> {
    file.write_all(format!("{kind} {ED25519} {}\n", hex(key)).as_bytes())?;
    file.sync_all()
}

/// Runs a program that comes with Windows and returns what it prints.
#[cfg(windows)]
fn tool(name: &str, args: &[&OsStr]) -> io::Result<Vec<u8>> {
    printed(windows_program(name).args(args))
}

#[cfg(windows)]
pub(crate) fn windows_program(name: &str) -> std::process::Command {
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()));
    std::process::Command::new(system.join("System32").join(name))
}

/// What a program prints, if it succeeds.
#[cfg(windows)]
pub(crate) fn printed(command: &mut std::process::Command) -> io::Result<Vec<u8>> {
    let out = command.output()?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        let name = Path::new(command.get_program()).file_name().unwrap_or_default().to_string_lossy();
        Err(io::Error::other(format!("{name} failed")))
    }
}

/// Creates a file that only its owner can read, before anything is written to it. If that is not
/// possible there is no file.
pub(crate) fn create_private(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    // Nobody else can open the file while its permissions are being set.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    let file = options.open(path)?;
    match owner_only(path).and_then(|()| is_private(path, &file)) {
        Ok(true) => Ok(file),
        other => {
            drop(file);
            let _ = fs::remove_file(path);
            Err(other.err().unwrap_or_else(|| io::Error::other("this folder cannot keep a file private")))
        }
    }
}

/// Whether only its owner can read a file. Some file systems ignore the permissions that a file is created
/// with, so this looks at the result.
#[cfg(unix)]
pub(crate) fn is_private(_: &Path, file: &File) -> io::Result<bool> {
    use std::os::unix::fs::PermissionsExt;
    Ok(file.metadata()?.permissions().mode() & 0o077 == 0)
}

#[cfg(windows)]
pub(crate) fn is_private(path: &Path, _: &File) -> io::Result<bool> {
    let found = tool("icacls.exe", &[std::path::absolute(path)?.as_ref()])?;
    let found = String::from_utf8_lossy(&found);
    Ok(found.matches(":(").count() == 1 && found.contains(":(F)"))
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn is_private(_: &Path, _: &File) -> io::Result<bool> {
    Ok(false)
}

/// A file is created with these permissions already.
#[cfg(not(windows))]
fn owner_only(_: &Path) -> io::Result<()> {
    Ok(())
}

/// A new file inherits the permissions of its folder. This replaces them with one entry, for the
/// current user, using the tools of Windows because the standard library has no access to them.
#[cfg(windows)]
fn owner_only(path: &Path) -> io::Result<()> {
    let tool = |name: &str, args: &[&OsStr]| -> io::Result<String> {
        tool(name, args).map(|out| String::from_utf8_lossy(&out).into_owned())
    };
    let path = std::path::absolute(path)?;
    // "PC\user","S-1-5-21-..."
    let user = tool("whoami.exe", &["/user".as_ref(), "/fo".as_ref(), "csv".as_ref(), "/nh".as_ref()])?;
    let id = user.trim().trim_end_matches('"').rsplit('"').next().unwrap_or_default();
    if !id.starts_with("S-1-") || !id.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'S' | b'-')) {
        return Err(io::Error::other("cannot tell which user this is"));
    }
    let grant = OsString::from(format!("*{id}:F"));
    // In a folder that hands nothing down, Windows gives a new file entries of its own, for example for all
    // administrators. They would stay beside ours. The file is still empty, so nothing is shown meanwhile.
    tool("icacls.exe", &[path.as_ref(), "/reset".as_ref()])?;
    tool("icacls.exe", &[path.as_ref(), "/inheritance:r".as_ref(), "/grant:r".as_ref(), &grant])?;
    Ok(())
}

/// Reads one half of a key. Messages never quote the file, which could be a private key.
fn read(path: &Path, wanted: &str) -> Result<[u8; 32], String> {
    let wrong = |why: &str| format!("cannot use the key {}: {why}", path.shown());
    let bytes = read_up_to(path, MAX_SIZE).map_err(|e| wrong(&e.to_string()))?;
    let text = bytes.and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
    let line = text.strip_suffix('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).unwrap_or(&text);
    match line.split(' ').collect::<Vec<_>>().as_slice() {
        [kind, alg, key] if *kind == wanted && *alg == ED25519 => {
            unhex(key).ok_or_else(|| wrong("it is malformed"))
        }
        [PRIVATE, ..] => Err(wrong("it is a private key; give the .doomkey.pub file")),
        [PUBLIC, ..] => Err(wrong("it is a public key; signing needs the .doomkey file")),
        _ => Err(wrong("it is not a key file")),
    }
}

pub(crate) fn private(path: &Path) -> Result<SigningKey, String> {
    read(path, PRIVATE).map(|seed| SigningKey::from_bytes(&seed))
}

pub(crate) fn public(path: &Path) -> Result<PublicKey, String> {
    let bytes = read(path, PUBLIC)?;
    PublicKey::new(&bytes)
        .ok_or_else(|| format!("cannot use the key {}: it is not a safe Ed25519 key", path.shown()))
}
