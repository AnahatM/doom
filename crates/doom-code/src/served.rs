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

/// Whether a part of a path is one of these names. The answer is the same on every system.
fn odd(part: &str) -> bool {
    let short = part.split('~').skip(1).any(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    part.starts_with('.')
        || part.ends_with(['.', ' '])
        || part.contains(|c: char| c.is_control())
        || short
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
    }
}
