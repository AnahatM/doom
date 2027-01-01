//! The contracts of two versions: which are gone, which say something else, and which ask for more.
//!
//! What a function asks for and ensures is compared by its bytecode. What it checks on the way, and what a struct
//! keeps, has the same meaning wherever its code changed around it, so that is compared by the text, if both
//! versions have a source. An artifact only shows how many such checks a function has.

use super::changes::{came_along, Found};
use super::code::{Code, Name};
use super::facts::{Facts, Place, Promise};
use doom_check::{implied, Kind, Part};
use std::collections::{BTreeMap, BTreeSet};

const KIND: &str = "contract";

/// Whose contracts they are, and of which kind.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Owner {
    pub module: String,
    /// `half()` or `Order`.
    pub name: String,
    pub kind: Kind,
}

/// One condition of a source.
pub(crate) struct Written {
    /// Without its texts.
    pub what: String,
    /// All that it says.
    pub text: String,
    /// What `&&` joins in it.
    pub parts: Vec<Part>,
    /// Each function that it calls, with a digest of what that does.
    pub calls: BTreeMap<String, String>,
    pub place: Place,
}

/// Whether what a condition said is still said by others, which may say more.
fn still_said(was: &Written, by: &[&Written]) -> bool {
    let same =
        |new: &&&Written| was.calls.iter().all(|(f, digest)| new.calls.get(f).is_none_or(|d| d == digest));
    let parts = by.iter().filter(same).flat_map(|new| &new.parts);
    was.parts.iter().all(|part| implied(part, parts.clone()))
}

pub(crate) type Claims = BTreeMap<Owner, Vec<Written>>;

pub(super) fn compare(old: &Facts, new: &Facts, found: &mut Found) {
    let (before, now) = (by_function(old), by_function(new));
    let sources = old.written.as_ref().zip(new.written.as_ref());
    for (name @ (module, function), code) in &new.code {
        let place = new.lines.get(name).unwrap_or(&None);
        let Some(was) = old.code.get(name) else {
            if (!code.promises.is_empty() || code.checks > 0) && !came_along(old, new, module) {
                found.other(KIND, place, format!("{module}.{function}() has contracts"));
            }
            continue;
        };
        let written = |all: &Claims, kind| {
            all.contains_key(&Owner { module: module.clone(), name: format!("{function}()"), kind })
        };
        let more = sources.and_then(|sources| promises_more(sources, (old, new), name, (was, code)));
        if let Some(more) = &more {
            let what = format!("{module}.{function}() promises more, ensures: {more}");
            found.other(KIND, place_of(&now, name, Kind::Ensures, place), what);
        }
        for kind in [Kind::Requires, Kind::Ensures] {
            if kind == Kind::Ensures && more.is_some() {
                continue;
            }
            // A check at the end of a function looks like an 'ensures' in its bytecode.
            if sources.is_none_or(|(a, b)| written(a, kind) || written(b, kind)) {
                let of = |all: &BTreeMap<_, Vec<&Promise>>| said(all, name, kind);
                counted(
                    name,
                    kind,
                    (was, code),
                    (of(&before), of(&now)),
                    place_of(&now, name, kind, place),
                    found,
                );
            }
        }
        if sources.is_none() && code.checks < was.checks {
            let what = format!("{module}.{function}() lost a promise, one that it checks on the way");
            found.wider(KIND, place, what);
        }
    }
    if let Some((before, now)) = sources {
        texts((old, before), (new, now), found);
    }
    let unproved = |all: &[&Promise]| all.iter().filter(|p| !p.proved).count();
    for ((module, function, kind), all) in &now {
        let Some(was) = before.get(&(*module, *function, *kind)) else { continue };
        if unproved(all) > unproved(was) {
            let place = all.iter().find(|p| !p.proved).map_or(&None, |p| &p.place);
            let what = format!("a '{kind}' of {module}.{function}() is no longer proved, only checked");
            found.other(KIND, place, what);
        }
    }
}

/// The new words of a function that ensures all that it did before, and more. The bytecode shows only that they are
/// other ones.
fn promises_more(
    (before, now): (&Claims, &Claims),
    (old, new): (&Facts, &Facts),
    name @ (module, function): &Name,
    (was, is): (&Code, &Code),
) -> Option<String> {
    // The same word has to mean the same.
    if old.takes.get(name)? != new.takes.get(name)? {
        return None;
    }
    let owner = Owner { module: module.clone(), name: format!("{function}()"), kind: Kind::Ensures };
    let (was_said, is_said) = (before.get(&owner)?, now.get(&owner)?);
    let (gone, added) = (without(was_said, is_said), without(is_said, was_said));
    let of =
        |code: &Code| code.promises.iter().filter(|(k, _)| *k == Kind::Ensures.name()).cloned().collect();
    let (was, is): (BTreeSet<_>, BTreeSet<_>) = (of(was), of(is));
    // If more is another one than these words say, a function in them is.
    let explained = !gone.is_empty() && was.difference(&is).count() == gone.len();
    (explained && gone.iter().all(|w| still_said(w, &added))).then(|| list(&added, false))
}

type ByFunction<'f> = BTreeMap<(&'f str, &'f str, &'f str), Vec<&'f Promise>>;

/// The contracts of one kind that a function has.
fn by_function(facts: &Facts) -> ByFunction<'_> {
    let mut out = ByFunction::new();
    for p in &facts.promises {
        out.entry((p.module.as_str(), p.function.as_str(), p.kind.as_str())).or_default().push(p);
    }
    out
}

fn said(all: &ByFunction, (module, function): &Name, kind: Kind) -> BTreeSet<String> {
    let all = all.get(&(module.as_str(), function.as_str(), kind.name()));
    all.into_iter().flatten().filter_map(|p| p.what.clone()).collect()
}

fn place_of<'f>(all: &ByFunction<'f>, (module, function): &Name, kind: Kind, other: &'f Place) -> &'f Place {
    let all = all.get(&(module.as_str(), function.as_str(), kind.name()));
    all.and_then(|all| all.first()).map_or(other, |p| &p.place)
}

/// What a function asks for or ensures, by its bytecode. `a` and `b` are how a source says it.
fn counted(
    (module, function): &Name,
    kind: Kind,
    (was, is): (&Code, &Code),
    (a, b): (BTreeSet<String>, BTreeSet<String>),
    at: &Place,
    found: &mut Found,
) {
    let of = |code: &Code| -> BTreeSet<String> {
        code.promises.iter().filter(|(k, _)| *k == kind.name()).map(|(_, p)| p.clone()).collect()
    };
    let (was, is) = (of(was), of(is));
    let list = |all: &BTreeSet<String>, others: &BTreeSet<String>| {
        all.difference(others).map(String::as_str).collect::<Vec<_>>().join(", ")
    };
    let (missing, added) = (list(&a, &b), list(&b, &a));
    let kind_name = kind.name();
    if was.difference(&is).next().is_some() {
        let what = if missing.is_empty() && !b.is_empty() && is.len() >= was.len() {
            // The words are the same, and a function in them is not.
            format!("a promise of {module}.{function}() means something else now, {kind_name}")
        } else if missing.is_empty() {
            format!("{module}.{function}() lost a promise, {kind_name}")
        } else if added.is_empty() {
            format!("{module}.{function}() lost a promise, {kind_name}: {missing}")
        } else {
            format!("{module}.{function}() lost a promise, {kind_name}: {missing}; now it says {added}")
        };
        found.wider(KIND, at, what);
    } else if is.len() > was.len() {
        let added = if added.is_empty() { added } else { format!(": {added}") };
        if kind == Kind::Requires {
            // Whoever could call it before may not be able to now.
            found.wider(
                KIND,
                at,
                format!("{module}.{function}() asks for more than before, requires{added}"),
            );
        } else {
            found.other(KIND, at, format!("{module}.{function}() promises more, {kind_name}{added}"));
        }
    }
}

/// What a function checks on the way and what a struct keeps, by the sources.
fn texts((old, before): (&Facts, &Claims), (new, now): (&Facts, &Claims), found: &mut Found) {
    let nothing = Vec::new();
    let here = |facts: &Facts, o: &Owner| match o.name.strip_suffix("()") {
        Some(function) => facts.code.contains_key(&(o.module.clone(), function.into())),
        None => facts.structs.contains(&(o.module.clone(), o.name.clone())),
    };
    let other = |o: &&Owner| !matches!(o.kind, Kind::Requires | Kind::Ensures);
    let owners: BTreeSet<&Owner> = before.keys().chain(now.keys()).filter(other).collect();
    for owner in owners.into_iter().filter(|o| here(old, o) && here(new, o)) {
        let Owner { module, name, kind } = owner;
        let kind = kind.name();
        let (was, is) = (before.get(owner).unwrap_or(&nothing), now.get(owner).unwrap_or(&nothing));
        let (gone, added) = (without(was, is), without(is, was));
        let place = added.first().copied().or(is.first()).map_or(&None, |w| &w.place);
        // What a loop counts down is a number and no condition.
        let more_said = owner.kind != Kind::Decreases && gone.iter().all(|w| still_said(w, &added));
        // The value of a constant is only shown if nothing else is different.
        let full = list(&gone, false) == list(&added, false);
        let (lost, more) = (list(&gone, full), list(&added, full));
        if !gone.is_empty() && !more_said {
            let more = if added.is_empty() {
                String::new()
            } else {
                format!("; now it says {}", if lost == more { "another text" } else { &more })
            };
            found.wider(KIND, place, format!("{module}.{name} lost a promise, {kind}: {lost}{more}"));
        } else if !added.is_empty() {
            found.other(KIND, place, format!("{module}.{name} promises more, {kind}: {more}"));
        }
        for w in is {
            let Some(old) = was.iter().find(|old| old.text == w.text) else { continue };
            for (f, _) in w.calls.iter().filter(|(f, digest)| old.calls.get(*f) != Some(*digest)) {
                let what = format!("{f}, which a '{kind}' of {module}.{name} calls, does something else now");
                found.wider(KIND, &w.place, what);
            }
        }
    }
}

/// Conditions for a message. Without its texts a condition can look as it did before, and a text of the source is
/// never shown, because it could be a key.
fn list(all: &[&Written], full: bool) -> String {
    let said = all.iter().map(|w| if full && !w.text.contains('"') { &*w.text } else { &*w.what });
    said.collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(", ")
}

/// Those of `all` that say what none of the others does. Two that say the same count as two.
fn without<'w>(all: &'w [Written], others: &[Written]) -> Vec<&'w Written> {
    let mut left: Vec<&str> = others.iter().map(|w| w.text.as_str()).collect();
    let new = |w: &&Written| match left.iter().position(|text| *text == w.text) {
        Some(at) => {
            left.swap_remove(at);
            false
        }
        None => true,
    };
    all.iter().filter(new).collect()
}
