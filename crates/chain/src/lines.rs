// SPDX-License-Identifier: BUSL-1.1
//! Append-only text files whose lines are either complete or absent.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Complete lines of an open file, and the length they take up. Bytes after the
/// last newline are an append that never finished and was never confirmed.
pub fn read_complete(file: &mut File) -> io::Result<(Vec<String>, u64)> {
    file.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let complete = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    bytes.truncate(complete);
    let text = String::from_utf8(bytes)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.utf8_error()))?;
    Ok((text.lines().map(str::to_string).collect(), complete as u64))
}

/// Complete lines of the file at `path`. Takes a shared lock, so it never sees
/// half of an append by a process that uses this module.
pub fn read(path: &Path) -> io::Result<Vec<String>> {
    let mut file = File::open(path)?;
    file.lock_shared()?;
    Ok(read_complete(&mut file)?.0)
}

/// Append `line` durably. Creates the file if needed.
pub fn append(path: &Path, line: &str) -> io::Result<()> {
    let mut file = open_locked(path, true)?;
    drop_torn_tail(path, &mut file)?;
    append_to(&mut file, line).map(|_| ())
}

/// Open for appending under an exclusive lock, which ends when the file closes.
pub(crate) fn open_locked(path: &Path, create: bool) -> io::Result<File> {
    let is_new = !path.exists();
    let file = OpenOptions::new()
        .create(create)
        .read(true)
        .append(true)
        .open(path)?;
    file.lock()?;
    if is_new {
        sync_directory(path)?;
    }
    Ok(file)
}

/// Write one line and return the length before it. If that fails, for example on
/// a full disk, cut the file back so that no half line stays behind.
pub(crate) fn append_to(file: &mut File, line: &str) -> io::Result<u64> {
    let before = file.metadata()?.len();
    let written = file
        .write_all(format!("{line}\n").as_bytes())
        .and_then(|()| file.sync_all());
    if let Err(error) = written {
        cut_back(file, before);
        return Err(error);
    }
    Ok(before)
}

/// Best effort: what stays behind has no newline and is dropped next time.
pub(crate) fn cut_back(file: &File, length: u64) {
    if let Err(error) = file.set_len(length).and_then(|()| file.sync_all()) {
        tracing::warn!(%error, "could not remove a half-written line");
    }
}

/// Move bytes after the last newline to `<path>.torn.<n>` and cut the file.
pub(crate) fn drop_torn_tail(path: &Path, file: &mut File) -> io::Result<()> {
    let length = file.metadata()?.len();
    if length == 0 {
        return Ok(());
    }
    file.seek(SeekFrom::End(-1))?;
    let mut last = [0];
    file.read_exact(&mut last)?;
    if last == *b"\n" {
        return Ok(());
    }
    let (_, complete) = read_complete(file)?;
    file.seek(SeekFrom::Start(complete))?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail)?;
    let kept = (1u32..)
        .map(|n| suffixed(path, &format!(".torn.{n}")))
        .find(|candidate| !candidate.exists());
    if let Some(kept) = kept {
        fs::write(&kept, &tail)?;
        tracing::warn!(
            file = %path.display(),
            kept = %kept.display(),
            bytes = tail.len(),
            "dropped a half-written line from an interrupted append"
        );
    }
    file.set_len(complete)?;
    file.sync_all()
}

/// `path` with `suffix` added to the file name.
pub(crate) fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Make a new or renamed entry in the directory of `path` durable.
pub(crate) fn sync_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        let parent = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        File::open(parent)?.sync_all()?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_torn_line_is_ignored_then_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.jsonl");
        append(&path, "one").unwrap();
        fs::write(&path, "one\n{\"half").unwrap();
        assert_eq!(read(&path).unwrap(), ["one"]);
        append(&path, "two").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "one\ntwo\n");
        let kept = fs::read_to_string(dir.path().join("x.jsonl.torn.1")).unwrap();
        assert_eq!(kept, "{\"half");
    }
}
