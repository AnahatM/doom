//! Capabilities and built-ins (SPEC.md sections 4 and 8).

use crate::container::{
    VERSION, VERSION_B, VERSION_CONTRACT, VERSION_FILES, VERSION_ID, VERSION_LIBRARY, VERSION_OUTSIDE,
    VERSION_SECRET, VERSION_TEXT,
};

macro_rules! named_enum {
    ($(#[$doc:meta])* $name:ident { $($(#[$note:meta])* $var:ident = $text:literal),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name { $($(#[$note])* $var),* }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$var),*];
            pub fn name(self) -> &'static str {
                match self { $($name::$var => $text),* }
            }
            pub fn from_name(s: &str) -> Option<Self> {
                match s { $($text => Some($name::$var),)* _ => None }
            }
        }
    };
}

named_enum!(
    /// A capability a module can declare with `needs`.
    Cap {
        Db = "db",
        Exec = "exec",
        FsRead = "fs.read",
        FsWrite = "fs.write",
        /// Lets the entry module answer requests on one port.
        HttpServe = "http.serve",
        Log = "log",
        Net = "net",
        /// Lets the runtime add a key to requests. See [`crate::origin::NetKey`].
        NetKey = "net.key",
        Secrets = "secrets",
    }
);

named_enum!(
    /// A built-in function.
    Builtin {
        Input = "input",
        Secret = "secret",
        Print = "print",
        Respond = "respond",
        Html = "html",
        Expect = "expect",
        Hash = "hash",
        Len = "len",
        Str = "str",
        Int = "int",
        Push = "push",
        Map = "map",
        Put = "put",
        Keys = "keys",
        DbQuery = "db.query",
        /// `db.query[Row]("...")`: checks every column against the fields of the struct.
        DbQueryTyped = "db.query_typed",
        DbExec = "db.exec",
        FsRead = "fs.read",
        FsWrite = "fs.write",
        Exec = "exec",
        NetSend = "net.send",
        HttpGet = "http.get",
        HttpPost = "http.post",
        /// The same two, with `none` where the server cannot be reached or does not answer properly.
        HttpTryGet = "http.try_get",
        HttpTryPost = "http.try_post",
        /// `json(x)`: writes a value whose shape the compiler passes along.
        JsonBuild = "json.build",
        /// `json.parse[T](s)`.
        JsonParse = "json.parse",
        /// `json.read[T](s)`: the same for JSON that others write, with `none` for what does not fit.
        JsonRead = "json.read",
        Hmac = "hmac",
        RandomBytes = "random.bytes",
        /// `id.new()`: a new reference to a record, which nobody can guess.
        IdNew = "id.new",
        /// `id.parse(text)`: the reference that a text spells, or none.
        IdParse = "id.parse",
        PasswordHash = "password.hash",
        PasswordVerify = "password.verify",
        /// Whether a text is the secret, which is all a program learns about it.
        SecretEquals = "secret.equals",
        TimeNow = "time.now",
        TimeMonotonic = "time.monotonic",
        /// One record for the operator, whatever the text contains.
        Log = "log",
        /// Answers of a handler: another path of the same server, a page for something that does not
        /// exist, and a page.
        Redirect = "redirect",
        NotFound = "not_found",
        Page = "page",
        /// A file as the answer of a handler. The program never sees what is in it.
        File = "file",
        /// Functions on texts and lists. They have no effect, and take no secret: see
        /// [`Builtin::takes_apart`].
        TextSplit = "text.split",
        TextJoin = "text.join",
        TextTrim = "text.trim",
        TextLower = "text.lower",
        TextUpper = "text.upper",
        TextContains = "text.contains",
        TextStartsWith = "text.starts_with",
        TextEndsWith = "text.ends_with",
        TextReplace = "text.replace",
        TextSlice = "text.slice",
        TextFind = "text.find",
        /// A decimal number as a whole number of its smallest units.
        TextDecimal = "text.decimal",
        ListSlice = "list.slice",
        ListReverse = "list.reverse",
        ListSort = "list.sort",
        ListContains = "list.contains",
        ListRange = "list.range",
        /// The checks of a contract. The compiler writes them, and no source can: `fn` is a keyword.
        Requires = "fn.requires",
        Ensures = "fn.ensures",
    }
);

impl Builtin {
    /// The built-in an author means by `name`.
    pub fn from_source(name: &str) -> Option<Self> {
        match Self::from_name(name) {
            Some(Builtin::DbQueryTyped | Builtin::JsonBuild | Builtin::Requires | Builtin::Ensures) => None,
            None if name == Builtin::JsonBuild.source_name() => Some(Builtin::JsonBuild),
            found => found,
        }
    }

    /// The name an author writes.
    pub fn source_name(self) -> &'static str {
        match self {
            Builtin::DbQueryTyped => Builtin::DbQuery.name(),
            Builtin::JsonBuild => "json",
            _ => self.name(),
        }
    }

    /// The first artifact version whose runtimes know the built-in.
    pub fn since(self) -> u64 {
        match self {
            Builtin::Map | Builtin::Put | Builtin::Keys | Builtin::DbQueryTyped => VERSION_B,
            Builtin::JsonBuild
            | Builtin::JsonParse
            | Builtin::HttpGet
            | Builtin::HttpPost
            | Builtin::Hmac
            | Builtin::RandomBytes
            | Builtin::PasswordHash
            | Builtin::PasswordVerify
            | Builtin::TimeNow
            | Builtin::TimeMonotonic
            | Builtin::Log
            | Builtin::Redirect
            | Builtin::NotFound
            | Builtin::Page => VERSION_LIBRARY,
            Builtin::IdNew | Builtin::IdParse => VERSION_ID,
            Builtin::SecretEquals => VERSION_SECRET,
            Builtin::Requires | Builtin::Ensures => VERSION_CONTRACT,
            Builtin::File => VERSION_FILES,
            Builtin::HttpTryGet | Builtin::HttpTryPost | Builtin::JsonRead | Builtin::TextDecimal => {
                VERSION_OUTSIDE
            }
            _ if self.takes_apart() => VERSION_TEXT,
            _ => VERSION,
        }
    }

    /// Number of arguments an author writes.
    pub fn source_arity(self) -> usize {
        match self {
            Builtin::Map | Builtin::TimeNow | Builtin::TimeMonotonic | Builtin::IdNew => 0,
            Builtin::Put | Builtin::TextReplace | Builtin::TextSlice | Builtin::ListSlice => 3,
            Builtin::Expect
            | Builtin::Push
            | Builtin::FsWrite
            | Builtin::Exec
            | Builtin::NetSend
            | Builtin::HttpPost
            | Builtin::HttpTryPost
            | Builtin::Hmac
            | Builtin::PasswordVerify
            | Builtin::SecretEquals
            | Builtin::TextSplit
            | Builtin::TextJoin
            | Builtin::TextContains
            | Builtin::TextStartsWith
            | Builtin::TextEndsWith
            | Builtin::TextFind
            | Builtin::TextDecimal
            | Builtin::ListContains
            | Builtin::ListRange => 2,
            _ => 1,
        }
    }

    /// Number of arguments the instruction takes. Templates arrive as (literal text, values).
    pub fn runtime_arity(self) -> usize {
        match self {
            Builtin::Html
            | Builtin::DbQuery
            | Builtin::DbExec
            | Builtin::HttpGet
            | Builtin::HttpTryGet
            | Builtin::Redirect => 2,
            // The third is the list of column types, or the body.
            Builtin::DbQueryTyped | Builtin::HttpPost | Builtin::HttpTryPost => 3,
            // The second is the shape.
            Builtin::JsonBuild | Builtin::JsonParse | Builtin::JsonRead => 2,
            _ => self.source_arity(),
        }
    }

    /// Whether it makes a new text or list from parts of others, or asks what is in one. With a secret,
    /// a few such calls would tell all of it.
    pub fn takes_apart(self) -> bool {
        matches!(
            self,
            Builtin::TextSplit
                | Builtin::TextJoin
                | Builtin::TextTrim
                | Builtin::TextLower
                | Builtin::TextUpper
                | Builtin::TextContains
                | Builtin::TextStartsWith
                | Builtin::TextEndsWith
                | Builtin::TextReplace
                | Builtin::TextSlice
                | Builtin::TextFind
                | Builtin::TextDecimal
                | Builtin::ListSlice
                | Builtin::ListReverse
                | Builtin::ListSort
                | Builtin::ListContains
                | Builtin::ListRange
        )
    }

    /// Whether it sends a request to another server.
    pub fn requests(self) -> bool {
        matches!(self, Builtin::HttpGet | Builtin::HttpPost | Builtin::HttpTryGet | Builtin::HttpTryPost)
    }

    /// Whether a call makes use of `cap`, which the module may then declare.
    pub fn uses(self, cap: Cap) -> bool {
        self.cap() == Some(cap) || (cap == Cap::NetKey && self.requests())
    }

    /// Whether it can change something outside the program, which no GET request may do. A record
    /// for the operator does not count.
    pub fn changes(self) -> bool {
        matches!(
            self,
            Builtin::DbExec
                | Builtin::FsWrite
                | Builtin::Exec
                | Builtin::NetSend
                | Builtin::HttpPost
                | Builtin::HttpTryPost
        )
    }

    /// The capability a call needs, if it has an effect.
    pub fn cap(self) -> Option<Cap> {
        match self {
            Builtin::Secret => Some(Cap::Secrets),
            Builtin::DbQuery | Builtin::DbQueryTyped | Builtin::DbExec => Some(Cap::Db),
            Builtin::FsRead | Builtin::File => Some(Cap::FsRead),
            Builtin::FsWrite => Some(Cap::FsWrite),
            Builtin::Exec => Some(Cap::Exec),
            Builtin::NetSend
            | Builtin::HttpGet
            | Builtin::HttpPost
            | Builtin::HttpTryGet
            | Builtin::HttpTryPost => Some(Cap::Net),
            Builtin::Log => Some(Cap::Log),
            Builtin::Input
            | Builtin::Print
            | Builtin::Respond
            | Builtin::Html
            | Builtin::Expect
            | Builtin::Hash
            | Builtin::Len
            | Builtin::Str
            | Builtin::Int
            | Builtin::Push
            | Builtin::Map
            | Builtin::Put
            | Builtin::Keys
            | Builtin::JsonBuild
            | Builtin::JsonParse
            | Builtin::JsonRead
            | Builtin::Hmac
            | Builtin::RandomBytes
            | Builtin::IdNew
            | Builtin::IdParse
            | Builtin::PasswordHash
            | Builtin::PasswordVerify
            | Builtin::SecretEquals
            | Builtin::TimeNow
            | Builtin::TimeMonotonic
            | Builtin::Redirect
            | Builtin::NotFound
            | Builtin::Page
            | Builtin::TextSplit
            | Builtin::TextJoin
            | Builtin::TextTrim
            | Builtin::TextLower
            | Builtin::TextUpper
            | Builtin::TextContains
            | Builtin::TextStartsWith
            | Builtin::TextEndsWith
            | Builtin::TextReplace
            | Builtin::TextSlice
            | Builtin::TextFind
            | Builtin::TextDecimal
            | Builtin::ListSlice
            | Builtin::ListReverse
            | Builtin::ListSort
            | Builtin::ListContains
            | Builtin::ListRange
            | Builtin::Requires
            | Builtin::Ensures => None,
        }
    }
}
