//! Marks that belong to a letter: vowel signs, tones, points (SPEC.md section 14.14). Many scripts cannot write a
//! name without them. They can also be piled up, doubled and put in another order, which looks the same or like
//! nothing at all. So each mark has a step, and after one letter the steps only go up: there is one order, and
//! nothing stands twice.
//!
//! The steps follow the syllables that chapters 9, 12, 13 and 16 of the Unicode Standard describe, for the scripts that
//! its annex 31 recommends for names. A mark that is not here is in no name, even if somebody writes it in old texts.

use crate::composed;
use regex::Regex;
use std::sync::LazyLock;

pub const NON_JOINER: char = '\u{200c}';
pub const JOINER: char = '\u{200d}';
/// The point between two syllables of Tibetan.
pub const TSHEG: char = '\u{f0b}';

/// Steps that several scripts share. Others stand between them.
const CHANGES: u8 = 1;
const VOWEL: u8 = 3;
/// From here on a mark ends the syllable, and can also stand behind a letter that is a vowel.
const ENDS: u8 = 9;
/// Takes the vowel away, or puts the next letter below.
const VIRAMA: u8 = 15;

/// Marks after one letter. No name needs more.
const MOST: u8 = 5;

static MARK: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^\p{M}$").ok());

/// Whether a character is a mark that changes the one before it.
pub fn is_mark(c: char) -> bool {
    // The pattern is constant and tested. If it ever failed to compile, refusing is safe.
    !c.is_ascii() && MARK.as_ref().is_none_or(|m| m.is_match(c.encode_utf8(&mut [0; 4])))
}

/// What a letter can have behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Letter {
    /// Every mark of its script.
    Whole,
    /// Only what ends a syllable: a sign of a vowel would make another vowel of it.
    Vowel,
    Nothing,
}

/// The letters and marks of the scripts of India, whose blocks have the same places for the same things.
fn indic(c: u32) -> (u32, u32) {
    (c & !0x7f, c & 0x7f)
}

fn letter(c: char) -> Letter {
    let n = u32::from(c);
    match n {
        0x900..=0xd7f => match indic(n) {
            (_, 0x04..=0x14 | 0x60 | 0x61) | (0x900, 0x72..=0x77) | (0xa00, 0x72 | 0x73) => Letter::Vowel,
            (_, 0x15..=0x39 | 0x58..=0x5f) | (0x900, 0x78..=0x7f) | (0x980, 0x70 | 0x71) | (0xb00, 0x71) => {
                Letter::Whole
            }
            _ => Letter::Nothing,
        },
        0xd85..=0xd96 | 0x17a5..=0x17b3 | 0x1023..=0x102a => Letter::Vowel,
        // Hebrew, Arabic, Sinhala, Thai, Lao, Tibetan, Myanmar and Khmer. No digit is a letter that takes marks.
        0x5d0..=0x5ea
        | 0x620..=0x64a
        | 0x671..=0x6d5
        | 0x6ee
        | 0x6ef
        | 0x6fa..=0x6ff
        | 0x750..=0x77f
        | 0x870..=0x8ff
        | 0xd9a..=0xdc6
        | 0xe01..=0xe2e
        | 0xe81..=0xeae
        | 0xedc..=0xedf
        | 0xf40..=0xf6c
        | 0x1000..=0x1021
        | 0x103f
        | 0x1780..=0x17a2 => Letter::Whole,
        _ if single(n) => Letter::Whole,
        _ if n < 0x370 || (0x1e00..0x1f00).contains(&n) => latin(c),
        _ => Letter::Nothing,
    }
}

/// Scripts of which only this is known here: a letter has one mark at most. Then there is no order.
fn single(n: u32) -> bool {
    matches!(n, 0x700..=0x86f | 0x1700..=0x177f | 0x1900..=0x1cff | 0xa800..=0xa95f | 0xa980..=0xaaff | 0xabc0..=0xabff)
}

/// A letter of Latin can have a tone, as those of many languages of Africa have, if it has nothing above it yet. An
/// `i` without its dot would become another letter by that.
fn latin(c: char) -> Letter {
    let dotless = matches!(c, '\u{131}' | '\u{237}' | '\u{269}' | '\u{26a}');
    let above = composed::parts(c).into_iter().any(|c| matches!(c, '\u{300}'..='\u{314}'));
    if dotless || above {
        Letter::Nothing
    } else {
        Letter::Whole
    }
}

fn step(c: char) -> Option<u8> {
    let n = u32::from(c);
    let step = match n {
        // Tones on letters of Latin that have no character for both.
        0x300..=0x304 | 0x30c => VOWEL,
        // Hebrew
        0x5b0..=0x5b9 | 0x5bb => VOWEL,
        0x5bc => VOWEL + 1,
        0x5c1 | 0x5c2 => VOWEL + 2,
        // Arabic
        0x64b..=0x650 | 0x652 => VOWEL,
        0x651 => VOWEL + 1,
        0x670 => ENDS,
        0x900..=0xd7f => match indic(n) {
            (0xb80 | 0xd00, 0x3c) => return None,
            (_, 0x3c) => CHANGES,
            (_, 0x3e..=0x4c | 0x62 | 0x63)
            | (0x900, 0x3a | 0x3b | 0x4e | 0x4f | 0x55..=0x57)
            | (0xd00, 0x57) => VOWEL,
            (0xb80, 0x01..=0x03) => return None,
            (_, 0x01..=0x03) | (0xa00, 0x70 | 0x71) => ENDS,
            (_, 0x4d) => VIRAMA,
            _ => return None,
        },
        // Sinhala
        0xd81..=0xd83 => ENDS,
        0xdca => VIRAMA,
        0xdcf..=0xddf | 0xdf2 | 0xdf3 => VOWEL,
        // Thai and Lao
        0xe31 | 0xe34..=0xe39 | 0xe47 | 0xeb1 | 0xeb4..=0xeb9 | 0xebb | 0xecd => VOWEL,
        0xe48..=0xe4c | 0xec8..=0xecc => ENDS,
        0xebc => CHANGES,
        // Tibetan: letters below others, vowels, and the sign for a nasal sound
        0xf90..=0xfb8 => CHANGES,
        0xf72 | 0xf74 | 0xf7a..=0xf7d => VOWEL,
        0xf7e | 0xf7f => ENDS,
        // Myanmar: four letters that join others, vowels from the left to the right, and what ends a syllable
        0x103b..=0x103e => u8::try_from(n - 0x103a).unwrap_or(CHANGES),
        0x1031 => 5,
        0x102d | 0x102e | 0x1032 => 6,
        0x102f | 0x1030 => 7,
        0x102b | 0x102c => 8,
        0x1036 => ENDS,
        0x1037 => ENDS + 1,
        0x103a => ENDS + 2,
        0x1038 => ENDS + 3,
        0x1039 | 0x17d2 => VIRAMA,
        // Khmer
        0x17c9 | 0x17ca => CHANGES,
        0x17b6..=0x17c5 => VOWEL,
        0x17c6 | 0x17c7 => ENDS,
        0x17cb..=0x17d1 => ENDS + 1,
        _ if single(n) => VOWEL,
        _ => return None,
    };
    Some(step)
}

/// Letters of Arabic that join the next one, so that a joiner that keeps them apart is seen (RFC 5892, appendix A.1).
fn joins_next(c: char) -> bool {
    matches!(u32::from(c), 0x620 | 0x626 | 0x628 | 0x62a..=0x62e | 0x633..=0x63f | 0x641..=0x647 | 0x649 | 0x64a
        | 0x66e | 0x66f | 0x678..=0x687 | 0x69a..=0x6bf | 0x6c1 | 0x6c2 | 0x6cc | 0x6ce | 0x6d0 | 0x6d1
        | 0x6fa..=0x6fc | 0x6ff)
}

/// Letters of Arabic that join the one before them, which are all but two.
fn joins_last(c: char) -> bool {
    matches!(u32::from(c), 0x620 | 0x622..=0x63f | 0x641..=0x64a | 0x66e | 0x66f | 0x671..=0x673 | 0x675..=0x6d3
        | 0x6d5 | 0x6ee | 0x6ef | 0x6fa..=0x6fc | 0x6ff)
}

/// Whether every mark, joiner and point between syllables of a text stands where it belongs. The text is in its
/// normal form. What a letter is, and whether the scripts go together, is not asked here.
pub fn stand_well(text: &str) -> bool {
    let all: Vec<char> = text.chars().collect();
    let at = |i: usize| all.get(i).copied().unwrap_or(' ');
    // The letter to which the marks belong, whether it is below another one, the step of the last mark, and how
    // many there are.
    let (mut letter_before, mut low, mut last, mut count) = (' ', false, 0, 0);
    for (i, &c) in all.iter().enumerate() {
        let before = if i == 0 { ' ' } else { at(i - 1) };
        let next = at(i + 1);
        let good = if is_mark(c) {
            let Some(step) = step(c) else { return false };
            count += 1;
            let tibetan = step == CHANGES && matches!(c, '\u{f90}'..='\u{fb8}');
            let above = matches!(c, '\u{300}'..='\u{36f}');
            let same = above == is_latin(letter_before) && (above || block(c) == block(letter_before));
            let up = step > last || (tibetan && step == last && count <= 3);
            let can = match letter(letter_before) {
                Letter::Whole => {
                    step != VIRAMA || last == 0 || is_dot(before) || kinzi(letter_before, before)
                }
                // Bengali and Khmer have words with this.
                Letter::Vowel => {
                    (ENDS..VIRAMA).contains(&step) || (matches!(c, '\u{9cd}' | '\u{17d2}') && last == 0)
                }
                Letter::Nothing => false,
            };
            last = step;
            // What puts the next letter below needs one that can go there. In Khmer a `ro` is drawn in front of the
            // others, wherever it stands among them, so it stands last.
            let below = match c {
                // These two tell two letters apart that have the same form.
                '\u{5c1}' | '\u{5c2}' => letter_before == '\u{5e9}',
                '\u{1039}' => letter(next) == Letter::Whole && block(next) == 0x1000,
                '\u{17d2}' => {
                    matches!(next, '\u{1780}'..='\u{17a2}') && !(low && letter_before == '\u{179a}')
                }
                _ => true,
            };
            letter_before.is_alphabetic() && same && up && can && count <= MOST && below
        } else {
            let joiner = match c {
                // In Telugu and Kannada every letter has a form below another one, so this is seen as well.
                NON_JOINER if matches!(before, '\u{c4d}' | '\u{ccd}') => {
                    letter(next) == Letter::Whole && block(next) == block(before)
                }
                NON_JOINER => joins_next(letter_before) && joins_last(next),
                JOINER => before == '\u{dca}' && matches!(next, '\u{dba}' | '\u{dbb}'),
                TSHEG => {
                    let tibetan = |c| block(c) == 0xf00 && c != TSHEG;
                    tibetan(before) && matches!(next, '\u{f40}'..='\u{f6c}')
                }
                // With a tone between them, the two that look like one letter of Lao do not meet.
                '\u{eb2}' => !(last == ENDS && i > 1 && at(i - 2) == '\u{ecd}'),
                _ => true,
            };
            (letter_before, low, last, count) = (c, before == '\u{17d2}', 0, 0);
            joiner
        };
        if !good {
            return false;
        }
    }
    true
}

/// The block of a letter or mark, as far as marks need it.
fn block(c: char) -> u32 {
    match u32::from(c) {
        // Arabic has several.
        0x600..=0x6ff | 0x750..=0x77f | 0x870..=0x8ff => 0x600,
        0xf00..=0xfff => 0xf00,
        0x1000..=0x109f => 0x1000,
        n => n & !0x7f,
    }
}

fn is_latin(c: char) -> bool {
    c.is_alphabetic()
        && matches!(u32::from(c), 0..=0x2af | 0x1e00..=0x1eff | 0x2c60..=0x2c7f | 0xa722..=0xa7ff)
}

/// In Myanmar a silent `nga` stands above the next letter.
fn kinzi(letter: char, before: char) -> bool {
    (letter, before) == ('\u{1004}', '\u{103a}')
}

/// The dot with which scripts of India write further consonants.
fn is_dot(c: char) -> bool {
    matches!(u32::from(c), 0x900..=0xd7f) && step(c) == Some(CHANGES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_told_apart() {
        assert!(
            is_latin('a')
                && is_latin('\u{1ea1}')
                && !is_latin('1')
                && !is_latin('\u{d7}')
                && !is_latin('\u{430}')
        );
        // Letters of Tibet that stand below others come at the same place, and are no dot.
        assert_eq!(step('\u{f90}'), Some(CHANGES));
        assert!(is_dot('\u{93c}') && !is_dot('\u{f90}') && !is_dot('\u{93e}'));
    }
}
