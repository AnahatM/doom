//! Codes of authenticator apps (RFC 6238) and recovery codes (SPEC.md section 14.14).

use crate::doom::Res;
use crate::password::random;
use crate::sha1::hmac;
use doom_code::url::percent_encoded;
use subtle::ConstantTimeEq;

/// Bytes of a secret, as RFC 4226 recommends.
const SECRET: usize = 20;
/// Seconds for which an app shows a code.
const STEP: u64 = 30;
const DIGITS: usize = 6;
/// Codes for whoever lost the app, and how many letters each has. 16 letters of 5 bits cannot be guessed.
pub(crate) const RECOVERY: usize = 10;
const LETTERS: usize = 16;

/// Letters and digits that nobody mistakes for one another (RFC 4648).
const BASE32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

fn base32(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 8 / 5 + 1);
    let (mut bits, mut held) = (0u32, 0);
    for b in bytes {
        bits = bits << 8 | u32::from(*b);
        held += 8;
        while held >= 5 {
            held -= 5;
            out.push(char::from(BASE32.get((bits >> held) as usize & 31).copied().unwrap_or_default()));
        }
        bits &= (1 << held) - 1;
    }
    out
}

/// A new secret for an app, as a text.
pub(crate) fn secret() -> Res<String> {
    let mut bytes = [0; SECRET];
    random(&mut bytes)?;
    Ok(base32(&bytes))
}

/// The bytes that such a text stands for. What is no letter of it counts as nothing: the text comes from the
/// tables of the runtime.
fn unbase32(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(SECRET);
    let (mut bits, mut held) = (0u32, 0);
    for c in text.bytes() {
        let Some(value) = BASE32.iter().position(|a| *a == c) else { continue };
        bits = bits << 5 | value as u32;
        held += 5;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held & 0xff) as u8);
            bits &= (1 << held) - 1;
        }
    }
    out
}

/// The code for one step of time (RFC 4226, section 5.3).
fn code(secret: &[u8], step: u64) -> String {
    let mac = hmac(secret, &step.to_be_bytes());
    let at = mac.last().map_or(0, |b| usize::from(b & 15));
    let four = mac.iter().skip(at).take(4).fold(0u32, |n, b| n << 8 | u32::from(*b));
    format!("{:0DIGITS$}", (four & 0x7fff_ffff) % 1_000_000)
}

/// The step to which a code belongs, if it is right at `wall` seconds or one step before or after it, and
/// newer than `last`, the last one that was used. So each code counts once, also if the clock goes back.
pub(crate) fn step(secret: &str, given: &str, wall: u64, last: Option<u64>) -> Option<u64> {
    let (secret, now) = (unbase32(secret), wall / STEP);
    let mut found = None;
    // All three are compared, so that the time does not show which one it was.
    for step in now.saturating_sub(1)..=now.saturating_add(1) {
        let same: bool = code(&secret, step).as_bytes().ct_eq(given.as_bytes()).into();
        if same && last.is_none_or(|last| step > last) {
            found = Some(step);
        }
    }
    found.filter(|_| !secret.is_empty())
}

/// What an app reads from a picture. The names are encoded, so they cannot add anything to it.
pub(crate) fn address(site: &str, name: &str, secret: &str) -> String {
    let (site, name) = (percent_encoded(site), percent_encoded(name));
    format!("otpauth://totp/{site}:{name}?secret={secret}&issuer={site}&algorithm=SHA1&digits={DIGITS}&period={STEP}")
}

/// New recovery codes, in the form in which [`tidy`] gives them back.
pub(crate) fn recovery() -> Res<Vec<String>> {
    (0..RECOVERY)
        .map(|_| {
            let mut bytes = [0; LETTERS * 5 / 8];
            random(&mut bytes)?;
            Ok(base32(&bytes))
        })
        .collect()
}

/// A recovery code for people: four groups of four.
pub(crate) fn shown(code: &str) -> String {
    let letters: Vec<char> = code.chars().collect();
    letters.chunks(4).map(|four| four.iter().collect::<String>()).collect::<Vec<_>>().join("-")
}

/// What somebody typed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Typed {
    /// Six digits from an app.
    Code(String),
    Recovery(String),
    /// Nothing, or something that is no code.
    Other,
}

/// Reads a code without the spaces and dashes that people put in between.
pub(crate) fn tidy(text: &str) -> Typed {
    // Longer texts are no code, and nobody waits until they are read.
    if text.len() > 100 {
        return Typed::Other;
    }
    let plain: String = text.chars().filter(|c| !matches!(c, ' ' | '-')).collect();
    let plain = plain.to_ascii_uppercase();
    if plain.len() == DIGITS && plain.bytes().all(|b| b.is_ascii_digit()) {
        Typed::Code(plain)
    } else if plain.len() == LETTERS && plain.bytes().all(|b| BASE32.contains(&b)) {
        Typed::Recovery(plain)
    } else {
        Typed::Other
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const KEY: &[u8] = b"12345678901234567890";

    /// RFC 4226, appendix D.
    #[test]
    fn counted_codes() {
        let codes = [
            "755224", "287082", "359152", "969429", "338314", "254676", "287922", "162583", "399871",
            "520489",
        ];
        for (n, wanted) in codes.iter().enumerate() {
            assert_eq!(code(KEY, n as u64), *wanted);
        }
    }

    /// RFC 6238, appendix B. It shows eight digits, and apps show the last six of them.
    #[test]
    fn codes_of_a_time() {
        let secret = base32(KEY);
        assert_eq!(secret, "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        assert_eq!(unbase32(&secret), KEY);
        for (time, eight) in [
            (59, "94287082"),
            (1_111_111_109, "07081804"),
            (1_111_111_111, "14050471"),
            (1_234_567_890, "89005924"),
            (2_000_000_000, "69279037"),
            (20_000_000_000, "65353130"),
        ] {
            let six = eight.get(2..).unwrap();
            assert_eq!(step(&secret, six, time, None), Some(time / 30), "{time}");
            // One step before and after, and no more.
            for (moved, found) in [(-60i64, false), (-30, true), (30, true), (60, false)] {
                let at = time.saturating_add_signed(moved);
                let near = (time as i64 + moved) / 30 >= 0 && (at / 30).abs_diff(time / 30) <= 1;
                assert_eq!(step(&secret, six, at, None).is_some(), found || near, "{time} {moved}");
            }
        }
    }

    #[test]
    fn each_code_counts_once() {
        let secret = base32(KEY);
        let now = 1_000_000;
        let (before, this, after) = (code(KEY, now / 30 - 1), code(KEY, now / 30), code(KEY, now / 30 + 1));
        let used = step(&secret, &this, now, None).unwrap();
        for old in [&before, &this] {
            assert_eq!(step(&secret, old, now, Some(used)), None);
        }
        assert_eq!(step(&secret, &after, now, Some(used)), Some(used + 1));
        // A clock that goes back by an hour makes no code good again.
        for wall in (now - 3_600..=now).step_by(30) {
            let then = code(KEY, wall / 30);
            assert_eq!(step(&secret, &then, wall, Some(used)), None, "{wall}");
        }
    }

    #[test]
    fn what_people_type() {
        let codes = recovery().unwrap();
        assert_eq!(codes.len(), RECOVERY);
        for code in codes {
            assert_eq!(shown(&code).len(), 19);
            assert_eq!(tidy(&shown(&code).to_lowercase()), Typed::Recovery(code));
        }
        assert_eq!(tidy(" 123 456 "), Typed::Code("123456".into()));
        for other in [
            "",
            "12345",
            "1234567",
            "12345a",
            "\u{661}\u{662}\u{663}\u{664}\u{665}\u{666}",
            "ABCDEFGHIJKLMNO1",
            &"1 ".repeat(60),
        ] {
            assert_eq!(tidy(other), Typed::Other, "{other:?}");
        }
        assert_eq!(step("", "123456", 0, None), None);
    }

    #[test]
    fn names_stay_names() {
        let address = address("notes.example.com", "ann&secret=X@example.com", "ABC");
        assert!(address
            .starts_with("otpauth://totp/notes.example.com:ann%26secret%3DX%40example.com?secret=ABC&"));
    }

    /// Without a key there is no right code, also not the one that an empty key would give.
    #[test]
    fn no_key_has_no_code() {
        assert_eq!(step("", &code(&[], 100), 100 * STEP, None), None);
        assert_eq!(step(&base32(KEY), &code(KEY, 100), 100 * STEP, None), Some(100));
    }
}
