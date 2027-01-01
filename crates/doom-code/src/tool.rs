//! Functions that agents may call over the Model Context Protocol (SPEC.md section 14.17). The compiler, the
//! judge and the runtime read them with the same code.

use crate::described::Described;
use crate::route::{Access, Path};

/// Tools that one program may have. An agent reads all of them before it does anything.
pub const MOST: usize = 100;
/// Longest name of a tool. Several model services take no longer ones.
const NAME: usize = 64;

/// Where the server answers agents, and what they may call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toolbox {
    /// What agents see as the name of the server.
    pub server: String,
    /// It has no values, and no route may take its requests.
    pub path: Path,
    /// No two of them have one name.
    pub tools: Vec<Tool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    pub name: String,
    /// What it does, for whoever decides to call it. Never empty.
    pub about: String,
    /// The arguments, as a struct whose fields stand in the order of the parameters.
    pub takes: Described,
    /// A function that takes the arguments and says whether they keep every promise of their types (SPEC.md
    /// section 6.9). The compiler adds it.
    pub keeps: Option<usize>,
    /// Everybody, or whom a function lets in. Never the log-in, because its cookie would come along with
    /// requests that another web site makes a browser send.
    pub access: Access,
    /// Whether everybody who is let in may see and change the same data.
    pub shared: bool,
    /// Whether it changes nothing.
    pub reads: bool,
    /// Whether it changes nothing here and may ask other servers, so that nobody waits for it. Never beside
    /// `reads`.
    pub aside: bool,
    pub handler: usize,
}

impl Tool {
    /// Whether queries that use the arguments must also use who is calling.
    pub fn personal(&self) -> bool {
        self.access != Access::Public && !self.shared
    }

    /// How many parameters its handler has: who is calling, and the arguments.
    pub fn params(&self) -> usize {
        usize::from(self.access != Access::Public) + self.takes.shape.structs.first().map_or(0, Vec::len)
    }

    pub fn guard(&self) -> Option<usize> {
        match self.access {
            Access::Guard(guard) => Some(guard),
            Access::Public | Access::Login => None,
        }
    }
}

/// Whether agents can call something by this name.
pub fn named(name: &str) -> bool {
    (1..=NAME).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !name.starts_with(|c: char| c.is_ascii_digit())
}

/// Whether this can be the name of a server. A package can have a `-` in its name.
pub fn server(name: &str) -> bool {
    (1..=NAME).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// The path at which agents are answered.
pub fn path(text: &str) -> Result<Path, &'static str> {
    let path = Path::parse(text)?;
    if path.plain().is_none() {
        return Err("the path of the tools has no values");
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_paths() {
        for good in ["add", "a", "_x9", &"a".repeat(64)] {
            assert!(named(good), "{good}");
        }
        for bad in ["", "9a", "a-b", "a.b", "a b", "\u{e9}", &"a".repeat(65)] {
            assert!(!named(bad), "{bad}");
        }
        assert!(server("a-1") && server("main") && !server("") && !server("a b"));
        assert!(path("/mcp").is_ok() && path("/").is_ok());
        assert!(path("/{x}").is_err() && path("mcp").is_err());
    }
}
