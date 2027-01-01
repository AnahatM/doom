use super::*;
use crate::value::{Heap, Label};
use std::collections::BTreeMap;

#[derive(Clone, Default)]
struct Count(Arc<Mutex<Vec<u8>>>);

impl Write for Count {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn shown(v: &Value) -> String {
    text(v, &Hidden::default())
}

fn heap() -> Heap {
    Heap::new()
}

#[test]
fn values_are_short_and_quiet() {
    let h = heap();
    let s = |t: &str| h.str(t.into(), Label::U).unwrap();
    for (v, wanted) in [
        (Value::none(), "none"),
        (Value::int(-3, Label::U), "-3"),
        (s("a\"b\\"), r#""a\"b\\""#),
        (s("\u{1b}[2J\r\ntrace  a"), r#""\u001b[2J\u000d\u000atrace  a""#),
        (s("\u{202e}\u{200b}\u{9b}\u{2028}"), r#""\u202e\u200b\u009b\u2028""#),
        (h.list(vec![s("a"), h.list(vec![], Label::U).unwrap()], Label::U).unwrap(), r#"["a", []]"#),
    ] {
        assert_eq!(shown(&v), wanted);
    }
    let long = shown(&s(&"\u{e9}".repeat(1_000)));
    assert!(long.ends_with("and 920 more") && long.chars().count() < 110, "{long}");
    let many = h.list((0..500).map(|i| Value::int(i, Label::U)).collect(), Label::U).unwrap();
    assert_eq!(shown(&many), "[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, and 490 more]");
    let mut deep = s("x");
    for _ in 0..50 {
        deep = h.list(vec![deep], Label::U).unwrap();
    }
    assert_eq!(shown(&deep), "[[[[...]]]]");
    let wide =
        h.list(vec![h.list((0..10).map(|_| s(&"a".repeat(99))).collect(), Label::U).unwrap(); 10], Label::U);
    assert!(shown(&wide.unwrap()).len() < 2 * VALUE);
}

#[test]
fn a_secret_is_hidden_wherever_it_is() {
    let h = heap();
    let secret = |t: &str| h.str(t.into(), Label::S).unwrap();
    let show = |t: &str| {
        let map = BTreeMap::from([("a".to_string(), secret(t)), ("b".into(), Value::int(1, Label::U))]);
        let key = h.put(h.empty_map().unwrap(), &secret(t), Value::int(1, Label::NONE)).unwrap();
        let all = vec![
            secret(t),
            Value::int(t.len() as i64, Label::S),
            Value::bool(t.len() > 3, Label::S.join(Label::U)),
            h.map_of(map, Label::U).unwrap(),
            key,
            h.list(vec![Value::none(); t.len()], Label::S).unwrap(),
        ];
        shown(&h.list(all, Label::NONE).unwrap())
    };
    let seen = show("hunter2");
    assert_eq!(
        seen,
        "[[REDACTED], [REDACTED], [REDACTED], {\"a\": [REDACTED], \"b\": 1}, [REDACTED], [REDACTED]]"
    );
    assert_eq!(seen, show("x"));
}

#[test]
fn a_trace_ends() {
    let to = Count::default();
    let trace = Trace::new(Box::new(to.clone()), true);
    for _ in 0..MOST + 10 {
        trace.step(None, 500, Step::Way(true));
    }
    trace.end();
    let written = String::from_utf8(to.0.lock().unwrap().clone()).unwrap();
    assert_eq!(written.lines().count(), MOST as usize);
    assert!(written.lines().last().unwrap().contains("too long"));
    for line in written.lines().take(3) {
        serde_json::from_str::<serde_json::Value>(line).unwrap();
    }
}

/// A value is hidden in the lines before, and wherever it is later.
#[test]
fn what_was_hidden_once_stays_hidden() {
    let h = heap();
    let s = |t: &str| h.str(t.into(), Label::U).unwrap();
    for json in [false, true] {
        let to = Count::default();
        let trace = Trace::new(Box::new(to.clone()), json);
        for pw in ["correct \"horse\"\n", "short"] {
            let all = h.list(vec![s(pw), s("other")], Label::U).unwrap();
            trace.step(None, 0, Step::Call(vec![&all]));
            assert_eq!(trace.given(Builtin::PasswordHash, [s(pw)].iter()), [HIDDEN]);
            trace.step(
                None,
                0,
                Step::Effect(Builtin::PasswordHash, vec![HIDDEN.into()], Some(&s("$argon2id$xyz"))),
            );
            trace.step(None, 0, Step::Result(&s(&format!("Bearer {pw}"))));
            let keys = [(pw.to_string(), s("x"))].into_iter().collect();
            trace.step(None, 0, Step::Result(&h.map_of(keys, Label::U).unwrap()));
            assert_eq!(trace.given(Builtin::Print, [s("$argon2id$xyz")].iter()), [HIDDEN]);
        }
        trace.end();
        let seen = String::from_utf8(to.0.lock().unwrap().clone()).unwrap();
        assert!(!seen.contains("horse") && !seen.contains("argon2id") && seen.contains("other"), "{seen}");
        // One that is short is hidden where it stands alone.
        assert_eq!(seen.matches("short").count(), 1, "{seen}");
    }
}
