//! What a person sets and asks who runs a server for others (SPEC.md section 13.6): the options, the file that
//! lets only this person stop the server, `doom status` and `doom stop`.

use crate::keys::{create_private, is_private};
use crate::shown::Shown;
use crate::{say, tell, REFUSED};
use clap::{Args, ValueEnum};
use doom_code::{hex, Program};
use doom_vm::{CutOff, LogFormat, Operator, Private, Proxies};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The exit code of a server whose stop took too long, so that somebody got no answer.
pub(crate) const CUT_OFF: u8 = 5;
/// The longest time that a stop may wait.
pub(crate) const STOP: u32 = 3_600;
/// The longest answer that is read. The numbers of the largest program are shorter.
const ANSWER: u64 = 4 * 1024 * 1024;
const TIME: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    /// Lines for people
    Text,
    /// One JSON object on each line
    Json,
}

/// The options of `doom run` for a server that others depend on.
#[derive(Args, Default)]
pub(crate) struct Options {
    /// Tell the operator at this second address whether the server is well, and its numbers; a port alone is one
    /// that only this computer reaches [default: nowhere]
    #[arg(long, value_name = "[ADDRESS:]PORT", value_parser = private)]
    private: Option<SocketAddr>,
    /// Write a file here with which doom stop can end the server
    #[arg(long, value_name = "FILE", requires = "private")]
    control: Option<PathBuf>,
    /// Seconds that doom stop waits for requests that still run; at most 3600 [default: 30]
    #[arg(long, value_name = "SECONDS", requires = "control", value_parser = clap::value_parser!(u32).range(1..=i64::from(STOP)))]
    stop_within: Option<u32>,
    /// Write a line for each request and job that takes this many milliseconds or more
    #[arg(long, value_name = "MILLISECONDS", value_parser = clap::value_parser!(u32).range(1..))]
    slow: Option<u32>,
    /// What the lines of the log look like. In JSON each request has a name, which a visitor sees on an error page
    /// [default: text]
    #[arg(long, value_name = "FORMAT")]
    log_format: Option<Format>,
}

/// The same from the command line or from a Deployfile.
#[derive(Debug, Clone, Default)]
pub(crate) struct Settings {
    pub private: Option<SocketAddr>,
    pub control: Option<PathBuf>,
    pub stop_within: Option<u32>,
    pub slow: Option<u32>,
    pub json: bool,
    pub proxies: Proxies,
}

impl Options {
    pub fn given(&self) -> bool {
        self.private.is_some() || self.control.is_some() || self.slow.is_some() || self.log_format.is_some()
    }

    pub fn settings(self) -> Settings {
        Settings {
            private: self.private,
            control: self.control,
            stop_within: self.stop_within,
            slow: self.slow,
            json: self.log_format == Some(Format::Json),
            proxies: Proxies::default(),
        }
    }
}

/// An address with a port, or a port of this computer.
pub(crate) fn private(s: &str) -> Result<SocketAddr, String> {
    let port = doom_code::route::port(s).map(|port| SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
    let address = port.or_else(|| s.parse().ok()).filter(|a: &SocketAddr| a.port() > 0);
    address
        .ok_or_else(|| "expected a port such as 9100, or an address and a port such as 127.0.0.1:9100".into())
}

impl Settings {
    /// Takes the second address and writes the file for `doom stop`. `write` gets the last line if a stop took too
    /// long. The file has to stay open as long as the server runs, which is what the second value is for.
    pub fn operator(
        self,
        program: &Program,
        write: impl Fn(&str) + Send + Sync + 'static,
    ) -> Result<(Operator, Option<File>), String> {
        if self.private.is_some() && program.routes.is_empty() && program.toolbox.is_none() {
            return Err("an address for the operator is for a server, and this program has no routes".into());
        }
        let bind = |address: SocketAddr| {
            let why = |e| format!("cannot listen for the operator at {address}: {e}");
            TcpListener::bind(address).map(Arc::new).map_err(why)
        };
        let listener = self.private.map(bind).transpose()?;
        let control = match (&self.control, self.private) {
            (Some(path), Some(address)) => Some(control(path, address)?),
            _ => None,
        };
        let (file, token) = control.unzip();
        let usual = Operator::default();
        let operator = Operator {
            log: if self.json { LogFormat::Json } else { LogFormat::Text },
            slow: self.slow.map(|ms| Duration::from_millis(ms.into())),
            private: listener.map(|listener| Private { listener, token, control: self.control }),
            stop_within: self.stop_within.map_or(usual.stop_within, |s| Duration::from_secs(s.into())),
            proxies: self.proxies,
            cut_off: CutOff(Arc::new(move |line| {
                write(line);
                std::process::exit(CUT_OFF.into());
            })),
        };
        Ok((operator, file))
    }
}

/// Writes the address and a new secret into a file that only this user can read, and keeps it from other servers.
fn control(path: &Path, address: SocketAddr) -> Result<(File, String), String> {
    let wrong = |why: String| format!("cannot write the control file {}: {why}", path.shown());
    let open = || -> io::Result<File> {
        match create_private(path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            made => drop(made?),
        }
        // Opened again, because the first one lets nobody read, and `doom stop` has to.
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        if !file.metadata()?.is_file() || !is_private(path, &file)? {
            // Its rights are not corrected here, because it may be the file of somebody else.
            return Err(io::Error::other("others can read this file; delete it"));
        }
        Ok(file)
    };
    let mut file = open().map_err(|e| wrong(e.to_string()))?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Err(wrong("another server uses it".into())),
        Err(TryLockError::Error(e)) => return Err(wrong(e.to_string())),
    }
    let mut old = String::new();
    let read = (&mut file).take(1024).read_to_string(&mut old);
    if read.is_err() || !(old.is_empty() || old.starts_with(HEAD)) {
        return Err(wrong("there is another file with this name".into()));
    }
    let mut secret = [0; 32];
    getrandom::fill(&mut secret).map_err(|e| wrong(format!("the system gave no random numbers: {e}")))?;
    let token = hex(&secret);
    let write = |file: &mut File| {
        file.set_len(0)?;
        file.seek(SeekFrom::Start(0))?;
        file.write_all(format!("{HEAD} {address} {token}\n").as_bytes())?;
        file.sync_all()?;
        // From here on others may read it, but no second server can take it.
        file.unlock()?;
        file.lock_shared()
    };
    write(&mut file).map_err(|e| wrong(e.to_string()))?;
    Ok((file, token))
}

/// The first word of a control file, so that no other file is taken for one or replaced.
const HEAD: &str = "doom-control";

/// The address and the secret in a control file.
fn controlled(path: &Path) -> Result<(SocketAddr, String), String> {
    let wrong = |why: &str| format!("cannot use the control file {}: {why}", path.shown());
    let mut text = String::new();
    let file = File::open(path).map_err(|e| wrong(&e.to_string()))?;
    file.take(1024).read_to_string(&mut text).map_err(|e| wrong(&e.to_string()))?;
    let words: Vec<&str> = text.split_whitespace().collect();
    let [HEAD, address, token] = words[..] else { return Err(wrong("it is none")) };
    let address = address.parse().map_err(|_| wrong("it has no address"))?;
    if !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(wrong("it has no key"));
    }
    Ok((address, token.into()))
}

/// Asks a server. `patience` is how long it may take to answer.
fn ask(address: SocketAddr, request: &str, token: &str, patience: Duration) -> Result<(u16, String), String> {
    // A server that listens everywhere is asked at this computer.
    let to =
        if address.ip().is_unspecified() { (Ipv4Addr::LOCALHOST, address.port()).into() } else { address };
    let talk = || -> io::Result<Vec<u8>> {
        let mut stream = TcpStream::connect_timeout(&to, TIME)?;
        stream.set_write_timeout(Some(TIME))?;
        stream.set_read_timeout(Some(patience))?;
        let length = if request.starts_with("POST") { "Content-Length: 0\r\n" } else { "" };
        let key = if token.is_empty() { String::new() } else { format!("Authorization: Bearer {token}\r\n") };
        write!(stream, "{request} HTTP/1.1\r\nHost: {to}\r\n{key}{length}Connection: close\r\n\r\n")?;
        let mut answer = Vec::new();
        stream.take(ANSWER).read_to_end(&mut answer)?;
        Ok(answer)
    };
    let answer = talk().map_err(|e| format!("no server answers the operator at {address}: {e}"))?;
    let answer = String::from_utf8_lossy(&answer);
    let read = || {
        let (head, body) = answer.split_once("\r\n\r\n")?;
        let status = head.strip_prefix("HTTP/1.1 ")?.get(..3)?.parse().ok()?;
        Some((status, body.to_string()))
    };
    read().ok_or_else(|| format!("what answers at {address} is not a server of Doom"))
}

/// What came from the other end, without what could control a terminal.
fn shown(text: &str) -> String {
    text.trim_end().chars().map(|c| if c.is_control() && c != '\n' { '?' } else { c }).collect()
}

fn failed(why: &str) -> u8 {
    say(format_args!("error: {why}"));
    REFUSED
}

/// `doom stop`: ends a server in an orderly way, and returns when it is gone.
pub(crate) fn stop(file: &Path) -> u8 {
    let (address, token) = match controlled(file) {
        Ok(found) => found,
        Err(why) => return failed(&why),
    };
    // The server itself knows how long to wait, and always answers in the end.
    let patience = Duration::from_secs(u64::from(STOP) + 60);
    let (status, body) = match ask(address, "POST /stop", &token, patience) {
        Ok(answer) => answer,
        Err(why) => return failed(&why),
    };
    if status != 200 {
        return failed(&shown(&body));
    }
    // Whoever starts the next one needs the port and the database.
    let until = Instant::now() + TIME;
    while Instant::now() < until && TcpStream::connect_timeout(&address, Duration::from_millis(250)).is_ok() {
        std::thread::sleep(Duration::from_millis(50));
    }
    tell(shown(&body));
    if body.trim_end() == "stopped, 0 cut off" {
        0
    } else {
        REFUSED
    }
}

/// `doom status`: says for a person how a server is doing. With `ready` it says only whether it can answer
/// visitors, for a container that has no other way to ask.
pub(crate) fn status(of: &str, ready: bool) -> u8 {
    let address = match private(of).or_else(|_| controlled(Path::new(of)).map(|(address, _)| address)) {
        Ok(address) => address,
        Err(why) => return failed(&why),
    };
    let (status, state) = match ask(address, "GET /ready", "", TIME) {
        Ok(answer) => answer,
        Err(why) => return failed(&why),
    };
    let code = if status == 200 { 0 } else { REFUSED };
    if ready {
        tell(shown(&state));
        return code;
    }
    match ask(address, "GET /metrics", "", TIME) {
        Ok((200, numbers)) => {
            tell(shown(&readable(&state, &Numbers::read(&numbers))));
            code
        }
        Ok((_, why)) => failed(&shown(&why)),
        Err(why) => failed(&why),
    }
}

/// The numbers as the server gives them: name, labels and value.
struct Numbers<'t>(Vec<(&'t str, Labels<'t>, f64)>);

type Labels<'t> = Vec<(&'t str, &'t str)>;

impl<'t> Numbers<'t> {
    fn read(text: &'t str) -> Self {
        let line = |line: &'t str| {
            let (series, value) = line.rsplit_once(' ')?;
            let (name, labels) = series.split_once('{').unwrap_or((series, "}"));
            let labels = labels.strip_suffix('}')?.split("\",");
            let labels =
                labels.filter_map(|l| l.split_once("=\"")).map(|(k, v)| (k, v.trim_end_matches('"')));
            Some((name.strip_prefix("doom_")?, labels.collect(), value.parse().ok()?))
        };
        Numbers(text.lines().filter(|l| !l.starts_with('#')).filter_map(line).collect())
    }

    /// The values of a name whose labels fit.
    fn all<'n>(
        &'n self,
        name: &'n str,
        with: &'n [(&'n str, &'n str)],
    ) -> impl Iterator<Item = (&'n [(&'t str, &'t str)], f64)> + 'n {
        self.0
            .iter()
            .filter(move |(n, labels, _)| *n == name && with.iter().all(|w| labels.contains(w)))
            .map(|(_, labels, value)| (labels.as_slice(), *value))
    }

    fn sum(&self, name: &str, with: &[(&str, &str)]) -> f64 {
        self.all(name, with).fold(0.0, |all, (_, n)| all + n)
    }

    fn one(&self, name: &str) -> Option<f64> {
        self.all(name, &[]).next().map(|(_, n)| n)
    }
}

fn label<'t>(labels: &[(&'t str, &'t str)], name: &str) -> &'t str {
    labels.iter().find(|(k, _)| *k == name).map_or("", |(_, v)| v)
}

/// Seconds as a person says them.
fn duration(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    match s {
        0..=119 => format!("{s} s"),
        120..=7_199 => format!("{} min", s / 60),
        7_200..=172_799 => format!("{} h", s / 3_600),
        _ => format!("{} days", s / 86_400),
    }
}

fn readable(state: &str, n: &Numbers) -> String {
    let one = |name: &str| n.one(name).unwrap_or_default();
    let mib = |name: &str| one(name) / 1_048_576.0;
    let mut out = vec![
        format!(
            "{}, up for {}",
            if state == "ok\n" { "ready" } else { state.trim_end() },
            duration(one("up_seconds"))
        ),
        format!(
            "memory {:.1} of {:.0} MiB, {} of {} workers busy, {} connections",
            mib("memory_bytes"),
            mib("memory_limit_bytes"),
            one("workers_busy"),
            one("workers"),
            one("connections")
        ),
        format!(
            "waiting: {} changes, {} pages, {} aside; {} at work aside",
            n.sum("waiting", &[("for", "changes")]),
            n.sum("waiting", &[("for", "pages")]),
            n.sum("waiting", &[("for", "aside")]),
            one("asking")
        ),
    ];
    out.extend(n.one("sessions").map(|s| format!("signed in: {s}")));
    let mut routes: Vec<_> =
        n.all("request_seconds_count", &[]).map(|(l, n)| (label(l, "route"), n)).collect();
    routes.sort_by(|a, b| b.1.total_cmp(&a.1));
    if !routes.is_empty() {
        let width = routes.iter().map(|(name, _)| name.chars().count()).max().unwrap_or_default().max(5);
        out.push(format!(
            "\n{:<width$}  {:>9}  {:>9}  {:>10}  {:>10}",
            "route", "answers", "errors", "mean ms", "mean fuel"
        ));
        for (route, answers) in routes {
            let with = [("route", route)];
            let statuses = n.all("requests_total", &with);
            let errors: f64 = statuses
                .filter(|(l, _)| label(l, "status").starts_with('5'))
                .fold(0.0, |all, (_, n)| all + n);
            let mean = |name: &str| n.sum(name, &with) / answers.max(1.0);
            let (ms, fuel) = (mean("request_seconds_sum") * 1_000.0, mean("fuel_total"));
            out.push(format!("{route:<width$}  {answers:>9}  {errors:>9}  {ms:>10.1}  {fuel:>10.0}"));
        }
    }
    let mut part = |title: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            out.push(format!("\n{title}"));
            out.extend(lines.into_iter().map(|l| format!("  {l}")));
        }
    };
    let refused = n.all("refused_total", &[]);
    part(
        "refused before the program",
        refused.map(|(l, n)| format!("{n} times {}: {}", label(l, "status"), label(l, "reason"))).collect(),
    );
    let doomed = n.all("doomed_total", &[]).map(|(l, n)| {
        let code = label(l, "code");
        format!("{n} times {code}; doom explain {code} says what it means")
    });
    part("stopped", doomed.collect());
    let now =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64();
    let jobs = n.all("job_runs_total", &[("result", "ended")]).map(|(l, ended)| {
        let with = [("job", label(l, "job"))];
        let doomed = n.sum("job_runs_total", &[with[0], ("result", "doomed")]);
        let last = match n.all("job_last_run_seconds", &with).next() {
            None => "it did not run yet".into(),
            Some((_, at)) => {
                let how = if n.sum("job_last_ok", &with) > 0.0 { "ended well" } else { "was stopped" };
                format!("the last one {how}, {} ago", duration(now - at))
            }
        };
        format!("{}: {} runs, {doomed} stopped; {last}", with[0].1, ended + doomed)
    });
    part("jobs", jobs.collect());
    out.join("\n")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn an_address_for_the_operator() {
        assert_eq!(private("9100").unwrap(), "127.0.0.1:9100".parse().unwrap());
        assert_eq!(private("[::1]:9100").unwrap(), "[::1]:9100".parse().unwrap());
        for bad in ["", "0", "65536", ":9100", "localhost:9100", "127.0.0.1", "127.0.0.1:0", "9100/", "+9100"]
        {
            assert!(private(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_control_file_is_private_and_belongs_to_one_server() {
        let dir = std::env::temp_dir().join(format!("doom-control-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (path, at) = (dir.join("control"), "127.0.0.1:9100".parse().unwrap());
        let (first, token) = control(&path, at).unwrap();
        assert_eq!(controlled(&path).unwrap(), (at, token.clone()));
        assert!(control(&path, at).unwrap_err().contains("another server"));
        // A second server did not change it.
        assert_eq!(controlled(&path).unwrap().1, token);
        drop(first);
        assert_ne!(control(&path, at).unwrap().1, token);
        // Something else with this name is neither read nor replaced.
        let other = dir.join("other");
        drop(create_private(&other).unwrap());
        std::fs::write(&other, "important").unwrap();
        assert!(control(&other, at).unwrap_err().contains("another file"));
        assert_eq!(std::fs::read(&other).unwrap(), b"important");
        let open = dir.join("open");
        std::fs::write(&open, "").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&open, std::os::unix::fs::PermissionsExt::from_mode(0o640)).unwrap();
        assert!(control(&open, at).unwrap_err().contains("others can read"));
        for bad in
            ["doom-control", "doom-control x y", "doom-control 127.0.0.1:1 a\r\nX: y z", "x 127.0.0.1:1 ab"]
        {
            std::fs::write(&other, bad).unwrap();
            assert!(controlled(&other).is_err(), "{bad}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn numbers_for_a_person() {
        let text = "# HELP doom_x y\ndoom_up_seconds 7300\ndoom_workers 8\n\
            doom_requests_total{route=\"GET /note/{id: int}\",status=\"200\"} 3\n\
            doom_requests_total{route=\"GET /note/{id: int}\",status=\"500\"} 1\n\
            doom_request_seconds_sum{route=\"GET /note/{id: int}\"} 0.5\n\
            doom_request_seconds_count{route=\"GET /note/{id: int}\"} 4\n\
            doom_refused_total{status=\"404\",reason=\"no route has this path\"} 2\n\
            doom_job_runs_total{job=\"every 60 s tidy\",result=\"ended\"} 5\n\
            doom_job_runs_total{job=\"every 60 s tidy\",result=\"doomed\"} 0\nbroken\ndoom_x{ 1\n";
        let shown = readable("ok\n", &Numbers::read(text));
        for part in [
            "ready, up for 2 h",
            "0 of 8 workers",
            "GET /note/{id: int}          4          1       125.0",
            "2 times 404: no route has this path",
            "every 60 s tidy: 5 runs, 0 stopped; it did not run yet",
        ] {
            assert!(shown.contains(part), "{part}\n{shown}");
        }
        assert!(readable("not ready: database\n", &Numbers::read(""))
            .starts_with("not ready: database, up for 0 s"));
    }
}
