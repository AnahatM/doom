//! Characters that do something instead of being seen. What comes from a program or a visitor must not hide text
//! from a person that a model or a terminal reads.

/// Whether a character ends a line, controls a terminal, turns the direction of text around, or is invisible.
/// Those that Unicode calls "default ignorable" are all here, because any of them can carry text that nobody sees.
pub fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
            | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
            | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// The text with an escape such as `\u{200b}` for each of these characters.
pub fn visible(text: &str) -> String {
    escaped(text, |c, _| hidden(c))
}

/// The same for text of several lines, where the ends of lines and tabs stay.
pub fn visible_lines(text: &str) -> String {
    escaped(text, hides)
}

/// Whether a text of several lines has something that nobody sees.
pub fn hides_something(text: &str) -> bool {
    let next = text.chars().skip(1).map(Some).chain([None]);
    text.chars().zip(next).any(|(c, next)| hides(c, next))
}

/// Whether a character is hidden in a text of several lines, and does not end one of them.
fn hides(c: char, next: Option<char>) -> bool {
    hidden(c) && !matches!((c, next), ('\n' | '\t', _) | ('\r', Some('\n')))
}

fn escaped(text: &str, hides: impl Fn(char, Option<char>) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.chars();
    while let Some(c) = rest.next() {
        if hides(c, rest.clone().next()) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

/// Whether a character ends a line or controls a terminal. A tab only makes room.
pub fn moves(c: char) -> bool {
    c != '\t' && c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

/// A text on one line: such characters are written as an escape, the short forms of a program or its number.
pub fn on_one_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if moves(c) => out.extend(c.escape_unicode()),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_stays_one() {
        assert_eq!(
            on_one_line("a\tb\r\n\u{1b}[2J\u{85}\u{2028}\\n \u{e9}"),
            "a\tb\\r\\n\\u{1b}[2J\\u{85}\\u{2028}\\n \u{e9}"
        );
        assert!((0..=0x10ffff).filter_map(char::from_u32).all(|c| !moves(c) || hidden(c)));
    }

    #[test]
    fn nothing_hides() {
        let tags: String = "hi".chars().filter_map(|c| char::from_u32(0xe0000 + c as u32)).collect();
        assert_eq!(visible(&format!("a{tags}b\n")), "a\\u{e0068}\\u{e0069}b\\u{a}");
        assert_eq!(visible_lines("a\tb\r\n\u{202e}c\rd"), "a\tb\r\n\\u{202e}c\\u{d}d");
        assert!(hides_something("a\rb") && !hides_something("a\r\n\tb"));
        assert_eq!(
            visible("Gr\u{fc}\u{df}e, \u{4f60}\u{597d}, \u{1f600}"),
            "Gr\u{fc}\u{df}e, \u{4f60}\u{597d}, \u{1f600}"
        );
    }
}
