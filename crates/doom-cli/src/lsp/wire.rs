//! The messages of the Language Server Protocol: a length, an empty line, and JSON.

use serde_json::{json, Value};
use std::io::{self, BufRead, Read, Write};

/// Longest message that is read. An editor sends the whole text of a file.
const MOST: usize = 32 * 1024 * 1024;
/// Longest line before a message, and how many of them.
const LINE: u64 = 1024;
const LINES: usize = 32;

/// The next message, or `None` at the end. A message that is not JSON is `Some(Err)`: the one after it can
/// still be read.
pub(crate) fn read(from: &mut impl BufRead) -> io::Result<Option<Result<Value, ()>>> {
    let broken = |why: &str| io::Error::new(io::ErrorKind::InvalidData, why);
    let mut length = None;
    for nth in 0.. {
        let mut line = Vec::new();
        from.take(LINE).read_until(b'\n', &mut line)?;
        if line.is_empty() && nth == 0 {
            return Ok(None);
        }
        if !line.ends_with(b"\n") || nth > LINES {
            return Err(broken("this is no header of a message"));
        }
        let line = String::from_utf8_lossy(&line);
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("Content-Length") {
                length = value.trim().parse::<usize>().ok();
            }
        }
    }
    let length = length
        .filter(|n| *n <= MOST)
        .ok_or_else(|| broken("the length of a message is missing or too large"))?;
    let mut body = Vec::new();
    from.take(length as u64).read_to_end(&mut body)?;
    if body.len() < length {
        return Err(broken("a message was cut off"));
    }
    Ok(Some(serde_json::from_slice(&body).map_err(drop)))
}

pub(crate) fn write(to: &mut impl Write, message: &Value) -> io::Result<()> {
    let body = message.to_string();
    write!(to, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    to.flush()
}

pub(crate) fn result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub(crate) fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

pub(crate) fn notify(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_read_one_after_the_other() {
        let mut out = Vec::new();
        write(&mut out, &json!({ "a": "\u{e9}" })).unwrap();
        out.extend(b"content-length: 3\r\nContent-Type: x\r\n\r\n{,}Content-Length: 2\n\n[]");
        let mut from = out.as_slice();
        assert_eq!(read(&mut from).unwrap(), Some(Ok(json!({ "a": "\u{e9}" }))));
        assert_eq!(read(&mut from).unwrap(), Some(Err(())));
        assert_eq!(read(&mut from).unwrap(), Some(Ok(json!([]))));
        assert_eq!(read(&mut from).unwrap(), None);
    }

    #[test]
    fn what_is_no_message_ends_the_conversation() {
        let long = format!("X: {}\r\n\r\n", "a".repeat(5000));
        let many = "X: a\r\n".repeat(100);
        for bad in [
            "\r\n",
            "Content-Length: -1\r\n\r\n",
            "Content-Length: 99999999999\r\n\r\n",
            "Content-Length: 5\r\n\r\n{}",
            "abc",
            &long,
            &many,
        ] {
            assert!(read(&mut bad.as_bytes()).is_err(), "{bad:.40}");
        }
    }
}
