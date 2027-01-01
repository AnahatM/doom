//! Rules for what a capability parameter covers, shared by the checker, the runtime and the Doomfile.

use crate::mail::Relay;
use crate::origin::{NetHeader, NetKey, Origin};
use crate::{route, Cap, Manifest};

/// `path` with `.`, empty components and inner `..` removed, using `/` between components.
/// `None` if it is absolute, names a drive, or climbs out of its starting directory.
/// `\` counts as a separator on every platform, so the answer never depends on the build machine.
fn normalise(path: &str) -> Option<String> {
    if path.starts_with(['/', '\\']) || path.contains([':', '\0']) {
        return None;
    }
    let mut out: Vec<&str> = Vec::new();
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            name => out.push(name),
        }
    }
    Some(out.join("/"))
}

/// A granted root must stay inside the directory given by `--root`.
pub fn valid_root(root: &str) -> bool {
    normalise(root).is_some()
}

/// SPEC.md section 6.2: whether a literal path lies in one of the declared roots.
pub fn literal_path_covered(path: &str, roots: &[String]) -> bool {
    let Some(path) = normalise(path) else {
        return false;
    };
    roots.iter().filter(|r| valid_root(r)).any(|r| {
        let r = r.trim_end_matches('/');
        !r.is_empty() && path.strip_prefix(r).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

/// Where a path lies: a granted root, and the way from there. Both are normalised, so neither
/// climbs, and an empty text stands for the directory itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub grant: String,
    pub rest: String,
}

impl Place {
    /// The root that covers `path`. If there are several, the widest counts.
    pub fn find(path: &str, roots: &[String]) -> Option<Place> {
        let path = normalise(path)?;
        let below = |root: &String| {
            let grant = normalise(root)?;
            let rest = match path.strip_prefix(grant.as_str())? {
                "" => "",
                rest if grant.is_empty() => rest,
                rest => rest.strip_prefix('/')?,
            };
            Some(Place { rest: rest.to_string(), grant })
        };
        roots.iter().filter_map(below).min_by_key(|p| p.grant.len())
    }

    /// The whole path, relative to the directory given by `--root`.
    pub fn path(&self) -> String {
        let parts = [self.grant.as_str(), self.rest.as_str()];
        parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("/")
    }
}

/// Why a grant of `param` for `cap` could never be used, if it is about the network.
pub fn unusable(cap: Cap, param: &str) -> Option<&'static str> {
    match cap {
        // Only a name, as in Part A, allows the simulated `net.send`.
        Cap::Net if !param.contains("://") => None,
        Cap::Net if Origin::parse(param).is_some() => None,
        Cap::Net => Some("write it as https://host or https://host:port, with nothing after it"),
        Cap::NetKey => NetKey::parse(param).err(),
        Cap::Mail => Relay::parse(param).err(),
        Cap::NetHeader => NetHeader::parse(param).err(),
        Cap::HttpServe if route::port(param).is_none() => Some("write it as a port, such as \"8080\""),
        _ => None,
    }
}

/// Whether a grant of `allowed` for `cap` covers the parameter `wanted`.
pub fn covered(cap: Cap, wanted: &str, allowed: &[String]) -> bool {
    match cap {
        Cap::FsRead | Cap::FsWrite => literal_path_covered(wanted, allowed),
        Cap::Db
        | Cap::Exec
        | Cap::HttpServe
        | Cap::Log
        | Cap::Mail
        | Cap::Net
        | Cap::NetHeader
        | Cap::NetKey
        | Cap::Secrets => allowed.iter().any(|a| a == wanted),
    }
}

/// What is left of a manifest under a ceiling. It never has more than the manifest or the ceiling.
pub fn narrowed(manifest: &Manifest, ceiling: &Manifest) -> Manifest {
    let part = |cap: Cap, params: &[String], allowed: &[String]| -> Vec<String> {
        let kept = params.iter().filter(|p| covered(cap, p, allowed));
        let mut out: Vec<String> = kept.cloned().collect();
        if matches!(cap, Cap::FsRead | Cap::FsWrite) {
            // A directory of the ceiling can also lie inside one that the program asks for.
            let inside = |a: &&String| !out.contains(a) && literal_path_covered(a, params);
            let inside: Vec<String> = allowed.iter().filter(inside).cloned().collect();
            out.extend(inside);
        }
        out
    };
    let left = manifest.iter().filter_map(|(cap, params)| {
        let kept = part(*cap, params, ceiling.get(cap)?);
        // Without a parameter such a capability would grant nothing, and the message would mislead.
        (params.is_empty() || !kept.is_empty()).then_some((*cap, kept))
    });
    left.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        let roots = ["data/x".to_string(), "./data/".into(), "../up".into(), "/etc".into(), "one.txt".into()];
        let find =
            |path: &str| Place::find(path, &roots).map(|p| (p.grant.clone(), p.rest.clone(), p.path()));
        let place = |g: &str, r: &str, p: &str| Some((g.to_string(), r.to_string(), p.to_string()));
        assert_eq!(find("data/x/y"), place("data", "x/y", "data/x/y"));
        assert_eq!(find("data\\.\\y/../z"), place("data", "z", "data/z"));
        assert_eq!(find("one.txt"), place("one.txt", "", "one.txt"));
        for bad in
            ["", "database", "data/../one", "../up/x", "/etc/passwd", "one.txt2", "data/a:b", "C:/data/x"]
        {
            assert_eq!(find(bad), None, "{bad:?}");
        }
        let all = Place::find("a/b", &[".".to_string()]).unwrap();
        assert_eq!((all.grant.as_str(), all.rest.as_str()), ("", "a/b"));
        assert_eq!(Place::find("a/../../b", &[".".to_string()]), None);
    }

    #[test]
    fn a_ceiling_only_takes_away() {
        let all = |l: &[(Cap, &[&str])]| -> Manifest {
            l.iter().map(|(c, p)| (*c, p.iter().map(|p| p.to_string()).collect())).collect()
        };
        let wants = all(&[
            (Cap::Db, &[]),
            (Cap::FsRead, &["data", "docs/a"]),
            (Cap::Net, &["a.example", "b.example"]),
            (Cap::Exec, &["git"]),
        ]);
        assert_eq!(narrowed(&wants, &wants), wants);
        assert_eq!(narrowed(&wants, &Manifest::new()), Manifest::new());
        let ceiling = all(&[
            (Cap::FsRead, &["data/public", "docs", "etc", "database"]),
            (Cap::Net, &["b.example", "c.example"]),
            (Cap::Exec, &["curl"]),
            (Cap::Secrets, &["K"]),
        ]);
        let left = all(&[(Cap::FsRead, &["docs/a", "data/public"]), (Cap::Net, &["b.example"])]);
        assert_eq!(narrowed(&wants, &ceiling), left);
        // Neither the program nor the server can climb out with a path.
        let climbs = all(&[(Cap::FsRead, &["data/../..", "/etc", "data/../data/public"])]);
        assert_eq!(narrowed(&wants, &climbs), all(&[(Cap::FsRead, &["data/../data/public"])]));
    }

    #[test]
    fn literal_paths() {
        let roots = ["data/".to_string(), "/etc".into(), "../up".into(), "a/b".into()];
        for ok in ["data", "data/x", "./data//x", "data/y/../x", "a/b/c"] {
            assert!(literal_path_covered(ok, &roots), "{ok}");
        }
        for bad in [
            "",
            ".",
            "x",
            "database",
            "data/../x",
            "data/../../data/x",
            "/etc/passwd",
            "/data/x",
            "../up/x",
            "a",
            "a/bc",
            "data\\..\\..\\x",
            "C:/data/x",
            "data/x:stream",
            "data/x\0",
        ] {
            assert!(!literal_path_covered(bad, &roots), "{bad}");
        }
    }
}
