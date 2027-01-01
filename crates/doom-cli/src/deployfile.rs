//! The `Deployfile` (SPEC.md section 13.5): what a server allows, and what it adds to every program
//! that runs there. It can only make a program stop earlier or do less.
//!
//! An entry that is not understood is an error, never skipped.

use crate::doomfile::{self, inside, number, problem, workers, Doomfile, Problem, Res, Source};
use crate::operate::{self, Settings};
use doom_code::{hex, Manifest};
use doom_vm::Proxies;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use toml::de::{DeTable, DeValue};
use toml::Spanned;

pub(crate) const NAME: &str = "Deployfile";

/// Entries of `[limits]` that a Doomfile does not have.
pub(crate) const LIMITS: [&str; 2] = ["body", "requests_per_minute"];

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
    pub workers: Option<u8>,
    pub idle: Option<u32>,
    pub total: Option<u32>,
    pub listen: IpAddr,
    pub hosts: Vec<String>,
    pub https: bool,
    pub root: PathBuf,
    pub database: Option<PathBuf>,
    /// Where the sessions are kept over a restart.
    pub sessions: Option<PathBuf>,
    pub log: PathBuf,
    /// Whether the database may have tables that number their records.
    pub numbered: bool,
    pub operations: Settings,
    /// Proxies that say who a visitor is, and in which header.
    pub proxies: Vec<String>,
    pub header: Option<String>,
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
        workers: None,
        idle: None,
        total: None,
        listen: Ipv4Addr::LOCALHOST.into(),
        hosts: Vec::new(),
        https: false,
        root: PathBuf::new(),
        database: None,
        sessions: None,
        log: PathBuf::new(),
        numbered: false,
        operations: Settings::default(),
        proxies: Vec::new(),
        header: None,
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
            "operations" => file.operate(&source, line, section)?,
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
    file.operations.proxies =
        Proxies::parse(&file.proxies, file.header.as_deref()).map_err(|msg| Problem { line: site, msg })?;
    // Without this a visitor could still come around the proxies and say anything about HTTPS.
    if !file.proxies.is_empty() && !file.https {
        return problem(site, "'proxies' is for a server behind a proxy; set 'https' as well");
    }
    Ok(file)
}

type Section<'v, 'i> = &'v DeTable<'i>;

fn flag(key: &str, line: u32, v: &Spanned<DeValue>) -> Res<bool> {
    v.get_ref().as_bool().ok_or_else(|| Problem { line, msg: format!("'{key}' must be true or false") })
}

/// A number that fits into 32 bits.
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
                "workers" => self.workers = Some(workers(key, line, value)?),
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
                "proxies" => self.proxies = source.strings(key, value)?,
                "address_header" => self.header = Some(source.string(key, value)?.to_ascii_lowercase()),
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
                "sessions" => self.sessions = Some(path(source, key, line, value)?),
                "log" => self.log = path(source, key, line, value)?,
                "numbered_tables" => self.numbered = flag(key, line, value)?,
                _ => return unknown(line, key, "files"),
            }
        }
        Ok(())
    }

    /// `at` is the line of the section.
    fn operate(&mut self, source: &Source, at: u32, section: Section) -> Res<()> {
        let set = &mut self.operations;
        for (key, line, value) in source.entries(section) {
            match key {
                "private" => {
                    let address = operate::private(source.string(key, value)?);
                    set.private = Some(address.map_err(|msg| Problem { line, msg })?);
                }
                "control" => set.control = Some(path(source, key, line, value)?),
                "stop_within" => set.stop_within = small(key, line, value, operate::STOP)?,
                "slow" => set.slow = small(key, line, value, u32::MAX)?,
                "log_format" => {
                    set.json = match source.string(key, value)? {
                        "json" => true,
                        "text" => false,
                        _ => return problem(line, "'log_format' must be \"text\" or \"json\""),
                    }
                }
                _ => return unknown(line, key, "operations"),
            }
        }
        if set.control.is_some() && set.private.is_none() {
            return problem(at, "'control' needs 'private', the address at which the server can be stopped");
        }
        if set.stop_within.is_some() && set.control.is_none() {
            return problem(
                at,
                "'stop_within' needs 'control', the file with which the server can be stopped",
            );
        }
        Ok(())
    }

    /// Everything here that decides what happens to a program. The deployed file has a copy, and two files
    /// with the same rules give the same value. Keys count by what they are.
    pub fn rules(&self) -> Result<Value, String> {
        let key = |k: &PathBuf| crate::keys::public(k).map(|k| hex(&k.bytes()));
        let text = |p: &PathBuf| p.to_string_lossy().into_owned();
        let mut rules = json!({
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
        });
        // What was deployed or approved before these entries existed still counts for a file without them.
        if let Some(workers) = self.workers {
            rules["workers"] = json!(workers);
        }
        if let Some(sessions) = &self.sessions {
            rules["sessions"] = json!(text(sessions));
        }
        let set = &self.operations;
        let more = [
            ("private", set.private.map(|a| json!(a.to_string()))),
            ("control", set.control.as_ref().map(|p| json!(text(p)))),
            ("stop_within", set.stop_within.map(|n| json!(n))),
            ("slow", set.slow.map(|n| json!(n))),
            ("log_format", set.json.then(|| json!("json"))),
            ("proxies", (!self.proxies.is_empty()).then(|| json!(self.proxies))),
            ("address_header", self.header.as_ref().map(|h| json!(h))),
        ];
        for (name, rule) in more {
            rule.into_iter().for_each(|rule| rules[name] = rule);
        }
        Ok(rules)
    }

    /// What is allowed here and still worth a second look.
    pub fn warnings(&self) -> Vec<String> {
        let believes_anybody = self.https && self.proxies.is_empty();
        let why =
            "'https' is set and 'proxies' is not, so whoever reaches this server can say who a visitor is; \
                   add the address of your proxy to [site] in the Deployfile: proxies = [\"127.0.0.1\"]";
        believes_anybody.then(|| why.into()).into_iter().collect()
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
        assert_eq!((file.operations.slow, file.operations.json), (Some(1_000), true));
    }

    #[test]
    fn the_example_for_operators() {
        let file = read(include_str!("../../../examples/running/Deployfile")).unwrap();
        let set = &file.operations;
        assert!(file.https && set.json && set.control.is_some() && set.proxies.named());
        assert_eq!(set.private.map(|a| a.to_string()).as_deref(), Some("127.0.0.1:9100"));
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
            (8, "sessions = \"../sessions\"\n"),
            (8, "sessions = true\n"),
            (8, "logs = \"x\"\n"),
            (8, "numbered_tables = \"yes\"\n"),
            (8, "[limit]\nfuel = 1\n"),
            (9, "[limits]\nfuel = 0\n"),
            (9, "[limits]\nfuel = -1\n"),
            (9, "[limits]\nbody = 4_000_001\n"),
            (9, "[limits]\nrequests_per_minute = 0\n"),
            (9, "[limits]\nrequests = 1\n"),
            (9, "[limits]\nworkers = 9\n"),
            (9, "[sessions]\nidle = 1801\n"),
            (9, "[sessions]\ntotal = 28801\n"),
            (9, "[site]\nlisten = \"everywhere\"\n"),
            (9, "[site]\nhosts = [\"a b\"]\n"),
            (8, "[site]\nlisten = \"0.0.0.0\"\n"),
            (8, "[site]\nhttps = true\n"),
            (9, "[grants]\ndbs = true\n"),
            (9, "[operations]\nprivate = 9100\n"),
            (9, "[operations]\nprivate = \"localhost:9100\"\n"),
            (9, "[operations]\nlog_format = \"xml\"\n"),
            (9, "[operations]\nslow = 0\n"),
            (8, "[operations]\ncontrol = \"control\"\n"),
            (8, "[operations]\nprivate = \"9100\"\nstop_within = 5\n"),
            (9, "[grants]\nmodule = 1\n"),
            (9, "[grants]\n\"fs.read\" = [\"../up\"]\n"),
            (9, concat!("[grants]\ndb = true # AKI", "AIOSFODNN7EXAMPLE\n")),
        ] {
            assert_eq!(read(&format!("{LEAST}{rest}")).unwrap_err().line, line, "{rest}");
        }
    }
}
