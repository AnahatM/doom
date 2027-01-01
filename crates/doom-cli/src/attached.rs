//! A process that never outlives the one that started it.

use std::io::{self, Read};
use std::process::{Command, Stdio};

/// The same command as this one.
pub(crate) fn doom() -> io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    // The other end of this pipe closes when its owner ends, however that happens.
    command.stdin(Stdio::piped());
    Ok(command)
}

/// Keeps Ctrl+C from the terminal away from a process. It ends with the pipe, and can tidy up before.
pub(crate) fn alone(command: &mut Command) {
    #[cfg(windows)]
    {
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
        std::os::windows::process::CommandExt::creation_flags(command, CREATE_NEW_PROCESS_GROUP);
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
}

/// Ends this process as soon as its standard input does.
pub(crate) fn end_with_stdin(at_the_end: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        let mut from = io::stdin();
        let mut some = [0; 256];
        while matches!(from.read(&mut some), Ok(n) if n > 0) {}
        at_the_end();
        std::process::exit(0);
    });
}
