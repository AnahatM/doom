//! The types of dates, uploads, mail, accounts and the later functions on files, texts and lists (SPEC.md
//! sections 14.8 to 14.14).

use super::{Id, Later, Ty, Types, BOOL, ERROR, INT, STR, UNIT, UPLOAD};
use crate::scope::TIME;
use doom_code::Builtin;
use std::collections::HashSet;

impl Types<'_, '_> {
    /// Whether a handler can get the files of a visitor in a parameter of this type.
    pub(super) fn is_files(&self, param: Option<Ty>) -> bool {
        matches!(param, Some(Ty::Map(file)) if self.kind(file) == Ty::Upload)
    }

    /// Whether there is a file of a visitor somewhere in a value of this type. Such values cannot be compared.
    pub(super) fn holds_upload(&self, t: Id) -> bool {
        let (mut seen, mut chosen) = (HashSet::new(), HashSet::new());
        let mut next = vec![t];
        while let Some(t) = next.pop() {
            match self.innermost(t) {
                Some((_, Ty::Upload)) => return true,
                Some((_, Ty::Struct(s))) if seen.insert(s) => {
                    next.extend(self.structs.get(s).into_iter().flatten().map(|field| field.1));
                }
                Some((_, Ty::Enum(e))) if chosen.insert(e) => {
                    next.extend(self.enums.get(e).into_iter().flatten().flatten());
                }
                _ => {}
            }
        }
        false
    }

    pub(super) fn library(&mut self, b: Builtin, args: [Id; 3], line: u32) -> Id {
        // What the arguments have to be, and what comes out.
        let (wanted, result): (&[Id], Ty) = match b {
            Builtin::TimeText | Builtin::TimeDay => (&[INT], Ty::Str),
            Builtin::TimeParse => (&[STR], Ty::Option(INT)),
            Builtin::TimeParts => (&[INT], Ty::Struct(TIME)),
            Builtin::TimeOf => (&[INT, INT, INT], Ty::Option(INT)),
            Builtin::TimeFormat => (&[INT, STR], Ty::Str),
            Builtin::TimeAddMonths => (&[INT, INT], Ty::Int),
            Builtin::TextRepeat => (&[STR, INT], Ty::Str),
            Builtin::TextPad | Builtin::TextPadEnd => (&[STR, INT, STR], Ty::Str),
            Builtin::TextCount => (&[STR, STR], Ty::Int),
            Builtin::TextLine => (&[STR], Ty::Str),
            Builtin::TextLines | Builtin::FsList => (&[STR], Ty::List(STR)),
            Builtin::ListSum => (&[self.new_type(Ty::List(INT))], Ty::Int),
            Builtin::ListMin | Builtin::ListMax => (&[self.new_type(Ty::List(INT))], Ty::Option(INT)),
            Builtin::ListUnique | Builtin::ListIndex => return self.compared(b, args, line),
            Builtin::ListJoin => {
                let item = self.unknown();
                let list = self.new_type(Ty::List(item));
                let [x, y, _] = args;
                let fits = self.want(x, list, "argument 1 of list.join()", line)
                    && self.want(y, list, "argument 2 of list.join()", line);
                return if fits { x } else { ERROR };
            }
            Builtin::FsExists => (&[STR], Ty::Bool),
            Builtin::FsLines => (&[STR, INT], Ty::List(STR)),
            Builtin::FsAppend => {
                self.later.push((line, Later::Text(b.name(), args[1])));
                (&[STR], Ty::Unit)
            }
            Builtin::MailSend => {
                self.later.push((line, Later::Text(b.name(), args[2])));
                (&[STR, STR], Ty::Bool)
            }
            Builtin::AccountCreate => (&[STR, STR], Ty::Option(STR)),
            Builtin::AccountInvite => (&[STR], Ty::Bool),
            Builtin::AccountRemove => (&[STR], Ty::Unit),
            Builtin::UploadName | Builtin::UploadKind => (&[UPLOAD], Ty::Str),
            Builtin::UploadSize => (&[UPLOAD], Ty::Int),
            Builtin::UploadText => (&[UPLOAD], Ty::Option(STR)),
            Builtin::UploadSave => (&[UPLOAD, STR], Ty::Bool),
            Builtin::UploadSample => (&[STR, STR], Ty::Upload),
            _ => return ERROR,
        };
        for (n, (found, wanted)) in args.into_iter().zip(wanted).enumerate() {
            let which = if b.source_arity() == 1 { String::new() } else { format!("argument {} of ", n + 1) };
            self.want(found, *wanted, &format!("{which}{}()", b.name()), line);
        }
        match result {
            Ty::Str => STR,
            Ty::Int => INT,
            Ty::Bool => BOOL,
            Ty::Unit => UNIT,
            made => self.new_type(made),
        }
    }

    /// The functions that compare the items of a list.
    fn compared(&mut self, b: Builtin, [list, item, _]: [Id; 3], line: u32) -> Id {
        let (item, what) = if b == Builtin::ListUnique {
            (self.unknown(), "each item of list.unique() is")
        } else {
            (item, "list.index() looks for")
        };
        let wanted = self.new_type(Ty::List(item));
        if !self.want(list, wanted, &format!("{}()", b.name()), line) {
            return ERROR;
        }
        self.later.push((line, Later::Single(what, item)));
        if b == Builtin::ListUnique {
            list
        } else {
            self.new_type(Ty::Option(INT))
        }
    }
}
