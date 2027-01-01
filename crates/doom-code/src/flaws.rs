//! Security flaws that show in a name or a text: hard-coded secrets, and programs that run text as
//! code (SPEC.md section 6.5). The compiler, the judge and the runtime share these lists.
//!
//! The lists find mistakes. They cannot find a secret that someone hides on purpose.

use regex::RegexSet;
use std::sync::LazyLock;

/// What a name ends in if it stands for a secret, in lower case and without `_`.
const SECRET: [&str; 17] = [
    "password",
    "passwd",
    "passphrase",
    "passcode",
    "pwd",
    "secret",
    "token",
    "apikey",
    "privatekey",
    "accesskey",
    "secretkey",
    "signingkey",
    "encryptionkey",
    "credential",
    "credentials",
    "cvv",
    "cardnumber",
];

/// Texts that are keys: private keys, tokens of well-known services, signed web tokens, passwords
/// inside a URL or an `Authorization` header, and stored password hashes. Whoever has the program can
/// try passwords against a hash in it, and everyone who runs the program has the same account.
const KEYS: [&str; 16] = [
    r"-----BEGIN [A-Z ]*PRIVATE KEY",
    r"\b(AKIA|ASIA)[0-9A-Z]{16}\b",
    r"\bAIza[0-9A-Za-z_-]{35}",
    r"\bgh[pousr]_[0-9A-Za-z]{36}",
    r"\bgithub_pat_[0-9A-Za-z_]{40}",
    r"\bglpat-[0-9A-Za-z_-]{20}",
    r"\bnpm_[0-9A-Za-z]{36}",
    r"\bxox[abeoprs]-[0-9A-Za-z-]{10}",
    r"\b[rs]k_(live|test)_[0-9A-Za-z]{16}",
    r"\bsk-[0-9A-Za-z_-]{20}",
    r"\bSG\.[0-9A-Za-z_-]{22}\.[0-9A-Za-z_-]{43}",
    r"\beyJ[0-9A-Za-z_-]{10,}\.eyJ[0-9A-Za-z_-]{10}",
    r"[A-Za-z]://[^/\s:@]+:[^/\s@]+@",
    r"\b(Bearer|Basic) [0-9A-Za-z._~+/-]{16}",
    r"\$argon2(id|i|d)\$v=[0-9]+\$m=[0-9]",
    r"\$2[abxy]\$[0-9]{2}\$[./0-9A-Za-z]{53}",
];

static KEY: LazyLock<Option<RegexSet>> = LazyLock::new(|| RegexSet::new(KEYS).ok());

/// How a match of `KEYS` can begin, or for an address with a password, what stands in it. A text without any of these
/// matches none of the patterns, which is far cheaper to see than to try them all.
fn could_hold_key(text: &str) -> bool {
    text.bytes().enumerate().any(|(at, byte)| {
        let begins: &[&str] = match byte {
            b'-' => &["-----BEGIN "],
            b'A' => &["AKIA", "ASIA", "AIza"],
            b'B' => &["Bearer ", "Basic "],
            b'S' => &["SG."],
            b'e' => &["eyJ"],
            b'g' => &["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "glpat-"],
            b'n' => &["npm_"],
            b'r' => &["rk_live_", "rk_test_"],
            b's' => &["sk_live_", "sk_test_", "sk-"],
            b'x' => &["xox"],
            b':' => &["://"],
            b'$' => &["$argon2", "$2"],
            _ => return false,
        };
        let rest = text.get(at..).unwrap_or_default();
        begins.iter().any(|begin| rest.starts_with(begin))
    })
}

/// Whether a variable, field or input with this name holds a secret, such as `db_password`,
/// `apiKey` or `X-Auth-Token`. `password_label` and `tokens` do not.
pub fn names_secret(name: &str) -> bool {
    let name: String = name.chars().filter(|c| !matches!(c, '_' | '-' | ' ' | '.')).collect();
    let name = name.to_lowercase();
    SECRET.iter().any(|word| name.ends_with(word))
}

/// Whether a part of a request with this name proves who sent it, such as a password in a form or
/// the header `Cookie`.
pub fn names_credential(name: &str) -> bool {
    let headers = ["authorization", "cookie", "proxy-authorization"];
    headers.iter().any(|h| name.eq_ignore_ascii_case(h)) || names_secret(name)
}

/// Whether a text contains a key or a password in a well-known form.
pub fn holds_key(text: &str) -> bool {
    // The shortest one is `x://u:p@`. Most texts of a program are shorter names of instructions.
    if text.len() < 8 || !could_hold_key(text) {
        return false;
    }
    // The patterns are constant and tested. If they ever failed to compile, refusing is safe.
    KEY.as_ref().is_none_or(|set| set.is_match(text))
}

/// How a program treats its arguments as code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runner {
    /// A command shell or a batch file. It has no safe use.
    Shell,
    /// Runs code, or another program, that its arguments name.
    Interpreter,
}

const SHELLS: [&str; 19] = [
    "ash",
    "bash",
    "busybox",
    "cmd",
    "command",
    "csh",
    "dash",
    "fish",
    "ksh",
    "mksh",
    "powershell",
    "pwsh",
    "rbash",
    "rksh",
    "sh",
    "tcsh",
    "toybox",
    "wsl",
    "zsh",
];

const INTERPRETERS: [&str; 52] = [
    "awk",
    "bun",
    "chroot",
    "cscript",
    "deno",
    "doas",
    "docker",
    "ed",
    "env",
    "ex",
    "expect",
    "gawk",
    "gdb",
    "irb",
    "julia",
    "lua",
    "luajit",
    "make",
    "mawk",
    "mshta",
    "nawk",
    "nice",
    "node",
    "nodejs",
    "nohup",
    "nsenter",
    "osascript",
    "perl",
    "php",
    "pkexec",
    "podman",
    "psql",
    "py",
    "pypy",
    "python",
    "pythonw",
    "r",
    "rscript",
    "ruby",
    "rundll32",
    "sed",
    "setsid",
    "sqlite",
    "ssh",
    "stdbuf",
    "su",
    "sudo",
    "tclsh",
    "timeout",
    "vim",
    "wscript",
    "xargs",
];

/// Whether `program`, with or without a directory, a version or `.exe`, runs text as code.
pub fn runner(program: &str) -> Option<Runner> {
    let name =
        program.rsplit(['/', '\\']).next().unwrap_or(program).trim_end_matches([' ', '.']).to_lowercase();
    if name.ends_with(".bat") || name.ends_with(".cmd") {
        return Some(Runner::Shell);
    }
    let name = name.trim_end_matches(".exe").trim_end_matches(".com");
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-'));
    if SHELLS.contains(&name) {
        Some(Runner::Shell)
    } else if INTERPRETERS.contains(&name) {
        Some(Runner::Interpreter)
    } else {
        None
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn secret_names() {
        for yes in [
            "password",
            "db_password",
            "dbPassword",
            "apiKey",
            "API_KEY",
            "x-auth-token",
            "secret",
            "card_number",
        ] {
            assert!(names_secret(yes), "{yes}");
        }
        for no in ["password_label", "tokens", "key", "name", "secretary", "passwords_seen", ""] {
            assert!(!names_secret(no), "{no}");
        }
    }

    #[test]
    fn known_keys() {
        assert!(KEY.is_some());
        // Put together here, so that this file does not look like a leak to other scanners.
        // Nothing that is a key is shorter than the texts that are not looked at.
        assert!(holds_key(concat!("x://", "u:p@")));
        for (a, b) in [
            ("-----BEGIN RSA PRIV", "ATE KEY-----"),
            ("AKIA", "IOSFODNN7EXAMPLE"),
            ("AIza", "SyA1234567890abcdefghijklmnopqrstuv"),
            ("ghp_", "abcdefghijklmnopqrstuvwxyz0123456789"),
            ("github_pat_", "abcdefghijklmnopqrstuvwxyz0123456789abcdefg"),
            ("glpat-", "abcdefghij0123456789"),
            ("npm_", "abcdefghijklmnopqrstuvwxyz0123456789"),
            ("xoxb-", "123456789012-abcdef"),
            ("sk_live_", "4eC39HqLyjWDarjtT1zdp7dc"),
            ("sk-", "proj-abcdefghij0123456789"),
            ("SG.", "abcdefghijklmnopqrstuv.abcdefghijklmnopqrstuvwxyz0123456789abcdefg"),
            ("eyJhbGciOiJIUzI1NiJ9.", "eyJzdWIiOiIxMjM0NTY3ODkwIn0.x"),
            ("see https://admin:", "hunter2@db.example/"),
            ("Bearer ", "abcdefghijklmnop0123"),
        ] {
            assert!(holds_key(&format!("{a}{b}")), "{a}");
            assert!(!holds_key(a), "{a}");
        }
        for no in [
            "",
            "https://example.com:8080/a@b",
            "Bearer {t}",
            "skipping-the-queue-is-not-allowed-here",
            "me@x.example",
        ] {
            assert!(!holds_key(no), "{no}");
        }
    }

    /// Whatever a pattern matches has one of the beginnings. Each word of a pattern stands here, some with another
    /// letter, and they are put together in every way that a small random generator finds.
    #[test]
    fn no_key_without_its_beginning() {
        let words = [
            "-----BEGIN ",
            "RSA ",
            "PRIVATE KEY",
            "AKIA",
            "ASIA",
            "AIza",
            "gh",
            "p_",
            "o_",
            "u_",
            "s_",
            "r_",
            "github",
            "_pat_",
            "gl",
            "pat-",
            "npm_",
            "xox",
            "b-",
            "a",
            "s",
            "r",
            "k_",
            "live",
            "test",
            "_",
            "sk-",
            "S",
            "G.",
            "SG.",
            "eyJ",
            ".",
            "x",
            "://",
            "u",
            ":",
            "@",
            "Bearer",
            "Basic",
            " ",
            "$argon2",
            "id",
            "$v=19",
            "$m=1",
            "$2",
            "b",
            "$",
            "10",
            "/",
            "\u{e9}",
            "k_live_",
            "eyJ0123456789",
            ".eyJ",
            "x://u",
            ":u@",
            "$argon2id",
            "$v=19$m=1",
            "$2b$10$",
        ];
        let set = KEY.as_ref().unwrap();
        let mut found = [0; KEYS.len()];
        let mut seed = 1_u64;
        let mut roll = |sides: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % sides
        };
        for _ in 0..400_000 {
            let mut text = String::new();
            for _ in 0..1 + roll(6) {
                text.push_str(words[roll(words.len())]);
                if roll(3) == 0 {
                    text.push_str(&"0aB9".repeat(14)[..[8, 10, 16, 22, 43, 53][roll(6)]].to_uppercase());
                }
            }
            for pattern in set.matches(&text) {
                assert!(could_hold_key(&text), "{text:?} fits {}", KEYS[pattern]);
                found[pattern] += 1;
            }
        }
        assert!(found.iter().all(|n| *n > 0), "{found:?}");
    }

    #[test]
    fn programs_that_run_text() {
        for shell in [
            "sh",
            "/bin/bash",
            "C:\\Windows\\System32\\CMD.EXE",
            "pwsh",
            "deploy.bat",
            "run.cmd",
            "sh ",
            "cmd.",
        ] {
            assert_eq!(runner(shell), Some(Runner::Shell), "{shell}");
        }
        for other in ["python3.12", "python", "node", "env", "/usr/bin/perl5", "sqlite3", "ruby.exe"] {
            assert_eq!(runner(other), Some(Runner::Interpreter), "{other}");
        }
        for no in ["echo", "git", "ls", "shred", "pythonic", "date", ""] {
            assert_eq!(runner(no), None, "{no}");
        }
    }
}
