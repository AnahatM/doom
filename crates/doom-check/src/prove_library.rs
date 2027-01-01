//! What [`super::Prover`] knows about dates, uploads and the later functions on files, texts and lists.

use super::{Kind, Prover, State, Sym, T};
use crate::linear::{Cond, Sum};
use crate::scope::TIME;
use doom_code::{calendar, limits, Builtin};
use doom_syntax::Expr;
use std::rc::Rc;

/// The most decimal places that `text.decimal` takes.
const PLACES: i64 = 18;

impl<'a> Prover<'a> {
    /// A number between these two.
    fn any_of(&mut self, low: i64, high: i64) -> Sym {
        Sym::Int(Rc::new(Sum::var(self.var(low.into(), high.into()))))
    }

    fn moment(&mut self) -> Sym {
        self.any_of(calendar::FIRST, calendar::LAST)
    }

    /// An Option about which nothing is known but the value in it.
    fn perhaps(&mut self, inner: Sym) -> Sym {
        let some = self.maybe();
        self.optional(some, inner)
    }

    /// Notes whether a built-in can refuse these values. That is no site of its own, so it only matters in
    /// contracts and in what they call. The limits of texts and lists do not count.
    pub(super) fn refuses(&mut self, b: Builtin, values: &[Sym], st: &mut State<'a>) {
        let asked = || self.purity.asked.get(self.function) == Some(&true);
        if self.tried > 0 || !(self.inner.is_some() || asked()) {
            return;
        }
        let any = Sym::Any;
        let at = |n: usize| values.get(n).unwrap_or(&any).clone();
        let within = |v: Sym, low: i64, high: i64| {
            let Sym::Int(n) = v else { return None };
            let [low, high] = [low, high].map(|n| Sum::constant(n.into()));
            Some(Cond::all([Cond::at_most(&low, &n)?, Cond::at_most(&n, &high)?]))
        };
        let fine = match b {
            Builtin::Int if matches!(at(0), Sym::Int(_)) => return,
            Builtin::Int | Builtin::TimeAddMonths => None,
            Builtin::TextSplit | Builtin::TextReplace | Builtin::TextCount => {
                Cond::at_most(&Sum::constant(1), &self.len(&at(1)))
            }
            Builtin::TextRepeat => within(at(1), 0, i64::MAX),
            Builtin::TextPad | Builtin::TextPadEnd => {
                let one = Cond::equal(&self.len(&at(2)), &Sum::constant(1));
                within(at(1), 0, i64::MAX).zip(one).map(|(a, b)| Cond::all([a, b]))
            }
            Builtin::TextDecimal => within(at(1), 0, PLACES),
            Builtin::TimeText | Builtin::TimeDay | Builtin::TimeParts | Builtin::TimeFormat => {
                within(at(0), calendar::FIRST, calendar::LAST)
            }
            _ => return,
        };
        if !fine.is_some_and(|c| self.sure(st, &c)) {
            self.can_stop(None);
        }
    }

    pub(super) fn library(&mut self, e: &Expr, b: Builtin, values: &[Sym], st: &mut State<'a>) -> Sym {
        let any = Sym::Any;
        let x = values.first().unwrap_or(&any);
        let fixed = |n: usize| Some(Rc::new(Sum::constant(n as i128)));
        match b {
            Builtin::TimeText => self.sized(T::Str, fixed("2026-12-30T14:05:09Z".len())),
            Builtin::TimeDay => self.sized(T::Str, fixed("2026-12-30".len())),
            // Each part takes as much room as the letters that stand for it, but one letter can be two digits.
            Builtin::TimeFormat => {
                let len = self.len(values.get(1).unwrap_or(&any));
                let made = self.sized(T::Str, None);
                let new = self.len(&made);
                st.know(Cond::at_most(&len, &new));
                st.know(len.plus(&len).and_then(|most| Cond::at_most(&new, &most)));
                made
            }
            Builtin::TimeAddMonths => self.moment(),
            Builtin::TimeParse | Builtin::TimeOf => {
                let moment = self.moment();
                self.perhaps(moment)
            }
            Builtin::TimeParts => self.parts(),
            Builtin::TextPad | Builtin::TextPadEnd => {
                let made = self.sized(T::Str, None);
                let (new, old) = (self.len(&made), self.len(x));
                st.know(Cond::at_most(&old, &new));
                if let Some(Sym::Int(width)) = values.get(1) {
                    st.know(Cond::at_most(width, &new));
                    if let (Some(kept), Some(filled)) = (Cond::equal(&new, &old), Cond::equal(&new, width)) {
                        st.assume(Cond::any([kept, filled]));
                    }
                }
                made
            }
            Builtin::TextRepeat | Builtin::UploadName | Builtin::UploadKind => self.sized(T::Str, None),
            Builtin::TextCount => {
                let (count, len) = (self.any_of(0, limits::TEXT as i64), self.len(x));
                if let Sym::Int(n) = &count {
                    st.know(Cond::at_most(n, &len));
                }
                count
            }
            // An escape is longer than what it stands for.
            Builtin::TextLine => {
                let made = self.sized(T::Str, None);
                st.know(Cond::at_most(&self.len(x), &self.len(&made)));
                made
            }
            Builtin::TextLines | Builtin::FsList => self.fresh(&T::List(Rc::new(T::Str))),
            Builtin::FsLines => {
                let made = self.fresh(&T::List(Rc::new(T::Str)));
                st.know(Cond::at_most(&self.len(&made), &Sum::constant(limits::LINES as i128)));
                made
            }
            Builtin::ListSum => {
                // Every sum of so many unknown numbers could be too large.
                self.must(Kind::Overflow, e, None, st);
                Sym::Int(self.whole())
            }
            Builtin::ListMin | Builtin::ListMax => {
                let some = Cond::at_most(&Sum::constant(1), &self.len(x));
                let some = some.unwrap_or_else(|| self.maybe());
                let found = self.whole();
                self.optional(some, Sym::Int(found))
            }
            Builtin::ListUnique => {
                let (made, len) = (self.sized(self.kind(x), None), self.len(x));
                st.know(Cond::at_most(&self.len(&made), &len));
                made
            }
            Builtin::ListJoin => {
                let len = self.len(x).plus(&self.len(values.get(1).unwrap_or(&any))).map(Rc::new);
                if let Some(len) = &len {
                    st.know(Cond::at_most(len, &Sum::constant(limits::LIST as i128)));
                }
                self.sized(self.kind(x), len)
            }
            Builtin::ListIndex => {
                let (at, len) = (self.any_of(0, limits::LIST as i64), self.len(x));
                let some = self.maybe();
                if let Sym::Int(n) = &at {
                    // Only if there is one: in an empty list no position is below the length.
                    st.know(Cond::below(n, &len).map(|below| Cond::any([some.not(), below])));
                }
                self.optional(some, at)
            }
            Builtin::FsExists | Builtin::UploadSave | Builtin::MailSend | Builtin::AccountInvite => {
                Sym::Bool(self.maybe())
            }
            Builtin::AccountCreate => self.fresh(&T::Option(Rc::new(T::Str))),
            Builtin::UploadSize => self.any_of(0, limits::UPLOAD as i64),
            Builtin::UploadText => self.fresh(&T::Option(Rc::new(T::Str))),
            _ => Sym::Any,
        }
    }

    fn parts(&mut self) -> Sym {
        let at = self.object(T::Struct(TIME));
        let ranges = [
            ("year", 1, 9_999),
            ("month", 1, 12),
            ("day", 1, 31),
            ("hour", 0, 23),
            ("minute", 0, 59),
            ("second", 0, 59),
            ("weekday", 1, 7),
        ];
        for (name, low, high) in ranges {
            let part = self.any_of(low, high);
            if let Some(o) = self.objects.get_mut(at) {
                o.fields.insert(name.into(), part);
            }
        }
        Sym::Object(at)
    }
}
