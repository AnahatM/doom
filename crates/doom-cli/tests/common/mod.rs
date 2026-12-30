//! Drives the real `doom` binary in a directory of its own.
#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

pub struct Bench {
    pub dir: PathBuf,
    env: Vec<(String, String)>,
}

pub struct Ran {
    pub exit: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Bench {
    pub fn new(name: &str) -> Bench {
        let dir = std::env::temp_dir().join(format!("doom-cli-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Bench { dir, env: Vec::new() }
    }

    pub fn env(mut self, k: &str, v: &str) -> Bench {
        self.env.push((k.into(), v.into()));
        self
    }

    pub fn doom(&self, args: &[&str]) -> Ran {
        self.doom_in(".", args)
    }

    /// Runs `doom` in a directory below this one.
    pub fn doom_in(&self, dir: &str, args: &[&str]) -> Ran {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_doom"));
        for (k, _) in std::env::vars_os().filter(|(k, _)| k.to_string_lossy().starts_with("DOOM_")) {
            cmd.env_remove(k);
        }
        let out =
            cmd.args(args).current_dir(self.dir.join(dir)).envs(self.env.iter().cloned()).output().unwrap();
        Ran {
            exit: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8(out.stdout).unwrap(),
            stderr: String::from_utf8(out.stderr).unwrap(),
        }
    }

    pub fn write(&self, name: &str, data: impl AsRef<[u8]>) {
        fs::write(self.dir.join(name), data).unwrap();
    }

    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.dir.join(name)).unwrap()
    }

    pub fn exists(&self, name: &str) -> bool {
        self.dir.join(name).exists()
    }

    /// Builds `src` as `t.doomed` and requires success.
    pub fn build(&self, src: &str) {
        self.write("t.doom", src);
        let r = self.doom(&["build", "t.doom"]);
        assert_eq!(r.exit, 0, "{}", r.stderr);
    }

    /// Builds and runs `src` with extra arguments.
    pub fn run(&self, src: &str, args: &[&str]) -> Ran {
        self.build(src);
        self.doom(&[&["run", "t.doomed"], args].concat())
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Ran {
    #[track_caller]
    pub fn is(&self, exit: i32, code: &str) {
        assert_eq!(self.exit, exit, "stdout {:.200} stderr {:.400}", self.stdout, self.stderr);
        assert!(self.stderr.contains(code), "expected {code} in {:.400}", self.stderr);
        assert!(!self.stderr.contains("panicked"), "{:.400}", self.stderr);
    }
}
