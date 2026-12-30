//! Handing a program over to a server, and what the server makes of it (SPEC.md section 13.5).
//!
//! The server never runs what it was given. It builds the program again from its source, so that a known
//! flaw is refused here as well, and signs the result together with its own controls. The controls stand
//! beside the program and never inside it, and can only take something away.

use crate::approval::Of;
use crate::deployfile::Deployfile;
use crate::finding::Finding;
use crate::package::{self, Sources, Texts};
use crate::{compile, deployfile, doomfile, keys, ruled, signatures, Sealed};
use doom_code::ir::{self, Expr, Stmt};
use doom_code::origin::NetKey;
use doom_code::{canonical, narrowed, sha256_hex, Builtin, Cap, Const, Manifest, Place, Program};
use doom_judge::{judge, signed, Judged, PublicKey, Refusal, Signer, Trust};
use doom_vm::Tried;
use ed25519_dalek::SigningKey;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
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
        let not = || Stop::Refused("J001", format!("{} is not {}", path.display(), self.name));
        let bytes = crate::read_up_to(path, MAX_SIZE)
            .map_err(|e| Stop::Refused("J001", format!("cannot read {}: {e}", path.display())))?;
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
                format!("this version of doom does not know the version of {}", path.display()),
            );
        }
        let known = |k: &String| self.parts.contains(&k.as_str()) || k == "magic" || k == "version";
        if !file.is_empty() || body.len() != self.parts.len() + 2 || !body.keys().all(known) {
            return Err(not());
        }
        Ok((body, signatures))
    }
}

/// Builds the package here and puts everything that a server needs into one signed file.
pub(crate) fn pack(
    key: &Path,
    out: Option<PathBuf>,
    approver: Option<&Path>,
) -> Result<PathBuf, Vec<Finding>> {
    let error = |msg: String| vec![Finding::error(msg)];
    let rules = ruled(&[], approver)?;
    let rules =
        rules.ok_or_else(|| error("there is no Doomfile here, and only a package can be deployed".into()))?;
    let out = out.unwrap_or_else(|| PathBuf::from(format!("{}.{PACKAGE}", rules.name)));
    if !has_extension(&out, PACKAGE) {
        return Err(error(format!("the name of {} must end in .{PACKAGE}", out.display())));
    }
    let key = keys::private(key).map_err(error)?;
    let package = package::load(&rules.entry, Some(&rules), Sources::Disk)?;
    let built = compile(&package, Some(&rules), true, None, std::slice::from_ref(&key))?;
    let artifact: Value = serde_json::from_str(&built.artifact).map_err(|_| error("no artifact".into()))?;
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let files: Texts = package.files.iter().map(|f| (name(&f.path), f.text.clone())).collect();
    if files.len() < package.files.len() {
        return Err(error("two modules have files of the same name; rename the entry".into()));
    }
    let body = json!({ "doomfile": rules.text, "files": files, "artifact": artifact });
    let text = PACKED.sealed(body, &key).ok_or_else(|| error("the package cannot be written down".into()))?;
    std::fs::write(&out, text).map_err(|e| error(format!("cannot write {}: {e}", out.display())))?;
    Ok(out)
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
        let malformed = || Stop::Refused("J001", format!("{} is malformed", package.display()));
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
            compile(&sources, Some(&rules), true, None, &[]).map_err(Stop::Found)?;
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
        let found = self.rehearsed(&statements)?;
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
            "rules_approved_by": self.approved_by,
            "server_key": self.key.id(),
            "time": u64::try_from(now).unwrap_or(u64::MAX),
        });
        let body = json!({ "artifact": artifact, "controls": self.controls, "record": record });
        if let Some(out) = out {
            let text = FINAL.sealed(body, &private).ok_or_else(malformed)?;
            std::fs::write(out, text).map_err(|e| wrong(format!("cannot write {}: {e}", out.display())))?;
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
        let malformed = || Stop::Refused("J001", format!("{} is malformed", path.display()));
        let record = body.remove("record").ok_or_else(malformed)?;
        let identical = record["identical"].as_bool().ok_or_else(malformed)?;
        let fuel = match &record["fuel"] {
            Value::Null => None,
            fuel => Some(fuel.as_str().and_then(|n| n.parse().ok()).ok_or_else(malformed)?),
        };
        let artifact = canonical(&body["artifact"]).ok_or_else(malformed)?;
        let keys: &[PublicKey] = if identical { &self.trusted } else { &[] };
        let judged =
            judge(artifact.as_bytes(), Trust { build_key: None, keys, require_signature: identical })?;
        self.fits(judged.program(), &[path])?;
        Ok(Deployed { judged, record, fuel: self.rules.fuel.into_iter().chain(fuel).min() })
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

    /// Whether what protects the program is out of its reach: the rules, the keys, the log, the database
    /// file and the program itself.
    fn apart(&self, grants: &[Manifest], also: &[&Path]) -> Res<()> {
        let r = &self.rules;
        let mut kept = vec![Path::new(deployfile::NAME), Path::new(Of::Server.name()), &r.log, &r.key];
        kept.extend(r.database.as_deref().into_iter().chain(r.trusted.iter().map(PathBuf::as_path)));
        kept.extend(also);
        for (cap, root) in
            grants.iter().flatten().flat_map(|(cap, params)| params.iter().map(move |p| (cap, p)))
        {
            if !matches!(cap, Cap::FsRead | Cap::FsWrite) {
                continue;
            }
            let place = Place::find(root, std::slice::from_ref(root)).map(|p| p.path()).unwrap_or_default();
            let place = full(&r.root.join(place));
            if let Some(file) = kept.iter().find(|file| full(file).starts_with(&place)) {
                let (cap, file) = (cap.name(), file.display());
                return stop(
                    "J012",
                    format!("{cap}({root:?}) reaches {file}, which the program must not touch"),
                );
            }
        }
        Ok(())
    }

    /// The statements of the program that the database here would refuse.
    fn rehearsed(&self, statements: &[(String, Tried)]) -> Res<Vec<Finding>> {
        let all: Vec<Tried> = statements.iter().map(|(_, s)| s.clone()).collect();
        let database = self.rules.database.as_deref();
        let found = doom_vm::rehearse(database, &all).map_err(|why| Stop::Refused("J012", why))?;
        if let (Some(table), false) = (found.numbered.first(), self.rules.numbered) {
            return stop("J012", format!("the table {table:?} in the database numbers its records"));
        }
        let shown = |(at, why): &(usize, String)| {
            let (place, tried) = statements.get(*at)?;
            let msg = format!("in {place}: the database refuses {:?}: {why}", tried.sql);
            Some(Finding::on_server("J012", msg))
        };
        Ok(found.wrong.iter().filter_map(shown).collect())
    }

    /// What the operator gives to one run of a deployed program.
    pub fn config(&self, deployed: &Deployed, inputs: HashMap<String, String>) -> doom_vm::Config {
        let r = &self.rules;
        let usual = doom_vm::Site::default();
        let seconds = |n: Option<u32>, usual| n.map_or(usual, |n| std::time::Duration::from_secs(n.into()));
        doom_vm::Config {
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
            },
        }
    }

    pub fn log(&self, shown: bool) -> Result<Log, String> {
        let path = &self.rules.log;
        let file = OpenOptions::new().append(true).create(true).open(path);
        let file = file.map_err(|e| format!("cannot write the log {}: {e}", path.display()))?;
        Ok(Log { file, line: Vec::new(), shown })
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
}

/// The record of effects: every line goes to the file with its time, and is lost only with the program.
pub(crate) struct Log {
    file: File,
    line: Vec<u8>,
    /// Whether the operator sees the events as well.
    shown: bool,
}

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.line.extend_from_slice(bytes);
        while let Some(end) = self.line.iter().position(|b| *b == b'\n') {
            let rest = self.line.split_off(end + 1);
            let line = std::mem::replace(&mut self.line, rest);
            let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
            // In one piece, so that two programs with one log do not mix their lines.
            self.file.write_all(&[format!("{time} ").as_bytes(), &line].concat())?;
            if self.shown || !line.starts_with(b"audit ") {
                let _ = io::stderr().write_all(&line);
            }
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// A path without links or a relative part. What does not exist yet stands below something that does.
fn full(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
    let there = path.ancestors().find_map(|a| Some((a, a.canonicalize().ok()?)));
    match there {
        Some((above, found)) => path.strip_prefix(above).map_or(found.clone(), |rest| {
            if rest.as_os_str().is_empty() {
                found
            } else {
                found.join(rest)
            }
        }),
        None => path,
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

/// Every statement for the database in the source, with the function it stands in.
pub(crate) fn statements(package: &ir::Package) -> Vec<(String, Tried)> {
    let mut all = Vec::new();
    for f in &package.functions {
        let module = package.modules.get(f.module).map_or("", |m| m.name.as_str());
        let mut found = Vec::new();
        f.body.iter().for_each(|s| in_statement(s, &mut found));
        all.extend(found.into_iter().map(|t| (format!("{module}.{}", f.name), t)));
    }
    all
}

fn in_statement(s: &Stmt, out: &mut Vec<Tried>) {
    let (first, inner): (Option<&Expr>, Vec<&Stmt>) = match s {
        Stmt::Store(_, e) | Stmt::Expr(e) => (Some(e), Vec::new()),
        Stmt::Return(e) => (e.as_ref(), Vec::new()),
        Stmt::If(e, a, b) => (Some(e), a.iter().chain(b).collect()),
        Stmt::While(e, a) => (Some(e), a.iter().collect()),
    };
    first.into_iter().for_each(|e| in_expression(e, out));
    inner.into_iter().for_each(|s| in_statement(s, out));
}

fn in_expression(e: &Expr, out: &mut Vec<Tried>) {
    let parts: Vec<&Expr> = match e {
        Expr::Const(_) | Expr::Load(_) => Vec::new(),
        Expr::List(all) | Expr::Concat(all) | Expr::Call(_, all) => all.iter().collect(),
        Expr::Not(a) | Expr::Neg(a) => vec![a],
        Expr::And(a, b) | Expr::Or(a, b) | Expr::Arith(_, a, b) | Expr::Cmp(_, a, b) | Expr::Index(a, b) => {
            vec![a, b]
        }
        Expr::Let(all, last) => all.iter().map(|(_, e)| e).chain([&**last]).collect(),
        Expr::If(a, b, c) => vec![a, b, c],
        Expr::Builtin(b, all) => {
            if let (
                Builtin::DbQuery | Builtin::DbQueryTyped | Builtin::DbExec,
                Some(Expr::Const(Const::Str(sql))),
            ) = (b, all.first())
            {
                let fields = match all.get(2) {
                    Some(Expr::Const(Const::List(fields))) => Some(fields.len()),
                    _ => None,
                };
                out.push(Tried { sql: sql.clone(), fields });
            }
            all.iter().collect()
        }
    };
    parts.into_iter().for_each(|e| in_expression(e, out));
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
