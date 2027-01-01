//! Routes of a web server (SPEC.md section 14): which request runs which function, and who may send it.
//! The compiler, the judge and the runtime read them with the same code.

use crate::accounts::{below, Keeper, Page};
use crate::job::When;
use crate::origin::{filled, literal};
use crate::shape::Shape;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    pub const ALL: [Method; 5] = [Method::Get, Method::Post, Method::Put, Method::Patch, Method::Delete];

    pub fn name(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }

    /// Whether any web site can make a visitor's browser send it, so that it must change nothing.
    pub fn only_reads(self) -> bool {
        self == Method::Get
    }

    /// Whether a route with this method can take JSON of a type.
    pub fn takes_json(self) -> bool {
        matches!(self, Method::Post | Method::Put | Method::Patch)
    }

    /// Whether a route with this method can take files.
    pub fn uploads(self) -> bool {
        matches!(self, Method::Post | Method::Put)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Segment {
    Text(String),
    /// `{name}`: any text that is not empty.
    Value(String),
}

/// The path of a route, such as `/users/{name}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Path(Vec<Segment>);

impl Path {
    pub fn parse(text: &str) -> Result<Path, &'static str> {
        let rest = text.strip_prefix('/').ok_or("a path begins with '/'")?;
        let mut path = Path(Vec::new());
        if rest.is_empty() {
            return Ok(path);
        }
        for part in rest.split('/') {
            let segment = match part.strip_prefix('{').and_then(|p| p.strip_suffix('}')) {
                Some(name) => {
                    let plain = !name.is_empty()
                        && !name.starts_with(|c: char| c.is_ascii_digit())
                        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
                    if !plain {
                        return Err("a value in a path is written {name}");
                    }
                    Segment::Value(name.into())
                }
                None if part.is_empty() => return Err("a path has no empty parts and does not end in '/'"),
                None if part == "." || part == ".." => return Err("a path has no '.' or '..'"),
                None if part.contains(['{', '}']) => return Err("a value stands for a whole part of a path"),
                None if part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b)) => {
                    Segment::Text(part.into())
                }
                None => return Err("a path may contain letters, digits, '-', '.', '_' and '~'"),
            };
            if matches!(segment, Segment::Value(_)) && path.0.contains(&segment) {
                return Err("two values of one path have the same name");
            }
            path.0.push(segment);
        }
        Ok(path)
    }

    /// The name and text of each value, if a request for these parts belongs to this path.
    pub fn values<'a>(&'a self, parts: &'a [String]) -> Option<Vec<(&'a str, &'a str)>> {
        if parts.len() != self.0.len() {
            return None;
        }
        let mut values = Vec::new();
        for (segment, part) in self.0.iter().zip(parts) {
            match segment {
                Segment::Text(t) if t == part => {}
                Segment::Value(name) if !part.is_empty() => values.push((name.as_str(), part.as_str())),
                _ => return None,
            }
        }
        Some(values)
    }

    /// This path and one more part, which is plain text.
    pub(crate) fn with(&self, part: &str) -> Path {
        Path(self.0.iter().cloned().chain([Segment::Text(part.into())]).collect())
    }

    /// The names of its values.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.iter().filter_map(|s| match s {
            Segment::Value(name) => Some(name.as_str()),
            Segment::Text(_) => None,
        })
    }

    /// Its text, if it has no values.
    pub fn plain(&self) -> Option<String> {
        let values = self.0.iter().any(|s| matches!(s, Segment::Value(_)));
        (!values).then(|| self.to_string())
    }

    /// Whether some request belongs to both paths.
    pub fn meets(&self, other: &Path) -> bool {
        self.0.len() == other.0.len()
            && self.0.iter().zip(&other.0).all(|pair| match pair {
                (Segment::Text(a), Segment::Text(b)) => a == b,
                _ => true,
            })
    }
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.0.is_empty() {
            return f.write_str("/");
        }
        self.0.iter().try_for_each(|s| match s {
            Segment::Text(t) => write!(f, "/{t}"),
            Segment::Value(name) => write!(f, "/{{{name}}}"),
        })
    }
}

/// Who may send the request of a route. Functions are positions, in the package or in the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Public,
    /// The function says who is signed in, or that nobody is.
    Guard(usize),
    /// The runtime knows who is signed in. See [`Login`].
    Login,
}

/// Whether the page of a route changes without a reload. The runtime then adds its script to it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Live {
    #[default]
    No,
    /// After a link or a form.
    Asked,
    /// Also by itself, after so many seconds.
    Every(u32),
}

impl Live {
    const DAY: u32 = 86_400;

    /// The time after which a page asks for itself, written like that of a job.
    pub fn every(text: &str) -> Result<Live, &'static str> {
        match When::every(text) {
            Ok(When::Every(seconds)) if seconds <= Self::DAY => Ok(Live::Every(seconds)),
            _ => Err("a live page asks for itself after \"10s\" to \"1d\"; write a number and one of s, m, h and d"),
        }
    }

    /// The time in the one form that an artifact has.
    pub fn time(self) -> Option<String> {
        let Live::Every(seconds) = self else { return None };
        Some(When::Every(seconds).time())
    }

    /// Whether a route with this method can be live: a form of a page sends nothing but GET and POST, and only a page
    /// that was asked for with GET can be asked for again.
    pub fn fits(self, method: Method) -> bool {
        match self {
            Live::No => true,
            Live::Asked => matches!(method, Method::Get | Method::Post),
            Live::Every(_) => method == Method::Get,
        }
    }
}

/// Whether forms of live pages lead nowhere: a POST is live for a page that is, and there is none.
pub fn alone(routes: &[Route]) -> bool {
    let live = |r: &&Route| r.live != Live::No;
    routes.iter().any(|r| live(&r)) && !routes.iter().filter(live).any(|r| r.method == Method::Get)
}

/// The JSON that a route takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Body {
    pub shape: Shape,
    /// A function that says whether a value keeps every promise of its type (SPEC.md section 6.9). The compiler
    /// adds it.
    pub keeps: Option<usize>,
}

/// One entry of the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub method: Method,
    pub path: Path,
    pub access: Access,
    /// Whether every signed-in person may see and change the same data.
    pub shared: bool,
    /// Whether it takes a form with files, and nothing else.
    pub upload: bool,
    /// Seconds since the last password after which the runtime asks for it again. Only behind the log-in.
    pub fresh: Option<u32>,
    /// The type of the JSON that it takes, and nothing else. Never beside `upload`.
    pub json: Option<Body>,
    pub live: Live,
    /// Whether it changes nothing here and may ask other servers, so that it runs beside the changes and nobody
    /// waits for it. Only a POST without files.
    pub aside: bool,
    pub handler: usize,
}

impl Route {
    /// Whether queries that use the request must also use who is signed in.
    pub fn personal(&self) -> bool {
        self.access != Access::Public && !self.shared
    }

    /// How many parameters its handler has: the request, who is signed in, and the files or the JSON.
    pub fn params(&self) -> usize {
        1 + usize::from(self.access != Access::Public) + usize::from(self.upload || self.json.is_some())
    }

    /// Whether one request could belong to both routes.
    pub fn meets(&self, other: &Route) -> bool {
        self.method == other.method && self.path.meets(&other.path)
    }
}

/// Where the runtime ends a session.
const LOGOUT: &str = "logout";

/// The log-in of a program. The runtime answers the requests for its page, for `/logout` and for the pages of
/// [`Keeper::pages`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Login {
    /// It has no values.
    pub path: Path,
    pub keeper: Keeper,
    /// Makes the page around the form.
    pub page: usize,
}

impl Login {
    pub fn path(text: &str) -> Result<Path, &'static str> {
        let path = Path::parse(text)?;
        if path.plain().is_none() {
            return Err("the path of the log-in page has no values");
        }
        if path.meets(&Self::logout()) {
            return Err("'/logout' is where people sign out; pick another path for the log-in page");
        }
        Ok(path)
    }

    pub fn logout() -> Path {
        Path(vec![Segment::Text(LOGOUT.into())])
    }

    /// The pages of the runtime below the path of the log-in. `fresh` says whether a route asks for the
    /// password again.
    pub fn pages(&self, fresh: bool) -> Vec<(Page, Path)> {
        self.keeper.pages(fresh).map(|page| (page, below(&self.path, page))).collect()
    }

    /// Whether the runtime answers some request for this path itself. `pages` are those of the runtime.
    pub fn owns(&self, path: &Path, pages: &[(Page, Path)]) -> bool {
        path.meets(&self.path)
            || path.meets(&Self::logout())
            || pages.iter().any(|(_, page)| path.meets(page))
    }
}

/// Checks the text an author wrote around the values of a redirect. It must be a path of the same
/// server: a target that anyone else can choose sends visitors to a copy of the page they trust.
pub fn local(parts: &[&str]) -> Result<(), &'static str> {
    let first = parts.first().copied().unwrap_or_default();
    if !first.starts_with('/') || first.starts_with("//") {
        return Err("the target must begin with one '/', because it is a path of this server");
    }
    literal(first, parts.get(1..).unwrap_or_default())
}

/// The target of a redirect with its values filled in, each percent-encoded. `None` if a value is not
/// acceptable where it stands. [`local`] must have accepted `parts`.
pub fn target(parts: &[&str], values: &[String]) -> Option<String> {
    filled(parts, values).filter(|t| is_local(t))
}

/// Whether a browser that is sent to this target stays on the server, and the target fits in a header.
pub fn is_local(target: &str) -> bool {
    target.starts_with('/')
        && !target.starts_with("//")
        // Browsers encode these, and read a backslash as a slash.
        && target.bytes().all(|b| b.is_ascii_graphic() && !b"\"#<>\\".contains(&b))
}

/// The port in `http.serve("8080")`, which has one spelling.
pub fn port(text: &str) -> Option<u16> {
    text.parse().ok().filter(|p: &u16| *p > 0 && p.to_string() == text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::{Accounts, Factor};

    #[test]
    fn paths() {
        let parts = |p: &str| p.split('/').skip(1).map(String::from).collect::<Vec<_>>();
        let users = Path::parse("/users/{name}/x").unwrap();
        assert_eq!(users.to_string(), "/users/{name}/x");
        assert_eq!(users.values(&parts("/users/a%2F/x")), Some(vec![("name", "a%2F")]));
        for other in ["/users/a", "/users//x", "/Users/a/x", "/users/a/x/", "/users/a/y", ""] {
            assert_eq!(users.values(&parts(other)), None, "{other}");
        }
        let root = Path::parse("/").unwrap();
        assert_eq!((root.to_string().as_str(), root.values(&[])), ("/", Some(vec![])));
        for bad in [
            "", "users", "//", "/a/", "/a//b", "/.", "/a/..", "/{}", "/{1a}", "/{a b}", "/x{a}", "/{a}x",
            "/{a", "/{a}/{a}", "/a b", "/a?b", "/a#b", "/a%20", "/\u{e9}", "/a\n", "/{{a}}",
        ] {
            assert!(Path::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn paths_that_meet() {
        let meet = |a: &str, b: &str| Path::parse(a).unwrap().meets(&Path::parse(b).unwrap());
        for (a, b) in [("/", "/"), ("/a", "/{x}"), ("/{x}/b", "/a/{y}"), ("/{x}", "/{y}")] {
            assert!(meet(a, b) && meet(b, a), "{a} {b}");
        }
        for (a, b) in [("/", "/{x}"), ("/a", "/b"), ("/a/{x}", "/b/{x}"), ("/a", "/a/{x}")] {
            assert!(!meet(a, b) && !meet(b, a), "{a} {b}");
        }
    }

    #[test]
    fn log_in() {
        let mut login = Login { path: Login::path("/sign-in").unwrap(), keeper: Keeper::Program(0), page: 0 };
        let owns = |login: &Login, path: &str| login.owns(&Path::parse(path).unwrap(), &login.pages(false));
        for path in ["/sign-in", "/logout", "/{x}"] {
            assert!(owns(&login, path), "{path}");
        }
        for path in ["/", "/login", "/logout/x", "/{x}/y", "/sign-in/again", "/sign-in/password"] {
            assert!(!owns(&login, path), "{path}");
        }
        login.keeper = Keeper::Runtime(Accounts { factor: Factor::None, mail: None });
        for path in ["/sign-in/again", "/sign-in/password", "/{x}/account", "/sign-in/{y}"] {
            assert!(owns(&login, path), "{path}");
        }
        for path in ["/sign-in/factor", "/sign-in/mail", "/sign-in/password/x", "/again"] {
            assert!(!owns(&login, path), "{path}");
        }
        for bad in ["/logout", "/{x}", "/a/{x}", "login", ""] {
            assert!(Login::path(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn redirects() {
        for good in [&["/"][..], &["/a?b=c"], &["/orders/", ""], &["/", ""], &["/a/", "/b?q=", ""]] {
            assert_eq!(local(good), Ok(()), "{good:?}");
        }
        for bad in [
            &[][..],
            &[""],
            &["", "/a"],
            &["a"],
            &["//evil.example"],
            &["/\\evil.example"],
            &["https://a.example/"],
            &["/a\r\nX: y"],
            &["/../a"],
            &["/a/", "/.."],
            &["/%2e%2e/a"],
            &["/a b"],
            &["javascript:x"],
        ] {
            assert!(local(bad).is_err(), "{bad:?}");
        }
        let to = |parts: &[&str], values: &[&str]| {
            target(parts, &values.iter().map(|v| v.to_string()).collect::<Vec<_>>())
        };
        assert_eq!(to(&["/orders/", ""], &["a/../b?c\r\n"]).unwrap(), "/orders/a%2F..%2Fb%3Fc%0D%0A");
        assert_eq!(to(&["/", "/", ""], &["a", "evil.example"]).unwrap(), "/a/evil.example");
        assert_eq!(to(&["/?next=", ""], &["//evil.example"]).unwrap(), "/?next=%2F%2Fevil.example");
        assert_eq!(to(&["/", "/", ""], &["", "evil.example"]), None);
        assert_eq!(to(&["/a/", "/b"], &[".."]), None);
        for bad in [
            "",
            "a",
            "//a",
            "/\\a",
            "/a\\b",
            "/a b",
            "/a\r\n",
            "/\u{e9}",
            "/\"",
            "/<",
            "/#a",
            "https://a.example",
        ] {
            assert!(!is_local(bad), "{bad:?}");
        }
    }

    #[test]
    fn ports() {
        assert_eq!(port("8080"), Some(8080));
        for bad in ["", "0", "080", "65536", "-1", "+80", "http", " 80"] {
            assert_eq!(port(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_refused_path_says_what_is_wrong_with_it() {
        for (path, why) in [
            ("/a//b", "no empty parts"),
            ("/a/../b", "no '.' or '..'"),
            ("/a/./b", "no '.' or '..'"),
            ("/{a}b", "a whole part"),
            ("/a{", "a whole part"),
            ("/{1a}", "is written {name}"),
            ("/a b", "may contain"),
        ] {
            assert!(Path::parse(path).is_err_and(|found| found.contains(why)), "{path}");
        }
    }
}
