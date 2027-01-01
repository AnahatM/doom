//! Runs a server as a process of its own and talks to it.
#![allow(dead_code)]

use super::Bench;
use std::fs::File;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub struct Server {
    process: Child,
    pub port: u16,
    log: PathBuf,
}

/// The status of an answer, and all of it.
pub struct Answer(pub u16, pub String);

impl Answer {
    pub fn body(&self) -> &str {
        self.1.split_once("\r\n\r\n").map_or("", |(_, body)| body)
    }

    /// The value of a cookie that the answer sets.
    pub fn cookie(&self, name: &str) -> Option<String> {
        let start = format!("Set-Cookie: {name}=");
        let line = self.1.lines().find_map(|l| l.strip_prefix(&start))?;
        line.split(';').next().map(String::from)
    }
}

/// A port that nobody uses at the moment, and that the system gives to nobody who asks for any port. Those begin at
/// 32768 on Linux and higher elsewhere, and one of them can be taken by a connection before the server starts.
pub fn free_port() -> u16 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    loop {
        // Each process begins at another place, because tests can run at the same time.
        let at = std::process::id().wrapping_mul(7919).wrapping_add(NEXT.fetch_add(1, Ordering::Relaxed));
        let port = 10_000 + 2 * (at % 10_000) as u16;
        // Whoever holds the port after it has it. So two tests never get the same one before their servers start.
        let Ok(held) = TcpListener::bind(("127.0.0.1", port + 1)) else { continue };
        if TcpListener::bind(("127.0.0.1", port)).is_ok() {
            std::mem::forget(held);
            return port;
        }
    }
}

impl Server {
    /// Builds `src`, in which `$PORT` stands for the port, and starts it.
    pub fn start(bench: &Bench, src: &str, args: &[&str]) -> Server {
        for _ in 0..5 {
            let port = free_port();
            bench.build(&src.replace("$PORT", &port.to_string()));
            if let Some(server) = Self::again(bench, port, args) {
                return server;
            }
        }
        panic!("the server did not start: {}", bench.read("log"));
    }

    /// Starts what was built before for this port. `None` if it ends instead.
    pub fn again(bench: &Bench, port: u16, args: &[&str]) -> Option<Server> {
        let log = bench.dir.join("log");
        let mut command = Command::new(env!("CARGO_BIN_EXE_doom"));
        command.args(["run", "t.doomed"]).args(args).current_dir(&bench.dir);
        command.stdout(Stdio::null()).stderr(File::create(&log).unwrap());
        let mut server = Server { process: command.spawn().unwrap(), port, log };
        let until = Instant::now() + Duration::from_secs(120);
        while !server.log().contains("serving http") {
            if server.process.try_wait().unwrap().is_some() {
                return None;
            }
            assert!(Instant::now() < until, "the server does not start");
            std::thread::sleep(Duration::from_millis(5));
        }
        Some(server)
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap()
    }

    pub fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
        stream
    }

    fn text(&self, method: &str, path: &str, cookie: &str, body: &str) -> String {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: localhost:{}\r\nSec-Fetch-Site: same-origin\r\n\
             Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
            self.port,
            body.len()
        )
    }

    /// One request. A server that ends in the middle of it gives the status 0.
    pub fn send(&self, method: &str, path: &str, cookie: &str, body: &str) -> Answer {
        let mut stream = self.connect();
        let _ = stream.write_all(self.text(method, path, cookie, body).as_bytes());
        read(stream)
    }

    /// The answer on a connection on which a request was sent.
    pub fn rest(&self, stream: TcpStream) -> Answer {
        read(stream)
    }

    /// All bytes of the answer, for a file that is no text.
    pub fn fetch(&self, path: &str) -> Vec<u8> {
        let (mut stream, mut bytes) = (self.connect(), Vec::new());
        stream.write_all(self.text("GET", path, "", "").as_bytes()).unwrap();
        let _ = stream.read_to_end(&mut bytes);
        bytes
    }

    pub fn get(&self, path: &str) -> Answer {
        self.send("GET", path, "", "")
    }

    pub fn post(&self, path: &str, body: &str) -> Answer {
        self.send("POST", path, "", body)
    }

    /// Sends the same request on many connections. All of them end at the same moment.
    pub fn at_once(&self, times: usize, method: &str, path: &str, body: &str) -> Vec<Answer> {
        let text = self.text(method, path, "", body);
        let (first, last) = text.split_at(text.len() - 1);
        let mut open: Vec<TcpStream> = (0..times).map(|_| self.connect()).collect();
        open.iter_mut().for_each(|s| s.write_all(first.as_bytes()).unwrap());
        open.iter_mut().for_each(|s| s.write_all(last.as_bytes()).unwrap());
        open.into_iter().map(read).collect()
    }

    /// Signs in and returns the cookies of the session and of the browser.
    pub fn sign_in(&self, name: &str, password: &str) -> Option<(String, String)> {
        let answer = self.post("/login", &format!("name={name}&password={password}"));
        let cookie = |name: &str| Some(format!("{name}={}", answer.cookie(name)?));
        Some((cookie("__Host-doom")?, cookie("__Host-doom-known").unwrap_or_default()))
    }

    /// Ends the process at once, as a crash would.
    pub fn kill(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }

    pub fn runs(&mut self) -> bool {
        self.process.try_wait().unwrap().is_none()
    }
}

fn read(mut stream: TcpStream) -> Answer {
    let mut bytes = Vec::new();
    let _ = stream.read_to_end(&mut bytes);
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let status = text.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    Answer(status, text)
}

impl Drop for Server {
    fn drop(&mut self) {
        self.kill();
    }
}
