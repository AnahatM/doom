//! Password hashes and random text (SPEC.md section 8). Authors choose nothing here, so they can
//! choose nothing weak.

use crate::builtins::INVALID;
use crate::doom::{doom, Doom, Res};
use argon2::{Algorithm, Argon2, Params, Version};
use subtle::ConstantTimeEq;

/// One of the settings that OWASP's Password Storage Cheat Sheet recommends: 19 MiB and 2 passes.
const KIB: u32 = 19 * 1024;
const PASSES: u32 = 2;
const PREFIX: &str = "$argon2id$v=19$m=19456,t=2,p=1$";
const SALT: usize = 16;
const HASH: usize = 32;
/// Shortest password that gets a hash, in scalar values. NIST SP 800-63B asks for 15 where nothing but
/// the password protects an account.
pub(crate) const MIN_PASSWORD: usize = 15;
pub(crate) const TOO_SHORT: Doom = doom("R040", "a password has at least 15 characters");
/// Longest password, in scalar values.
pub(crate) const MAX_PASSWORD: usize = 1_024;
/// Fuel for one hash, so that one run makes at most 20 of them.
pub(crate) const FUEL: u64 = 100_000;
/// Bytes one hash works in.
pub(crate) const MEMORY: usize = KIB as usize * 1024;

const FAILED: Doom = doom("R050", "password could not be hashed");
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Random bytes from the operating system.
pub(crate) fn random(out: &mut [u8]) -> Res<()> {
    getrandom::fill(out).map_err(|_| doom("R050", "the operating system gave no random bytes"))
}

/// Base64 without padding, as hashes of this format use it.
pub(crate) fn base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let bits = (0..3).fold(0u32, |n, i| n << 8 | u32::from(chunk.get(i).copied().unwrap_or(0)));
        for i in 0..=chunk.len() {
            let digit = ALPHABET.get((bits >> (18 - 6 * i)) as usize & 63).copied().unwrap_or(b'?');
            out.push(char::from(digit));
        }
    }
    out
}

/// The salt that is written as `text`, if `text` is the one way to write it.
fn salt_of(text: &str) -> Option<[u8; SALT]> {
    let mut bits = 0u32;
    let mut held = 0;
    let mut out = Vec::new();
    for c in text.bytes() {
        bits = bits << 6 | u32::try_from(ALPHABET.iter().position(|a| *a == c)?).ok()?;
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push(u8::try_from(bits >> held).ok()?);
            bits &= (1 << held) - 1;
        }
    }
    let salt: [u8; SALT] = out.try_into().ok()?;
    (base64(&salt) == text).then_some(salt)
}

fn argon2id(password: &str, salt: &[u8; SALT]) -> Res<String> {
    #[cfg(test)]
    HASHES.set(HASHES.get() + 1);
    let params = Params::new(KIB, PASSES, 1, Some(HASH)).map_err(|_| FAILED)?;
    let mut hash = [0; HASH];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut hash)
        .map_err(|_| FAILED)?;
    Ok(base64(&hash))
}

pub(crate) fn hash(password: &str) -> Res<String> {
    let mut salt = [0; SALT];
    random(&mut salt)?;
    Ok(format!("{PREFIX}{}${}", base64(&salt), argon2id(password, &salt)?))
}

/// Whether `password` belongs to `stored`. Without a stored hash the answer is no, after the same
/// work. A hash of another kind is refused: it could ask for any amount of memory.
pub(crate) fn verify(password: &str, stored: Option<&str>) -> Res<bool> {
    let Some(stored) = stored else {
        argon2id(password, &[0; SALT])?;
        return Ok(false);
    };
    let (salt, hash) = stored.strip_prefix(PREFIX).and_then(|s| s.split_once('$')).ok_or(INVALID)?;
    let salt = salt_of(salt).ok_or(INVALID)?;
    if hash.len() != base64(&[0; HASH]).len() || !hash.bytes().all(|b| ALPHABET.contains(&b)) {
        return Err(INVALID);
    }
    Ok(argon2id(password, &salt)?.as_bytes().ct_eq(hash.as_bytes()).into())
}

#[cfg(test)]
thread_local! {
    /// How often this thread did the work of one hash.
    static HASHES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// How many hashes `work` makes. Their time would depend on what else the computer does.
#[cfg(test)]
pub(crate) fn hashes(work: impl FnOnce()) -> u32 {
    let before = HASHES.get();
    work();
    HASHES.get() - before
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn base64_without_padding() {
        for (plain, text) in [("", ""), ("f", "Zg"), ("fo", "Zm8"), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(plain.as_bytes()), text);
        }
        let salt = [7; SALT];
        let text = base64(&salt);
        assert_eq!(salt_of(&text), Some(salt));
        // The last digit has bits that do not count; only one spelling is accepted.
        let other = format!("{}x", text.get(..21).unwrap());
        for bad in [other.as_str(), "", "Zg", &format!("{text}A"), &text.replace('H', "-")] {
            assert_eq!(salt_of(bad), None, "{bad}");
        }
    }

    #[test]
    fn hashes_verify_and_differ() {
        let (a, b) = (hash("correct horse").unwrap(), hash("correct horse").unwrap());
        assert_ne!(a, b);
        assert_eq!(a.len(), PREFIX.len() + 22 + 1 + 43);
        assert_eq!(verify("correct horse", Some(&a)), Ok(true));
        assert_eq!(verify("correct horsf", Some(&a)), Ok(false));
        assert_eq!(verify("correct horse", None), Ok(false));
    }

    /// Otherwise the time would show who has an account.
    #[test]
    fn an_unknown_user_takes_the_same_work() {
        let stored = hash("correct horse").unwrap();
        for stored in [Some(stored.as_str()), None] {
            assert_eq!(hashes(|| assert!(!verify("correct horsf", stored).unwrap())), 1);
        }
    }

    #[test]
    fn other_hashes_are_refused() {
        let good = hash("x").unwrap();
        for bad in [
            String::new(),
            good.replace("m=19456", "m=4194304"),
            good.replace("t=2", "t=1"),
            good.replace("argon2id", "argon2i"),
            good.replace("v=19", "v=16"),
            good.get(..good.len() - 1).unwrap().into(),
            format!("{good}A"),
            format!("{good}\n"),
            "$2b$12$abcdefghijklmnopqrstuuJ1sJ3bqvGzN2gTqvC1mYb0h8u3bJ7lK".into(),
        ] {
            assert_eq!(verify("x", Some(&bad)), Err(INVALID), "{bad}");
        }
    }
}
