//! Handing a program over to a server, and what the server makes of it (SPEC.md section 13.5).
//!
//! The server never runs what it was given. It builds the program again from its source, so that a known
//! flaw is refused here as well, and signs the result together with its own controls. The controls stand
//! beside the program and never inside it, and can only take something away.

use crate::approval::Of;
use crate::deployfile::Deployfile;
use crate::finding::Finding;
use crate::package::{self, Sources, Texts};
use crate::shown::Shown;
use crate::{compile, deployfile, doomfile, keys, ruled, signatures, tables, Extent, Sealed};
use doom_check::Statement;
use doom_code::mail;
use doom_code::origin::NetKey;
use doom_code::{canonical, narrowed, sha256_hex, Cap, Manifest, Place, Program};
use doom_judge::{judge, signed, Judged, PublicKey, Refusal, Signer, Trust};
use doom_vm::{full_path, Operator};
use ed25519_dalek::SigningKey;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const PACKAGE: &str = "doompack";
pub(crate) const DEPLOYED: &str = "deployed";
/// An artifact, all sources, and room for what stands around them.
const MAX_SIZE: usize = doom_judge::MAX_ARTIFACT + 2 * package::MAX_SOURCE;

/// One kind of signed file. The kind is part of what is signed, so that none can stand for another.
struct Form {
    magic: &'static str,
    parts: &'static [&'static str],
    /// How messages call it.
    name: &'static str,
}

const PACKED: Form = Form {
    magic: "DOOM PACKAGE",
    parts: &["doomfile", "files", "artifact"],
    name: "a package for deployment",
};
const FINAL: Form =
    Form { magic: "DOOM DEPLOYMENT", parts: &["artifact", "controls", "record"], name: "a deployed program" };
const VERSION: u64 = 1;
/// What trying the statements of a program may cost. The answer is the same on a slow computer.
const TRIAL: tables::Budget = tables::Budget { time: None, ..tables::BUDGET };

/// Why nothing was deployed or started.
pub(crate) enum Stop {
    /// Something that the author of the program, or whoever gave the command, has to correct.
    Found(Vec<Finding>),
    Refused(&'static str, String),
}

impl From<Refusal> for Stop {
    fn from(r: Refusal) -> Stop {
        Stop::Refused(r.code, r.msg)
    }
}

type Res<T> = Result<T, Stop>;

fn stop<T>(code: &'static str, msg: impl Into<String>) -> Res<T> {
    Err(Stop::Refused(code, msg.into()))
}

fn wrong(msg: impl Into<String>) -> Stop {
    Stop::Found(vec![Finding::error(msg)])
}

impl Form {
    fn text(&self, body: &Value) -> Option<String> {
        Some(format!("{} {VERSION}\n{}", self.magic, canonical(body)?))
    }

    fn sealed(&self, mut body: Value, key: &SigningKey) -> Option<String> {
        body["magic"] = json!(self.magic);
        body["version"] = json!(VERSION);
        let signatures = signatures(std::slice::from_ref(key), &self.text(&body)?);
        canonical(&json!({ "body": body, "signatures": signatures })).map(|text| text + "\n")
    }

    /// The parts of a file of this form that one of the keys signed.
    fn open(&self, path: &Path, keys: &[PublicKey]) -> Res<(Map<String, Value>, Signer)> {
        let (body, signatures) = self.unchecked(path)?;
        let text = self.text(&Value::Object(body.clone())).unwrap_or_default();
        let signer = signed(Some(&signatures), &text, keys)?;
        Ok((body, signer))
    }

    /// The same without a look at the signatures, which are returned.
    fn unchecked(&self, path: &Path) -> Res<(Map<String, Value>, Value)> {
        let not = || Stop::Refused("J001", format!("{} is not {}", path.shown(), self.name));
        let bytes = crate::read_up_to(path, MAX_SIZE)
            .map_err(|e| Stop::Refused("J001", format!("cannot read {}: {e}", path.shown())))?;
        let Some(Value::Object(mut file)) = doom_judge::parse(&bytes.ok_or_else(not)?) else {
            return Err(not());
        };
        let (Some(Value::Object(body)), Some(signatures)) = (file.remove("body"), file.remove("signatures"))
        else {
            return Err(not());
        };
        if body.get("magic").and_then(Value::as_str) != Some(self.magic) {
            return Err(not());
        }
        if body.get("version").and_then(Value::as_u64) != Some(VERSION) {
            return stop(
                "J007",
                format!("this version of doom does not know the version of {}", path.shown()),
            );
        }
        let known = |k: &String| self.parts.contains(&k.as_str()) || k == "magic" || k == "version";
        if !file.is_empty() || body.len() != self.parts.len() + 2 || !body.keys().all(known) {
            return Err(not());
        }
        Ok((body, signatures))
    }
}

/// Builds the package here and puts everything that a server needs into one signed file. Also gives the
/// statements that its own tables do not fit; the server tries all of them on its database.
pub(crate) fn pack(
    key: &Path,
    out: Option<PathBuf>,
    approver: Option<&Path>,
) -> Result<(PathBuf, Vec<Finding>), Vec<Finding>> {
    let error = |msg: String| vec![Finding::error(msg)];
    let rules = ruled(&[], approver)?;
    let rules =
        rules.ok_or_else(|| error("there is no Doomfile here, and only a package can be deployed".into()))?;
    let out = out.unwrap_or_else(|| PathBuf::from(format!("{}.{PACKAGE}", rules.name)));
    if !has_extension(&out, PACKAGE) {
        return Err(error(format!("the name of {} must end in .{PACKAGE}", out.shown())));
    }
    let key = keys::private(key).map_err(error)?;
    let package = package::load(&rules.entry, Some(&rules), Sources::Disk)?;
    let built = compile(&package, Some(&rules), Extent::Whole(None), None, std::slice::from_ref(&key))?;
    let artifact: Value = serde_json::from_str(&built.artifact).map_err(|_| error("no artifact".into()))?;
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let files: Texts = package.files.iter().map(|f| (name(&f.path), f.text.clone())).collect();
    if files.len() < package.files.len() {
        return Err(error("two modules have files of the same name; rename the entry".into()));
    }
    let body = json!({ "doomfile": rules.text, "files": files, "artifact": artifact });
    let text = PACKED.sealed(body, &key).ok_or_else(|| error("the package cannot be written down".into()))?;
    std::fs::write(&out, text).map_err(|e| error(format!("cannot write {}: {e}", out.shown())))?;
    Ok((out, built.unfit))
}

/// The Doomfile and the sources in a package, whoever signed it. Nothing of it may run.
pub(crate) fn contents(path: &Path) -> Res<(doomfile::Doomfile, Texts)> {
    let malformed = || Stop::Refused("J001", format!("{} is malformed", path.shown()));
    let (body, _) = PACKED.unchecked(path)?;
    let rules = doomfile::from(body["doomfile"].as_str().ok_or_else(malformed)?);
    let rules = rules.map_err(|p| Stop::Found(crate::in_doomfile(p)))?;
    Ok((rules, serde_json::from_value(body["files"].clone()).map_err(|_| malformed())?))
}

pub(crate) fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

/// A server that may deploy: its rules, its key, and who approved the rules.
pub(crate) struct Server {
    rules: Deployfile,
    controls: Value,
    trusted: Vec<PublicKey>,
    key: PublicKey,
    approved_by: Option<String>,
}

impl Server {
    /// The server whose Deployfile is here, or `None` if there is no Deployfile.
    pub fn here(approver: Option<&Path>) -> Res<Option<Server>> {
        let at = |p: doomfile::Problem| {
            Stop::Found(vec![Finding::new(Path::new(deployfile::NAME), p.line, "B001", &p.msg)])
        };
        let Some(rules) = deployfile::here().map_err(at)? else { return Ok(None) };
        let approved_by = Of::Server.check(Some(&|| rules.rules()), approver);
        let approved_by = approved_by.map_err(|why| Stop::Refused("J010", why))?;
        let unusable = |why: String| Stop::Refused("J003", why);
        let trusted =
            rules.trusted.iter().map(|k| keys::public(k)).collect::<Result<_, _>>().map_err(unusable)?;
        let key = keys::public(&rules.key).map_err(unusable)?;
        let controls = rules.rules().map_err(unusable)?;
        Ok(Some(Server { controls, trusted, key, approved_by, rules }))
    }

    /// Makes the final version of a package. `out` is where it goes, or `None` if this is only a test.
    pub fn deploy(&self, package: &Path, key: &Path, out: Option<&Path>) -> Res<Done> {
        let private = keys::private(key).map_err(wrong)?;
        if private.verifying_key().to_bytes() != self.key.bytes() {
            return stop("J003", "this private key does not belong to the server key in the Deployfile");
        }
        let (body, _) = PACKED.open(package, &self.trusted)?;
        let malformed = || Stop::Refused("J001", format!("{} is malformed", package.shown()));
        let given = &body["artifact"];
        let handed_over = canonical(given).ok_or_else(malformed)?;
        let trust = Trust { build_key: None, keys: &self.trusted, require_signature: true };
        judge(handed_over.as_bytes(), trust)?;

        // Its author sees the same messages as at home, for the rules of this version of doom.
        let source = body["doomfile"].as_str().ok_or_else(malformed)?;
        let rules = doomfile::from(source).map_err(|p| Stop::Found(crate::in_doomfile(p)))?;
        let files: Texts = serde_json::from_value(body["files"].clone()).map_err(|_| malformed())?;
        let sources =
            package::load(&rules.entry, Some(&rules), Sources::Given(&files)).map_err(Stop::Found)?;
        let Sealed { artifact, judged, statements, .. } =
            compile(&sources, Some(&rules), Extent::Whole(None), None, &[]).map_err(Stop::Found)?;
        if sources.files.len() != files.len() {
            return stop("J011", "the package holds a file that the program does not use");
        }

        let mut artifact: Value = serde_json::from_str(&artifact).map_err(|_| malformed())?;
        let compiler = |artifact: &Value| artifact["body"]["verdict"]["compiler"].clone();
        let identical = given["body"] == artifact["body"];
        if !identical && compiler(given) == compiler(&artifact) {
            return stop(
                "J011",
                "the program that was handed over is not what this version of doom makes of its source",
            );
        }
        if identical {
            // The same program, so the signature of its author still fits.
            artifact["signatures"] = given["signatures"].clone();
        }
        let files: Vec<&Path> = [package, key].into_iter().chain(out).collect();
        self.fits(judged.program(), &files)?;
        let found = self.rehearsed(&statements, judged.program(), &sources)?;
        if !found.is_empty() {
            return Err(Stop::Found(found));
        }

        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let digest = |f: &package::File| (f.path.to_string_lossy().replace('\\', "/"), json!(f.sha256));
        let record = json!({
            "package": { "name": rules.name, "version": rules.version },
            "sources": sources.files.iter().map(digest).collect::<Map<_, _>>(),
            "doomfile_sha256": sha256_hex(source.as_bytes()),
            "handed_over": { "compiler": compiler(given), "seal": given["seal"], "signatures": given["signatures"] },
            "built": { "compiler": compiler(&artifact), "seal": artifact["seal"] },
            "identical": identical,
            // A number of the Doomfile can be larger than a number in JSON may be.
            "fuel": rules.fuel.map(|n| n.to_string()),
            "workers": rules.workers,
            "rules_approved_by": self.approved_by,
            "server_key": self.key.id(),
            "time": u64::try_from(now).unwrap_or(u64::MAX),
        });
        let body = json!({ "artifact": artifact, "controls": self.controls, "record": record });
        if let Some(out) = out {
            let text = FINAL.sealed(body, &private).ok_or_else(malformed)?;
            std::fs::write(out, text).map_err(|e| wrong(format!("cannot write {}: {e}", out.shown())))?;
        }
        Ok(Done { name: rules.name, version: rules.version, identical })
    }

    /// Checks a deployed program before it starts. What it may do is what the server's rules say now, and
    /// they have to be the ones with which it was deployed.
    pub fn open(&self, path: &Path) -> Res<Deployed> {
        let (mut body, _) = FINAL.open(path, std::slice::from_ref(&self.key))?;
        if body["controls"] != self.controls {
            return stop(
                "J011",
                "the rules in the Deployfile have changed since this was deployed; deploy it again",
            );
        }
        let malformed = || Stop::Refused("J001", format!("{} is malformed", path.shown()));
        let record = body.remove("record").ok_or_else(malformed)?;
        let identical = record["identical"].as_bool().ok_or_else(malformed)?;
        let fuel = match &record["fuel"] {
            Value::Null => None,
            fuel => Some(fuel.as_str().and_then(|n| n.parse().ok()).ok_or_else(malformed)?),
        };
        let workers = record["workers"].as_u64().and_then(|n| u8::try_from(n).ok());
        let artifact = canonical(&body["artifact"]).ok_or_else(malformed)?;
        let keys: &[PublicKey] = if identical { &self.trusted } else { &[] };
        let judged =
            judge(artifact.as_bytes(), Trust { build_key: None, keys, require_signature: identical })?;
        self.fits(judged.program(), &[path])?;
        let fuel = self.rules.fuel.into_iter().chain(fuel).min();
        let workers = self.rules.workers.into_iter().chain(workers).min();
        Ok(Deployed { judged, record, fuel, workers })
    }

    /// Whether the program asks for no more than it may have, and has what it needs.
    fn fits(&self, program: &Program, also: &[&Path]) -> Res<()> {
        let ceiling = &self.rules.ceiling;
        if let Some(why) = ceiling.refuses(program).filter(|_| !self.rules.narrow) {
            return stop("J008", why);
        }
        let left: Vec<_> = program.modules.iter().map(|m| narrowed(&m.manifest, ceiling.grants())).collect();
        let params = |cap: Cap| left.iter().filter_map(move |m| m.get(&cap)).flatten();
        let mut names: BTreeSet<String> = params(Cap::Secrets).cloned().collect();
        names.extend(params(Cap::NetKey).filter_map(|p| Some(NetKey::parse(p).ok()?.secret)));
        if params(Cap::Mail).next().is_some() {
            names.extend([mail::USER, mail::PASSWORD].map(String::from));
        }
        let secrets = crate::secrets();
        // An empty secret would be equal to what a visitor leaves out.
        names.retain(|n| secrets.get(n).is_none_or(String::is_empty));
        if let Some(name) = names.first() {
            return stop(
                "J012",
                format!("the program needs the secret {name}; set DOOM_SECRET_{name} here first"),
            );
        }
        self.apart(&left, also)
    }

    /// Whether what protects the program is out of its reach: the rules, the keys, the log, the sessions, the
    /// database file and the program itself.
    fn apart(&self, grants: &[Manifest], also: &[&Path]) -> Res<()> {
        let r = &self.rules;
        let mut kept = vec![Path::new(deployfile::NAME), Path::new(Of::Server.name()), &r.log, &r.key];
        kept.extend(r.sessions.as_deref());
        kept.extend(r.operations.control.as_deref());
        // The engine keeps changes in files beside the database.
        let beside = r.database.iter().flat_map(|db| {
            ["-wal", "-shm", "-journal", "-server"].map(|end| PathBuf::from(format!("{}{end}", db.display())))
        });
        let beside: Vec<PathBuf> = beside.collect();
        kept.extend(beside.iter().map(PathBuf::as_path));
        kept.extend(r.database.as_deref().into_iter().chain(r.trusted.iter().map(PathBuf::as_path)));
        kept.extend(also);
        for (cap, root) in
            grants.iter().flatten().flat_map(|(cap, params)| params.iter().map(move |p| (cap, p)))
        {
            if !matches!(cap, Cap::FsRead | Cap::FsWrite) {
                continue;
            }
            let place = Place::find(root, std::slice::from_ref(root)).map(|p| p.path()).unwrap_or_default();
            let place = full_path(&r.root.join(place));
            if let Some(file) = kept.iter().find(|file| full_path(file).starts_with(&place)) {
                let (cap, file) = (cap.name(), file.shown());
                return stop(
                    "J012",
                    format!("{cap}({root:?}) reaches {file}, which the program must not touch"),
                );
            }
        }
        Ok(())
    }

    /// The migrations and statements of the program that the database here would refuse. The database is not
    /// changed: everything is tried on empty tables of the same form.
    fn rehearsed(
        &self,
        statements: &[Statement],
        program: &Program,
        sources: &package::Package,
    ) -> Res<Vec<Finding>> {
        let database = self.rules.database.as_deref();
        let refused = |why: String| Stop::Refused("J012", why);
        let there = database.filter(|p| p.exists());
        if let (Some(path), false) = (there, self.rules.numbered) {
            let copy = tables::BUDGET.tables().and_then(|t| t.copy(path).map(|()| t)).map_err(refused)?;
            if let Some(table) = copy.numbered().map_err(refused)?.first() {
                return stop("J012", format!("the table {table:?} in the database numbers its records"));
            }
        }
        // Without a file, a program has only the tables that it makes itself.
        let file = Some(database.unwrap_or(Path::new("")));
        let looked = tables::look(statements, &program.migrations, file, TRIAL).map_err(refused)?;
        let ran = there.map(doom_vm::migrated).transpose().map_err(refused)?.map_or(0, |ran| ran.len());
        let stopped = there.map(|path| tables::unfilled(statements, ran, Some(path))).unwrap_or_default();
        // What could not be tried does not go to a server.
        let untried = looked.remarks.into_iter().filter(|r| r.why.starts_with(tables::UNCHECKED));
        let wrong = looked.wrong.into_iter().chain(untried).map(|p| (p.statement, p.why)).chain(stopped);
        let shown = |(at, why): (usize, String)| {
            let s = statements.get(at)?;
            let module = sources.modules.get(s.module).map_or("", |m| &m.name);
            Some(Finding::on_server("J012", format!("in {module}.{}: {why}, in {:?}", s.function, s.sql)))
        };
        Ok(wrong.filter_map(shown).collect())
    }

    pub fn warnings(&self) -> Vec<String> {
        self.rules.warnings()
    }

    /// What the operator gives to one run of a deployed program.
    pub fn config(
        &self,
        deployed: &Deployed,
        inputs: HashMap<String, String>,
        operator: Operator,
    ) -> Result<doom_vm::Config, String> {
        let r = &self.rules;
        let usual = doom_vm::Site::default();
        let seconds = |n: Option<u32>, usual| n.map_or(usual, |n| std::time::Duration::from_secs(n.into()));
        let sessions = r.sessions.as_deref().filter(|_| deployed.judged.program().login.is_some());
        Ok(doom_vm::Config {
            inputs,
            secrets: crate::secrets(),
            root: r.root.clone(),
            db: r.database.clone(),
            fuel: deployed.fuel.unwrap_or(doom_code::limits::FUEL),
            audit: true,
            ceiling: Some(r.ceiling.grants().clone()),
            numbered: r.numbered,
            isolated: false,
            site: doom_vm::Site {
                listen: r.listen,
                hosts: r.hosts.clone(),
                idle: seconds(r.idle, usual.idle),
                total: seconds(r.total, usual.total),
                https: r.https,
                body: r.body.map_or(usual.body, |n| n as usize),
                rate: r.rate,
                workers: deployed.workers.map(usize::from),
            },
            mail_folder: None,
            mail_roots: None,
            sessions: sessions.map(crate::sessions::open).transpose()?,
            // What a program does for its visitors is in the log, and no more than that.
            trace: None,
            operator: operator.into(),
        })
    }

    /// Takes what the operator has for himself: an address, a file, and a line for the log at the very end.
    pub fn operator(&self, program: &Program, shown: bool) -> Result<(Operator, Option<File>), String> {
        let log = Mutex::new(self.log(shown)?);
        let write = move |line: &str| {
            let _ = log.lock().unwrap_or_else(PoisonError::into_inner).write_all(line.as_bytes());
        };
        self.rules.operations.clone().operator(program, write)
    }

    pub fn log(&self, shown: bool) -> Result<Log, String> {
        let path = &self.rules.log;
        let file = OpenOptions::new().append(true).create(true).open(path);
        let file = file.map_err(|e| format!("cannot write the log {}: {e}", path.shown()))?;
        Ok(Log { file, line: Vec::new(), shown, json: self.rules.operations.json })
    }
}

/// What came of one package.
pub(crate) struct Done {
    pub name: String,
    pub version: String,
    pub identical: bool,
}

/// A deployed program that passed all checks.
pub(crate) struct Deployed {
    pub judged: Judged,
    pub record: Value,
    fuel: Option<u64>,
    workers: Option<u8>,
}

/// The record of effects: every line goes to the file with its time, and is lost only with the program.
pub(crate) struct Log {
    file: File,
    line: Vec<u8>,
    /// Whether the operator sees the events as well.
    shown: bool,
    /// Whether the lines have their time already.
    json: bool,
}

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.line.extend_from_slice(bytes);
        while let Some(end) = self.line.iter().position(|b| *b == b'\n') {
            let rest = self.line.split_off(end + 1);
            let line = std::mem::replace(&mut self.line, rest);
            // In one piece, so that two programs with one log do not mix their lines.
            let event = if self.json {
                self.file.write_all(&line)?;
                // Inside of a text the quotes would have a backslash.
                let kind = br#""kind":"audit""#;
                line.windows(kind.len()).any(|part| part == kind)
            } else {
                let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
                self.file.write_all(&[format!("{time} ").as_bytes(), &line].concat())?;
                line.starts_with(b"audit ")
            };
            if self.shown || !event {
                let _ = io::stderr().write_all(&line);
            }
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Shows the record of a deployed program, and returns the program. Nothing here is verified.
pub(crate) fn inspect(path: &Path, out: &mut dyn Write) -> Res<Judged> {
    let (body, signatures) = FINAL.unchecked(path)?;
    let ids: BTreeSet<_> =
        signatures.as_array().into_iter().flatten().map(|s| s["key_id"].to_string()).collect();
    let show = || -> io::Result<()> {
        writeln!(out, "deployed, signatures by {} not checked", Vec::from_iter(ids).join(", "))?;
        for part in ["record", "controls"] {
            writeln!(out, "{part}")?;
            for (key, value) in body[part].as_object().into_iter().flatten() {
                let shown = |v: &Value| canonical(v).unwrap_or_default();
                writeln!(out, "  {}: {}", shown(&json!(key)), shown(value))?;
            }
        }
        Ok(())
    };
    let _ = show();
    let artifact = canonical(&body["artifact"]).unwrap_or_default();
    Ok(judge(artifact.as_bytes(), Trust::default())?)
}

/// The names and seals in the first line of the log, and what `doom judge` says.
pub(crate) fn summary(record: &Value) -> BTreeMap<&'static str, Value> {
    BTreeMap::from([
        ("package", record["package"]["name"].clone()),
        ("version", record["package"]["version"].clone()),
        ("seal", record["built"]["seal"].clone()),
        ("server_key", record["server_key"].clone()),
    ])
}
