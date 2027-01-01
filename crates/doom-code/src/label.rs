//! What a value is about, one bit for each fact (SPEC.md section 6.5). The checker follows these through the
//! source, and the machine through every value, so both take the numbers from here.

pub type Bits = u16;

macro_rules! labels {
    ($($(#[$about:meta])* $name:ident = $bits:expr;)*) => {
        $($(#[$about])* pub const $name: Bits = $bits;)*
        /// All of them with their names.
        #[cfg(test)]
        const ALL: &[(&str, Bits)] = &[$((stringify!($name), $name)),*];
    };
}

labels! {
    /// Untrusted.
    U = 1;
    /// Secret.
    S = 2;
    /// From a request of someone who signed in, for a route that is not `shared`. It may ask for data of
    /// somebody else, so a query that uses it must also use `WHO`.
    PERSONAL = 4;
    /// Holds the whole name of who is signed in. Whatever could be only a part of it, or something beside it, loses
    /// this.
    WHO = 8;
    /// Part of a request, also after a check made it trusted.
    REQUEST = 16;
    /// Comes from the database, so that a field of it can be the number of a record. Only the checker needs it.
    ROW = 32;
    /// The number of a record. Whoever sees one can guess the others.
    NUMBER = 64;
    /// Text from outside that passed `expect`. It has the form that the author asked for, and is still nothing
    /// that may run as code.
    CHECKED = 128;
    /// A number or id made from such text. It cannot be a command or an option, and it is still no constant.
    /// Only the machine needs it.
    CONVERTED = 256;
    /// About somebody who is signed in, and the author did not say that others may read it. It may not go to
    /// an AI model.
    PRIVATE = 512;
    /// The same on a route that is not `shared`, so that not even other people who are signed in may read it.
    /// It may not go to them in a mail.
    OWN = 1024;
    /// May be something that does not hold the name of who is signed in: what an `if` chose, or an item of a list.
    /// Only the checker needs it.
    LACKS = 2048;
    /// *Doubtful*: a text with that name in it which could be read as one with the name of somebody else.
    UNSURE = 4096;
}

/// The name of a person has a separator of paths in it. Only the machine needs it, so it shares the bit of
/// [`LACKS`].
pub const PARTED: Bits = LACKS;

/// What `personal.share` takes away.
pub const PERSON: Bits = PRIVATE | OWN;

/// The label of what was made from parts of something, such as a name in small letters. A changed name is not the
/// name any more, so it does not say who is signed in. It is still about that person and nobody else, also on
/// a route that is `shared`: everybody there may see the data, and not who asks for it.
#[inline]
pub fn derived(l: Bits) -> Bits {
    if l & (WHO | UNSURE) != 0 {
        nameless(l) | PERSONAL | OWN
    } else {
        l
    }
}

/// The label of what says nothing about a name that was there, not even that it is about the person.
#[inline]
pub fn nameless(l: Bits) -> Bits {
    l & !(WHO | UNSURE | LACKS)
}

/// The label of a text that could be read as one with another name in it.
#[inline]
pub fn unsure(l: Bits) -> Bits {
    if l & WHO != 0 {
        l & !WHO | UNSURE
    } else {
        l
    }
}

/// Whether it may not ask for data, because it could be that of somebody else. Where a route is shared, all who are
/// signed in may see the same.
pub fn doubtful(l: Bits) -> bool {
    l & UNSURE != 0 && l & PERSON != PRIVATE
}

/// The label of what `personal.share` gives back. It names nobody, so no question takes it for who is signed in.
pub fn shared(l: Bits) -> Bits {
    derived(l) & !PERSON
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_name_is_still_about_somebody() {
        for kept in [U, U | PRIVATE, U | PERSON] {
            assert_eq!(derived(kept | WHO), kept | PERSONAL | OWN);
            assert_eq!((derived(kept), shared(kept)), (kept, U));
            assert_eq!(shared(kept | WHO), U | PERSONAL);
        }
    }

    #[test]
    fn each_label_has_a_bit_of_its_own() {
        let mut all = 0;
        for (name, bits) in ALL {
            assert_eq!((bits.count_ones(), all & bits), (1, 0), "{name}");
            all |= bits;
        }
    }
}
