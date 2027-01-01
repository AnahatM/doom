//! What people write who know other languages, and how Doom writes it. A parser stops where the text makes
//! no sense any more, so these look at the words around that place.

use crate::lexer::Tok;

/// Words that begin a statement in other languages.
const WORDS: [(&[&str], &str); 7] = [
    (&["switch", "case", "when"], "a value is taken apart with 'match value { ... }'"),
    (&["elif", "elsif", "elseif"], "write 'else if'"),
    (&["var", "val", "mut", "auto"], "a new variable is written 'let name = value', and it can change later"),
    (&["const"], "a 'const' stands outside of the functions; in here write 'let name = value'"),
    (&["enum", "struct"], "types stand outside of the functions"),
    (&["loop", "do", "repeat", "until", "unless"], "loops are 'while condition { ... }' and 'for item in list { ... }'"),
    (
        &["try", "catch", "throw", "raise", "except"],
        "there are no exceptions; what can be missing is an Option, opened with '??', 'let name = option else { ... }' or 'match'",
    ),
];

const TYPED: &str = "the type of a variable is found by the compiler; write 'let name = value'";
const COUNT: &str = "'for' visits a list, 'for item in list { ... }', and list.range(0, n) counts";
const STEP: &str = "there is no short form for this; write it out, as in 'n = n + 1'";

fn word(tok: Option<&Tok>) -> &str {
    match tok {
        Some(Tok::Ident(name)) => name,
        _ => "",
    }
}

fn mark(tok: Option<&Tok>) -> &str {
    match tok {
        Some(Tok::P(p) | Tok::Kw(p)) => p,
        _ => "",
    }
}

fn begins(name: &str) -> Option<&'static str> {
    WORDS.iter().find(|(words, _)| words.contains(&name)).map(|(_, hint)| *hint)
}

/// Whether a value stands here, right behind another one. No two values follow each other in a line.
fn value(tok: Option<&Tok>) -> bool {
    matches!(tok, Some(Tok::Ident(_) | Tok::Int(_) | Tok::Str(_)))
}

/// Advice for a statement that begins with a word of another language. `tok` gives the tokens of its line.
pub(crate) fn statement<'t>(tok: impl Fn(usize) -> Option<&'t Tok>) -> Option<&'static str> {
    let (first, second) = (tok(0), tok(1));
    if matches!(mark(second), "-")
        && matches!(mark(tok(2)), "-")
        && matches!(mark(tok(3)), "" | "}" | ";" | ")")
    {
        return Some(STEP).filter(|_| !value(tok(3)));
    }
    let hint = begins(word(first))?;
    (value(second) || matches!(mark(second), "{" | "!" | "true" | "false")).then_some(hint)
}

/// Advice for the place where the parser stopped. `tok(0)` is the token that does not fit, `tok(-1)` the one
/// before it. `begun` is how this statement began, or the one before if this one begins here.
pub(crate) fn unexpected<'t>(
    tok: impl Fn(isize) -> Option<&'t Tok>,
    begun: Option<&Tok>,
) -> Option<&'static str> {
    let (before, here) = (mark(tok(-1)), mark(tok(0)));
    Some(match (before, here) {
        ("+" | "-" | "*" | "/" | "%" | "&&" | "||" | "??", "=") | ("+", "+") => STEP,
        (_, "+") if mark(tok(1)) == "+" => STEP,
        ("==" | "!=", "=") => "compare with '==' or '!='",
        ("for", "(") => COUNT,
        (".", ".") => "there are no ranges; list.range(0, n) gives the numbers from 0 up to but without n",
        (_, "=") if matches!(mark(begun), "if" | "while") => "compare with '=='",
        (_, ":") if mark(tok(-2)) == "let" => TYPED,
        (_, "let") => "a constant outside of the functions is written 'const NAME = value'",
        (_, "{") if begins(word(begun)).is_some() => return begins(word(begun)),
        _ => match (word(tok(-1)), word(tok(0))) {
            ("not", _) | (_, "not") => "write '!' for not",
            (_, "and" | "or") => "write '&&' for and, '||' for or",
            ("mut", _) if mark(tok(-2)) == "let" => "every variable can change, so leave 'mut' out",
            (_, "def" | "function" | "func" | "fun" | "async" | "public" | "private" | "static") => {
                "a function is written 'fn name(x: Int) -> Int { ... }', with 'pub' before it for other modules"
            }
            (_, "class" | "interface" | "type" | "record") => {
                "a type is written 'struct Name { field: Type }' or 'enum Name { One, Two(Int) }'"
            }
            (_, "elif" | "elsif" | "elseif") => "write 'else if'",
            _ => return None,
        },
    })
}

/// Advice for a character that no token begins with.
pub(crate) fn character(rest: &str) -> Option<&'static str> {
    Some(match rest.chars().next()? {
        '\'' | '`' | '\u{201c}' | '\u{201d}' | '\u{2018}' | '\u{2019}' => {
            "a text stands between \" and \", and {name} in it stands for a value"
        }
        '?' if rest.starts_with("?.") => {
            "an Option has no fields; open it first with 'let name = option else { ... }' or 'match'"
        }
        '?' => "'if a { b } else { c }' picks one of two values, and 'option ?? value' opens an Option",
        '$' => "a value in a text is written \"{name}\"",
        '#' => "a comment begins with //",
        '&' => "write '&&' for and",
        '|' => "write '||' for or, and ',' between the variants of an enum",
        _ => return None,
    })
}

/// Advice for a name right before a text, as in `f"..."`.
pub(crate) fn prefix(name: &str) -> Option<&'static str> {
    Some(match name {
        "f" | "F" | "r" | "R" | "b" | "u" | "fr" | "rf" | "s" | "t" => {
            "a text needs no letter before it; {name} in it always stands for a value"
        }
        "html" | "print" | "respond" | "log" | "secret" | "input" => {
            "a function is called with round brackets, as in html(\"<p>{name}</p>\")"
        }
        _ => return None,
    })
}
