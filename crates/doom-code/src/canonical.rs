//! Canonical JSON (SPEC.md section 9.2). The output is pure ASCII.

use serde_json::Value;
use std::fmt::Write;

/// Serialises `v`, or returns `None` if it holds a number the canonical form does not define:
/// anything with a fraction or exponent, or outside the 64-bit integer ranges.
pub fn canonical(v: &Value) -> Option<String> {
    let mut out = String::new();
    write_value(v, &mut out)?;
    Some(out)
}

fn write_value(v: &Value, out: &mut String) -> Option<()> {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        // Most numbers of an artifact are places that have one digit.
        Value::Number(n) => match (n.as_u64(), n.as_i64()) {
            (Some(n @ 0..=9), _) => out.push(char::from(b'0' + n as u8)),
            (Some(n), _) => write!(out, "{n}").ok()?,
            (None, Some(n)) => write!(out, "{n}").ok()?,
            (None, None) => return None,
        },
        Value::String(s) => write_string(s, out),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(item, out)?;
            }
            out.push(']');
        }
        Value::Object(map) => {
            // UTF-8 byte order is code point order. Looked at here rather than relying on the map type.
            if map.keys().is_sorted() {
                write_entries(map.iter(), out)?;
            } else {
                let mut entries: Vec<_> = map.iter().collect();
                entries.sort_by(|a, b| a.0.cmp(b.0));
                write_entries(entries.into_iter(), out)?;
            }
        }
    }
    Some(())
}

fn write_entries<'v>(entries: impl Iterator<Item = (&'v String, &'v Value)>, out: &mut String) -> Option<()> {
    out.push('{');
    for (i, (k, item)) in entries.enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_string(k, out);
        out.push(':');
        write_value(item, out)?;
    }
    out.push('}');
    Some(())
}

fn write_string(s: &str, out: &mut String) {
    out.push('"');
    if s.bytes().all(|b| matches!(b, b' '..=b'~') && b != b'"' && b != b'\\') {
        out.push_str(s);
        out.push('"');
        return;
    }
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    // Writing to a String cannot fail.
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn matches_python_json_dumps() {
        let v = json!({"b": [1, -2, true, null], "a": "q\"\\\n\r\t\u{8}\u{c}\u{1}\u{7f}~\u{e9}\u{ffff}\u{1f600}/", "\u{e9}": {}, "B": []});
        // json.dumps(v, sort_keys=True, separators=(",", ":"))
        let want = r#"{"B":[],"a":"q\"\\\n\r\t\b\f\u0001\u007f~\u00e9\uffff\ud83d\ude00/","b":[1,-2,true,null],"\u00e9":{}}"#;
        assert_eq!(canonical(&v).unwrap(), want);
    }

    #[test]
    fn integers_only() {
        assert_eq!(
            canonical(&json!([i64::MIN, u64::MAX])).unwrap(),
            "[-9223372036854775808,18446744073709551615]"
        );
        assert_eq!(canonical(&json!([1.0])), None);
        assert_eq!(canonical(&serde_json::from_str("1e3").unwrap()), None);
        assert_eq!(canonical(&serde_json::from_str("99999999999999999999").unwrap()), None);
    }
}
