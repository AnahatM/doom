//! Reading and writing HTTP messages: what the client and the server have in common.

use crate::doom::{doom, Doom, Res, TEXT_LIMIT};
use doom_code::limits;
use std::io::{self, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

pub(crate) const UNPROVEN: Doom = doom("R050", "the server could not prove that it is the right one");
pub(crate) const SLOW: Doom = doom("R050", "the server took too long");
pub(crate) const BROKEN: Doom = doom("R050", "the server broke off the response");
pub(crate) const MALFORMED: Doom = doom("R050", "the response is not valid HTTP");

/// A connection that must finish by a fixed time, however slowly the other side sends.
pub(crate) struct Timed {
    pub stream: TcpStream,
    pub until: Instant,
}

impl Timed {
    fn left(&self) -> io::Result<Option<Duration>> {
        match self.until.saturating_duration_since(Instant::now()) {
            left if left.is_zero() => Err(ErrorKind::TimedOut.into()),
            left => Ok(Some(left)),
        }
    }
}

impl Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(self.left()?)?;
        self.stream.read(buf)
    }
}

impl Write for Timed {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(self.left()?)?;
        self.stream.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

/// What a failed read or write means.
pub(crate) fn failure(e: &io::Error) -> Doom {
    match e.kind() {
        // Windows and Unix report a time limit differently.
        ErrorKind::TimedOut | ErrorKind::WouldBlock => SLOW,
        _ if e.get_ref().is_some_and(|inner| inner.is::<rustls::Error>()) => UNPROVEN,
        _ => BROKEN,
    }
}

/// Reads ahead in blocks.
pub(crate) struct Source<'a, R> {
    stream: &'a mut R,
    buffer: Vec<u8>,
    at: usize,
}

impl<'a, R: Read> Source<'a, R> {
    pub fn new(stream: &'a mut R) -> Self {
        Source { stream, buffer: Vec::new(), at: 0 }
    }

    /// Unread bytes, reading more if there are none. Empty at the end of the stream.
    fn peek(&mut self) -> Res<&[u8]> {
        if self.at >= self.buffer.len() {
            self.buffer.resize(16 * 1024, 0);
            let n = loop {
                match self.stream.read(&mut self.buffer) {
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    read => break read.map_err(|e| failure(&e))?,
                }
            };
            self.buffer.truncate(n);
            self.at = 0;
        }
        Ok(self.buffer.get(self.at..).unwrap_or_default())
    }

    /// A line without its CR LF, of at most `left` bytes, which are used up.
    pub fn line(&mut self, left: &mut usize) -> Res<Vec<u8>> {
        let mut line = Vec::new();
        while line.last() != Some(&b'\n') {
            let bytes = self.peek()?;
            if bytes.is_empty() {
                return Err(BROKEN);
            }
            let n = bytes.iter().position(|b| *b == b'\n').map_or(bytes.len(), |at| at + 1);
            line.extend(bytes.iter().take(n));
            self.at += n;
            *left = left.checked_sub(n).ok_or(MALFORMED)?;
        }
        let line = line.strip_suffix(b"\r\n").ok_or(MALFORMED)?;
        if line.iter().any(|b| b.is_ascii_control() && *b != b'\t') {
            return Err(MALFORMED);
        }
        Ok(line.to_vec())
    }

    /// Moves bytes to `body`: exactly `wanted` of them, or all until the stream ends.
    pub fn take(&mut self, wanted: Option<usize>, body: &mut Vec<u8>) -> Res<()> {
        let mut left = wanted;
        while left != Some(0) {
            let bytes = self.peek()?;
            if bytes.is_empty() {
                return if left.is_none() { Ok(()) } else { Err(BROKEN) };
            }
            let n = bytes.len().min(left.unwrap_or(usize::MAX));
            // A character takes at most four bytes, so anything longer is over the limit.
            if body.len() + n > limits::TEXT * 4 {
                return Err(TEXT_LIMIT);
            }
            body.extend(bytes.iter().take(n));
            self.at += n;
            left = left.map(|l| l - n);
        }
        Ok(())
    }
}
