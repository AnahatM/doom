//! `doom dev` (SPEC.md section 2.12): checks, tests and runs a program again after every change.
//!
//! A program with findings or a failing test never runs. The last good version keeps running until there is a
//! better one, so that a server stays up while somebody writes.

use crate::finding::Finding;
use crate::shown::Shown;
use crate::{attached, doomfile, package, say, tell, temporary, testing, UNJUDGED};
use clap::Parser;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::{Duration, SystemTime};
use testing::Tested;

/// How often the files are looked at. Asking the system to tell of changes would need code that this project does
/// not allow itself, and looking costs nothing that can be measured.
const PAUSE: Duration = Duration::from_millis(200);
const PREFIX: &str = "doom-dev";

type Seen = BTreeMap<PathBuf, (Option<SystemTime>, u64)>;

struct Dev {
    source: Option<PathBuf>,
    sign: Vec<PathBuf>,
    /// For `doom run`, as they were given.
    options: Vec<String>,
    /// The folders with sources of the last program that could be read.
    folders: BTreeSet<PathBuf>,
    artifact: PathBuf,
    program: Option<Child>,
    /// Whether the Doomfile asks for a signature and there is no key.
    unsigned: bool,
}

/// Runs until somebody ends it. `given` begins with a source file if there is one.
pub(crate) fn run(given: &[String]) -> u8 {
    let mut dev = match Dev::new(given) {
        Ok(dev) => dev,
        Err(why) => {
            say(why);
            return UNJUDGED;
        }
    };
    dev.find_folders();
    let mut seen = dev.look();
    dev.round();
    loop {
        std::thread::sleep(PAUSE);
        dev.ended();
        let now = dev.look();
        if now == seen {
            continue;
        }
        // The Doomfile can name other folders now. An editor may write in several steps.
        dev.find_folders();
        seen = settled(&dev, now, &seen);
        dev.round();
    }
}

/// What the files are when they no longer change.
fn settled(dev: &Dev, mut now: Seen, before: &Seen) -> Seen {
    loop {
        std::thread::sleep(PAUSE / 4);
        let next = dev.look();
        if next == now {
            break;
        }
        now = next;
    }
    let names = now.keys().chain(before.keys()).collect::<BTreeSet<_>>();
    let changed = names.into_iter().filter(|f| now.get(*f) != before.get(*f));
    let changed: Vec<String> = changed.map(|f| f.shown()).collect();
    if !changed.is_empty() {
        tell(format_args!("\nchanged: {}", changed.join(", ")));
    }
    now
}

impl Dev {
    fn new(given: &[String]) -> Result<Dev, String> {
        let source = given.first().filter(|s| !s.starts_with('-')).map(PathBuf::from);
        let (mut sign, mut options) = (Vec::new(), Vec::new());
        let mut rest = given.iter().skip(usize::from(source.is_some()));
        while let Some(option) = rest.next() {
            if option == "--sign" {
                sign.push(rest.next().ok_or("error: --sign needs a KEY.doomkey")?.into());
            } else {
                options.push(option.clone());
            }
        }
        // A wrong option is reported now, and not after each change.
        let whole = ["doom", "run", "program.doomed"].into_iter().map(String::from).chain(options.clone());
        crate::Cli::try_parse_from(whole).map_err(|e| e.to_string().trim_end().to_string())?;
        let name = temporary(PREFIX).map_err(|e| format!("error: {e}"))?;
        Ok(Dev {
            source,
            sign,
            options,
            folders: BTreeSet::new(),
            artifact: std::env::temp_dir().join(name).with_extension("doomed"),
            program: None,
            unsigned: false,
        })
    }

    fn entry(&self, rules: Option<&doomfile::Doomfile>) -> PathBuf {
        let named = self.source.clone().or(rules.map(|r| r.entry.clone()));
        named.unwrap_or_else(|| "main.doom".into())
    }

    /// Finds out where the sources are. While the Doomfile cannot be read, they are where they were.
    fn find_folders(&mut self) {
        let rules = doomfile::here();
        if rules.is_ok() || self.folders.is_empty() {
            let rules = rules.ok().flatten();
            self.folders = BTreeSet::from([folder(&self.entry(rules.as_ref()))]);
            self.folders.extend(rules.iter().flat_map(|r| r.dependencies.iter().map(|d| d.path.clone())));
        }
    }

    /// The sources, and the Doomfile with its approval, with the time and size of each.
    fn look(&self) -> Seen {
        let mut seen = Seen::new();
        for folder in &self.folders {
            for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = folder.join(file.file_name());
                let path = path.strip_prefix(".").map(Path::to_path_buf).unwrap_or(path);
                if let Some(meta) = file.metadata().ok().filter(|_| crate::is_source(&path)) {
                    seen.insert(path, (meta.modified().ok(), meta.len()));
                }
            }
        }
        for name in [doomfile::NAME, crate::approval::NAMES[0]] {
            if let Ok(meta) = std::fs::metadata(name) {
                seen.insert(name.into(), (meta.modified().ok(), meta.len()));
            }
        }
        seen
    }

    /// Checks, tests, and starts the program again if all is well.
    fn round(&mut self) {
        match self.ready() {
            Ok(told) => {
                self.stop();
                let started = self.start();
                match started {
                    Ok(true) => tell(format_args!("ok: {told}; started")),
                    Ok(false) => tell(format_args!("ok: {told}")),
                    Err(e) => say(format_args!("error: cannot start the program: {e}")),
                }
            }
            Err(problems) => {
                problems.iter().for_each(say);
                let n = problems.len();
                let s = if n == 1 { "" } else { "s" };
                let kept = if self.program.is_some() {
                    "the last good version keeps running"
                } else {
                    "nothing runs"
                };
                say(format_args!("{n} problem{s}; {kept}"));
            }
        }
    }

    /// Builds the program and runs its tests, and says how that went.
    fn ready(&mut self) -> Result<String, Vec<String>> {
        let (tests, runs) = self.built().map_err(|f| f.iter().map(Finding::to_string).collect::<Vec<_>>())?;
        let failed: Vec<String> =
            tests.iter().filter(|t| t.failed.is_some()).map(Tested::to_string).collect();
        if !failed.is_empty() {
            return Err(failed);
        }
        let told = match tests.iter().filter(|t| !t.contract).count() {
            0 => "nothing is wrong".to_string(),
            1 => "1 test passed".into(),
            n => format!("{n} tests passed"),
        };
        Ok(if runs {
            told
        } else {
            format!("{told}; the Doomfile asks for a signature, so give --sign KEY.doomkey to run it")
        })
    }

    /// Checks everything, runs the tests, and builds the program if they pass and it may run.
    fn built(&mut self) -> Result<(Vec<Tested>, bool), Vec<Finding>> {
        let rules = doomfile::here().map_err(crate::in_doomfile)?;
        let entry = self.entry(rules.as_ref());
        // The Doomfile can ask for a signature, which only a person can give.
        self.unsigned = self.sign.is_empty() && rules.as_ref().is_some_and(|r| r.require_signature);
        crate::check(self.source.as_deref(), None, None)?;
        let mut tests: Vec<PathBuf> =
            package::sources(&entry)?.into_iter().filter(|f| testing::is_test(f)).collect();
        if self.source.is_some() {
            // Other programs can stand in the same folder.
            let own = format!("{}_test.doom", entry.file_stem().unwrap_or_default().to_string_lossy());
            tests.retain(|f| f.file_name().is_some_and(|n| n.to_string_lossy() == own));
        }
        let tests = match tests.as_slice() {
            [] => Vec::new(),
            files => testing::run(files, rules.as_ref(), testing::plan(crate::property::RUNS, None)?, None)?,
        };
        if !self.unsigned && tests.iter().all(|t| t.failed.is_none()) {
            let out = Some(self.artifact.clone());
            crate::build(self.source.as_deref(), out, &self.sign, None, None, None)?;
        }
        Ok((tests, !self.unsigned))
    }

    /// Starts the program that was built, unless it lacks a signature.
    fn start(&mut self) -> std::io::Result<bool> {
        if self.unsigned {
            return Ok(false);
        }
        let mut command = attached::doom()?;
        command.arg("run").arg(&self.artifact).arg("--attached").args(&self.options);
        attached::alone(&mut command);
        self.program = Some(command.spawn()?);
        Ok(true)
    }

    fn stop(&mut self) {
        if let Some(mut program) = self.program.take() {
            let _ = program.kill();
            let _ = program.wait();
        }
    }

    /// Says so if the program is done.
    fn ended(&mut self) {
        if let Some(Ok(Some(status))) = self.program.as_mut().map(Child::try_wait) {
            self.program = None;
            match status.code() {
                Some(0) => tell("the program ended"),
                code => say(format_args!("the program stopped with exit code {}", code.unwrap_or(-1))),
            }
        }
    }
}

fn folder(file: &Path) -> PathBuf {
    match file.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.into(),
        _ => ".".into(),
    }
}

/// Removes an artifact that `doom dev` made for one run, and no other file.
pub(crate) fn remove(artifact: &Path) {
    let name = artifact.file_name().unwrap_or_default().to_string_lossy();
    if name.starts_with(PREFIX) && artifact.parent() == Some(&*std::env::temp_dir()) {
        let _ = std::fs::remove_file(artifact);
    }
}
