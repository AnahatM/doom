//! What a log-in is made of (SPEC.md sections 14.3 and 14.14): who keeps the accounts, whether they have a
//! second factor, and the pages that the runtime answers itself. The compiler, the judge and the runtime read
//! this with the same code.

use crate::composed::composed;
use crate::job;
use crate::origin::Origin;
use crate::route::{Method, Path};
use crate::script;
use crate::shown::hidden;
use crate::signs;

/// Who keeps the names and password hashes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Keeper {
    /// The program, in a table of its own. The function gives the stored hash of a person, or none.
    Program(usize),
    /// The runtime, in tables that no program can read or change.
    Runtime(Accounts),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accounts {
    pub factor: Factor,
    pub mail: Option<Mail>,
}

/// A code from an app or a list, besides the password.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Factor {
    None,
    Allowed,
    Required,
}

impl Factor {
    /// How an artifact says it. Nothing stands there for [`Factor::None`].
    pub fn name(self) -> Option<&'static str> {
        match self {
            Factor::None => None,
            Factor::Allowed => Some("allowed"),
            Factor::Required => Some("required"),
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [Factor::Allowed, Factor::Required].into_iter().find(|f| f.name() == Some(name))
    }
}

/// The names of the accounts are addresses, and a link by e-mail sets a password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mail {
    /// The address of this server as people know it, such as `https://notes.example.com`. Links lead there,
    /// whatever a request says about its host.
    pub site: String,
    /// Whether everyone who asks for a link gets an account.
    pub open: bool,
}

impl Mail {
    /// Whether a link may begin with this text.
    pub fn site(text: &str) -> Result<(), &'static str> {
        const FORM: &str =
            "write the address of the site as https://host or https://host:port, with nothing after it";
        let origin = Origin::parse(text).ok_or(FORM)?;
        let local = origin.host == "localhost" || origin.address().is_some_and(|a| a.is_loopback());
        if !origin.secure && !local {
            return Err("the address of the site begins with https://, or the link could be read on its way");
        }
        // One way to write it, so that a review compares like with like.
        let scheme = if origin.secure { "https" } else { "http" };
        if text != format!("{scheme}://{}", origin.authority()) {
            return Err("write the address of the site in lower case and without its usual port");
        }
        Ok(())
    }
}

/// A page that the runtime answers itself, below the path of the log-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// Asks for the password once more.
    Again,
    /// What a person sees of their own account: the sessions, and the way to the pages below.
    Account,
    /// Ends all sessions of a person.
    Everywhere,
    /// A new password for whoever knows the old one.
    Password,
    /// Sets up the second factor, or ends it.
    Factor,
    /// Asks for a link by e-mail.
    Mail,
    /// Where such a link leads: a new password for whoever has it.
    New,
}

/// What the function around the forms is told about the page that it makes, as the variants of `account.Page`. The
/// tag of a variant is its place here, so a new one comes last. Without a page it is the log-in itself.
pub const FRAMES: [(&str, Option<Page>); 7] = [
    ("SignIn", None),
    ("Again", Some(Page::Again)),
    ("Account", Some(Page::Account)),
    ("Password", Some(Page::Password)),
    ("Factor", Some(Page::Factor)),
    ("Mail", Some(Page::Mail)),
    ("New", Some(Page::New)),
];

impl Page {
    pub const ALL: [Page; 7] =
        [Page::Again, Page::Account, Page::Everywhere, Page::Password, Page::Factor, Page::Mail, Page::New];

    /// The last part of its path.
    pub fn name(self) -> &'static str {
        match self {
            Page::Again => "again",
            Page::Account => "account",
            Page::Everywhere => "everywhere",
            Page::Password => "password",
            Page::Factor => "factor",
            Page::Mail => "mail",
            Page::New => "new",
        }
    }

    pub fn methods(self) -> &'static [Method] {
        match self {
            Page::Account => &[Method::Get],
            Page::Everywhere => &[Method::Post],
            _ => &[Method::Get, Method::Post],
        }
    }
}

impl Keeper {
    /// The pages of the runtime. `fresh` says whether some route asks for the password again.
    pub fn pages(&self, fresh: bool) -> impl Iterator<Item = Page> + '_ {
        Page::ALL.into_iter().filter(move |page| match (self, page) {
            (Keeper::Program(_), Page::Again) => fresh,
            (Keeper::Program(_), _) => false,
            (Keeper::Runtime(a), Page::Factor) => a.factor != Factor::None,
            (Keeper::Runtime(a), Page::Mail | Page::New) => a.mail.is_some(),
            (Keeper::Runtime(_), _) => true,
        })
    }

    pub fn accounts(&self) -> Option<&Accounts> {
        match self {
            Keeper::Program(_) => None,
            Keeper::Runtime(a) => Some(a),
        }
    }
}

/// The path of a page below that of the log-in.
pub fn below(login: &Path, page: Page) -> Path {
    login.with(page.name())
}

/// Seconds since the last password after which a route asks for it again, from a text such as `5m`.
pub fn fresh(text: &str) -> Result<u32, &'static str> {
    const LEAST: u32 = 10;
    /// No session lasts longer.
    const LONGEST: u32 = 8 * 3600;
    let seconds = job::seconds(text)?;
    match seconds.filter(|n| *n <= LONGEST) {
        Some(n) if n >= LEAST => Ok(n),
        Some(_) => Err("the time after 'fresh' is at least 10 seconds"),
        None => Err("the time after 'fresh' is at most 8 hours, because no session lasts longer"),
    }
}

/// Longest name of a person, in scalar values.
pub const MAX_NAME: usize = 256;

/// The one way in which the runtime writes the name of an account: without spaces around it and in lower case,
/// so that nobody can look like somebody else with a capital letter. `None` if it cannot be a name, also because it
/// has letters that show nothing, or that look like those of another script.
pub fn name(text: &str) -> Option<String> {
    // In lower case this one would become two characters, of which the second is no letter.
    let name = composed(&text.trim().replace('\u{130}', "i").to_lowercase());
    // Where a mark or a joiner may stand is asked below.
    let sign = |c| matches!(c, signs::JOINER | signs::NON_JOINER | signs::TSHEG) || signs::is_mark(c);
    let plain = |c: char| (c.is_alphanumeric() && !hidden(c)) || " .,_-+'@".contains(c) || sign(c);
    let fits = !name.is_empty() && name.chars().count() <= MAX_NAME;
    (fits && name.chars().all(plain) && !name.contains("  ") && script::plain(&name)).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_names() {
        for (text, seconds) in [("10s", 10), ("5m", 300), ("8h", 28_800)] {
            assert_eq!(fresh(text), Ok(seconds));
        }
        for bad in ["", "9s", "0m", "05m", "481m", "9h", "1d", "5", "m", "-5m", "5 m", "99999999999h"] {
            assert!(fresh(bad).is_err(), "{bad:?}");
        }
        assert_eq!(name(" Ann.Lee@Example.COM ").as_deref(), Some("ann.lee@example.com"));
        assert_eq!(name("\u{c9}lo\u{ef}se O'Neil").as_deref(), Some("\u{e9}lo\u{ef}se o'neil"));
        let long = "a".repeat(MAX_NAME + 1);
        for bad in
            ["", "  ", "a\nb", "a\u{0}", "a  b", "a\u{202e}b", "a\u{200b}", "<b>", "a\"b", long.as_str()]
        {
            assert_eq!(name(bad), None, "{bad:?}");
        }
    }

    /// Each of them stays as it is, so it is in the normal form in which it is stored.
    #[test]
    fn people_everywhere_have_names() {
        let names = [
            // Hindi, Marathi, Nepali, Sanskrit
            "मुद्गल",
            "श्रीमती",
            "अंकित शर्मा",
            "कृष्ण",
            "सुनीता",
            "आँचल",
            "ज्ञानेश्वर",
            "ऋषि",
            "लक्ष्मी",
            "माधुरी दीक्षित",
            "दुःखभञ्जन",
            // Bengali, Assamese
            "রবীন্দ্রনাথ ঠাকুর",
            "শেখ মুজিবুর রহমান",
            "অ্যান্ড্রু",
            "চাঁদ",
            "সত্যজিৎ রায়",
            // Punjabi, Gujarati, Odia
            "ਮਨਮੋਹਨ ਸਿੰਘ",
            "ਸਿੱਖ",
            "ਗੁਰਪ੍ਰੀਤ ਕੌਰ",
            "મહાત્મા ગાંધી",
            "નરેન્દ્ર",
            "ଜଗନ୍ନାଥ",
            "ନବୀନ ପଟ୍ଟନାୟକ",
            // Tamil, Telugu, Kannada, Malayalam, Sinhala
            "தமிழ்",
            "சுப்பிரமணியன்",
            "கௌசல்யா",
            "ஜோசப் விஜய்",
            "శ్రీనివాస్",
            "నాగార్జున",
            "ವಿಶ್ವೇಶ್ವರಯ್ಯ",
            "ಪುನೀತ್ ರಾಜ್\u{200c}ಕುಮಾರ್",
            "കൃഷ്ണൻ",
            "മോഹൻലാൽ",
            "ගයාන්",
            "ශ්\u{200d}රී",
            "ප්\u{200d}රියංකා",
            "මහින්ද රාජපක්ෂ",
            // Thai, Lao, Khmer, Myanmar, Tibetan
            "ลิ้ม",
            "สมชาย",
            "ณัฐวุฒิ",
            "ยิ่งลักษณ์ ชินวัตร",
            "สิทธิ์",
            "น้ำผึ้ง",
            "เปี๊ยก",
            "ບຸນມີ",
            "ຄຳສິງ",
            "ຫຼວງ",
            "សុខា",
            "ស្រី ភ្នំ",
            "ច័ន្ទ",
            "ស៊ីសុវត្ថិ",
            "អារ្យ",
            "អោងសាន",
            "အောင်ဆန်းစုကြည်",
            "ဦးသန့်",
            "ခင်မောင်လွင်",
            "ဝင်္ကပါ",
            "བསྟན་འཛིན་རྒྱ་མཚོ",
            "སྒྲོལ་མ",
            // Arabic, Persian, Urdu, Hebrew, Dhivehi
            "مُحَمَّد",
            "عَبْدُ اللّٰه",
            "فاطمة",
            "آمنة",
            "رؤى",
            "علی\u{200c}رضا",
            "مُحَمَّد اقبال",
            "מֹשֶׁה",
            "שָׂרָה",
            "יִצְחָק רַבִּין",
            "އިބްރާހީމް",
            // Latin with tones, Vietnamese, Greek, Cyrillic, East Asia, Ethiopia, Armenia, Georgia
            "adébáyọ̀ ṣọlá",
            "ɔ̀kɛ́",
            "nguyễn thị ánh",
            "ngũgĩ",
            "łukasz żółć",
            "josé núñez",
            "άννα παΐζη",
            "юлія їжак",
            "сергей йовков",
            "がんばれ",
            "渡辺 ジュン",
            "陳大文",
            "김민준",
            "አበበ ቢቂላ",
            "անի",
            "ნინო",
            "javanese ꦗꦮ",
        ];
        for good in names {
            assert_eq!(name(good).as_deref(), Some(good), "{good} {}", good.escape_unicode());
        }
    }

    /// What looks the same is the same name, and what cannot be told from it is none.
    #[test]
    fn marks_have_one_order() {
        for (typed, kept) in [
            // Other ways to type the same.
            ("Jose\u{301}", "jos\u{e9}"),
            ("ade\u{301}ba\u{301}yo\u{300}\u{323}", "ad\u{e9}b\u{e1}y\u{1ecd}\u{300}"),
            ("\u{938}\u{95c}\u{915}", "\u{938}\u{921}\u{93c}\u{915}"),
            ("\u{b95}\u{bc6}\u{bbe}", "\u{b95}\u{bca}"),
            ("\u{645}\u{651}\u{64e}", "\u{645}\u{64e}\u{651}"),
            ("\u{5e9}\u{5c1}\u{5bc}\u{5b8}", "\u{5e9}\u{5b8}\u{5bc}\u{5c1}"),
            ("\u{e40}\u{e40}\u{e21}", "\u{e41}\u{e21}"),
            ("\u{e19}\u{e49}\u{e4d}\u{e32}", "\u{e19}\u{e49}\u{e33}"),
            ("\u{1014}\u{103a}\u{1037}", "\u{1014}\u{1037}\u{103a}"),
        ] {
            assert_eq!(name(typed).as_deref(), Some(kept), "{}", typed.escape_unicode());
        }
        for bad in [
            // At the beginning, after a space, a sign, a digit, and on a circle.
            "\u{93e}\u{92e}",
            "\u{301}ann",
            "ann \u{301}lee",
            "ann-\u{301}",
            "7\u{301}",
            "\u{967}\u{93e}",
            "\u{25cc}\u{93e}",
            "\u{a0}\u{301}",
            // Piled up and doubled.
            "o\u{300}\u{300}",
            "n\u{303}\u{303}",
            "\u{1ecd}\u{300}\u{300}",
            "z\u{300}\u{301}\u{302}\u{303}\u{304}",
            "\u{92e}\u{94b}\u{94b}",
            "\u{92e}\u{902}\u{902}",
            "\u{915}\u{93c}\u{93c}",
            "\u{92e}\u{94d}\u{94d}",
            "\u{e25}\u{e34}\u{e34}\u{e49}",
            "\u{e25}\u{e49}\u{e49}",
            "\u{645}\u{64e}\u{64e}",
            "\u{645}\u{651}\u{651}",
            "\u{5de}\u{5b9}\u{5b9}",
            "\u{780}\u{7a6}\u{7a6}",
            "\u{5d3}\u{5c1}",
            // In another order.
            "\u{92e}\u{902}\u{93e}",
            "\u{915}\u{93e}\u{93c}",
            "\u{915}\u{93f}\u{94d}\u{937}",
            "\u{e25}\u{e49}\u{e34}",
            "\u{1000}\u{1031}\u{103b}",
            "\u{1000}\u{102f}\u{102d}",
            "\u{179f}\u{17d2}\u{179a}\u{17d2}\u{178f}",
            "\u{179f}\u{17bb}\u{17d2}\u{178f}",
            "\u{eaa}\u{ecd}\u{ec9}\u{eb2}",
            // A vowel with a sign that makes another vowel of it.
            "\u{905}\u{93e}",
            "\u{90f}\u{945}",
            "\u{985}\u{9be}",
            "\u{a05}\u{a3e}",
            "\u{d85}\u{dcf}",
            "\u{1791}\u{17d2}",
            // Marks on Latin that make another letter, or that nobody sees.
            "a\u{338}",
            "l\u{335}",
            "o\u{337}",
            "i\u{307}",
            "\u{131}\u{301}",
            "\u{131}\u{307}",
            "n\u{329}",
            "a\u{34f}",
            "a\u{489}",
            "a\u{20dd}",
            "a\u{fe0f}",
            // A mark of one script on a letter of another one.
            "a\u{93e}",
            "\u{915}\u{301}",
            "\u{915}\u{9be}",
            "\u{431}\u{300}",
            "a\u{64e}",
            // Joiners where nothing changes, at the ends, and doubled.
            "ann\u{200c}lee",
            "ann\u{200d}",
            "\u{200c}\u{639}\u{644}\u{6cc}",
            "\u{639}\u{644}\u{6cc}\u{200c}",
            "\u{639}\u{644}\u{6cc}\u{200c}\u{200c}\u{631}",
            "\u{631}\u{200c}\u{639}",
            "\u{639}\u{200d}\u{644}",
            "\u{915}\u{94d}\u{200d}\u{937}",
            "\u{915}\u{94d}\u{200c}\u{937}",
            "\u{cb0}\u{200c}\u{c95}",
            "\u{c9c}\u{ccd}\u{200c}",
            "\u{d9a}\u{dca}\u{200d}\u{d9a}",
            "\u{d9a}\u{200d}\u{dbb}",
            // The point between syllables stands between syllables of Tibetan.
            "\u{f56}\u{f0b}\u{f0b}\u{f58}",
            "\u{f0b}\u{f56}",
            "\u{f56}\u{f0b}",
            "a\u{f0b}b",
        ] {
            assert_eq!(name(bad), None, "{}", bad.escape_unicode());
        }
    }

    /// No two names of the same letters and marks in another order.
    #[test]
    fn no_other_order_is_another_name() {
        for word in [
            "\u{915}\u{93c}\u{93f}\u{902}",
            "\u{e25}\u{e38}\u{e49}",
            "\u{645}\u{64e}\u{651}\u{670}",
            "\u{1000}\u{103b}\u{103d}\u{1031}\u{102c}",
            "\u{e9}\u{323}",
            "\u{1794}\u{17ca}\u{17bb}\u{17c6}",
        ] {
            let all: Vec<char> = word.chars().collect();
            let (first, marks) = all.split_first().unwrap();
            let mut found = std::collections::BTreeSet::new();
            let mut orders = vec![Vec::new()];
            for mark in marks {
                orders = orders
                    .into_iter()
                    .flat_map(|order: Vec<char>| {
                        (0..=order.len()).map(move |at| {
                            let mut next = order.clone();
                            next.insert(at, *mark);
                            next
                        })
                    })
                    .collect();
            }
            for order in orders {
                found.extend(name(&[first].into_iter().chain(&order).collect::<String>()));
            }
            assert_eq!(found.len(), 1, "{word}: {found:?}");
        }
    }

    /// Letters that show nothing: the Hangul fillers count as letters.
    #[test]
    fn nobody_looks_like_somebody_else() {
        for blank in ['\u{3164}', '\u{115f}', '\u{1160}', '\u{ffa0}'] {
            assert_eq!(name(&format!("ann{blank}")), None, "{blank:?}");
            assert_eq!(name(&blank.to_string()), None, "{blank:?}");
        }
        assert_eq!(name("\u{430}nn"), None);
        assert_eq!(name("\u{130}lker I\u{15f}\u{131}k").as_deref(), Some("ilker i\u{15f}\u{131}k"));
    }

    #[test]
    fn addresses_of_a_site() {
        for good in [
            "https://notes.example.com",
            "https://a.example:8443",
            "http://localhost:8080",
            "http://127.0.0.1",
        ] {
            assert_eq!(Mail::site(good), Ok(()), "{good}");
        }
        for bad in [
            "",
            "notes.example.com",
            "http://notes.example.com",
            "https://Notes.example.com",
            "https://a.example:443",
            "https://a.example/",
            "https://a.example/login",
            "https://user@a.example",
            "https://a.example?x",
            "http://10.0.0.1",
            "javascript:x",
        ] {
            assert!(Mail::site(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn pages_only_where_they_are_needed() {
        let names = |k: &Keeper, fresh| k.pages(fresh).map(Page::name).collect::<Vec<_>>();
        assert!(names(&Keeper::Program(0), false).is_empty());
        assert_eq!(names(&Keeper::Program(0), true), ["again"]);
        let mut accounts = Accounts { factor: Factor::None, mail: None };
        assert_eq!(
            names(&Keeper::Runtime(accounts.clone()), false),
            ["again", "account", "everywhere", "password"]
        );
        accounts.factor = Factor::Allowed;
        accounts.mail = Some(Mail { site: "https://a.example".into(), open: false });
        assert_eq!(names(&Keeper::Runtime(accounts), false).len(), 7);
        let login = Path::parse("/login").unwrap();
        assert_eq!(below(&login, Page::New).to_string(), "/login/new");
        assert_eq!(below(&Path::parse("/").unwrap(), Page::New).to_string(), "/new");
    }
}
