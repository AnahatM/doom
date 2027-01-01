//! Running a granted program (SPEC.md section 8, "Programs").

use crate::doom::{doom, Doom, Res, TEXT_LIMIT};
use doom_code::limits;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const FAILED: Doom = doom("R050", "program could not be run");
const TIMEOUT: Duration = Duration::from_secs(5);

/// Runs `program` without a shell and returns its standard output.
pub(crate) fn run(program: &str, args: &[String]) -> Res<String> {
    let mut child = Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FAILED)?;
    let result = collect(&mut child);
    if result.is_err() {
        // Already failing: nothing more can be done if the process is gone.
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn collect(child: &mut Child) -> Res<String> {
    let deadline = Instant::now() + TIMEOUT;
    let most = limits::TEXT * 4;
    let out = child.stdout.take().ok_or(FAILED)?;
    let (send, receive) = mpsc::channel();
    // Reading on its own thread, because a grandchild can hold the pipe open past the timeout.
    thread::Builder::new()
        .spawn(move || {
            let mut bytes = Vec::new();
            let read = out.take(most as u64 + 1).read_to_end(&mut bytes);
            let _ = send.send(read.map(|_| bytes));
        })
        .map_err(|_| FAILED)?;
    let bytes = receive.recv_timeout(TIMEOUT).map_err(|_| FAILED)?.map_err(|_| FAILED)?;
    if bytes.len() > most {
        return Err(TEXT_LIMIT);
    }
    while child.try_wait().map_err(|_| FAILED)?.is_none() {
        if Instant::now() >= deadline {
            return Err(FAILED);
        }
        thread::sleep(Duration::from_millis(1));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;

    #[test]
    fn a_program_has_a_limit_for_its_text_and_its_time() {
        let code = |program: &str, args: &[&str]| {
            run(program, &args.iter().map(|s| s.to_string()).collect::<Vec<_>>()).map_err(|d| d.code)
        };
        assert_eq!(code("echo", &["a"]), Ok("a\n".into()));
        // It would go on for ever.
        assert_eq!(code("yes", &[]), Err("R012"));
        // It says at once that nothing more comes, and does not end.
        let begun = Instant::now();
        assert_eq!(code("sh", &["-c", "exec >&-; sleep 300"]), Err("R050"));
        assert!(begun.elapsed() < TIMEOUT * 20);
    }
}
