//! The `doom` command (SPEC.md section 2).
#![forbid(unsafe_code)]

mod api;
mod approval;
mod attached;
mod checking;
mod confined;
mod database;
mod dependencies;
mod deploy;
mod deployfile;
mod dev;
mod doomfile;
mod explain;
mod finding;
mod fmt;
mod guide;
mod icons;
mod inspect;
mod keys;
mod library;
mod lsp;
mod mailing;
mod mcp;
mod new;
mod operate;
mod package;
mod property;
mod prove;
mod repairs;
mod review;
mod sessions;
mod shown;
mod tables;
mod testing;

use approval::Of;
use clap::{Args, Parser, Subcommand};
use deploy::{Deployed, Done, Server, Stop};
use doom_check::{Note, Proof, Statement};
use doom_code::{
    body_of, canonical, hex, hides_something, limits, seal_signed, visible_lines, Cap, Manifest, Program,
    ED25519,
};
use doom_judge::{judge, Judged, PublicKey, Signer, Trust};
use doomfile::{Doomfile, Problem};
use ed25519_dalek::{Signer as _, SigningKey};
use finding::{document, Built, Finding, Hardened};
use package::{Package, Sources};
use serde_json::{json, Value};
use shown::Shown;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;
use testing::Tested;

const REFUSED: u8 = 1;
const UNJUDGED: u8 = 2;
const DOOMED: u8 = 3;

const CHECKS: [&str; 5] = [
    "static types",
    "label-flow (untrusted, secret)",
    "capability manifest",
    "definite assignment",
    "literal-only code templates",
];

#[derive(Parser)]
#[command(name = "doom", version, about = "Build, judge and run Doom programs")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Compile source to a sealed artifact
    Build {
        /// Source file whose `main` runs [default: the package described by the Doomfile here]
        source: Option<PathBuf>,
        /// Artifact to write [default: the source path with the extension .doomed, or
        /// <package name>.doomed]
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Sign the artifact with this private key; may be repeated
        #[arg(long, value_name = "KEY.doomkey")]
        sign: Vec<PathBuf>,
        /// Also write the manifest and the verdict to this file
        #[arg(long, value_name = "FILE.verdict.json")]
        verdict: Option<PathBuf>,
        /// Print the result as one JSON document, with advice for each finding
        #[arg(long)]
        json: bool,
        /// Refuse to build unless this public key approved the rules of the Doomfile
        #[arg(long, value_name = "KEY.doomkey.pub")]
        approver: Option<PathBuf>,
        /// Also check the statements of the program against the tables of this database
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
    },
    /// Find everything that is wrong with a program, and write nothing
    Check {
        /// Source file whose `main` runs, or a file with tests [default: the package described by the
        /// Doomfile here]
        source: Option<PathBuf>,
        /// Print the result as one JSON document, with advice for each finding
        #[arg(long)]
        json: bool,
        /// Repair what has one right answer, and check again. It never gives the program a permission
        #[arg(long)]
        fix: bool,
        /// With --fix: change nothing, and say what would be changed
        #[arg(long, requires = "fix")]
        dry_run: bool,
        /// Refuse unless this public key approved the rules of the Doomfile
        #[arg(long, value_name = "KEY.doomkey.pub")]
        approver: Option<PathBuf>,
        /// Also check the statements of the program against the tables of this database
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
    },
    /// Say which contracts and calculations are sure to hold, and which the machine has to check
    Prove {
        /// Source file whose `main` runs [default: the package described by the Doomfile here]
        source: Option<PathBuf>,
        /// Print the result as one JSON document
        #[arg(long)]
        json: bool,
        /// Exit with code 1 if anything is left for the machine to check
        #[arg(long)]
        fail_on_checked: bool,
    },
    /// Describe the routes of a program as OpenAPI 3.1, for programs that call it
    Api {
        /// Source file whose `main` runs [default: the package described by the Doomfile here]
        source: Option<PathBuf>,
        /// File to write [default: standard output]
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Show what a person has to look at before trusting a program, or what became wider since another version
    Review {
        /// Folder of a package, source file, artifact or .doompack [default: the package here]. With
        /// two, this is the old version
        first: Option<PathBuf>,
        /// The new version
        second: Option<PathBuf>,
        /// Print the result as one JSON document
        #[arg(long)]
        json: bool,
        /// Print Markdown, for a pull request
        #[arg(long, conflicts_with = "json")]
        markdown: bool,
    },
    /// Check, test and run a program again after every change, until you press Ctrl+C
    Dev {
        /// A source file [default: the package here], then --sign KEY.doomkey if the Doomfile asks for it, and
        /// every option of doom run, such as --db app.sqlite
        #[arg(value_name = "SOURCE | OPTION", trailing_var_arg = true, allow_hyphen_values = true)]
        given: Vec<String>,
    },
    /// Create a directory with a small package: a Doomfile, a program and its test
    New {
        /// Name of the directory and of the package
        name: String,
        #[command(flatten)]
        kind: Kinds,
    },
    /// Copy a module that somebody else wrote into this package, and pin its text in the Doomfile
    Add {
        /// Folder that holds the module, or a library that comes with doom: 'ui' for pages, 'ai' and 'chat' for AI models
        folder: PathBuf,
        /// Name of the module to import [default: the name of the folder]
        #[arg(long = "as", value_name = "NAME")]
        name: Option<String>,
        /// Allow all that the module asks for [default: nothing, until you write it into the Doomfile]
        #[arg(long)]
        grant: bool,
        /// Put it in the place of the one that is here
        #[arg(long)]
        replace: bool,
    },
    /// Give source files the usual layout, without changing what they mean
    Fmt {
        /// Files to change [default: every .doom file beside the entry of the package, or here]
        files: Vec<PathBuf>,
        /// Change nothing, and fail if a file has another layout
        #[arg(long)]
        check: bool,
        /// Print the result as one JSON document
        #[arg(long)]
        json: bool,
    },
    /// Run the tests in files named *_test.doom, with no effect outside of them
    Test {
        /// Files with tests [default: all beside the entry of the package, or here]
        files: Vec<PathBuf>,
        /// How often a test with parameters runs, each time with other values
        #[arg(long, value_name = "N", default_value_t = property::RUNS, value_parser = clap::value_parser!(u32).range(1..=1_000_000))]
        runs: u32,
        /// Make the same values as the run that showed this number [default: new values each time]
        #[arg(long, value_name = "N")]
        seed: Option<u32>,
        /// Run only this test, and show its calls, results, effects and conditions with their lines
        #[arg(long, value_name = "NAME")]
        trace: Option<String>,
        /// Print the result as one JSON document
        #[arg(long)]
        json: bool,
        /// Refuse to test unless this public key approved the rules of the Doomfile
        #[arg(long, value_name = "KEY.doomkey.pub")]
        approver: Option<PathBuf>,
    },
    /// Serve an editor: errors while you type, layout, names and explanations, over stdin and stdout
    Lsp {
        /// Accepted because many editors give it; there is no other way
        #[arg(long)]
        stdio: bool,
    },
    /// Serve a coding agent: check, fix, format, test, prove, review and the guides, over stdin and stdout
    Mcp {
        /// The folder whose files it may read and write [default: the current one]
        folder: Option<PathBuf>,
        /// Answer one call from standard input. The server starts itself like this
        #[arg(long, hide = true)]
        call: bool,
    },
    /// Say what an error code means and how to correct it
    Explain {
        /// A code such as B020 [default: a list of all codes]
        code: Option<String>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Read a guide of this version, without a network
    Guide {
        /// A topic such as language, or its beginning [default: a list of all topics]
        topic: Option<String>,
        /// The whole language on one page, for a coding agent
        #[arg(long, conflicts_with_all = ["topic", "search"])]
        short: bool,
        /// Show the sections of all guides that fit these words best
        #[arg(long, value_name = "WORDS", conflicts_with = "topic")]
        search: Option<String>,
    },
    /// Show the files of Doom with their icons in the file manager. What opens a file stays as it is
    Icons {
        /// Take away what this command added
        #[arg(long)]
        remove: bool,
    },
    /// Build the package here and put all that a server needs into one signed file
    Pack {
        /// Private key of the developer
        #[arg(long, value_name = "KEY.doomkey")]
        sign: PathBuf,
        /// File to write [default: <package name>.doompack]
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Refuse to pack unless this public key approved the rules of the Doomfile
        #[arg(long, value_name = "KEY.doomkey.pub")]
        approver: Option<PathBuf>,
    },
    /// Build a package again on the server, add the controls of the Deployfile here, and sign the result
    Deploy {
        /// Files made by doom pack; more than one only with --check
        #[arg(required = true)]
        packages: Vec<PathBuf>,
        /// Private key of this server
        #[arg(long, value_name = "KEY.doomkey")]
        key: PathBuf,
        /// File to write [default: <package name>.deployed]
        #[arg(short, long, conflicts_with = "check")]
        out: Option<PathBuf>,
        /// Write nothing, and say which packages could be deployed
        #[arg(long)]
        check: bool,
        /// Print the result as one JSON document, with advice for each finding
        #[arg(long)]
        json: bool,
        /// Refuse to deploy unless this public key approved the rules of the Deployfile
        #[arg(long, value_name = "KEY.doomkey.pub")]
        approver: Option<PathBuf>,
    },
    /// Sign the rules of the Doomfile or Deployfile here, so that changing them needs this key again
    Approve {
        /// Private key of the person who decides what may be done
        #[arg(long, value_name = "KEY.doomkey")]
        key: PathBuf,
    },
    /// Create a key pair to sign artifacts: <NAME>.doomkey and <NAME>.doomkey.pub
    Keygen { name: PathBuf },
    /// Verify a sealed artifact
    Judge {
        #[command(flatten)]
        file: Artifact,
        /// Refuse the artifact if it needs more than the [grants] in this file allow
        #[arg(long, value_name = "FILE")]
        policy: Option<PathBuf>,
    },
    /// Show an artifact's manifest, verdict and bytecode
    Inspect { artifact: PathBuf },
    /// Look at the migrations of a database, or copy it while a server uses it
    Db {
        #[command(subcommand)]
        command: database::Command,
    },
    /// Verify a sealed artifact, then run it
    Run {
        #[command(flatten)]
        file: Artifact,
        /// Give the program an input; may be repeated
        #[arg(long = "input", value_name = "NAME=VALUE", value_parser = name_value)]
        inputs: Vec<(String, String)>,
        /// Base directory for file capabilities [default: .]
        #[arg(long)]
        root: Option<PathBuf>,
        /// SQLite database file [default: a private database in memory]
        #[arg(long)]
        db: Option<PathBuf>,
        /// Instructions the program may execute; a Doomfile's limit cannot be raised [default: 2000000]
        #[arg(long)]
        fuel: Option<u64>,
        /// Print the audit log to stderr: afterwards, or after each request for a server
        #[arg(long)]
        audit: bool,
        /// Address at which a server listens [default: 127.0.0.1]
        #[arg(long, value_name = "ADDRESS")]
        listen: Option<IpAddr>,
        /// Name under which visitors reach a server, if it is not localhost; may be repeated
        #[arg(long = "host", value_name = "NAME[:PORT]", value_parser = host_name)]
        hosts: Vec<String>,
        /// Seconds without a request after which a server signs a person out; at most 1800
        #[arg(long, value_name = "SECONDS", value_parser = clap::value_parser!(u32).range(1..=1800))]
        session_idle: Option<u32>,
        /// Seconds after which a server signs a person out in any case; at most 28800
        #[arg(long, value_name = "SECONDS", value_parser = clap::value_parser!(u32).range(1..=28800))]
        session_total: Option<u32>,
        /// Requests that only read and that a server answers at the same time, at most 8; 1 answers all
        /// requests one after the other [default: the number of processors]
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(1..=8))]
        workers: Option<u8>,
        /// Keep the sessions of a server in this file, so that nobody is signed out by a restart
        /// [default: only in memory]
        #[arg(long, value_name = "FILE")]
        sessions: Option<PathBuf>,
        /// Show every call, result, effect and condition with its line on stderr, to find a mistake. Secrets
        /// are hidden
        #[arg(long)]
        trace: bool,
        /// Write the trace as one JSON object in each line
        #[arg(long)]
        trace_json: bool,
        /// Write the trace to this file instead of stderr
        #[arg(long, value_name = "FILE")]
        trace_file: Option<PathBuf>,
        #[command(flatten)]
        mailing: Box<mailing::Mailing>,
        #[command(flatten)]
        operations: Box<operate::Options>,
        /// End with standard input, and remove the artifact once it is read. For doom dev
        #[arg(long, hide = true)]
        attached: bool,
    },
    /// Say how a running server is doing: whether it is ready, its requests, its jobs
    Status {
        /// Its --private address, or its --control file
        #[arg(value_name = "[ADDRESS:]PORT | FILE")]
        server: String,
        /// Say only whether it can answer visitors, and fail if not
        #[arg(long)]
        ready: bool,
    },
    /// Stop a running server: it takes no new requests, finishes the others and ends
    Stop {
        /// Its --control file
        #[arg(value_name = "FILE")]
        control: PathBuf,
    },
}

/// What a new package is for.
#[derive(Args)]
#[group(multiple = false)]
struct Kinds {
    /// Pages with a form and a database
    #[arg(long)]
    web: bool,
    /// Pages for people with accounts, who see only their own records
    #[arg(long)]
    login: bool,
    /// JSON for other programs, which call with a token
    #[arg(long)]
    api: bool,
    /// A command that reads files and writes a report
    #[arg(long)]
    tool: bool,
}

impl Kinds {
    fn chosen(&self) -> new::Kind {
        let asked = [true, self.web, self.login, self.api, self.tool];
        let last = new::Kind::ALL.into_iter().zip(asked).rfind(|(_, asked)| *asked);
        last.map_or(new::Kind::Plain, |(kind, _)| kind)
    }
}

#[derive(Args)]
struct Artifact {
    artifact: PathBuf,
    /// Refuse the artifact unless it is signed by a trusted key, or with the key in DOOM_BUILD_KEY
    /// if no key is trusted
    #[arg(long)]
    require_signature: bool,
    /// Refuse the artifact unless this public key, or another one given, signed it
    #[arg(long, value_name = "KEY.doomkey.pub")]
    trust: Vec<PathBuf>,
    /// Refuse the artifact unless this public key approved the rules of the Doomfile here
    #[arg(long, value_name = "KEY.doomkey.pub")]
    approver: Option<PathBuf>,
}

fn name_value(s: &str) -> Result<(String, String), String> {
    let (name, value) = s.split_once('=').ok_or("expected NAME=VALUE")?;
    Ok((name.into(), value.into()))
}

fn host_name(s: &str) -> Result<String, String> {
    let (name, port) = s.split_once(':').map_or((s, None), |(name, port)| (name, Some(port)));
    let plain = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b));
    if plain && port.is_none_or(|p| doom_code::route::port(p).is_some()) {
        Ok(s.to_ascii_lowercase())
    } else {
        Err("expected a name such as www.example.com, or a name and a port".into())
    }
}

fn main() -> ExitCode {
    let command = Cli::parse().command;
    let (code, last_words) = match &command {
        Command::Build { .. } => (REFUSED, "build refused: internal fault; no artifact was produced"),
        Command::Keygen { .. }
        | Command::Explain { .. }
        | Command::Approve { .. }
        | Command::Pack { .. }
        | Command::Deploy { .. }
        | Command::Fmt { .. }
        | Command::Check { .. }
        | Command::Prove { .. }
        | Command::Api { .. }
        | Command::Review { .. }
        | Command::Dev { .. }
        | Command::New { .. }
        | Command::Add { .. }
        | Command::Lsp { .. }
        | Command::Mcp { .. }
        | Command::Guide { .. }
        | Command::Icons { .. }
        | Command::Db { .. }
        | Command::Status { .. }
        | Command::Stop { .. }
        | Command::Test { .. } => (REFUSED, "error: internal fault"),
        Command::Judge { .. } | Command::Inspect { .. } => {
            (UNJUDGED, "judgment failed[J001]: internal fault")
        }
        Command::Run { .. } => (DOOMED, "DOOMED[R099]: internal fault (execution stopped, fail-closed)"),
    };
    // A panic must fail closed with a documented code, and its message could hold program data.
    std::panic::set_hook(Box::new(|_| {}));
    // Bounded recursion needs more stack than some platforms give the main thread.
    let worker = std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(move || execute(command));
    let result = worker.ok().and_then(|w| w.join().ok());
    ExitCode::from(result.unwrap_or_else(|| {
        say(last_words);
        code
    }))
}

/// Writes a line to stderr. Unlike `eprintln!`, does not panic if stderr is closed.
/// Text for the operator. Much of it quotes a program, and nothing of that may control the terminal or hide.
fn say(line: impl std::fmt::Display) {
    let _ = writeln!(io::stderr(), "{}", visible_lines(&line.to_string()));
}

fn tell(line: impl std::fmt::Display) {
    let _ = writeln!(io::stdout(), "{}", visible_lines(&line.to_string()));
}

/// A document for a program, such as a coding agent. A model reads what stands in it, so nothing in it hides
/// either.
fn tell_document(document: Value) {
    tell(canonical(&seen(document)).unwrap_or_default());
}

/// The same document with escapes for all characters in its texts that nobody would see.
fn seen(mut document: Value) -> Value {
    match &mut document {
        Value::String(text) if hides_something(text) => *text = visible_lines(text),
        Value::Array(items) => items.iter_mut().for_each(|v| *v = seen(v.take())),
        Value::Object(entries) => entries.values_mut().for_each(|v| *v = seen(v.take())),
        _ => {}
    }
    document
}

fn execute(command: Command) -> u8 {
    match command {
        Command::Build { source, out, sign, verdict, json, approver, db } => {
            let done = build(source.as_deref(), out, &sign, verdict, approver.as_deref(), db.as_deref());
            let done = if json { checking::offered(done, source.as_deref()) } else { done };
            reported(done, json, "build refused: no artifact was produced")
        }
        Command::Check { source, json, fix: true, dry_run, approver, db } => {
            let given = checking::Given {
                source: source.as_deref(),
                approver: approver.as_deref(),
                database: db.as_deref(),
            };
            checking::fix(given, dry_run, json)
        }
        Command::Check { source, json, approver, db, .. } => {
            let given = checking::Given {
                source: source.as_deref(),
                approver: approver.as_deref(),
                database: db.as_deref(),
            };
            checking::check(given, json)
        }
        Command::Prove { source, json, fail_on_checked } => proved(source.as_deref(), json, fail_on_checked),
        Command::Api { source, out } => api::run(source.as_deref(), out.as_deref()),
        Command::Dev { given } => dev::run(&given),
        Command::Review { first, second, json, markdown } => {
            let form = match (json, markdown) {
                (true, _) => review::Form::Json,
                (_, true) => review::Form::Markdown,
                _ => review::Form::Text,
            };
            review::run(first.as_deref(), second.as_deref(), form)
        }
        Command::New { name, kind } => match new::create(&name, kind.chosen()) {
            Ok(files) => {
                files.iter().for_each(|f| tell(format_args!("created {name}/{f}")));
                tell(format_args!("\nNow run:\n    cd {name}\n    {}", kind.chosen().next(&name)));
                if kind.chosen() == new::Kind::Plain {
                    tell("\nThere are others to begin with: --web, --login, --api and --tool");
                }
                0
            }
            Err(e) => {
                say(format_args!("error: {e}"));
                REFUSED
            }
        },
        Command::Add { folder, name, grant, replace } => {
            match dependencies::add(&folder, name.as_deref(), grant, replace) {
                Ok(done) => added(&done),
                Err(e) => {
                    say(format_args!("error: {e}"));
                    REFUSED
                }
            }
        }
        Command::Db { command } => database::run(command),
        Command::Lsp { .. } => lsp::serve(),
        Command::Mcp { call: true, .. } => mcp::answer(),
        Command::Mcp { folder, .. } => mcp::serve(folder.as_deref()),
        Command::Guide { topic, short, search } => {
            guide::show(if short { Some("short") } else { topic.as_deref() }, search.as_deref())
        }
        Command::Icons { remove } => icons::run(remove),
        Command::Status { server, ready } => operate::status(&server, ready),
        Command::Stop { control } => operate::stop(&control),
        Command::Explain { code, json } => explained(code.as_deref(), json),
        Command::Fmt { files, check, json } => formatted(files, check, json),
        Command::Test { files, runs, seed, trace, json, approver } => {
            let watched = trace.as_deref().map(|name| testing::Watched { name, json });
            tested(files, runs, seed, watched, json, approver.as_deref())
        }
        Command::Pack { sign, out, approver } => match deploy::pack(&sign, out, approver.as_deref()) {
            Ok((out, unfit)) => {
                unfit.iter().for_each(|f| say(f.warning()));
                tell(format_args!("packed {}", out.shown()));
                0
            }
            Err(findings) => {
                findings.iter().for_each(say);
                say("nothing was packed");
                REFUSED
            }
        },
        Command::Deploy { packages, key, out, check, json, approver } => {
            deployed(&packages, &key, out, check, json, approver.as_deref())
        }
        Command::Approve { key } => match approved(&key) {
            Ok(()) => 0,
            Err(e) => {
                say(format_args!("error: {e}"));
                REFUSED
            }
        },
        Command::Keygen { name } => match keys::generate(&name) {
            Ok((private, public, id)) => {
                tell(format_args!("created {} (keep it secret)", private.shown()));
                tell(format_args!("created {}  key id {id}", public.shown()));
                0
            }
            Err(e) => {
                say(format_args!("error: {e}"));
                REFUSED
            }
        },
        Command::Judge { file, policy } if is_deployed(&file.artifact) => {
            match at_server(&file).and_then(|(server, d)| {
                server.warnings().iter().for_each(warn);
                match policy.and_then(|p| exceeds(&p, d.judged.program())) {
                    Some(why) => Err(unjudged("J008", &why)),
                    None => Ok(d),
                }
            }) {
                Ok(d) => {
                    let what = canonical(&json!(deploy::summary(&d.record))).unwrap_or_default();
                    tell(format_args!("ok: {} may start here; {what}", file.artifact.shown()));
                    0
                }
                Err(code) => code,
            }
        }
        Command::Judge { file, policy } => match rules(&file).and_then(|r| judged(&file, r.as_ref())) {
            Ok(j) => {
                if let Some(why) = policy.and_then(|p| exceeds(&p, j.program())) {
                    say(format_args!("judgment failed[J008]: {why}"));
                    return UNJUDGED;
                }
                tell(format_args!(
                    "ok: {} seal and bytecode judged sound; signature {}",
                    file.artifact.shown(),
                    signature(&j)
                ));
                0
            }
            Err(code) => code,
        },
        Command::Inspect { artifact } if is_deployed(&artifact) => {
            let out = &mut io::stdout().lock();
            match deploy::inspect(&artifact, out) {
                Ok(j) => {
                    let _ = inspect::show(&j, out);
                    0
                }
                Err(why) => stopped(why, "judgment failed"),
            }
        }
        Command::Inspect { artifact } => match load(&artifact, false, &[]) {
            Ok(j) => {
                let _ = inspect::show(&j, &mut io::stdout().lock());
                0
            }
            Err(code) => code,
        },
        Command::Run {
            file,
            inputs,
            root,
            db,
            fuel,
            audit,
            listen,
            hosts,
            session_idle,
            session_total,
            workers,
            sessions,
            trace,
            trace_json,
            trace_file,
            mailing,
            operations,
            attached,
        } => {
            if attached {
                let artifact = file.artifact.clone();
                attached::end_with_stdin(move || dev::remove(&artifact));
            }
            if is_deployed(&file.artifact) {
                let traced = trace || trace_json || trace_file.is_some();
                let given = root.is_some() || db.is_some() || fuel.is_some() || listen.is_some() || traced;
                let given = given || workers.is_some() || sessions.is_some();
                let given = given || mailing.given() || operations.given();
                if given || !hosts.is_empty() || session_idle.is_some() || session_total.is_some() {
                    say("refused: the Deployfile decides how a deployed program runs; only --input, --audit and --approver can be given");
                    return UNJUDGED;
                }
                return started(&file, inputs, audit);
            }
            let rules = match rules(&file) {
                Ok(rules) => rules,
                Err(code) => return code,
            };
            let j = match judged(&file, rules.as_ref()) {
                Ok(j) => j,
                Err(code) => return code,
            };
            if attached {
                dev::remove(&file.artifact);
            }
            let to: Option<Box<dyn Write + Send>> = match trace_file {
                Some(path) => match File::create_new(&path) {
                    Ok(file) => Some(Box::new(file)),
                    Err(e) => {
                        say(format_args!("error: cannot write the trace {}: {e}", path.shown()));
                        return REFUSED;
                    }
                },
                None => (trace || trace_json).then(|| Box::new(io::stderr()) as _),
            };
            let limit = rules.as_ref().and_then(|r| r.fuel);
            let most = rules.as_ref().and_then(|r| r.workers);
            let usual = doom_vm::Site::default();
            let sessions = match sessions.map(|path| kept_sessions(&path, j.program())).transpose() {
                Ok(sessions) => sessions,
                Err(why) => {
                    say(format_args!("refused: {why}"));
                    return UNJUDGED;
                }
            };
            let (mail_folder, mail_roots) = match mailing.read() {
                Ok(given) => given,
                Err(why) => {
                    say(format_args!("refused: {why}"));
                    return UNJUDGED;
                }
            };
            let write = |line: &str| drop(io::stderr().write_all(line.as_bytes()));
            let (operator, _control) = match operations.settings().operator(j.program(), write) {
                Ok(taken) => taken,
                Err(why) => {
                    say(format_args!("refused: {why}"));
                    return UNJUDGED;
                }
            };
            let config = doom_vm::Config {
                inputs: inputs.into_iter().collect(),
                secrets: secrets(),
                root: root.unwrap_or_else(|| ".".into()),
                db,
                // The command line can lower the limit of the Doomfile but not raise it.
                fuel: fuel.into_iter().chain(limit).min().unwrap_or(limits::FUEL),
                audit,
                ceiling: None,
                numbered: true,
                isolated: false,
                site: doom_vm::Site {
                    listen: listen.unwrap_or(usual.listen),
                    hosts,
                    idle: session_idle.map_or(usual.idle, |s| Duration::from_secs(s.into())),
                    total: session_total.map_or(usual.total, |s| Duration::from_secs(s.into())),
                    workers: workers.into_iter().chain(most).min().map(usize::from),
                    ..usual
                },
                mail_folder,
                mail_roots,
                sessions,
                trace: to.map(|to| doom_vm::Trace::new(to, trace_json)),
                operator: operator.into(),
            };
            match rules.and_then(|r| r.refuses(j.program())) {
                Some(why) => {
                    say(format_args!("DOOMED[R020]: {why} (not started, fail-closed)"));
                    if audit {
                        let event = json!({ "event": "doomed", "code": "R020", "reason": why });
                        say(format_args!("audit {}", canonical(&event).unwrap_or_default()));
                    }
                    DOOMED
                }
                None => run(&j, config),
            }
        }
    }
}

/// The file for the sessions of a program that has any.
fn kept_sessions(path: &Path, program: &Program) -> Result<doom_vm::SessionFile, String> {
    if program.login.is_none() {
        return Err("--sessions is for a server with a log-in, and this program has none".into());
    }
    sessions::open(path)
}

/// Shows what `doom build` or `doom check` found.
fn reported(done: Result<Built, Vec<Finding>>, as_json: bool, refusal: &str) -> u8 {
    if as_json {
        tell_document(document(&done));
        return if done.is_ok() { 0 } else { REFUSED };
    }
    match done {
        Ok(b) => {
            for h in b.hardened.iter().filter(|h| h.dependency.is_none()) {
                tell(format_args!("{}:{}: hardened: {}", h.file.shown(), h.line, h.msg));
            }
            for (name, count) in b.elsewhere() {
                tell(format_args!("dependency {name}: hardened in {count} places"));
            }
            b.unfit.iter().for_each(|f| say(f.warning()));
            for r in &b.remarks {
                say(format_args!("{}:{}: note: {}", r.file.shown(), r.line, r.msg));
            }
            let mut capabilities = b.capabilities.clone();
            if let Some((proved, checked)) = b.contracts {
                capabilities
                    .push_str(&format!("  contracts: {proved} proved, {checked} checked at run time"));
            }
            tell(match &b.artifact {
                Some((out, signed)) => {
                    format!("built {}  signed={signed}  capabilities: {capabilities}", out.shown())
                }
                None => format!("ok: nothing is wrong  capabilities: {capabilities}"),
            });
            0
        }
        Err(findings) => {
            findings.iter().for_each(say);
            say(refusal);
            REFUSED
        }
    }
}

fn added(done: &dependencies::Added) -> u8 {
    let d = &done.dependency;
    let name = &d.name;
    let modules: Vec<_> = d.modules.keys().map(String::as_str).collect();
    tell(format_args!("added {}  modules: {}", d.path.shown(), modules.join(", ")));
    tell(format_args!("it asks for: {}", capabilities(&done.needs)));
    tell(format_args!("it may use:  {}", capabilities(&d.grants)));
    if d.grants != done.needs {
        tell(format_args!(
            "If it should have more, write it under [dependencies.{name}.grants] in the Doomfile."
        ));
    }
    if done.approved {
        tell("The rules changed, so they have to be approved again: doom approve");
    }
    tell(format_args!("To use it, write: import {name}"));
    0
}

fn proved(source: Option<&Path>, as_json: bool, all: bool) -> u8 {
    let lines = ruled(source.map(PathBuf::from).as_slice(), None)
        .and_then(|rules| prove::run(&entry(source, rules.as_ref())?, rules.as_ref(), Sources::Disk));
    let failed = lines.as_ref().map_or(true, |lines| prove::fails(lines) || (all && prove::unproved(lines)));
    match &lines {
        _ if as_json => {
            let document =
                lines.as_ref().map_or_else(|f| finding::refusal(f), |l| prove::document(l, !failed));
            tell_document(document);
        }
        Ok(lines) => {
            lines.iter().filter(|l| l.listed()).for_each(tell);
            prove::elsewhere(lines).iter().for_each(|(name, count)| tell(count.line(name)));
            tell(prove::summary(lines));
        }
        Err(findings) => {
            findings.iter().for_each(say);
            say("nothing was proved");
        }
    }
    if failed {
        REFUSED
    } else {
        0
    }
}

fn formatted(files: Vec<PathBuf>, check: bool, as_json: bool) -> u8 {
    let files = if files.is_empty() {
        let entry = doomfile::here().map_err(in_doomfile);
        entry.and_then(|r| package::sources(r.as_ref().map_or(Path::new("main.doom"), |r| &r.entry)))
    } else {
        Ok(files)
    };
    let done = files.and_then(|files| fmt::format(&files, check));
    match done {
        _ if as_json => {
            let document = fmt::document(&done, check);
            let ok = document["ok"] == true;
            tell_document(document);
            if ok {
                0
            } else {
                REFUSED
            }
        }
        Ok(changed) => {
            let what = if check { "has another layout" } else { "formatted" };
            changed.iter().for_each(|f| tell(format_args!("{}: {what}", f.shown())));
            if check && !changed.is_empty() {
                REFUSED
            } else {
                0
            }
        }
        Err(findings) => {
            findings.iter().for_each(say);
            say("nothing was formatted");
            REFUSED
        }
    }
}

fn tested(
    files: Vec<PathBuf>,
    runs: u32,
    seed: Option<u32>,
    watched: Option<testing::Watched>,
    as_json: bool,
    approver: Option<&Path>,
) -> u8 {
    let run = || {
        let files = if files.is_empty() {
            testing::files(doomfile::here().map_err(in_doomfile)?.as_ref())?
        } else {
            files
        };
        let rules = ruled(&files, approver)?;
        testing::run(&files, rules.as_ref(), testing::plan(runs, seed)?, watched)
    };
    let done = run();
    let ok = done.as_ref().is_ok_and(|tests| tests.iter().all(|t| t.failed.is_none()));
    match done {
        _ if as_json => tell_document(testing::document(&done)),
        Ok(tests) => {
            tests.iter().flat_map(|t| &t.trace).for_each(tell);
            // One line for all contracts that were kept, and one for each that needs a look.
            let kept = |t: &&Tested| t.contract && t.failed.is_none() && t.runs() > 0;
            tests.iter().filter(|t| !kept(t)).for_each(tell);
            let (functions, runs) =
                tests.iter().filter(kept).fold((0, 0), |(n, runs), t| (n + 1, runs + u64::from(t.runs())));
            if functions > 0 {
                let s = if functions == 1 { "" } else { "s" };
                tell(format_args!("ok      contracts of {functions} function{s}  ({runs} runs)"));
            }
            let failed = tests.iter().filter(|t| t.failed.is_some()).count();
            let passed = tests.iter().filter(|t| !t.contract && t.failed.is_none()).count();
            tell(format_args!("{passed} passed, {failed} failed"));
        }
        Err(findings) => {
            findings.iter().for_each(say);
            say("no test was run");
        }
    }
    if ok {
        0
    } else {
        REFUSED
    }
}

fn explained(code: Option<&str>, as_json: bool) -> u8 {
    let entries: Vec<_> = match code {
        None => explain::ENTRIES.iter().collect(),
        Some(code) => match explain::find(code) {
            Some(entry) => vec![entry],
            None => {
                say(format_args!("error: there is no code {code:?}; doom explain lists them all"));
                return REFUSED;
            }
        },
    };
    if as_json {
        let all: Vec<Value> = entries.iter().map(|e| e.json()).collect();
        // One code gives one object, and no code gives a list.
        let shown = if code.is_some() { all.first().cloned() } else { Some(json!(all)) };
        tell(shown.and_then(|v| canonical(&v)).unwrap_or_default());
    } else if code.is_none() {
        entries.iter().for_each(|e| tell(format_args!("{}  {}", e.code, e.title)));
    } else {
        for e in entries {
            tell(format_args!("{}: {}\n\n{}\n\nWhat to do: {}", e.code, e.title, e.why, e.fix));
            for (title, src) in
                e.example.iter().flat_map(|(wrong, right)| [("Wrong", wrong), ("Right", right)])
            {
                tell(format_args!("\n{title}:\n"));
                src.lines().for_each(|l| tell(format_args!("    {l}").to_string().trim_end()));
            }
            if !e.cwe.is_empty() {
                let known: Vec<_> = e.cwe.iter().map(|n| format!("CWE-{n}")).collect();
                tell(format_args!("\nKnown as: {}", known.join(", ")));
            }
        }
    }
    0
}

fn is_deployed(path: &Path) -> bool {
    deploy::has_extension(path, deploy::DEPLOYED)
}

fn unjudged(code: &str, why: &str) -> u8 {
    say(format_args!("judgment failed[{code}]: {why}"));
    UNJUDGED
}

/// Says why nothing was deployed or started.
fn stopped(why: Stop, what: &str) -> u8 {
    match why {
        Stop::Found(findings) => {
            findings.iter().for_each(say);
            say(what);
            REFUSED
        }
        Stop::Refused(code, msg) => {
            say(format_args!("{what}[{code}]: {msg}"));
            UNJUDGED
        }
    }
}

fn deployed(
    packages: &[PathBuf],
    key: &Path,
    out: Option<PathBuf>,
    check: bool,
    as_json: bool,
    approver: Option<&Path>,
) -> u8 {
    const REFUSAL: &str = "deployment refused";
    let error = |msg: &str| Stop::Found(vec![Finding::error(msg)]);
    let one = |server: &Server, package: &Path| {
        let name = out.clone().unwrap_or_else(|| {
            // Beside the Deployfile, where it has to be started, and named like the package file.
            let stem = package.file_stem().unwrap_or_default();
            PathBuf::from(stem).with_extension(deploy::DEPLOYED)
        });
        if !is_deployed(&name) {
            return Err(error("the name of the deployed program must end in .deployed"));
        }
        server.deploy(package, key, (!check).then_some(&*name)).map(|done| (done, name))
    };
    let start = || {
        if packages.len() > 1 && !check {
            return Err(error("deploy one package after the other, or give --check"));
        }
        let server = Server::here(approver)?;
        let server =
            server.ok_or_else(|| error("there is no Deployfile here, which says what this server allows"))?;
        Ok(server)
    };
    let (results, warnings): (Vec<_>, _) = match start() {
        Ok(server) => (packages.iter().map(|p| (Some(p), one(&server, p))).collect(), server.warnings()),
        Err(why) => (vec![(None, Err(why))], Vec::new()),
    };
    let failed = results.iter().filter_map(|(_, r)| r.as_ref().err());
    let code =
        failed.map(|s| if matches!(s, Stop::Found(_)) { REFUSED } else { UNJUDGED }).max().unwrap_or(0);
    if as_json {
        let shown = |(package, result): &(Option<&PathBuf>, Result<(Done, PathBuf), Stop>)| -> Value {
            let mut shown = match result {
                Ok((done, name)) => {
                    let Done { name: package, version, identical } = done;
                    let (written, name) = (!check, name.to_string_lossy());
                    json!({ "ok": true, "name": package, "version": version, "identical": identical,
                            "deployed": written.then_some(name), "findings": [] })
                }
                Err(Stop::Found(found)) => finding::refusal(found),
                Err(Stop::Refused(code, msg)) => finding::refused(code, msg),
            };
            shown["package"] = json!(package.map(|p| p.shown()));
            shown
        };
        let all: Vec<Value> = results.iter().map(shown).collect();
        let mut document = json!({ "ok": code == 0, "packages": all });
        if !warnings.is_empty() {
            document["warnings"] = json!(warnings);
        }
        tell_document(document);
        return code;
    }
    warnings.iter().for_each(warn);
    for (package, result) in results {
        match result {
            Ok((done, name)) => {
                let how = if done.identical {
                    "the same program that was handed over"
                } else {
                    "built by another version of doom than the program that was handed over"
                };
                let did = if check { "could deploy" } else { "deployed" };
                let at = if check { String::new() } else { format!(" as {}", name.shown()) };
                tell(format_args!("{did} {} {}{at}: {how}", done.name, done.version));
            }
            Err(why) => {
                if let (Some(package), true) = (package, packages.len() > 1) {
                    say(format_args!("{}:", package.shown()));
                }
                stopped(why, REFUSAL);
            }
        }
    }
    code
}

fn warn(why: &String) {
    say(format_args!("warning: {why}"));
}

/// The server here, and a program that was deployed on it.
fn at_server(file: &Artifact) -> Result<(Server, Deployed), u8> {
    if file.require_signature || !file.trust.is_empty() {
        say("refused: the Deployfile names the key that a deployed program must be signed with");
        return Err(UNJUDGED);
    }
    let find = || {
        let server = Server::here(file.approver.as_deref())?.ok_or_else(|| {
            Stop::Refused("J011", "a deployed program runs only beside the Deployfile of its server".into())
        })?;
        let program = server.open(&file.artifact)?;
        Ok((server, program))
    };
    find().map_err(|why| stopped(why, "judgment failed").max(UNJUDGED))
}

fn started(file: &Artifact, inputs: Vec<(String, String)>, audit: bool) -> u8 {
    let (server, program) = match at_server(file) {
        Ok(found) => found,
        Err(code) => return code,
    };
    let taken = server.operator(program.judged.program(), audit);
    let config = taken.and_then(|(operator, control)| {
        Ok((server.config(&program, inputs.into_iter().collect(), operator)?, control))
    });
    let (config, _control) = match config {
        Ok(config) => config,
        Err(why) => return unjudged("J012", &why),
    };
    let mut event = json!(deploy::summary(&program.record));
    event["event"] = json!("deployment.started");
    // Without the record nothing may happen.
    let format = config.operator.log;
    let log = server.log(audit).and_then(|mut log| {
        log.write_all(format.happened(event).as_bytes()).map_err(|e| format!("cannot write the log: {e}"))?;
        Ok(log)
    });
    let mut log = match log {
        Ok(log) => log,
        Err(why) => return unjudged("J012", &why),
    };
    let outcome = doom_vm::run(&program.judged, config, &mut io::stdout(), &mut log);
    let mut kept = true;
    for event in &outcome.audit {
        kept &= log.write_all(format.audited(event).as_bytes()).is_ok();
    }
    end(format, &outcome);
    if !kept {
        say("DOOMED[R050]: the log could not be written (execution stopped, fail-closed)");
    }
    if outcome.doom.is_some() || !kept {
        DOOMED
    } else {
        0
    }
}

/// Signs the rules of the Doomfile or Deployfile here and shows them.
fn approved(key: &Path) -> Result<(), String> {
    let told = |name: &str, p: Problem| format!("{name}:{}: {}", p.line, p.msg);
    let (of, rules, lines) = match deployfile::here().map_err(|p| told(deployfile::NAME, p))? {
        Some(server) => (Of::Server, server.rules()?, server.described()?),
        None => {
            let rules = doomfile::here().map_err(|p| told(doomfile::NAME, p))?;
            let rules = rules.ok_or_else(|| format!("there is no {} here", doomfile::NAME))?;
            (Of::Package, rules.rules()?, rules.described())
        }
    };
    let id = of.approve(&rules, key)?;
    lines.iter().for_each(|line| tell(format_args!("  {line}")));
    tell(format_args!("approved by key {id}: wrote {}", of.name()));
    Ok(())
}

/// The rules of the Doomfile here for judging and running an artifact.
fn rules(file: &Artifact) -> Result<Option<Doomfile>, u8> {
    let fail = |code: &str, msg: String| {
        say(format_args!("judgment failed[{code}]: {msg}"));
        UNJUDGED
    };
    if let Some(why) = misplaced(&file.artifact) {
        return Err(fail("J003", why));
    }
    // A server runs what was deployed on it, and nothing that somebody put beside it.
    if !matches!(Path::new(deployfile::NAME).try_exists(), Ok(false))
        || doomfile::elsewhere(&file.artifact, deployfile::NAME).is_some()
    {
        let why = "a directory with a Deployfile runs only programs that were deployed there (.deployed)";
        return Err(fail("J011", why.into()));
    }
    let rules =
        doomfile::here().map_err(|p| fail("J003", format!("{}:{}: {}", doomfile::NAME, p.line, p.msg)))?;
    match approval::refuses(rules.as_ref(), file.approver.as_deref()) {
        Some(why) => Err(fail("J010", why)),
        None => Ok(rules),
    }
}

fn judged(file: &Artifact, rules: Option<&Doomfile>) -> Result<Judged, u8> {
    let trusted = trusted(&file.trust, rules.map_or(&[], |r| &r.keys)).map_err(|e| {
        say(format_args!("judgment failed[J003]: {e}"));
        UNJUDGED
    })?;
    load(&file.artifact, file.require_signature || rules.is_some_and(|r| r.require_signature), &trusted)
}

/// Why the policy of a pipeline refuses this program, if it does or cannot be applied.
fn exceeds(policy: &Path, program: &Program) -> Option<String> {
    let policy = match doomfile::policy(policy) {
        Ok(policy) => policy,
        Err(e) => return Some(e),
    };
    let known = |name: &str| program.modules.iter().any(|m| m.name == name);
    let stranger = policy.strangers(known).next().map(|p| p.msg);
    policy.refuses(program).or(stranger)
}

/// The keys to accept. The command line can narrow what the Doomfile trusts but not widen it.
fn trusted(asked: &[PathBuf], listed: &[PathBuf]) -> Result<Vec<PublicKey>, String> {
    let read = |paths: &[PathBuf]| paths.iter().map(|p| keys::public(p)).collect::<Result<Vec<_>, _>>();
    let (asked, listed) = (read(asked)?, read(listed)?);
    if asked.is_empty() {
        return Ok(listed);
    }
    match asked.iter().find(|a| !listed.is_empty() && !listed.contains(a)) {
        Some(stranger) => Err(format!("the Doomfile does not trust the key {}", stranger.id())),
        None => Ok(asked),
    }
}

fn signature(judged: &Judged) -> String {
    match judged.signer() {
        Some(Signer::BuildKey) => "verified with the build key".into(),
        Some(Signer::Key(id)) => format!("verified, by key {id}"),
        None => "not checked".into(),
    }
}

/// The build key, if one is set. A key that is not text is an error, not an absent key.
fn build_key() -> Result<Option<Vec<u8>>, &'static str> {
    match std::env::var_os("DOOM_BUILD_KEY") {
        None => Ok(None),
        Some(k) if k.is_empty() => Ok(None),
        Some(k) => match k.into_string() {
            Ok(k) => Ok(Some(k.into_bytes())),
            Err(_) => Err("DOOM_BUILD_KEY is not valid Unicode"),
        },
    }
}

fn secrets() -> HashMap<String, String> {
    std::env::vars_os()
        .filter_map(|(k, v)| {
            let name = k.to_str()?.strip_prefix("DOOM_SECRET_")?.to_string();
            Some((name, v.into_string().ok()?))
        })
        .collect()
}

/// At most `limit` bytes of a file, or `None` if it is longer.
fn read_up_to(path: &Path, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    File::open(confined::file(path)?)?.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    Ok((bytes.len() <= limit).then_some(bytes))
}

fn is_verdict(path: &Path) -> bool {
    path.to_string_lossy().to_ascii_lowercase().ends_with(".verdict.json")
}

fn is_source(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("doom"))
}

/// Why `file` cannot be used from here, if a Doomfile elsewhere has rules for it.
fn misplaced(file: &Path) -> Option<String> {
    let dir = doomfile::elsewhere(file, doomfile::NAME)?;
    Some(format!(
        "{} belongs to the package in {}; run doom there, so that its Doomfile applies",
        file.shown(),
        dir.shown()
    ))
}

fn in_doomfile(p: Problem) -> Vec<Finding> {
    vec![Finding::new(Path::new(doomfile::NAME), p.line, "B001", &p.msg)]
}

/// The rules of the Doomfile here for building these files.
fn ruled(files: &[PathBuf], approver: Option<&Path>) -> Result<Option<Doomfile>, Vec<Finding>> {
    let rules = doomfile::here().map_err(in_doomfile)?;
    if let Some(why) = files.iter().find_map(|f| misplaced(f)) {
        return Err(vec![Finding::error(why)]);
    }
    match approval::refuses(rules.as_ref(), approver) {
        Some(why) => Err(vec![Finding::new(Path::new(doomfile::NAME), 1, "B014", &why)]),
        None => Ok(rules),
    }
}

/// A name that nobody can guess, for a file or directory that is not there yet.
fn temporary(prefix: &str) -> io::Result<String> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(format!("{prefix}-{}", hex(&random)))
}

/// The file whose `main` runs.
fn entry(source: Option<&Path>, rules: Option<&Doomfile>) -> Result<PathBuf, Vec<Finding>> {
    match (source, rules) {
        (Some(s), _) => Ok(s.to_path_buf()),
        (None, Some(rules)) => Ok(rules.entry.clone()),
        (None, None) => {
            let why = match doomfile::elsewhere(Path::new(doomfile::NAME), doomfile::NAME) {
                Some(dir) => format!("the Doomfile of this package is in {}; run doom there", dir.shown()),
                None => "there is no Doomfile here; name the source file".into(),
            };
            Err(vec![Finding::error(why)])
        }
    }
}

/// Everything that `build` does before it writes a file.
fn check(
    source: Option<&Path>,
    approver: Option<&Path>,
    database: Option<&Path>,
) -> Result<Built, Vec<Finding>> {
    let rules = ruled(source.map(PathBuf::from).as_slice(), approver)?;
    // A module on its own says nothing about what it may do and who calls it.
    let source = source.filter(|s| !rules.as_ref().is_some_and(|rules| part_of(s, rules)));
    examined(&entry(source, rules.as_ref())?, rules.as_ref(), Sources::Disk, database)
}

/// Whether the file is a module of the package here, and no program of its own.
fn part_of(source: &Path, rules: &Doomfile) -> bool {
    let Ok(package) = package::load(&rules.entry, Some(rules), Sources::Disk) else { return false };
    let Ok(wanted) = source.canonicalize() else { return false };
    let same = |f: &package::File| f.path.canonicalize().is_ok_and(|path| path == wanted);
    let own = package.files.iter().zip(&package.modules).skip(1).find(|(f, _)| same(f));
    own.is_some_and(|(_, m)| !m.functions.iter().any(|f| f.name == "main"))
}

/// The same for sources from anywhere.
fn examined(
    entry: &Path,
    rules: Option<&Doomfile>,
    from: Sources,
    database: Option<&Path>,
) -> Result<Built, Vec<Finding>> {
    if testing::is_test(entry) {
        testing::check(entry, rules, from)?;
        return Ok(Built {
            artifact: None,
            capabilities: "none".into(),
            hardened: Vec::new(),
            contracts: None,
            unfit: Vec::new(),
            remarks: Vec::new(),
        });
    }
    let package = package::load(entry, rules, from)?;
    let sealed = compile(&package, rules, Extent::Whole(database), None, &[])?.fit()?;
    Ok(Built::new(&package, &sealed, None, rules))
}

impl Built {
    fn new(
        package: &Package,
        sealed: &Sealed,
        artifact: Option<(PathBuf, String)>,
        rules: Option<&Doomfile>,
    ) -> Built {
        let capabilities = match sealed.judged.program().modules.as_slice() {
            [only] => capabilities(&only.manifest),
            all => {
                let each = all.iter().map(|m| format!("{}: {}", m.name, capabilities(&m.manifest)));
                each.collect::<Vec<_>>().join("; ")
            }
        };
        let file =
            |module: usize| package.files.get(module).or(package.files.first()).map(|f| f.path.clone());
        let holder = |module: usize| {
            let name = &package.modules.get(module)?.name;
            Some(rules?.dependencies.holder(name)?.name.clone())
        };
        let shown = |n: &Note| Hardened {
            dependency: holder(n.module),
            file: file(n.module).unwrap_or_default(),
            line: n.line,
            msg: n.msg.clone(),
        };
        Built {
            hardened: sealed.notes.iter().map(shown).collect(),
            unfit: sealed.unfit.clone(),
            remarks: sealed.remarks.iter().map(shown).collect(),
            artifact,
            capabilities,
            contracts: prove::tally(&sealed.contracts),
        }
    }
}

fn build(
    source: Option<&Path>,
    out: Option<PathBuf>,
    sign: &[PathBuf],
    verdict_file: Option<PathBuf>,
    approver: Option<&Path>,
    database: Option<&Path>,
) -> Result<Built, Vec<Finding>> {
    let error = |msg: String| vec![Finding::error(msg)];
    let rules = ruled(source.map(PathBuf::from).as_slice(), approver)?;
    let entry = entry(source, rules.as_ref())?;
    let out = out.unwrap_or_else(|| match (source, &rules) {
        (None, Some(rules)) => PathBuf::from(format!("{}.doomed", rules.name)),
        _ => entry.with_extension("doomed"),
    });
    if is_source(&out)
        || out == entry
        || keys::is_key(&out)
        || is_verdict(&out)
        || out.file_name().is_some_and(|n| {
            [doomfile::NAME, deployfile::NAME]
                .iter()
                .chain(&approval::NAMES)
                .any(|f| n.eq_ignore_ascii_case(f))
        })
        || is_deployed(&out)
        || deploy::has_extension(&out, deploy::PACKAGE)
    {
        return Err(error(
            "the artifact cannot replace a source file, a key, a verdict, a Doomfile or something for a server".into(),
        ));
    }
    if let Some(v) = verdict_file.as_deref().filter(|v| !is_verdict(v)) {
        return Err(error(format!("the name of {} must end in .verdict.json", v.shown())));
    }
    let build_key = build_key().map_err(|e| error(e.into()))?;
    let signers = sign.iter().map(|p| keys::private(p).map_err(error));
    let signers = signers.collect::<Result<Vec<_>, _>>()?;
    let different: HashSet<_> = signers.iter().map(|k| k.verifying_key().to_bytes()).collect();
    if different.len() < signers.len() {
        return Err(error("the same key is given twice".into()));
    }

    let package = package::load(&entry, rules.as_ref(), Sources::Disk)?;
    let sealed = compile(&package, rules.as_ref(), Extent::Whole(database), build_key.as_deref(), &signers)?;
    let Sealed { artifact, judged, .. } = &sealed;
    let program = judged.program();
    let cannot_write = |path: &Path, e: io::Error| error(format!("cannot write {}: {e}", path.shown()));
    // The verdict goes first, so that a build that fails here leaves no artifact.
    if let Some(path) = &verdict_file {
        let text = standalone(artifact, program).ok_or_else(|| error("no verdict".into()))?;
        std::fs::write(path, text).map_err(|e| cannot_write(path, e))?;
    }
    if let Err(e) = std::fs::write(&out, artifact) {
        verdict_file.iter().for_each(|path| drop(std::fs::remove_file(path)));
        return Err(cannot_write(&out, e));
    }

    let signed = match judged.signer() {
        None => "no".into(),
        Some(Signer::BuildKey) => "yes".into(),
        Some(Signer::Key(_)) => signers
            .iter()
            .map(|k| doom_code::key_id(k.verifying_key().as_bytes()))
            .collect::<Vec<_>>()
            .join(","),
    };
    Ok(Built::new(&package, &sealed, Some((out, signed)), rules.as_ref()))
}

/// An artifact that passed the judge.
struct Sealed {
    artifact: String,
    judged: Judged,
    notes: Vec<Note>,
    /// What the program says to the database.
    statements: Vec<Statement>,
    /// Statements that do not fit the tables. `doom check` refuses them. A build only warns, because the machine
    /// refuses them as well, and the database of a server can have other tables.
    unfit: Vec<Finding>,
    /// What could go wrong with the others.
    remarks: Vec<Note>,
    /// Each contract, and whether it is proved.
    contracts: Vec<Proof>,
}

fn found(package: &Package, module: usize, line: u32, code: &str, msg: &str) -> Finding {
    let file = package.files.get(module).or(package.files.first());
    Finding::new(file.map_or(Path::new(""), |f| &f.path), line, code, msg)
}

/// Everything that is wrong with a package, or what the code generator needs.
fn checked(
    package: &Package,
    rules: Option<&Doomfile>,
    whole: bool,
) -> Result<doom_check::Checked, Vec<Finding>> {
    let at = |module, line, code: &str, msg: &str| found(package, module, line, code, msg);
    let mut refused = rules.map(|r| beyond(r, package, whole, at)).unwrap_or_default();
    match doom_check::check(&package.modules) {
        Ok(checked) if refused.is_empty() => Ok(checked),
        Ok(_) => Err(refused),
        Err(found) => {
            refused.extend(found.iter().map(|f| at(f.module, f.line, f.code, &f.msg)));
            Err(refused)
        }
    }
}

/// How much of a program there is.
#[derive(Clone, Copy)]
enum Extent<'a> {
    /// All modules of the Doomfile, and the database that has more tables than the program makes, if any.
    Whole(Option<&'a Path>),
    /// One file, whatever the Doomfile says about others.
    Alone,
    /// What a test needs.
    Part,
}

/// Tries the statements of a program. Says what is certain to go wrong, and what only could.
fn tried(
    package: &Package,
    checked: &doom_check::Checked,
    database: Option<&Path>,
) -> Result<(Vec<Finding>, Vec<Note>), Vec<Finding>> {
    if let Some(missing) = database.filter(|p| !p.is_file()) {
        return Err(vec![Finding::error(format!("there is no database {}", missing.shown()))]);
    }
    let statements = &checked.statements;
    let looked = tables::look(statements, &checked.package.migrations, database, tables::BUDGET);
    let tables::Looked { wrong, mut remarks } = looked.map_err(|e| vec![Finding::error(e)])?;
    let module = |at: usize| statements.get(at).map_or(0, |s| s.module);
    let shown = |p: &tables::Problem| found(package, module(p.statement), p.line, "B046", &p.why);
    let unfit = wrong.iter().map(shown).collect();
    for (statement, why) in tables::unfilled(statements, 0, None) {
        remarks.push(tables::Problem {
            statement,
            line: statements.get(statement).map_or(1, |s| s.line()),
            why,
        });
    }
    let note = |p: tables::Problem| Note { module: module(p.statement), line: p.line, msg: p.why };
    Ok((unfit, remarks.into_iter().map(note).collect()))
}

/// Checks, compiles, seals and judges a package.
fn compile(
    package: &Package,
    rules: Option<&Doomfile>,
    extent: Extent,
    build_key: Option<&[u8]>,
    signers: &[SigningKey],
) -> Result<Sealed, Vec<Finding>> {
    let checked = checked(package, rules, matches!(extent, Extent::Whole(_)))?;
    let (unfit, remarks) = match extent {
        Extent::Whole(database) => tried(package, &checked, database)?,
        Extent::Alone => tried(package, &checked, None)?,
        Extent::Part => (Vec::new(), Vec::new()),
    };
    let at = |module, line, code: &str, msg: &str| found(package, module, line, code, msg);
    let mut program = doom_code::generate(&checked.package).map_err(|e| vec![at(0, 1, "B003", &e)])?;
    program.lines.files = package.shown_files(&program);
    if let (Some(toolbox), Some(rules)) = (&mut program.toolbox, rules) {
        if doom_code::tool::server(&rules.name) {
            toolbox.server.clone_from(&rules.name);
        }
    }
    let body = body_of(&program, verdict(package, &checked, rules));
    let artifact = seal_signed(body, build_key, |text| signatures(signers, text))
        .ok_or_else(|| vec![at(0, 1, "B001", "program cannot be sealed")])?;
    // The compiler's own output must pass the judge. What fails here is over a limit of the machine.
    let public: Vec<_> =
        signers.iter().filter_map(|k| PublicKey::new(k.verifying_key().as_bytes())).collect();
    let trust =
        Trust { build_key, keys: &public, require_signature: build_key.is_some() || !signers.is_empty() };
    let judged = judge(artifact.as_bytes(), trust).map_err(|r| {
        vec![at(0, 1, "B001", &format!("program exceeds a machine limit ({}: {})", r.code, r.msg))]
    })?;
    let doom_check::Checked { notes, contracts, statements, .. } = checked;
    Ok(Sealed { artifact, judged, statements, unfit, remarks, notes, contracts })
}

impl Sealed {
    /// The program, unless one of its statements is certain to stop it.
    fn fit(self) -> Result<Sealed, Vec<Finding>> {
        if self.unfit.is_empty() {
            Ok(self)
        } else {
            Err(self.unfit)
        }
    }
}

/// The `signatures` of an artifact with this canonical body.
fn signatures(signers: &[SigningKey], text: &str) -> Vec<Value> {
    let entry = |key: &SigningKey| {
        let id = doom_code::key_id(key.verifying_key().as_bytes());
        json!({ "alg": ED25519, "key_id": id, "sig": hex(&key.sign(text.as_bytes()).to_bytes()) })
    };
    signers.iter().map(entry).collect()
}

/// The text of a `*.verdict.json` file: what a pipeline can decide on without reading bytecode.
fn standalone(artifact: &str, program: &Program) -> Option<String> {
    let artifact: Value = serde_json::from_str(artifact).ok()?;
    // What the program may do as a whole, whatever number of modules it has.
    let mut manifest: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (cap, params) in program.modules.iter().flat_map(|m| &m.manifest) {
        manifest.entry(cap.name()).or_default().extend(params.iter().map(String::as_str));
    }
    let mut out = json!({
        "seal": artifact["seal"],
        "module": artifact["body"]["module"],
        "manifest": manifest,
        "verdict": artifact["body"]["verdict"],
        "signatures": artifact.get("signatures").unwrap_or(&json!([])),
    });
    if let Some(modules) = artifact["body"]["modules"].as_object().filter(|m| m.len() > 1) {
        out["modules"] = modules.iter().map(|(name, m)| (name.clone(), m["manifest"].clone())).collect();
    }
    for key in ["routes", "login", "jobs", "migrations", "tools"] {
        if let Some(found) = artifact["body"].get(key) {
            out[key] = found.clone();
        }
    }
    canonical(&out).map(|text| text + "\n")
}

/// Every `needs` entry the Doomfile does not allow, and ceilings that apply to nothing.
fn beyond(
    rules: &Doomfile,
    package: &Package,
    whole: bool,
    at: impl Fn(usize, u32, &str, &str) -> Finding,
) -> Vec<Finding> {
    let known = |name: &str| package.modules.iter().any(|m| m.name == name);
    let mut out: Vec<Finding> = rules
        .strangers(known)
        .filter(|_| whole)
        .map(|p| Finding::new(Path::new(doomfile::NAME), p.line, "B001", &p.msg))
        .collect();
    for (i, m) in package.modules.iter().enumerate() {
        for need in &m.needs {
            // An unknown capability is reported by the checker.
            let refusals = Cap::from_name(&need.cap).map(|cap| rules.refusals(&m.name, cap, &need.params));
            out.extend(refusals.into_iter().flatten().map(|(code, why)| at(i, need.line, code, &why)));
        }
    }
    out
}

fn verdict(package: &Package, checked: &doom_check::Checked, rules: Option<&Doomfile>) -> Value {
    let name = |f: &package::File| f.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let several = package.modules.len() > 1;
    let module = |i: usize| package.modules.get(i).map(|m| m.name.as_str());
    let listed = |notes: &[Note], what: &str| -> Vec<Value> {
        let entry = |n: &Note| {
            let mut entry = json!({ "line": n.line, what: n.msg });
            if several {
                entry["module"] = json!(module(n.module));
            }
            entry
        };
        notes.iter().map(entry).collect()
    };
    let mut verdict = json!({
        "compiler": concat!("doom/", env!("CARGO_PKG_VERSION")),
        "source": package.files.first().map(name),
        "source_sha256": package.files.first().map(|f| &f.sha256),
        "checks": CHECKS,
        "hardening": listed(&checked.notes, "note"),
    });
    // Where the author, and not the compiler, says that text from outside is fit for use.
    if !checked.accepted.is_empty() {
        verdict["accepted"] = listed(&checked.accepted, "pattern").into();
    }
    if let Some(contracts) = prove::verdict(package, &checked.contracts) {
        verdict["contracts"] = contracts;
    }
    if several {
        let source = |(i, f): (usize, &package::File)| json!({ "module": module(i), "source": name(f), "source_sha256": f.sha256 });
        verdict["sources"] = package.files.iter().enumerate().map(source).collect();
    }
    if let Some(rules) = rules {
        verdict["package"] = json!({ "name": rules.name, "version": rules.version });
        // Which of the modules somebody else wrote.
        let held =
            |m: &doom_syntax::Module| Some((m.name.clone(), json!(rules.dependencies.holder(&m.name)?.name)));
        let held: serde_json::Map<_, _> = package.modules.iter().filter_map(held).collect();
        if !held.is_empty() {
            verdict["package"]["dependencies"] = held.into();
        }
    }
    verdict
}

fn capabilities(manifest: &Manifest) -> String {
    if manifest.is_empty() {
        return "none".into();
    }
    let one = |(cap, params): (&doom_code::Cap, &Vec<String>)| match params.as_slice() {
        [] => cap.name().to_string(),
        p => format!("{}({})", cap.name(), p.iter().map(|p| format!("{p:?}")).collect::<Vec<_>>().join(", ")),
    };
    manifest.iter().map(one).collect::<Vec<_>>().join(", ")
}

fn load(path: &Path, require_signature: bool, keys: &[PublicKey]) -> Result<Judged, u8> {
    let fail = |code: &str, msg: &str| {
        say(format_args!("judgment failed[{code}]: {msg}"));
        UNJUDGED
    };
    if is_source(path) {
        say("refused: source is never executed directly; build it first and use the .doomed artifact");
        return Err(UNJUDGED);
    }
    let key = build_key().map_err(|e| fail("J003", e))?;
    let bytes = read_up_to(path, doom_judge::MAX_ARTIFACT)
        .map_err(|e| fail("J001", &format!("cannot read {}: {e}", path.shown())))?
        .ok_or_else(|| fail("J001", "artifact is too large"))?;
    let trust = Trust { build_key: key.as_deref(), keys, require_signature };
    judge(&bytes, trust).map_err(|r| fail(r.code, &r.msg))
}

/// Says why a program was stopped.
fn end(format: doom_vm::LogFormat, outcome: &doom_vm::Outcome) {
    let _ = io::stderr().write_all(format.ended(outcome).as_bytes());
}

fn run(judged: &Judged, config: doom_vm::Config) -> u8 {
    let format = config.operator.log;
    let outcome = doom_vm::run(judged, config, &mut io::stdout(), &mut io::stderr());
    end(format, &outcome);
    for event in &outcome.audit {
        let _ = io::stderr().write_all(format.audited(event).as_bytes());
    }
    if outcome.doom.is_some() {
        DOOMED
    } else {
        0
    }
}
