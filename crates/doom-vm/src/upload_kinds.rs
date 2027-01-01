//! Tells what a file is by its first bytes, and not by what a visitor says (SPEC.md section 14.10). The names
//! are the endings that `file` sends. Kinds that can hold a script, and plain text, are not told.

/// Brands of a film that browsers play, as they stand in the first box of an MP4 file.
const FILMS: [&[u8]; 14] = [
    b"isom", b"iso2", b"iso3", b"iso4", b"iso5", b"iso6", b"iso8", b"iso9", b"mp41", b"mp42", b"avc1",
    b"M4V ", b"dash", b"MSNV",
];

/// The ending that fits, or `None` for everything that is not known.
pub(crate) fn kind(bytes: &[u8]) -> Option<&'static str> {
    const FIXED: [(&[u8], &str); 8] = [
        (b"\x89PNG\r\n\x1a\n", "png"),
        (b"\xff\xd8\xff", "jpg"),
        (b"GIF87a", "gif"),
        (b"GIF89a", "gif"),
        (b"wOF2", "woff2"),
        (b"%PDF-", "pdf"),
        (b"PK\x03\x04", "zip"),
        (b"ID3", "mp3"),
    ];
    let fixed = FIXED.iter().find(|(begin, _)| bytes.starts_with(begin)).map(|(_, kind)| *kind);
    fixed.or_else(|| webp(bytes)).or_else(|| boxes(bytes)).or_else(|| webm(bytes)).or_else(|| {
        if is_icon(bytes) {
            Some("ico")
        } else {
            is_sound(bytes).then_some("mp3")
        }
    })
}

fn webp(bytes: &[u8]) -> Option<&'static str> {
    let inside = bytes.strip_prefix(b"RIFF")?.get(4..)?;
    inside.starts_with(b"WEBP").then_some("webp")
}

/// The first box of an MP4 or AVIF file names the kinds that it can be read as.
fn boxes(bytes: &[u8]) -> Option<&'static str> {
    let size = usize::try_from(u32::from_be_bytes(*bytes.first_chunk()?)).ok()?;
    let brands = bytes.get(..size).filter(|_| size <= 4096)?.get(4..)?.strip_prefix(b"ftyp")?;
    let (first, rest) = brands.split_at_checked(4)?;
    // Behind the first brand stands its version.
    let mut all = rest.get(4..)?.chunks(4).chain([first]);
    if all.clone().any(|brand| matches!(brand, b"avif" | b"avis")) {
        return Some("avif");
    }
    // Others, such as HEIC, have the same form.
    (FILMS.contains(&first) && all.any(|brand| FILMS.contains(&brand))).then_some("mp4")
}

/// WebM is a kind of Matroska, and says so in the first element.
fn webm(bytes: &[u8]) -> Option<&'static str> {
    let head = bytes.strip_prefix(b"\x1a\x45\xdf\xa3")?;
    let named = head.get(..head.len().min(64))?.windows(7).any(|w| w == b"\x42\x82\x84webm");
    named.then_some("webm")
}

/// A table of pictures that begins behind the table itself.
fn is_icon(bytes: &[u8]) -> bool {
    let count = match bytes {
        [0, 0, 1, 0, low, high, ..] => usize::from(u16::from_le_bytes([*low, *high])),
        _ => return false,
    };
    let first = bytes.get(18..22).and_then(|b| b.first_chunk()).map(|b| u32::from_le_bytes(*b));
    count > 0
        && first.and_then(|at| usize::try_from(at).ok()) == Some(6 + 16 * count)
        && bytes.len() > 6 + 16 * count
}

/// The head of a piece of MPEG sound, layer III, with a known speed and rate.
fn is_sound(bytes: &[u8]) -> bool {
    match bytes {
        [0xff, second, third, _, ..] => {
            let (version, layer) = (second >> 3 & 3, second >> 1 & 3);
            let (speed, rate) = (third >> 4, third >> 2 & 3);
            second >> 5 == 7 && version != 1 && layer == 1 && !matches!(speed, 0 | 15) && rate != 3
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::kind;

    #[test]
    fn first_bytes() {
        let film = |size: u8, brands: &str| [&[0, 0, 0, size], brands.as_bytes()].concat();
        let known: [(&str, Vec<u8>); 17] = [
            ("png", b"\x89PNG\r\n\x1a\n....".to_vec()),
            ("jpg", b"\xff\xd8\xff\xe0..JFIF".to_vec()),
            ("gif", b"GIF89a..".to_vec()),
            ("gif", b"GIF87a..".to_vec()),
            ("webp", b"RIFF\x10\0\0\0WEBPVP8 ".to_vec()),
            ("woff2", b"wOF2....".to_vec()),
            ("pdf", b"%PDF-1.7".to_vec()),
            ("zip", b"PK\x03\x04....".to_vec()),
            ("mp3", b"ID3\x04....".to_vec()),
            ("mp3", b"\xff\xfb\x90\x64".to_vec()),
            ("mp3", b"\xff\xf3\x80\0".to_vec()),
            ("mp4", film(24, "ftypisom\0\0\x02\0isommp41")),
            ("mp4", film(20, "ftypmp42\0\0\0\0isom....")),
            ("avif", film(24, "ftypavif\0\0\0\0mif1miaf")),
            ("avif", film(24, "ftypmif1\0\0\0\0mif1avif")),
            ("webm", b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01\x42\x82\x84webm".to_vec()),
            ("ico", [&[0, 0, 1, 0, 1, 0][..], &[0; 12], &[22, 0, 0, 0, 1]].concat()),
        ];
        for (ending, bytes) in &known {
            assert_eq!(kind(bytes), Some(*ending), "{bytes:?}");
            // Cut short in what tells the kind, it is nothing.
            assert_eq!(bytes.get(..2).map(kind), Some(None));
        }
        let unknown: [Vec<u8>; 21] = [
            Vec::new(),
            b"<svg xmlns=\"http://www.w3.org/2000/svg\">".to_vec(),
            b"<?xml version=\"1.0\"?><svg/>".to_vec(),
            b"<!DOCTYPE html><script>alert(1)</script>".to_vec(),
            b" \x89PNG\r\n\x1a\n".to_vec(),
            b"\x89PNG\n\x1a\n".to_vec(),
            b"a,b\n1,2\n".to_vec(),
            b"{\"a\":1}".to_vec(),
            b"MZ\x90\0".to_vec(),
            b"\x7fELF".to_vec(),
            b"#!/bin/sh\n".to_vec(),
            b"RIFF\x10\0\0\0WAVEfmt ".to_vec(),
            b"\x1a\x45\xdf\xa3\x42\x82\x88matroska".to_vec(),
            b"\xff\xfe<\0h\0".to_vec(),
            b"\xff\xfb\xf0\0".to_vec(),
            film(24, "ftypheic\0\0\0\0mif1heic"),
            film(20, "ftypqt  \0\0\0\0qt  "),
            film(200, "ftypisom\0\0\0\0isom"),
            film(4, "ftypisom\0\0\0\0isom"),
            b"\0\0\x01\0\0\0".to_vec(),
            b"\0\0\x01\0\x01\0<script>alert(1)</script>".to_vec(),
        ];
        for bytes in &unknown {
            assert_eq!(kind(bytes), None, "{bytes:?}");
        }
    }

    #[test]
    fn a_table_of_pictures_holds_some() {
        let icon = |count: u8, at: u8, len: usize| {
            let mut bytes = [&[0, 0, 1, 0, count][..], &[0; 13], &[at]].concat();
            bytes.resize(len, 0);
            kind(&bytes)
        };
        assert_eq!(icon(1, 22, 23), Some("ico"));
        assert_eq!((icon(0, 6, 23), icon(1, 22, 22), icon(1, 21, 23)), (None, None, None));
        let film = |size: u32| {
            let mut bytes = [&size.to_be_bytes()[..], b"ftypisom\0\0\0\0isom"].concat();
            bytes.resize(8_192, 0);
            kind(&bytes)
        };
        assert_eq!((film(20), film(4_096), film(4_100)), (Some("mp4"), Some("mp4"), None));
    }
}
