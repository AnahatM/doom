//! The one way to write a letter with its marks: normal form C of Unicode, as far as the letters of names go. The
//! tables come from `UnicodeData.txt` of Unicode 15, in lower case and without the scripts that nobody writes any
//! more.

use std::collections::HashMap;
use std::sync::LazyLock;

/// For each mark, letters and what they become with it.
#[rustfmt::skip]
const MADE: [(char, &str); 53] = [
    ('\u{300}', "aàeèiìoòuùüǜnǹеѐиѝēḕōṑwẁâầăằêềôồơờưừyỳἀἂἁἃἐἒἑἓἠἢἡἣἰἲἱἳὀὂὁὃὐὒὑὓὠὢὡὣαὰεὲηὴιὶοὸυὺωὼϊῒϋῢ"),
    ('\u{301}', "aáeéiíoóuúyýcćlĺnńrŕsśzźüǘgǵåǻæǽøǿϊΐαάεέηήιίϋΰοόυύωώϒϓгѓкќçḉēḗïḯkḱmḿõṍōṓpṕũṹwẃâấăắêếôốơớưứἀἄἁἅἐἔἑἕἠἤἡἥἰἴἱἵὀὄὁὅὐὔὑὕὠὤὡὥ"),
    ('\u{302}', "aâeêiîoôuûcĉgĝhĥjĵsŝwŵyŷzẑạậẹệọộ"),
    ('\u{303}', "aãnñoõiĩuũvṽâẫăẵeẽêễôỗơỡưữyỹ"),
    ('\u{304}', "aāeēiīoōuūüǖäǟȧǡæǣǫǭöȫõȭȯȱyȳиӣуӯgḡḷḹṛṝαᾱιῑυῡ"),
    ('\u{306}', "aăeĕgğiĭoŏuŭийуўжӂаӑеӗȩḝạặαᾰιῐυῠ"),
    ('\u{307}', "cċeėgġzżaȧoȯbḃdḋfḟhḣmṁnṅpṗrṙsṡśṥšṧṣṩtṫwẇxẋyẏſẛ"),
    ('\u{308}', "aäeëiïoöuüyÿιϊυϋϒϔеёіїаӓәӛжӝзӟиӥоӧөӫэӭуӱчӵыӹhḧõṏūṻwẅxẍtẗ"),
    ('\u{309}', "aảâẩăẳeẻêểiỉoỏôổơởuủưửyỷ"),
    ('\u{30a}', "aåuůwẘyẙ"),
    ('\u{30b}', "oőuűуӳ"),
    ('\u{30c}', "cčdďeělľnňrřsštťzžaǎiǐoǒuǔüǚgǧkǩʒǯjǰhȟ"),
    ('\u{30f}', "aȁeȅiȉoȍrȑuȕѵѷ"),
    ('\u{311}', "aȃeȇiȋoȏrȓuȗ"),
    ('\u{313}', "αἀεἐηἠιἰοὀυὐωὠρῤ"),
    ('\u{314}', "αἁεἑηἡιἱοὁυὑωὡρῥ"),
    ('\u{31b}', "oơuư"),
    ('\u{323}', "bḅdḍhḥkḳlḷmṃnṇrṛsṣtṭvṿwẉzẓaạeẹiịoọơợuụưựyỵ"),
    ('\u{324}', "uṳ"),
    ('\u{325}', "aḁ"),
    ('\u{326}', "sștț"),
    ('\u{327}', "cçgģkķlļnņrŗsştţeȩdḑhḩ"),
    ('\u{328}', "aąeęiįuųoǫ"),
    ('\u{32d}', "dḓeḙlḽnṋtṱuṷ"),
    ('\u{32e}', "hḫ"),
    ('\u{330}', "eḛiḭuṵ"),
    ('\u{331}', "bḇdḏkḵlḻnṉrṟtṯzẕhẖ"),
    ('\u{342}', "ἀἆἁἇἠἦἡἧἰἶἱἷὐὖὑὗὠὦὡὧαᾶηῆιῖϊῗυῦϋῧωῶ"),
    ('\u{345}', "ἀᾀἁᾁἂᾂἃᾃἄᾄἅᾅἆᾆἇᾇἠᾐἡᾑἢᾒἣᾓἤᾔἥᾕἦᾖἧᾗὠᾠὡᾡὢᾢὣᾣὤᾤὥᾥὦᾦὧᾧὰᾲαᾳάᾴᾶᾷὴῂηῃήῄῆῇὼῲωῳώῴῶῷ"),
    ('\u{653}', "\u{627}\u{622}"),
    ('\u{654}', "\u{627}\u{623}\u{648}\u{624}\u{64a}\u{626}\u{6d5}\u{6c0}\u{6c1}\u{6c2}\u{6d2}\u{6d3}"),
    ('\u{655}', "\u{627}\u{625}"),
    ('\u{93c}', "\u{928}\u{929}\u{930}\u{931}\u{933}\u{934}"),
    ('\u{9be}', "\u{9c7}\u{9cb}"),
    ('\u{9d7}', "\u{9c7}\u{9cc}"),
    ('\u{b3e}', "\u{b47}\u{b4b}"),
    ('\u{b56}', "\u{b47}\u{b48}"),
    ('\u{b57}', "\u{b47}\u{b4c}"),
    ('\u{bbe}', "\u{bc6}\u{bca}\u{bc7}\u{bcb}"),
    ('\u{bd7}', "\u{b92}\u{b94}\u{bc6}\u{bcc}"),
    ('\u{c56}', "\u{c46}\u{c48}"),
    ('\u{cc2}', "\u{cc6}\u{cca}"),
    ('\u{cd5}', "\u{cbf}\u{cc0}\u{cc6}\u{cc7}\u{cca}\u{ccb}"),
    ('\u{cd6}', "\u{cc6}\u{cc8}"),
    ('\u{d3e}', "\u{d46}\u{d4a}\u{d47}\u{d4b}"),
    ('\u{d57}', "\u{d46}\u{d4c}"),
    ('\u{dca}', "\u{dd9}\u{dda}\u{ddc}\u{ddd}"),
    ('\u{dcf}', "\u{dd9}\u{ddc}"),
    ('\u{ddf}', "\u{dd9}\u{dde}"),
    ('\u{102e}', "\u{1025}\u{1026}"),
    ('\u{1b35}', "\u{1b05}\u{1b06}\u{1b07}\u{1b08}\u{1b09}\u{1b0a}\u{1b0b}\u{1b0c}\u{1b0d}\u{1b0e}\u{1b11}\u{1b12}\u{1b3a}\u{1b3b}\u{1b3c}\u{1b3d}\u{1b3e}\u{1b40}\u{1b3f}\u{1b41}\u{1b42}\u{1b43}"),
    ('\u{3099}', "かがきぎくぐけげこごさざしじすずせぜそぞただちぢつづてでとどはばひびふぶへべほぼうゔゝゞカガキギクグケゲコゴサザシジスズセゼソゾタダチヂツヅテデトドハバヒビフブヘベホボウヴワヷヰヸヱヹヲヺヽヾ"),
    ('\u{309a}', "はぱひぴふぷへぺほぽハパヒピフプヘペホポ"),
];

/// Letters that are always written as several characters, or have a second number.
#[rustfmt::skip]
const APART: [(char, &str); 47] = [
    ('\u{374}', "ʹ"), ('\u{958}', "\u{915}\u{93c}"), ('\u{959}', "\u{916}\u{93c}"),
    ('\u{95a}', "\u{917}\u{93c}"), ('\u{95b}', "\u{91c}\u{93c}"), ('\u{95c}', "\u{921}\u{93c}"),
    ('\u{95d}', "\u{922}\u{93c}"), ('\u{95e}', "\u{92b}\u{93c}"), ('\u{95f}', "\u{92f}\u{93c}"),
    ('\u{9dc}', "\u{9a1}\u{9bc}"), ('\u{9dd}', "\u{9a2}\u{9bc}"), ('\u{9df}', "\u{9af}\u{9bc}"),
    ('\u{a33}', "\u{a32}\u{a3c}"), ('\u{a36}', "\u{a38}\u{a3c}"), ('\u{a59}', "\u{a16}\u{a3c}"),
    ('\u{a5a}', "\u{a17}\u{a3c}"), ('\u{a5b}', "\u{a1c}\u{a3c}"), ('\u{a5e}', "\u{a2b}\u{a3c}"),
    ('\u{b5c}', "\u{b21}\u{b3c}"), ('\u{b5d}', "\u{b22}\u{b3c}"), ('\u{f43}', "\u{f42}\u{fb7}"),
    ('\u{f4d}', "\u{f4c}\u{fb7}"), ('\u{f52}', "\u{f51}\u{fb7}"), ('\u{f57}', "\u{f56}\u{fb7}"),
    ('\u{f5c}', "\u{f5b}\u{fb7}"), ('\u{f69}', "\u{f40}\u{fb5}"), ('\u{f73}', "\u{f71}\u{f72}"),
    ('\u{f75}', "\u{f71}\u{f74}"), ('\u{f76}', "\u{fb2}\u{f80}"), ('\u{f78}', "\u{fb3}\u{f80}"),
    ('\u{f81}', "\u{f71}\u{f80}"), ('\u{f93}', "\u{f92}\u{fb7}"), ('\u{f9d}', "\u{f9c}\u{fb7}"),
    ('\u{fa2}', "\u{fa1}\u{fb7}"), ('\u{fa7}', "\u{fa6}\u{fb7}"), ('\u{fac}', "\u{fab}\u{fb7}"),
    ('\u{fb9}', "\u{f90}\u{fb5}"), ('\u{1f71}', "ά"), ('\u{1f73}', "έ"), ('\u{1f75}', "ή"),
    ('\u{1f77}', "ί"), ('\u{1f79}', "ό"), ('\u{1f7b}', "ύ"), ('\u{1f7d}', "ώ"), ('\u{1fbe}', "ι"),
    ('\u{1fd3}', "ΐ"), ('\u{1fe3}', "ΰ"),
];

/// Two characters that look like another one. This is no rule of Unicode, but people type both. Thai and Lao have a
/// letter that looks like two others, and Hebrew has three pairs with a number of their own.
const ALIKE: [(&str, &str); 7] = [
    ("\u{e40}\u{e40}", "\u{e41}"),
    ("\u{e4d}\u{e32}", "\u{e33}"),
    ("\u{ec0}\u{ec0}", "\u{ec1}"),
    ("\u{ecd}\u{eb2}", "\u{eb3}"),
    ("\u{5f0}", "\u{5d5}\u{5d5}"),
    ("\u{5f1}", "\u{5d5}\u{5d9}"),
    ("\u{5f2}", "\u{5d9}\u{5d9}"),
];

static JOINED: LazyLock<HashMap<(char, char), char>> = LazyLock::new(|| pairs().collect());
static PARTS: LazyLock<HashMap<char, String>> = LazyLock::new(|| {
    let made = pairs().map(|((letter, mark), whole)| (whole, [letter, mark].iter().collect()));
    made.chain(APART.iter().map(|(whole, parts)| (*whole, (*parts).to_string()))).collect()
});

fn pairs() -> impl Iterator<Item = ((char, char), char)> {
    MADE.iter().flat_map(|(mark, letters)| {
        let whole = letters.chars().skip(1).step_by(2);
        letters.chars().step_by(2).zip(whole).map(|(letter, whole)| ((letter, *mark), whole))
    })
}

/// Marks after one letter stand in the order of these numbers, and those with zero stay where they are. A mark that
/// no name can have needs none.
fn order(c: char) -> u8 {
    match u32::from(c) {
        0x93c | 0x9bc | 0xa3c | 0xabc | 0xb3c | 0xc3c | 0xcbc | 0x1037 => 7,
        0x3099 | 0x309a => 8,
        0x94d | 0x9cd | 0xa4d | 0xacd | 0xb4d | 0xbcd | 0xc4d | 0xccd | 0xd4d | 0xdca | 0x1039 | 0x103a
        | 0x17d2 => 9,
        c @ 0x5b0..=0x5b9 => u8::try_from(c - 0x5b0).unwrap_or(0) + 10,
        0x5bb => 20,
        0x5bc => 21,
        0x5c1 => 24,
        0x5c2 => 25,
        c @ 0x64b..=0x652 => u8::try_from(c - 0x64b).unwrap_or(0) + 27,
        0x670 => 35,
        0xc56 => 91,
        0xe38 | 0xe39 => 103,
        0xe48..=0xe4b => 107,
        0xeb8 | 0xeb9 => 118,
        0xec8..=0xecb => 122,
        0xf71 => 129,
        0xf72 | 0xf7a..=0xf7d => 130,
        0xf74 => 132,
        0x327 | 0x328 => 202,
        0x31b => 216,
        0x323..=0x326 | 0x32d | 0x32e | 0x330 | 0x331 | 0x655 => 220,
        0x300..=0x314 | 0x342 | 0x653 | 0x654 => 230,
        0x345 => 240,
        _ => 0,
    }
}

fn apart(c: char, out: &mut Vec<char>) {
    match PARTS.get(&c) {
        Some(parts) => parts.chars().for_each(|c| apart(c, out)),
        None => out.push(c),
    }
}

/// The letters and marks of which a letter is made.
pub fn parts(c: char) -> Vec<char> {
    let mut out = Vec::new();
    apart(c, &mut out);
    out
}

/// A text in lower case in its normal form.
pub fn composed(text: &str) -> String {
    if text.is_ascii() {
        return text.into();
    }
    let mut all = Vec::with_capacity(text.len());
    text.chars().for_each(|c| apart(c, &mut all));
    for run in all.chunk_by_mut(|_, next| order(*next) > 0) {
        // The first one is the letter. Equal numbers keep their order, which one sees.
        run.sort_by_key(|c| order(*c));
    }
    let mut out: Vec<char> = Vec::with_capacity(all.len());
    // Where the last letter is, and the number of the last mark after it that did not become a part of it.
    let (mut letter, mut last) = (None, 0);
    for c in all {
        let number = order(c);
        let near = letter.is_some_and(|at: usize| at + 1 == out.len());
        if let Some(whole) = letter
            .filter(|_| near || last < number)
            .and_then(|at| out.get_mut(at))
            .and_then(|before| Some((JOINED.get(&(*before, c)).copied()?, before)))
        {
            *whole.1 = whole.0;
            continue;
        }
        if number == 0 {
            letter = Some(out.len());
        }
        last = number;
        out.push(c);
    }
    let text: String = out.into_iter().collect();
    ALIKE.iter().fold(text, |text, (two, one)| text.replace(two, one))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_get_their_marks() {
        for (typed, whole) in [
            ("jose\u{301}", "jos\u{e9}"),
            ("i\u{302}\u{301}", "\u{ee}\u{301}"),
            ("vie\u{323}\u{302}t", "vi\u{1ec7}t"),
            ("vie\u{302}\u{323}t", "vi\u{1ec7}t"),
            ("\u{1eb9}\u{300}", "\u{1eb9}\u{300}"),
            ("e\u{300}\u{323}", "\u{1eb9}\u{300}"),
            ("\u{438}\u{306}", "\u{439}"),
            ("\u{3b1}\u{301}", "\u{3ac}"),
            ("\u{1f71}", "\u{3ac}"),
            ("\u{958}", "\u{915}\u{93c}"),
            ("\u{bc6}\u{bbe}", "\u{bca}"),
            ("\u{dd9}\u{dcf}\u{dca}", "\u{ddd}"),
            ("\u{304b}\u{3099}", "\u{304c}"),
            ("\u{631}\u{651}\u{64e}", "\u{631}\u{64e}\u{651}"),
            ("\u{1014}\u{103a}\u{1037}", "\u{1014}\u{1037}\u{103a}"),
            ("\u{e40}\u{e40}", "\u{e41}"),
        ] {
            assert_eq!(composed(typed), whole, "{typed}");
            assert_eq!(composed(whole), whole);
        }
    }

    /// A mark of the same place in between keeps a letter and a mark apart.
    #[test]
    fn a_mark_in_between_keeps_them_apart() {
        for apart in ["a\u{313}\u{301}", "\u{3a5}\u{334}\u{334}"] {
            assert_eq!(composed(apart), apart);
        }
        assert_eq!(composed("a\u{323}\u{301}"), "\u{1ea1}\u{301}");
    }
}
