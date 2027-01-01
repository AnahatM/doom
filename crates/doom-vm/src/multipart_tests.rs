use super::*;
use std::io;

const B: &str = "aB3";

fn text(head: &str, content: &str) -> String {
    format!("--{B}\r\nContent-Disposition: form-data; {head}\r\n\r\n{content}\r\n")
}

fn all(parts: &[String]) -> Vec<u8> {
    format!("{}--{B}--\r\n", parts.concat()).into()
}

fn read_with(body: &[u8], boundary: &str) -> Result<(Fields, Files), u16> {
    let mut stream = body;
    read(&mut Source::new(&mut stream), body.len(), boundary, &Room::new(ALL)).map_err(|r| r.0)
}

fn status(body: &[u8]) -> u16 {
    read_with(body, B).map_or_else(|status| status, |_| 200)
}

/// Writes a form again as a browser would.
fn written(fields: &Fields, files: &Files) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, value) in fields {
        out.extend(text(&format!("name=\"{name}\""), value).into_bytes());
    }
    for (name, file) in files {
        let head = format!("name=\"{name}\"; filename=\"{}\"\r\nContent-Type: a/b", file.name);
        let part = text(&head, "\u{0}");
        let (before, after) = part.split_once('\u{0}').unwrap();
        out.extend([before.as_bytes(), file.bytes(), after.as_bytes()].concat());
    }
    out.extend(format!("--{B}--").into_bytes());
    out
}

fn sample() -> Vec<u8> {
    let photo = "name=\"photo\"; filename=\"a b.png\"\r\nContent-Type: image/png";
    all(&[text("name=\"title\"", "T\u{e9}a"), text(photo, "\u{89}PNG\r\n--aB\n\r\n\r\n")])
}

#[test]
fn a_form_with_a_file() {
    let (fields, files) = read_with(&sample(), B).unwrap();
    assert_eq!(fields, Fields::from([("title".to_string(), "T\u{e9}a".to_string())]));
    let [(field, file)] = files.as_slice() else { panic!("{files:?}") };
    assert_eq!((field.as_str(), file.name.as_str()), ("photo", "a b.png"));
    assert_eq!(file.bytes(), "\u{89}PNG\r\n--aB\n\r\n\r\n".as_bytes());
    assert_eq!(read_with(&written(&fields, &files), B), Ok((fields, files)));
    assert_eq!(read_with(&all(&[]), B), Ok((Fields::new(), Files::new())));
    // Nobody chose a file, and one that is empty.
    let nothing = text("name=\"photo\"; filename=\"\"\r\nContent-Type: application/octet-stream", "");
    let empty = text("name=\"other\"; filename=\"x\"", "");
    let (_, files) = read_with(&all(&[nothing, empty]), B).unwrap();
    assert_eq!((files.len(), files[0].0.as_str(), files[0].1.bytes()), (1, "other", &b""[..]));
}

#[test]
fn what_readers_understand_differently_is_refused() {
    let one = |head: &str| status(&all(&[text(head, "x")]));
    for good in [
        "name=\"a\"",
        "name=\"a\" ",
        "name=\"a\"; filename=\"b\"",
        "filename=\"b\"; name=\"a\"",
        "name=\"a\";filename=\"\u{e9} %22;=.png\"",
        "name=\"a\"; filename=\"b\"\r\nContent-Type: audio/webm;codecs=opus",
        "name=\"a\"; filename=\"b\"\r\nCONTENT-TYPE:text/plain",
    ] {
        assert_eq!(one(good), 200, "{good}");
    }
    for bad in [
        "",
        "name=a",
        "name=\"\"",
        "name=\"a",
        "name='a'",
        "name=\"a\";",
        "name=\"a\"; x=\"y\"",
        "name=\"a\"; name=\"a\"",
        "Name=\"a\"",
        "name =\"a\"",
        "name=\"a\\\"b\"",
        "name=\"a\"; filename=\"C:\\b.png\"",
        "name=\"a\"; filename=\"b\"; filename=\"c\"",
        "name=\"a\"; filename=\"b\"; filename*=UTF-8''c",
        "name=\"a\"; filename*=UTF-8''c",
        "name=\"a\"; filename=b",
        "name=\"a\"; filename=\"\"",
        "name=\"a\u{7}\"",
        "name=\"a\u{85}\"",
        "name=\"a\nb\"",
        "name=\"a\rb\"",
        "name=\"a\"\nX: y",
        "filename=\"b\"",
        "name=\"_charset_\"",
        "name=\"_Charset_\"",
        "name=\"a\"\r\nContent-Type: text/plain",
        "name=\"a\"\r\nX-Other: y",
        "name=\"a\"\r\n folded: y",
        "name=\"a\"\r\nContent-Length: 1",
        "name=\"a\"\r\nContent-Disposition: form-data; name=\"a\"",
        "name=\"a\"; filename=\"b\"\r\nContent-Transfer-Encoding: base64",
        "name=\"a\"; filename=\"b\"\r\nContent-Transfer-Encoding: binary",
        "name=\"a\"; filename=\"b\"\r\nContent-Type: text/plain; charset=utf-7",
        "name=\"a\"; filename=\"b\"\r\nContent-Type: Multipart/Mixed; boundary=x",
        "name=\"a\"; filename=\"b\"\r\nContent-Type: message/rfc822",
        "name=\"a\"; filename=\"b\"\r\nContent-Type: a/b\r\nContent-Type: a/b",
    ] {
        assert_eq!(one(bad), 400, "{bad}");
    }
    let whole = |text: &str| status(text.as_bytes());
    let part = text("name=\"a\"", "x");
    for bad in [
        String::new(),
        "x".into(),
        format!("--{B}"),
        format!("--{B}\r\n"),
        format!("--{B}\r\n\r\n--{B}--"),
        format!("--{B}\r\n--{B}--"),
        format!("--{B}\r\n\r\nx\r\n--{B}--"),
        // Without an end, with something before the beginning or after the end.
        part.clone(),
        format!("\r\n{part}--{B}--\r\n"),
        format!("x{part}--{B}--\r\n"),
        format!("{part}--{B}--\r\nx"),
        format!("{part}--{B}--\r\n\r\n"),
        format!("{part}--{B}--\n"),
        format!("{part}--{B}--{part}--{B}--"),
        // Space behind the line, line feeds alone, and the line inside of a value.
        format!("{part}--{B} --"),
        format!("{part}--{B}--").replace("\r\n", "\n"),
        format!("{part}--{B}--").replace(&format!("x\r\n--{B}"), &format!("x\n--{B}")),
        format!("--{B} \r\n{}--{B}--", &part[7..]),
        format!("--{B}x\r\n{}--{B}--", &part[7..]),
        format!("{}--{B}--", text("name=\"a\"", &format!("x--{B}y"))),
        format!("{}--{B}--", text("name=\"a\"", &format!("\n--{B}--"))),
        format!("{}--{B}--", text("name=\"a\"", "\u{0}")),
        // Two fields with one name, whatever they are.
        format!("{part}{part}--{B}--"),
        format!("{part}{}--{B}--", text("name=\"a\"; filename=\"b\"", "y")),
        format!("{0}{0}--{B}--", text("name=\"a\"; filename=\"b\"", "y")),
        format!("{0}{0}--{B}--", text("name=\"a\"; filename=\"\"", "")),
    ] {
        assert_eq!(whole(&bad), 400, "{bad:?}");
    }
    assert_eq!(status(&[text("name=\"a\"", "").replace("\r\n--", "").as_bytes(), b"\xff"].concat()), 400);
}

#[test]
fn what_is_too_much_is_refused() {
    let many = |n: usize| (0..n).map(|i| text(&format!("name=\"a{i}\""), "")).collect::<Vec<_>>();
    assert_eq!((status(&all(&many(20))), status(&all(&many(21)))), (200, 413));
    let long = |n: usize| status(&all(&[text("name=\"a\"", &"\u{e9}".repeat(n))]));
    assert_eq!((long(limits::TEXT), long(limits::TEXT + 1)), (200, 413));
    let three = |text_of: &str| {
        let parts: Vec<_> = (0..3).map(|i| text(&format!("name=\"a{i}\""), text_of)).collect();
        status(&all(&parts))
    };
    assert_eq!(three(&"\u{20ac}".repeat(limits::TEXT / 4)), 200);
    assert_eq!(three(&"\u{20ac}".repeat(limits::TEXT / 2)), 413);
    // The lines before a part.
    let head = |n: usize| status(&all(&[text(&format!("name=\"{}\"", "a".repeat(n)), "")]));
    assert_eq!((head(1_900), head(2_100)), (200, 400));
}

/// Every form that is cut short or has one byte changed is refused, or is read as what it says.
#[test]
fn changed_forms() {
    let body = sample();
    for end in 0..body.len() - 2 {
        assert_eq!(status(&body[..end]), 400, "{end}");
    }
    let mut accepted = 0;
    for at in 0..body.len() {
        for byte in *b"\0\t\n\r \"-;:=\\aB\x7f\x80\xff" {
            let mut raw = body.clone();
            raw[at] = byte;
            if let Ok((fields, files)) = read_with(&raw, B) {
                accepted += 1;
                assert!(fields.values().all(|v| printable(v)));
                assert_eq!(read_with(&written(&fields, &files), B), Ok((fields, files)), "{at} {byte}");
            }
        }
    }
    assert!(accepted > 300, "{accepted}");
}

#[test]
fn boundaries() {
    let from = |kind: &str| {
        let headers = Fields::from([("content-type".to_string(), kind.to_string())]);
        boundary(&headers).map(String::from).map_err(|r| r.0)
    };
    for good in ["aB3", "----WebKitFormBoundary7MA4YWxkTrZu0gW", "a'+_-.b"] {
        assert_eq!(from(&format!("multipart/form-data; boundary={good}")).as_deref(), Ok(good));
    }
    assert_eq!(from("Multipart/Form-Data;boundary=a").as_deref(), Ok("a"));
    for other in [
        "",
        "text/plain",
        "multipart/mixed; boundary=a",
        "application/x-www-form-urlencoded",
        "multipart/form-datax; boundary=a",
    ] {
        assert_eq!(from(other), Err(415), "{other}");
    }
    let long = "a".repeat(71);
    for bad in [
        "",
        "boundary=",
        "boundary=\"a\"",
        "Boundary=a",
        "boundary=a b",
        "boundary=a; charset=utf-8",
        "charset=utf-8; boundary=a",
        "boundary=a;",
        "boundary=a, multipart/form-data",
        "boundary=---",
        "boundary=a\u{e9}",
        "boundary=a:b",
        "boundary=a ;x=y",
        &format!("boundary={long}"),
    ] {
        assert_eq!(from(&format!("multipart/form-data; {bad}")), Err(400), "{bad}");
    }
    let packed = Fields::from([
        ("content-type".to_string(), "multipart/form-data; boundary=a".to_string()),
        ("content-encoding".to_string(), "gzip".to_string()),
    ]);
    assert_eq!(boundary(&packed).map_err(|r| r.0), Err(415));
}

#[test]
fn a_line_that_repeats_itself_is_found() {
    for wanted in ["--a", "--a-a--a-b", "aabaaab", "x"] {
        let finder = Finder::new(wanted.as_bytes());
        for text in ["--a-a--a-a--a-b", "aabaabaaab", "aaaaabaaab", "", "x", "----a", "ax--a-a--a-bx"] {
            for from in 0..=text.len() {
                let want = text[from..].find(wanted).map(|at| at + from);
                assert_eq!(finder.find(text.as_bytes(), from), want, "{wanted} in {text} from {from}");
            }
        }
    }
}

/// Sends bytes without an end, and counts them.
struct Endless(usize);

impl Read for Endless {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        buf.fill(b'-');
        self.0 += buf.len();
        Ok(buf.len())
    }
}

/// Says so before each read.
struct Watched<R, F>(R, F);

impl<R: Read, F: FnMut()> Read for Watched<R, F> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.1();
        self.0.read(buf)
    }
}

/// What a visitor announces takes no memory, only what arrives, and all of them share what there is.
#[test]
fn memory_is_shared() {
    let room = Room::new(ALL);
    let used = || room.taken();
    let mut silent = &b"--"[..];
    assert_eq!(read(&mut Source::new(&mut silent), limits::UPLOAD, B, &room).map_err(|r| r.0), Err(400));
    assert_eq!(used(), 0);
    let mut held = Vec::new();
    for _ in 0..8 {
        let mut share = Share { bytes: 0, of: room.clone() };
        share.grow(limits::UPLOAD).unwrap();
        held.push(share);
    }
    let mut next = Endless(0);
    assert_eq!(read(&mut Source::new(&mut next), limits::UPLOAD, B, &room), Err(FULL));
    // Without room nothing is read.
    assert_eq!((next.0, used()), (0, ALL));
    held.pop();
    assert_eq!(read(&mut Source::new(&mut next), limits::UPLOAD, B, &room), Err(MALFORMED));
    assert!(next.0 <= limits::UPLOAD + 16 * 1024, "{}", next.0);
    drop(held);
    assert_eq!(used(), 0);
    // Whoever sends most of a body and then nothing more has little more than what arrived.
    for sent in [1, 70_000, 3_000_000, limits::UPLOAD - 1] {
        let mut part = &vec![b'-'; sent][..];
        let mut most = 0;
        let mut seen = Watched(&mut part, || most = most.max(used()));
        assert_eq!(read(&mut Source::new(&mut seen), limits::UPLOAD, B, &room).map_err(|r| r.0), Err(400));
        assert!(most <= sent + (sent / 8).max(STEP), "{most} for {sent}");
    }
    // The share is given back once nobody has the files any more.
    let body = sample();
    let mut stream = body.as_slice();
    let (_, mut files) = read(&mut Source::new(&mut stream), body.len(), B, &room).unwrap();
    assert!(used() >= body.len());
    let kept = files.pop();
    drop(files);
    assert!(used() >= body.len());
    drop(kept);
    assert_eq!(used(), 0);
}

#[test]
fn nothing_stands_beside_the_line() {
    let part = text("name=\"a\"", "v");
    assert_eq!(status(&all(std::slice::from_ref(&part))), 200);
    // Two characters in the place of the end of the line.
    assert_eq!(status(&all(&[part.replacen("aB3\r\n", "aB3xy", 1)])), 400);
    assert_eq!(status(&all(&[part.replacen("aB3\r\n", "aB3 \n", 1)])), 400);
    let made = |name: &str, bytes: &[u8]| Sent::made(name.into(), bytes.to_vec());
    assert_eq!(made("a", b"1"), made("a", b"1"));
    assert!(made("a", b"1") != made("a", b"2") && made("a", b"1") != made("b", b"1"));
}
