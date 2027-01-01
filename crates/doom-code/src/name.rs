//! What each built-in makes of the name of who is signed in (SPEC.md section 6.5), for the compiler and the machine.

use crate::Builtin;

/// Whether what a built-in gives can still say who is signed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Name {
    /// If what it was given does, unless its own rule says otherwise: it is the same value, a text that holds the whole name, or one that stands for it.
    Kept,
    /// Only items that it leaves as they are.
    Items,
    /// Never. What was made from a name need not be that name any more.
    Gone,
}

impl Builtin {
    /// Whoever adds a built-in decides this too: the test below names all of them.
    pub fn name_after(self) -> Name {
        match self {
            Builtin::Str
            | Builtin::Expect
            | Builtin::Int
            | Builtin::IdParse
            | Builtin::Hash
            | Builtin::Hmac
            | Builtin::PasswordHash
            | Builtin::JsonBuild
            | Builtin::Html
            | Builtin::HtmlChoice
            | Builtin::Page
            | Builtin::JsonAnswer
            | Builtin::PersonalShare
            | Builtin::PersonalRefuse
            | Builtin::NotFound
            | Builtin::Push
            | Builtin::Put
            | Builtin::Keys => Name::Kept,
            Builtin::ListSlice
            | Builtin::ListReverse
            | Builtin::ListSort
            | Builtin::ListUnique
            | Builtin::ListJoin => Name::Items,
            _ => Name::Gone,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All that give no name. A new built-in is missing here, and this test fails until somebody has thought about
    /// what a visitor could do with it.
    const GONE: &str = "respond print log input secret len map db.query db.query_typed db.exec fs.read fs.write fs.exists \
        fs.list fs.lines fs.append exec net.send http.get http.post http.try_get http.try_post json.parse json.read \
        random.bytes id.new password.verify secret.equals time.now time.monotonic redirect file text.split text.join \
        text.trim text.lower text.upper text.contains text.starts_with text.ends_with text.replace text.slice text.find \
        text.decimal text.repeat text.pad text.pad_end text.count text.lines text.line list.contains list.range list.sum list.min list.max \
        list.index time.text time.day time.parse time.parts time.of time.format time.add_months upload.name upload.size \
        upload.kind upload.text upload.save upload.sample mail.send json.schema account.create account.invite account.remove \
        text.url fn.requires fn.ensures";

    #[test]
    fn every_builtin_has_a_rule_for_the_name() {
        let gone: Vec<&str> = GONE.split_whitespace().collect();
        for b in Builtin::ALL {
            let listed = gone.contains(&b.name());
            assert_eq!(listed, b.name_after() == Name::Gone, "is what {} gives the name?", b.name());
        }
        assert_eq!(gone.len(), Builtin::ALL.iter().filter(|b| b.name_after() == Name::Gone).count());
    }
}
