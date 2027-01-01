//! In which script a letter is written, as far as the names of accounts need it (SPEC.md section 14.14). Nobody
//! may get a name that looks like that of somebody else, and people everywhere should be able to use their own.

use crate::signs;

type Script = u32;

/// Another way to write a letter that has a usual one, or a part of one: small capitals, letters in circles, wide
/// or mathematical ones, single parts of a syllable. With them there would be two names that look the same.
const NO: Script = u32::MAX;
const LATIN: Script = 0;
const GREEK: Script = 0x370;
const CYRILLIC: Script = 0x400;
const ARMENIAN: Script = 0x530;
const HEBREW: Script = 0x590;
const ARABIC: Script = 0x600;
const SYRIAC: Script = 0x700;
const GEORGIAN: Script = 0x10a0;
const ETHIOPIC: Script = 0x1200;
const SYLLABICS: Script = 0x1400;
const CHEROKEE: Script = 0x13a0;
const KHMER: Script = 0x1780;
const COPTIC: Script = 0x2c80;
const LISU: Script = 0xa4d0;
const KANA: Script = 0x3040;
const BOPOMOFO: Script = 0x3100;
const HANGUL: Script = 0x3130;
const HAN: Script = 0x3400;

/// Each run is a script of its own, or each 128 letters of it are.
const OWN: Script = u32::MAX - 1;
const BLOCKS: Script = u32::MAX - 2;

/// Where each run of letters begins that belong together. It ends where the next one begins.
#[rustfmt::skip]
const RUNS: [(u32, Script); 91] = [
    (0x0000, LATIN), (0x02b0, NO), (0x0370, GREEK), (0x03e2, COPTIC), (0x03f0, GREEK), (0x0400, CYRILLIC),
    (0x0530, ARMENIAN), (0x0590, HEBREW), (0x0600, ARABIC), (0x0700, SYRIAC), (0x0750, ARABIC),
    (0x0780, BLOCKS), (0x0860, SYRIAC), (0x0870, ARABIC), (0x0900, BLOCKS), (0x0f00, OWN), (0x1000, OWN),
    (0x10a0, GEORGIAN), (0x1100, NO), (0x1200, ETHIOPIC), (0x13a0, CHEROKEE), (0x1400, SYLLABICS),
    (0x1680, OWN), (0x16a0, OWN), (0x1700, OWN), (0x1780, KHMER), (0x1800, OWN), (0x18b0, SYLLABICS),
    (0x1900, OWN), (0x1950, OWN), (0x19e0, KHMER), (0x1a00, OWN), (0x1b00, OWN), (0x1b80, OWN),
    (0x1c00, OWN), (0x1c50, OWN), (0x1c80, CYRILLIC), (0x1c90, GEORGIAN), (0x1cc0, OWN), (0x1d00, NO),
    (0x1e00, LATIN), (0x1f00, GREEK), (0x2000, NO), (0x2c00, OWN), (0x2c60, LATIN), (0x2c80, COPTIC),
    (0x2d00, GEORGIAN), (0x2d30, OWN), (0x2d80, ETHIOPIC), (0x2de0, NO), (0x3005, HAN), (0x3040, KANA),
    (0x3100, BOPOMOFO), (0x3130, HANGUL), (0x3190, NO), (0x31a0, BOPOMOFO), (0x31c0, NO), (0x31f0, KANA),
    (0x3200, NO), (0x3400, HAN), (0xa000, OWN), (0xa4d0, LISU), (0xa500, OWN), (0xa640, CYRILLIC),
    (0xa674, NO), (0xa680, CYRILLIC), (0xa6a0, OWN), (0xa700, NO), (0xa722, LATIN), (0xa800, OWN),
    (0xa960, NO), (0xa980, OWN), (0xab30, LATIN), (0xab70, CHEROKEE), (0xabc0, OWN), (0xac00, HANGUL),
    (0xd7a4, NO), (0x10000, OWN), (0x16fe0, HAN), (0x17000, OWN), (0x1b000, KANA), (0x1b170, OWN),
    (0x1bca0, NO), (0x1e100, OWN), (0x1e900, OWN), (0x1ec70, NO), (0x20000, HAN), (0x2f800, NO),
    (0x30000, HAN), (0x34000, NO), (0x110000, NO),
];

/// Scripts in which many letters look like those of another one of them.
const ALIKE: [Script; 7] = [LATIN, GREEK, CYRILLIC, ARMENIAN, CHEROKEE, COPTIC, LISU];

/// The script of a letter or a digit. Digits from 0 to 9 belong to every one.
fn of(c: char) -> Option<Script> {
    // An `a` and a `g` for writing down sounds, a long `s`, letters above another one, and three letters of Khmer that
    // Unicode advises against, because they look like others.
    if matches!(c, '\u{17a3}' | '\u{17a4}' | '\u{17a8}' | 'ɑ' | 'ɡ' | 'ſ' | 'ª' | 'º' | 'ꟸ' | 'ꟹ' | '\u{ab5b}'..='\u{ab5f}' | '\u{ab69}'..='\u{ab6a}')
    {
        return Some(NO);
    }
    let after = RUNS.partition_point(|(from, _)| *from <= u32::from(c));
    let script = match after.checked_sub(1).and_then(|at| RUNS.get(at)) {
        Some((from, OWN)) => *from,
        Some((_, BLOCKS)) => u32::from(c) & !0x7f,
        Some((_, script)) => *script,
        None => NO,
    };
    (!c.is_ascii_digit()).then_some(script)
}

/// Whether the letters of a name go together, so that it does not look like a name in other letters. In a word all
/// of them are of one script, or of those that Japanese, Chinese and Korean use together with each other and with
/// Latin. In the whole name there is only one script of those with letters that look the same.
/// Marks and joiners belong to the letter before them. The name is in its normal form.
pub fn plain(name: &str) -> bool {
    if !signs::stand_well(name) {
        return false;
    }
    let sign = |c: char| signs::is_mark(c) || matches!(c, signs::JOINER | signs::NON_JOINER | signs::TSHEG);
    let words = name.split(|c: char| !c.is_alphanumeric() && !sign(c));
    let scripts = |word: &str| word.chars().filter(|c| !sign(*c)).filter_map(of).collect();
    let words: Vec<Vec<Script>> = words.map(scripts).collect();
    let together = |word: &Vec<Script>| {
        let one = word.first().is_none_or(|first| word.iter().all(|script| script == first));
        let east = |more| word.iter().all(|script| *script == more || matches!(*script, LATIN | HAN));
        one || [KANA, BOPOMOFO, HANGUL].into_iter().any(east)
    };
    let alike = ALIKE.iter().filter(|script| words.iter().flatten().any(|found| found == *script)).count();
    alike <= 1 && words.iter().all(together) && !words.iter().flatten().any(|script| *script == NO)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runs_are_in_order() {
        assert!(RUNS.windows(2).all(|w| matches!(w, [(a, _), (b, _)] if a < b)));
    }

    #[test]
    fn people_everywhere_have_names() {
        for good in [
            "ann",
            "bj\u{f6}rn-7",
            "o'neil",
            "ɛmɛli ŋɔ",
            "nguyễn văn an",
            "γιώργος παπαδόπουλος",
            "иван петров",
            "юлія_1990",
            "անի",
            "דוד",
            "محمد علي",
            "رضا ۱۲",
            "ნინო",
            "አበበ",
            "राम",
            "สมชาย",
            "山田太郎",
            "佐々木 ヒロシ",
            "たなか kenji",
            "sato山",
            "王小明",
            "小明ㄅㄆ",
            "김민준",
            "김jun",
            "team ישראל",
            "dr. محمد",
            "7",
        ] {
            assert!(plain(good), "{good}");
        }
    }

    #[test]
    fn letters_that_do_not_go_together() {
        for bad in [
            // An `а` and an `о` of Cyrillic, an `ο` of Greek, an `օ` of Armenian, an `ꓲ` of Lisu.
            "\u{430}nn",
            "b\u{43e}b",
            "b\u{3bf}b",
            "b\u{585}b",
            "ann\u{a4f2}",
            "\u{430}. smith",
            "ann иванова",
            "иван παπ",
            // Letters that look like an `o` without being Latin.
            "b\u{101d}b",
            "b\u{647}b",
            "ann\u{663}",
            "はな김",
            "김ㄅ",
            // Other ways to write the same.
            "\u{ff41}nn",
            "\u{1d41a}nn",
            "\u{24d0}nn",
            "\u{1d00}nn",
            "\u{251}nn",
            "ann\u{2071}",
            "ann\u{2b0}",
            "o\u{2bc}neil",
            "ﬁn",
            "\u{fefb}",
            "ｶﾅ",
            "\u{1112}\u{1161}\u{11ab}",
            "\u{f900}",
            "\u{2f800}",
            "a\u{345}",
        ] {
            assert!(!plain(bad), "{bad}");
        }
    }
}
