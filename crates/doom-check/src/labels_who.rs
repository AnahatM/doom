//! What says who is signed in, and what does not any more (SPEC.md section 6.5). The machine has the same rules.

use super::{Analysis, Env, Label, CHECKED, LACKS, PERSONAL, U, UNSURE, WHO};
use doom_code::label::{self, doubtful};
use doom_syntax::{Arm, BinOp, Expr, StrLit};

/// A place that a program gives values to: a field of a struct, or a value that a variant of an enum holds. The
/// numbers are the positions of the struct and the field, or of the enum, the variant and the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Slot {
    Field(usize, usize),
    Held(usize, usize, usize),
}

/// Whether a value with this label holds the name of who is signed in, whatever the program does.
pub(super) fn says_who(l: Label) -> bool {
    l & (WHO | LACKS) == WHO
}

/// The label of what was made from something with label `l`. What was made from a name is not the name.
pub(super) fn derived(l: Label) -> Label {
    label::derived(l) | LACKS
}

/// Whether a text with this label may not ask for data of a person.
pub(super) fn strange(l: Label) -> bool {
    (l & PERSONAL != 0 || doubtful(l)) && !says_who(l)
}

/// The label of a text that is joined from these parts, each a literal or the label of a value. `an` with `n` behind it
/// is `ann` too, so a name needs a literal on each side where something else follows. The machine also looks at what
/// is in the literals and in the name.
pub(super) fn joined(parts: &[Joined]) -> Label {
    let all = together(parts.iter().map(|p| if let Joined::Value(l) = p { *l } else { LACKS }));
    let fixed = |at: Option<usize>| match at.and_then(|at| parts.get(at)) {
        None | Some(Joined::Literal) => true,
        // A value of the program itself.
        Some(Joined::Value(l)) => *l == LACKS,
    };
    let apart = |at: usize| fixed(at.checked_sub(1)) && fixed(Some(at + 1));
    let named = |sure: bool| {
        let of =
            move |p: &Joined| matches!(p, Joined::Value(l) if if sure { says_who(*l) } else { l & WHO != 0 });
        parts.iter().enumerate().filter(move |(_, p)| of(p)).map(|(at, _)| at)
    };
    if named(true).any(apart) {
        // Whoever wrote the rest has a part in it, so it is no address and no account of the person.
        let more = parts.iter().any(|p| matches!(p, Joined::Value(l) if *l & WHO == 0 && *l != LACKS));
        all & !LACKS | if more { PERSONAL } else { 0 }
    } else if named(false).all(apart) {
        all
    } else {
        label::unsure(all) | LACKS
    }
}

/// A part of a joined text.
#[derive(Debug, Clone, Copy)]
pub(super) enum Joined {
    /// Text of the author, which is not empty.
    Literal,
    Value(Label),
}

/// The parts of a template.
pub(super) fn parts(t: &StrLit, labels: &[Label]) -> Vec<Joined> {
    let mut parts = Vec::new();
    for (at, text) in t.lits.iter().enumerate() {
        if !text.is_empty() {
            parts.push(Joined::Literal);
        }
        parts.extend(labels.get(at).map(|l| Joined::Value(*l)));
    }
    parts
}

/// The label of an answer that only depends on a name, such as whether it is another one or what stands under it in a
/// map. It is not the name, and whoever is signed in cannot choose it.
pub(super) fn nameless(l: Label) -> Label {
    label::nameless(l) | LACKS
}

/// The label of what holds all of these. It holds the name if one of them does.
pub(super) fn together(labels: impl IntoIterator<Item = Label>) -> Label {
    let (all, lacks) = labels.into_iter().fold((0, LACKS), |(all, lacks), l| (all | l, lacks & l));
    all & !LACKS | lacks
}

/// The label of `l` after it was asked for with something of label `key`, which says nothing about whose it is.
pub(super) fn asked_with(l: Label, key: Label) -> Label {
    l | nameless(key) & !LACKS
}

/// The label of a number or id that was made from text. If the text held more than the name of a person, it says
/// nobody's name: `0{x}` with a visitor's x is the number x.
pub(super) fn converted(l: Label) -> Label {
    let l = l & !(U | CHECKED);
    let l = if l & UNSURE != 0 { derived(l) } else { l };
    if l & (PERSONAL | WHO) == PERSONAL | WHO {
        l | LACKS
    } else {
        l
    }
}

impl<'a> Analysis<'a, '_> {
    /// Whether this puts two texts together.
    pub(super) fn joins(&self, op: BinOp, e: &Expr) -> bool {
        op == BinOp::Add && !self.facts.sums.contains(&(self.module, e.id))
    }

    /// The values that the literal or `with` at `e` gives to fields. All others come from a value with the label `rest`.
    pub(super) fn values(
        &mut self,
        e: &Expr,
        rest: Label,
        fields: &'a [(String, Expr)],
        env: &mut Env<'a>,
    ) -> Label {
        let of = self.facts.built.get(&(self.module, e.id)).copied();
        let positions = of.and_then(|of| self.facts.fields.get(of));
        let mut labels = Vec::new();
        for (name, value) in fields {
            let l = self.expr(value, env);
            labels.push((name.as_str(), l));
            if let Some((of, at)) = of.zip(positions.and_then(|p| p.get(name.as_str())).copied()) {
                self.gives(Slot::Field(of, at), l);
            }
        }
        if let Some(of) = of {
            self.promises(of, rest, &labels, e.line);
        }
        together(labels.into_iter().map(|(_, l)| l))
    }

    /// `s with { ... }`.
    pub(super) fn with(
        &mut self,
        e: &Expr,
        from: &'a Expr,
        fields: &'a [(String, Expr)],
        env: &mut Env<'a>,
    ) -> Label {
        let whole = self.expr(from, env);
        // All other fields stay as they are, also in a struct that came from a request or a database as a whole.
        let of = self.facts.built.get(&(self.module, e.id)).copied().filter(|_| !says_who(whole));
        if let Some((of, all)) = of.and_then(|of| Some((of, self.facts.fields.get(of)?))) {
            for (_, at) in all.iter().filter(|(name, _)| fields.iter().all(|(changed, _)| changed != *name)) {
                self.gives(Slot::Field(of, *at), whole & !WHO);
            }
        }
        together([whole, self.values(e, whole, fields, env)])
    }

    /// A variant of an enum with the values that it holds.
    pub(super) fn variant(
        &mut self,
        (of, variant): (usize, usize),
        items: &'a [Expr],
        env: &mut Env<'a>,
    ) -> Label {
        let labels = self.all(items, env);
        for (at, l) in labels.iter().enumerate() {
            self.gives(Slot::Held(of, variant, at), *l);
        }
        together(labels)
    }

    fn gives(&mut self, to: Slot, l: Label) {
        let l = l & (WHO | PERSONAL | UNSURE | LACKS);
        let all = self.given.entry(to).or_default();
        if *all | l != *all {
            *all |= l;
            self.waiting.extend(self.readers.get(&to).into_iter().flatten());
        }
    }

    /// What this place is given anywhere. Whoever asks is looked at again if there is more of it.
    fn given_to(&mut self, from: Slot) -> Label {
        self.readers.entry(from).or_default().extend(self.reading);
        self.given.get(&from).copied().unwrap_or_default()
    }

    /// The label of the field that `e` reads from a struct with label `l`. That one of its fields holds the name of a
    /// person says nothing about the others.
    pub(super) fn field(&mut self, e: &Expr, l: Label) -> Label {
        let field = self.facts.read.get(&(self.module, e.id));
        let Some((of, at)) = field.filter(|_| l & WHO != 0) else { return l };
        let given = self.given_to(Slot::Field(*of, *at));
        if given & WHO == 0 {
            nameless(l) | l & given & UNSURE
        } else if given & LACKS != 0 {
            l | LACKS
        } else if says_who(l) {
            // The request, or a text that could be read in two ways, can be in another field.
            l & !((PERSONAL | UNSURE) & !given)
        } else {
            l
        }
    }

    /// The names that an arm gives to what its variant holds, with their labels. `l` is that of the enum. Only a
    /// program makes an enum, so what its variants are given anywhere is all that they can hold.
    pub(super) fn held<A>(&mut self, value: &Expr, arm: &'a Arm<A>, l: Label) -> Vec<(&'a str, Label)> {
        let of = self.facts.chosen.get(&(self.module, value.id)).copied();
        let variants = of.and_then(|of| self.scope.enums.get(of)).map(|(_, e)| e.variants.as_slice());
        let variant = variants.and_then(|all| all.iter().position(|v| v.name == arm.variant));
        let mut label = |at: usize| {
            let Some((of, variant)) = of.zip(variant) else { return l };
            let given = self.given_to(Slot::Held(of, variant, at));
            let lacks = given & LACKS != 0 || l & (WHO | LACKS) == LACKS;
            let named = WHO | PERSONAL | UNSURE;
            l & !(named | LACKS) | l & given & named | if lacks { LACKS } else { 0 }
        };
        arm.bound().map(|(at, name)| (name.as_str(), label(at))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A number made from a text with more in it than the name says nobody's name.
    #[test]
    fn a_number_of_a_name_is_the_name_only_if_nothing_else_was_there() {
        for (from, to) in [
            (U | PERSONAL | WHO, PERSONAL | WHO | LACKS),
            (U | PERSONAL, PERSONAL),
            (CHECKED | WHO, WHO),
            (UNSURE, derived(UNSURE)),
        ] {
            assert_eq!(converted(from), to, "{from}");
        }
        assert!(!says_who(converted(U | PERSONAL | WHO)) && says_who(converted(U | WHO)));
    }
}
