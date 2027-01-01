//! More on files (SPEC.md section 14.11): whether there is one, what a folder holds, adding to the end, and
//! reading a large file a piece at a time.

use super::{Asked, Failed, Files, How, ELSEWHERE, FILE_LIMIT, UNREADABLE, UNWRITABLE};
use crate::builtins::{pay, undecided, UNNAMED};
use crate::doom::{doom, Doom, Res, FAULT, LIST_LIMIT, TEXT_LIMIT};
use crate::machine::Machine;
use crate::text::{number, ITEM};
use crate::value::{Label, Value};
use cap_std::fs::File;
use doom_code::{limits, Builtin, Cap};
use std::io::{BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::Path;

const NO_FOLDER: Doom = doom("R050", "folder could not be read");
/// Bytes that `fs.lines` gives at once if its lines are long. One line may be longer.
const BATCH: usize = 16 * 1024 * 1024;
/// Bytes that are read from a file at once.
const BLOCK: usize = 64 * 1024;
/// Pays for bytes that are only counted, a block at a time.
struct Owed<'a> {
    fuel: &'a mut u64,
    bytes: usize,
}

impl Owed<'_> {
    fn add(&mut self, bytes: usize) -> Res<()> {
        self.bytes += bytes;
        if self.bytes >= BLOCK {
            pay(self.fuel, std::mem::take(&mut self.bytes))?;
        }
        Ok(())
    }
}

impl Files {
    fn exists(&mut self, root: &Path, at: &impl Asked) -> Res<bool> {
        match self.open(root, at, How::Read) {
            Ok(_) => Ok(true),
            Err(e) if e.missing() => Ok(false),
            Err(e) => Err(e.doom(UNREADABLE)),
        }
    }

    /// The names of the files in a folder. Links, hidden files, and names that are no text are left out.
    fn list(&mut self, root: &Path, at: &impl Asked, fuel: &mut u64) -> Res<Vec<String>> {
        if !self.folder_is_exact(root, at).map_err(|e| e.doom(NO_FOLDER))? {
            return Err(ELSEWHERE);
        }
        let (dir, name) = self.start(root, at.place()).map_err(|e| e.doom(NO_FOLDER))?;
        let name = if name.is_empty() { "." } else { name };
        let folder = dir.open_dir(name).map_err(|e| Failed::Refused(e).doom(NO_FOLDER))?;
        let mut names = Vec::new();
        for entry in folder.entries().map_err(|_| NO_FOLDER)? {
            let entry = entry.map_err(|_| NO_FOLDER)?;
            let name = entry.file_name().into_string();
            pay(fuel, ITEM + name.as_ref().map_or(0, String::len))?;
            let Ok(name) = name else { continue };
            if name.starts_with('.') || !entry.file_type().is_ok_and(|kind| kind.is_file()) {
                continue;
            }
            if names.len() >= limits::LIST {
                return Err(LIST_LIMIT);
            }
            names.push(name);
        }
        names.sort_unstable();
        Ok(names)
    }

    /// Adds to the end of a regular file, creating it if needed.
    fn append(&mut self, root: &Path, at: &impl Asked, data: &str) -> Res<()> {
        let mut file = self.open(root, at, How::Append).map_err(|e| e.doom(UNWRITABLE))?;
        let size = |file: &File| file.metadata().map(|m| m.len()).map_err(|_| UNWRITABLE);
        let old = size(&file)?;
        if old.saturating_add(data.len() as u64) > limits::LOG {
            return Err(FILE_LIMIT);
        }
        let mut rest = data.as_bytes();
        while !rest.is_empty() {
            match file.write(rest) {
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Ok(n) if n > 0 => rest = rest.get(n..).unwrap_or_default(),
                _ => {
                    // Such as a full disk. A part of a line would be worse than none. If another program
                    // wrote in the meantime, this would take its text away too.
                    let written = (data.len() - rest.len()) as u64;
                    if size(&file)? == old + written {
                        let _ = file.set_len(old);
                    }
                    return Err(UNWRITABLE);
                }
            }
        }
        Ok(())
    }

    /// The lines of a file that begin at line `from`. No more are read than are given.
    fn lines(&mut self, root: &Path, at: &impl Asked, from: u64, fuel: &mut u64) -> Res<Vec<String>> {
        let lost = |_| UNREADABLE;
        let mut file = self.open(root, at, How::Read).map_err(|e| e.doom(UNREADABLE))?;
        let found = file.metadata().map_err(lost)?;
        if found.len() > limits::LOG {
            return Err(FILE_LIMIT);
        }
        let path = at.path();
        let mut to = self.reached(&path, from, &mut file, &found, |bytes| pay(fuel, bytes))?;
        let began = to.line;
        file.seek(SeekFrom::Start(to.offset)).map_err(lost)?;
        let mut file = BufReader::with_capacity(BLOCK, file);
        let mut owed = Owed { fuel, bytes: 0 };
        // Whether the line begins in the block that is read. Then its lines are counted one by one.
        let mut near = false;
        while to.line < from {
            // Most of the time a whole block belongs to lines before that one.
            let block = if near { &[] } else { file.fill_buf().map_err(lost)? };
            let ends = block.iter().filter(|b| **b == b'\n').count() as u64;
            near |= to.line + ends >= from;
            if ends > 0 && !near {
                let n = block.len();
                to.passed.add(block);
                file.consume(n);
                owed.add(n)?;
                (to.line, to.offset) = (to.line + ends, to.offset + n as u64);
                continue;
            }
            let mut whole = false;
            while !whole {
                let block = file.fill_buf().map_err(lost)?;
                let mut rest = block;
                let n = rest.skip_until(b'\n').map_err(lost)?;
                let Some(line) = block.get(..n).filter(|line| !line.is_empty()) else { break };
                whole = line.ends_with(b"\n");
                to.passed.add(line);
                file.consume(n);
                owed.add(n)?;
                to.offset += n as u64;
            }
            // The end of the file, perhaps after a line that is not finished.
            if !whole {
                return pay(owed.fuel, owed.bytes).map(|()| Vec::new());
            }
            to.line += 1;
        }
        pay(owed.fuel, owed.bytes)?;
        let (mut lines, mut bytes) = (Vec::new(), 0);
        let mut raw = Vec::new();
        while lines.len() < limits::LINES && bytes < BATCH {
            raw.clear();
            // A character takes at most four bytes, so anything longer is over the limit.
            let most = limits::TEXT * 4 + 2;
            let n = file.by_ref().take(most as u64 + 1).read_until(b'\n', &mut raw).map_err(lost)?;
            if n > most {
                return Err(TEXT_LIMIT);
            }
            if n == 0 {
                break;
            }
            pay(owed.fuel, ITEM + n)?;
            bytes += n;
            let whole = raw.strip_suffix(b"\n");
            if whole.is_some() {
                to.passed.add(&raw);
                (to.line, to.offset) = (to.line + 1, to.offset + n as u64);
            }
            let text = whole.map_or(raw.as_slice(), |text| text.strip_suffix(b"\r").unwrap_or(text));
            lines.push(String::from_utf8_lossy(text).into_owned());
        }
        // Without a line there may be an end that is not written yet, and the place before it still counts.
        if !lines.is_empty() {
            // Whoever reads on needs the new place and not the old one.
            self.remember(path, began, to, &found);
        }
        Ok(lines)
    }
}

impl Machine<'_> {
    pub(crate) fn more_on_files(&mut self, b: Builtin, path: &Value, second: Option<&Value>) -> Res<Value> {
        match b {
            Builtin::FsExists => {
                let at = self.place(Cap::FsRead, path)?;
                let _whole = self.shared.reading()?;
                Ok(Value::bool(self.files.exists(&self.config.root, &at)?, Label::U))
            }
            Builtin::FsList => {
                let at = self.place(Cap::FsRead, path)?;
                let names = {
                    let _whole = self.shared.reading()?;
                    self.files.list(&self.config.root, &at, &mut self.fuel)?
                };
                self.texts(names)
            }
            Builtin::FsLines => {
                let from = second.ok_or(FAULT)?;
                undecided(from)?;
                // The name has to say by itself whose file it is.
                if path.deep().anonymous() {
                    return Err(UNNAMED);
                }
                // Which lines are read is a part of the question, like the name.
                let asked = path.deep().join(from.deep().nameless());
                let from = u64::try_from(number(from)?);
                let from = from.map_err(|_| doom("R002", "index out of bounds"))?;
                let at = self.place(Cap::FsRead, &Value::new(path.data.clone(), asked))?;
                let lines = {
                    let _whole = self.shared.reading()?;
                    self.files.lines(&self.config.root, &at, from, &mut self.fuel)?
                };
                self.texts(lines)
            }
            Builtin::FsAppend => {
                let data = self.written(second.ok_or(FAULT)?)?;
                let at = self.place(Cap::FsWrite, path)?;
                let _alone = self.shared.writing()?;
                self.files.append(&self.config.root, &at, &data)?;
                Ok(Value::none())
            }
            _ => Err(FAULT),
        }
    }

    /// A list of texts from outside.
    fn texts(&self, texts: Vec<String>) -> Res<Value> {
        let texts = texts.into_iter().map(|t| self.heap.str(t, Label::U)).collect::<Res<_>>()?;
        self.heap.list(texts, Label::U)
    }
}

#[cfg(test)]
#[path = "files_library_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests;
