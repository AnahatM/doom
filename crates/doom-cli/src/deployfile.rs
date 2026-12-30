//! The `Deployfile` (SPEC.md section 13.5): what a server allows, and what it adds to every program
//! that runs there. It can only make a program stop earlier or do less.
//!
//! An entry that is not understood is an error, never skipped.

use crate::doomfile::{self, inside, problem, Doomfile, Problem, Res, Source};
use doom_code::{hex, Manifest};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use toml::de::{DeTable, DeValue};
use toml::Spanned;

pub(crate) const NAME: &str = "Deployfile";

#[derive(Debug)]
pub(crate) struct Deployfile {
    /// The public key of the server, relative to the Deployfile. Only programs with its signature run.
    pub key: PathBuf,
    /// Whether a program that asks for more than `[grants]` runs with less, instead of being refused.
    pub narrow: bool,
    /// Public keys of those who may hand over packages. There is at least one.
    pub trusted: Vec<PathBuf>,
    /// What any program may do here at most.
    pub ceiling: Doomfile,
    pub fuel: Option<u64>,
    pub body: Option<u32>,
    pub rate: Option<u32>,
    pub idle: Option<u32>,
    pub total: Option<u32>,
    pub listen: IpAddr,
    pub hosts: Vec<String>,
    pub https: bool,
    pub root: PathBuf,
    pub database: Option<PathBuf>,
    pub log: PathBuf,
    /// Whether the database may have tables that number their records.
    pub numbered: bool,
}

/// The Deployfile of the current directory, or `None` if there is none.
pub(crate) fn here() -> Res<Option<Deployfile>> {
    let Some(text) = doomfile::text(NAME)? else { return Ok(None) };
    let file = doomfile::printable(read(&text))?;
    // One directory cannot be both: files of a package do not belong beside the keys of a server.
    if !matches!(Path::new(doomfile::NAME).try_exists(), Ok(false)) {
        return problem(1, "a Deployfile and a Doomfile cannot be in the same directory");
    }
    Ok(Some(file))
}

fn read(text: &str) -> Res<Deployfile> {
    let source = Source(text);
    let root = source.root()?;
    let mut file = Deployfile {
        key: PathBuf::new(),
        narrow: false,
        trusted: Vec::new(),
        ceiling: Doomfile::ceiling(NAME, Manifest::new()),
        fuel: None,
        body: None,
        rate: None,
        idle: None,
        total: None,
        listen: Ipv4Addr::LOCALHOST.into(),
        hosts: Vec::new(),
        https: false,
        root: PathBuf::new(),
        database: None,
        log: PathBuf::new(),
        numbered: false,
    };
    let mut site = 1;
    for (key, line, value) in source.entries(root.get_ref()) {
        let section = source.table(key, value)?;
        match key {
            "server" => file.server(&source, section)?,
            "trust" => file.trust(&source, section)?,
            "grants" => {
                let mut ceiling = Manifest::new();
                for (key, line, value) in source.entries(section) {
                    source.grant(key, line, value, &mut ceiling)?;
                }
                file.ceiling = Doomfile::ceiling(NAME, ceiling);
            }
            "limits" => file.limits(&source, section)?,
            "sessions" => file.sessions(&source, section)?,
            "site" => {
                site = line;
                file.site(&source, section)?;
            }
            "files" => file.files(&source, section)?,
            _ => return problem(line, format!("unknown section '{key}'")),
        }
    }
    let missing = [
        ("[server] needs 'key', the public key of this server", file.key.as_os_str().is_empty()),
        ("[trust] needs 'keys', the public keys of those who may deploy", file.trusted.is_empty()),
        ("[files] needs 'root', the directory of the program's files", file.root.as_os_str().is_empty()),
        ("[files] needs 'log', where the record of effects goes", file.log.as_os_str().is_empty()),
    ];
    if let Some((why, _)) = missing.iter().find(|(_, missing)| *missing) {
        return problem(1, *why);
    }
    if file.https && file.hosts.is_empty() {
        return problem(site, "with 'https', 'hosts' must say under which names the proxy is reached");
    }
    if !file.https && !file.listen.is_loopback() {
        let why =
            "only this computer can reach a server without HTTPS; put a proxy before it and set 'https'";
        return problem(site, why);
    }
    Ok(file)
}

type Section<'v, 'i> = &'v DeTable<'i>;

fn flag(key: &str, line: u32, v: &Spanned<DeValue>) -> Res<bool> {
    v.get_ref().as_bool().ok_or_else(|| Problem { line, msg: format!("'{key}' must be true or false") })
}

fn number(key: &str, line: u32, v: &Spanned<DeValue>, most: u64) -> Res<u64> {
    let n = v.get_ref().as_integer().and_then(|n| u64::from_str_radix(n.as_str(), n.radix()).ok());
    n.filter(|n| (1..=most).contains(n))
        .ok_or_else(|| Problem { line, msg: format!("'{key}' must be a number from 1 to {most}") })
}

/// The same for a number that fits into 32 bits.
fn small(key: &str, line: u32, v: &Spanned<DeValue>, most: u32) -> Res<Option<u32>> {
    number(key, line, v, most.into()).map(|n| u32::try_from(n).ok())
}

fn unknown<T>(line: u32, key: &str, section: &str) -> Res<T> {
    problem(line, format!("unknown entry '{key}' in [{section}]"))
}

/// A path below the Deployfile.
fn path(source: &Source, key: &str, line: u32, v: &Spanned<DeValue>) -> Res<PathBuf> {
    let path = source.string(key, v)?;
    if inside(path) {
        Ok(path.into())
    } else {
        problem(line, format!("'{key}' must be a path beside or below the Deployfile, written with '/'"))
    }
}

impl Deployfile {
    fn server(&mut self, source: &Source, section: Section) -> Res<()> {
        for (key, line, value) in source.entries(section) {
            match key {
                "key" => self.key = path(source, key, line, value)?,
                "narrow" => self.narrow = flag(key, line, value)?,
                _ => return unknown(line, key, "server"),
            }
        }
        Ok(())
    }

    fn trust(&mut self, source: &Source, section: Section) -> Res<()> {
        for (key, line, value) in source.entries(section) {
            let "keys" = key else { return unknown(line, key, "trust") };
            let keys = source.strings(key, value)?;
            if let Some(bad) = keys.iter().find(|k| !inside(k)) {
                return problem(
                    line,
                    format!("{bad:?} must be a file below the Deployfile, written with '/'"),
                );
            }
            self.trusted = keys.into_iter().map(PathBuf::from).collect();
        }
        Ok(())
    }

    fn limits(&mut self, source: &Source, section: Section) -> Res<()> {
        for (key, line, value) in source.entries(section) {
            match key {
                "fuel" => self.fuel = Some(number(key, line, value, i64::MAX as u64)?),
                "body" => self.body = small(key, line, value, 4_000_000)?,
                "requests_per_minute" => self.rate = small(key, line, value, 1_000_000)?,
                _ => return unknown(line, key, "limits"),
            }
        }
        Ok(())
    }

    fn sessions(&mut self, source: &Source, section: Section) -> Res<()> {
        for (key, line, value) in source.entries(section) {
            match key {
                "idle" => self.idle = small(key, line, value, 1_800)?,
                "total" => self.total = small(key, line, value, 28_800)?,
                _ => return unknown(line, key, "sessions"),
            }
        }
        Ok(())
    }

    fn site(&mut self, source: &Source, section: Section) -> Res<()> {
        for (key, line, value) in source.entries(section) {
            match key {
                "listen" => {
                    let address = source.string(key, value)?.parse();
                    self.listen = address.map_err(|_| Problem {
                        line,
                        msg: "'listen' must be an address such as 127.0.0.1".into(),
                    })?;
                }
                "hosts" => {
                    let names = source.strings(key, value)?.into_iter().map(|h| crate::host_name(&h));
                    let names = names.collect::<Result<_, _>>();
                    self.hosts = names.map_err(|msg| Problem { line, msg: format!("'hosts': {msg}") })?;
                }
                "https" => self.https = flag(key, line, value)?,
                _ => return unknown(line, key, "site"),
            }
        }
        Ok(())
    }

    fn files(&mut self, source: &Source, section: Section) -> Res<()> {
        for (key, line, value) in source.entries(section) {
            match key {
                "root" => self.root = path(source, key, line, value)?,
                "database" => self.database = Some(path(source, key, line, value)?),
                "log" => self.log = path(source, key, line, value)?,
                "numbered_tables" => self.numbered = flag(key, line, value)?,
                _ => return unknown(line, key, "files"),
            }
        }
        Ok(())
    }

    /// Everything here that decides what happens to a program. The deployed file has a copy, and two files
    /// with the same rules give the same value. Keys count by what they are.
    pub fn rules(&self) -> Result<Value, String> {
        let key = |k: &PathBuf| crate::keys::public(k).map(|k| hex(&k.bytes()));
        let text = |p: &PathBuf| p.to_string_lossy().into_owned();
        Ok(json!({
            "server_key": key(&self.key)?,
            "trusted_keys": self.trusted.iter().map(key).collect::<Result<BTreeSet<_>, _>>()?,
            "narrow": self.narrow,
            "grants": self.ceiling.granted(),
            // A number of the file can be larger than a number in JSON may be.
            "fuel": self.fuel.map(|n| n.to_string()),
            "body": self.body,
            "requests_per_minute": self.rate,
            "session_idle": self.idle,
            "session_total": self.total,
            "listen": self.listen.to_string(),
            "hosts": self.hosts.iter().collect::<BTreeSet<_>>(),
            "https": self.https,
            "root": text(&self.root),
            "database": self.database.as_ref().map(text),
            "log": text(&self.log),
            "numbered_tables": self.numbered,
        }))
    }

    /// The same for people, one rule on each line.
    pub fn described(&self) -> Result<Vec<String>, String> {
        let rules = self.rules()?;
        let shown = |(k, v): (&String, &Value)| {
            (!v.is_null())
                .then(|| format!("{}: {}", k.replace('_', " "), doom_code::canonical(v).unwrap_or_default()))
        };
        Ok(rules.as_object().into_iter().flatten().filter_map(shown).collect())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const LEAST: &str = "[server]\nkey = \"s.doomkey.pub\"\n[trust]\nkeys = [\"d.doomkey.pub\"]\n[files]\nroot = \"site\"\nlog = \"effects.log\"\n";

    #[test]
    fn the_example_of_the_specification() {
        let spec = include_str!("../../../SPEC.md").replace("\r\n", "\n");
        let start = spec.find("```\n[server]").unwrap() + 4;
        let len = spec[start..].find("```").unwrap();
        let file = read(&spec[start..start + len]).unwrap();
        assert!(file.https && !file.narrow && !file.numbered);
        assert_eq!((file.rate, file.idle), (Some(120), Some(900)));
        assert_eq!(file.hosts, ["www.example.com"]);
    }

    #[test]
    fn nothing_is_allowed_by_default() {
        let file = read(LEAST).unwrap();
        assert!(file.listen.is_loopback() && !file.numbered && !file.narrow && !file.https);
        assert_eq!(file.ceiling.granted(), json!({}));
        for section in [
            "[server]\nkey = \"s.doomkey.pub\"\n",
            "[trust]\nkeys = [\"d.doomkey.pub\"]\n",
            "root = \"site\"\n",
            "log = \"effects.log\"\n",
        ] {
            let without = LEAST.replace(section, "");
            assert!(read(&without).unwrap_err().msg.contains("needs"), "{section}");
        }
    }

    #[test]
    fn what_is_not_understood_or_not_safe_is_an_error_with_its_line() {
        for (line, rest) in [
            (8, "database = \"../app.db\"\n"),
            (8, "database = \"/app.db\"\n"),
            (8, "logs = \"x\"\n"),
            (8, "numbered_tables = \"yes\"\n"),
            (8, "[limit]\nfuel = 1\n"),
            (9, "[limits]\nfuel = 0\n"),
            (9, "[limits]\nfuel = -1\n"),
            (9, "[limits]\nbody = 4_000_001\n"),
            (9, "[limits]\nrequests_per_minute = 0\n"),
            (9, "[limits]\nrequests = 1\n"),
            (9, "[sessions]\nidle = 1801\n"),
            (9, "[sessions]\ntotal = 28801\n"),
            (9, "[site]\nlisten = \"everywhere\"\n"),
            (9, "[site]\nhosts = [\"a b\"]\n"),
            (8, "[site]\nlisten = \"0.0.0.0\"\n"),
            (8, "[site]\nhttps = true\n"),
            (9, "[grants]\ndbs = true\n"),
            (9, "[grants]\nmodule = 1\n"),
            (9, "[grants]\n\"fs.read\" = [\"../up\"]\n"),
            (9, concat!("[grants]\ndb = true # AKI", "AIOSFODNN7EXAMPLE\n")),
        ] {
            assert_eq!(read(&format!("{LEAST}{rest}")).unwrap_err().line, line, "{rest}");
        }
    }
}
