//! Which files `file()` hands out, and as what (SPEC.md section 14.3). A browser runs none of these as a
//! page of this server.

/// How a file is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kind {
    /// The value of `Content-Type`.
    pub media: &'static str,
    /// Whether a browser stores it instead of opening it. It still shows a picture that is part of a page.
    pub attachment: bool,
}

const KINDS: [(&str, Kind); 17] = [
    ("avif", shown("image/avif")),
    ("csv", stored("text/csv; charset=utf-8")),
    ("gif", shown("image/gif")),
    ("ico", shown("image/x-icon")),
    ("jpeg", shown("image/jpeg")),
    ("jpg", shown("image/jpeg")),
    ("json", stored("application/json")),
    ("mp3", shown("audio/mpeg")),
    ("mp4", shown("video/mp4")),
    ("pdf", stored("application/pdf")),
    ("png", shown("image/png")),
    ("svg", stored("image/svg+xml")),
    ("txt", stored("text/plain; charset=utf-8")),
    ("webm", shown("video/webm")),
    ("webp", shown("image/webp")),
    ("woff2", shown("font/woff2")),
    ("zip", stored("application/zip")),
];

const fn shown(media: &'static str) -> Kind {
    Kind { media, attachment: false }
}

const fn stored(media: &'static str) -> Kind {
    Kind { media, attachment: true }
}

/// The endings that are served, for a message.
pub fn endings() -> String {
    KINDS.map(|(ending, _)| ending).join(", ")
}

/// How files with this ending are sent, if they are at all. The dot is not part of it.
pub fn by_ending(ending: &str) -> Option<Kind> {
    KINDS.iter().find(|(e, _)| e.eq_ignore_ascii_case(ending)).map(|(_, kind)| *kind)
}

/// How the file at this path is sent, or `None` if it is not. Neither is anything whose name means
/// something else on one of the systems: hidden files, devices, and names that Windows shortens.
pub fn kind(path: &str) -> Option<Kind> {
    if path.split(['/', '\\']).any(odd) {
        return None;
    }
    let name = path.rsplit(['/', '\\']).next()?;
    by_ending(name.rsplit_once('.')?.1)
}

/// The name under which a browser stores the file at this path, for a header. Without one it would take the end of
/// the address, which a visitor writes and which can have the ending of a program. The ending is that of the file.
pub fn stored_as(path: &str) -> String {
    /// Characters before the ending.
    const MOST: usize = 100;
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    let (stem, ending) = name.rsplit_once('.').unwrap_or((name, ""));
    // Browsers read more into quotes, `%` and other scripts than one of them says.
    let plain = |c: char| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' };
    let stem: String = stem.chars().take(MOST).map(plain).collect();
    let ending: String = ending.chars().map(plain).collect();
    format!("{stem}.{ending}")
}

/// The ending under which a file from a visitor is stored at this path, as `upload.kind` names it. `None` if
/// it is never stored there: nothing that `file` does not send, no `svg`, which can hold a script, and nothing
/// that is plain text, because the first bytes of a text do not say what it is.
pub fn keeps(path: &str) -> Option<&'static str> {
    kind(path)?;
    found_as(path.rsplit_once('.')?.1)
}

/// The name that `upload.kind` has for files with this ending.
pub fn found_as(ending: &str) -> Option<&'static str> {
    if ending.eq_ignore_ascii_case("jpeg") {
        return Some("jpg");
    }
    let plain = |e: &str| matches!(e, "svg" | "txt" | "csv" | "json");
    KINDS.iter().map(|(e, _)| *e).find(|e| e.eq_ignore_ascii_case(ending) && !plain(e))
}

/// Whether Windows could have made this name, such as `LONGNA~1`, for a file that has a longer one.
pub fn shortened(part: &str) -> bool {
    part.split('~').skip(1).any(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// Whether a part of a path is one of these names. The answer is the same on every system.
fn odd(part: &str) -> bool {
    part.starts_with('.')
        || part.ends_with(['.', ' '])
        || part.contains(|c: char| c.is_control())
        || shortened(part)
        || device(part)
}

/// Windows opens these instead of a file, in every folder and with every ending.
fn device(part: &str) -> bool {
    let name = part.split('.').next().unwrap_or_default().trim_end().to_ascii_lowercase();
    let numbered = |of: &str| {
        let mut rest = name.strip_prefix(of).unwrap_or_default().chars();
        matches!((rest.next(), rest.next()), (Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'), None))
    };
    matches!(name.as_str(), "con" | "prn" | "aux" | "nul" | "conin$" | "conout$")
        || numbered("com")
        || numbered("lpt")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_gets_a_name_that_says_one_thing() {
        for (path, name) in [
            ("exports/orders 2026.csv", "orders_2026.csv"),
            ("a/\u{202e}fdp.exe.pdf", "_fdp.exe.pdf"),
            ("a/x\"; filename=\"run.bat.txt", "x___filename__run.bat.txt"),
            ("a/b%2ebat.PDF", "b_2ebat.PDF"),
            ("\u{e9}\r\nSet-Cookie: a.json", "___Set-Cookie__a.json"),
        ] {
            assert_eq!(stored_as(path), name);
        }
        assert_eq!(stored_as(&format!("{}.zip", "a".repeat(400))).len(), 104);
    }

    #[test]
    fn only_these_files_are_served() {
        for (path, media) in [
            ("a.png", "image/png"),
            ("pictures/A B.JPeG", "image/jpeg"),
            ("x.html.png", "image/png"),
            ("com10.txt", "text/plain; charset=utf-8"),
            ("console.svg", "image/svg+xml"),
            ("a~b.zip", "application/zip"),
        ] {
            assert_eq!(kind(path).map(|k| k.media), Some(media), "{path}");
        }
        for path in [
            "",
            "png",
            ".png",
            "a.",
            "a.html",
            "a.png.html",
            "a.htm",
            "a.xhtml",
            "a.xml",
            "a.css",
            "a.js",
            "a.wasm",
            "a.png.",
            "a.png ",
            "a.png\0",
            "a.\u{ff50}ng",
            "a.png/b",
            "b.html/a",
            ".git/a.json",
            "a/.b.png",
            "a ./b.png",
            "con.png",
            "NUL .txt",
            "aux/a.png",
            "Com1.x.png",
            "lpt\u{b2}.png",
            "CONIN$.txt",
            "EVIL~1.TXT",
            "a\\.b.png",
        ] {
            assert_eq!(kind(path), None, "{path:?}");
        }
        assert!(["pdf", "svg", "txt", "csv", "json", "zip"]
            .iter()
            .all(|e| by_ending(e).is_some_and(|k| k.attachment)));
        assert!(endings().contains("jpg, json"));
        for (path, found) in [
            ("a.png", Some("png")),
            ("a/b.JPEG", Some("jpg")),
            ("a.jpg", Some("jpg")),
            ("a.svg", None),
            ("a.txt", None),
            ("a.csv", None),
            ("a.json", None),
            ("a.html", None),
            ("a.png.html", None),
            (".a.png", None),
            ("con.png", None),
            ("a.", None),
            ("a", None),
        ] {
            assert_eq!(keeps(path), found, "{path}");
        }
    }

    #[test]
    fn a_name_with_a_control_character_is_no_plain_one() {
        for name in ["a\u{7}b", "a\n", "\u{85}a"] {
            assert!(odd(name), "{name:?}");
        }
        assert!(!odd("a b"));
    }
}
