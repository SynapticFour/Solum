// SPDX-License-Identifier: BUSL-1.1

use std::fs::{self, File};
use std::io::{self, Write};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::lines;

/// Hash that precedes the first record in a chain (64 hex zero characters).
pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Debug, Error)]
pub enum ChainError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: io::Error,
    },
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("{path}:{line} is corrupt: {reason}")]
    Corrupt {
        path: String,
        line: usize,
        reason: String,
    },
    #[error("hash chain broken at seq {seq}: {reason}")]
    ChainBroken { seq: u64, reason: String },
    #[error("{path} would exceed its limit of {max} bytes; archive the log and its head file together before appending (the chain is not rotated silently)")]
    Capacity { path: String, max: u64 },
}

/// One hash-chained record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record<T> {
    /// Monotonically increasing sequence number, starting at 1.
    pub seq: u64,
    pub event: T,
    /// Hash of the previous record (or [`GENESIS_HASH`] for the first record).
    pub prev_hash: String,
    /// SHA-256 over `seq || prev_hash || json(event)`, hex-encoded.
    pub hash: String,
}

/// Number and hash of the last record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Head {
    pub seq: u64,
    pub hash: String,
}

impl Default for Head {
    fn default() -> Self {
        Self {
            seq: 0,
            hash: GENESIS_HASH.to_string(),
        }
    }
}

impl Head {
    fn of<T>(records: &[Record<T>]) -> Self {
        records.last().map_or_else(Self::default, |last| Self {
            seq: last.seq,
            hash: last.hash.clone(),
        })
    }

    /// Whether `records` contain this head at its place.
    fn is_in<T>(&self, records: &[Record<T>]) -> Result<(), ChainError> {
        if self.seq == 0 {
            return Ok(());
        }
        let broken = |reason: String| ChainError::ChainBroken {
            seq: self.seq,
            reason,
        };
        let found = usize::try_from(self.seq - 1)
            .ok()
            .and_then(|index| records.get(index));
        match found {
            None => Err(broken(format!(
                "records are missing: the log ends at seq {}, {} were written",
                records.len(),
                self.seq
            ))),
            Some(record) if record.hash != self.hash => Err(broken(
                "the log was replaced: this record is not the one that was written".into(),
            )),
            Some(_) => Ok(()),
        }
    }
}

fn compute_hash<T: Serialize>(seq: u64, prev_hash: &str, event: &T) -> Result<String, ChainError> {
    // Field order is fixed by the struct definition, so `serde_json::to_string`
    // is stable for one schema version. This is no general canonicalization.
    let mut hasher = Sha256::new();
    hasher.update(seq.to_be_bytes());
    hasher.update(prev_hash.as_bytes());
    hasher.update(serde_json::to_string(event)?.as_bytes());
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn next_record<T: Serialize>(head: &Head, event: T) -> Result<Record<T>, ChainError> {
    let seq = head.seq + 1;
    Ok(Record {
        seq,
        hash: compute_hash(seq, &head.hash, &event)?,
        event,
        prev_hash: head.hash.clone(),
    })
}

/// Check that `records` form one unbroken chain from the start.
pub fn verify_records<T: Serialize>(records: &[Record<T>]) -> Result<(), ChainError> {
    let mut head = Head::default();
    for record in records {
        let broken = |reason: String| ChainError::ChainBroken {
            seq: record.seq,
            reason,
        };
        if record.seq != head.seq + 1 {
            return Err(broken(format!(
                "expected seq {}, found {}",
                head.seq + 1,
                record.seq
            )));
        }
        if record.prev_hash != head.hash {
            return Err(broken("prev_hash does not match preceding record".into()));
        }
        if compute_hash(record.seq, &record.prev_hash, &record.event)? != record.hash {
            return Err(broken(
                "stored hash does not match recomputed hash — record was altered".into(),
            ));
        }
        head = Head {
            seq: record.seq,
            hash: record.hash.clone(),
        };
    }
    Ok(())
}

/// Append-only, hash-chained log in one file, with its head in another.
///
/// Opening and reading never write. Appends take an exclusive lock and pick up
/// records that another process appended in the meantime, so a CLI command next
/// to a running sidecar does not fork the chain.
#[derive(Debug)]
pub struct ChainFile<T> {
    path: PathBuf,
    head_path: PathBuf,
    head: Head,
    /// Length of the log up to `head`.
    length: u64,
    max_bytes: u64,
    event: PhantomData<T>,
}

impl<T: Serialize + DeserializeOwned> ChainFile<T> {
    /// Open the log and check the chain and its head. A missing log is an empty
    /// one, unless the head file says that there were records.
    pub fn open(
        path: impl Into<PathBuf>,
        head_path: impl Into<PathBuf>,
        max_bytes: u64,
    ) -> Result<(Self, Vec<Record<T>>), ChainError> {
        let (path, head_path) = (path.into(), head_path.into());
        let (records, length) = match File::open(&path) {
            Ok(mut file) => {
                file.lock_shared().map_err(|e| io_error(&path, e))?;
                load(&path, &head_path, &mut file)?
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                check_head::<T>(&head_path, &[])?;
                (Vec::new(), 0)
            }
            Err(e) => return Err(io_error(&path, e)),
        };
        let chain = Self {
            path,
            head_path,
            head: Head::of(&records),
            length,
            max_bytes,
            event: PhantomData,
        };
        Ok((chain, records))
    }

    /// Default place of the head file: `<log>.head`.
    pub fn default_head_path(path: &Path) -> PathBuf {
        lines::suffixed(path, ".head")
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Head after the last append or open.
    pub fn head(&self) -> &Head {
        &self.head
    }

    /// Read the log again and check the chain and its head.
    pub fn read(&self) -> Result<Vec<Record<T>>, ChainError> {
        let (current, records) = Self::open(&self.path, &self.head_path, self.max_bytes)?;
        self.head.is_in(&records)?;
        drop(current);
        Ok(records)
    }

    /// Append one event. When this returns, the record and the new head are on
    /// disk. On an error the log is as before.
    ///
    /// The second value holds records another process appended since the last
    /// call, in order.
    pub fn append(&mut self, event: T) -> Result<(Record<T>, Vec<Record<T>>), ChainError> {
        let io = |e| io_error(&self.path, e);
        let is_first = self.head.seq == 0;
        let mut file = lines::open_locked(&self.path, is_first).map_err(io)?;
        lines::drop_torn_tail(&self.path, &mut file).map_err(io)?;

        let mut head = self.head.clone();
        let mut others = Vec::new();
        if file.metadata().map_err(io)?.len() != self.length || is_first {
            let (mut records, _) = load(&self.path, &self.head_path, &mut file)?;
            self.head.is_in(&records)?;
            head = Head::of(&records);
            let known = usize::try_from(self.head.seq).unwrap_or(usize::MAX);
            others = records.split_off(known.min(records.len()));
        }

        let record = next_record(&head, event)?;
        let line = serde_json::to_string(&record)?;
        let length = file.metadata().map_err(io)?.len();
        let new_length = length.saturating_add(line.len() as u64 + 1);
        if new_length > self.max_bytes {
            return Err(ChainError::Capacity {
                path: self.path.display().to_string(),
                max: self.max_bytes,
            });
        }
        let new_head = Head {
            seq: record.seq,
            hash: record.hash.clone(),
        };
        lines::append_to(&mut file, &line).map_err(io)?;
        if let Err(error) = write_head(&self.head_path, &new_head) {
            lines::cut_back(&file, length);
            return Err(error);
        }
        self.head = new_head;
        self.length = new_length;
        Ok((record, others))
    }

    /// Pick up records that another process appended. Cheap when the file has not
    /// changed in length.
    pub fn refresh(&mut self) -> Result<Vec<Record<T>>, ChainError> {
        let length = match fs::metadata(&self.path) {
            Ok(metadata) => metadata.len(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
            Err(e) => return Err(io_error(&self.path, e)),
        };
        if length == self.length {
            return Ok(Vec::new());
        }
        let (current, mut records) = Self::open(&self.path, &self.head_path, self.max_bytes)?;
        self.head.is_in(&records)?;
        let known = usize::try_from(self.head.seq).unwrap_or(usize::MAX);
        let others = records.split_off(known.min(records.len()));
        *self = current;
        Ok(others)
    }

    /// Replace the file at `path` with a chained log of `events`. For logs from
    /// before the chain. Refuses when there is a head file, because then the log
    /// was chained already.
    pub fn convert(path: &Path, head_path: &Path, events: Vec<T>) -> Result<(), ChainError> {
        if head_path.exists() {
            let error = io::Error::new(io::ErrorKind::AlreadyExists, "the log is chained already");
            return Err(io_error(head_path, error));
        }
        let mut text = String::new();
        let mut head = Head::default();
        for event in events {
            let record = next_record(&head, event)?;
            text.push_str(&serde_json::to_string(&record)?);
            text.push('\n');
            head = Head {
                seq: record.seq,
                hash: record.hash,
            };
        }
        replace(path, text.as_bytes()).map_err(|e| io_error(path, e))?;
        write_head(head_path, &head)
    }
}

fn io_error(path: &Path, source: io::Error) -> ChainError {
    ChainError::Io {
        path: path.display().to_string(),
        source,
    }
}

/// Read and check a locked log. Returns the records and their length in bytes.
fn load<T: Serialize + DeserializeOwned>(
    path: &Path,
    head_path: &Path,
    file: &mut File,
) -> Result<(Vec<Record<T>>, u64), ChainError> {
    let (text, length) = lines::read_complete(file).map_err(|e| io_error(path, e))?;
    let mut records = Vec::new();
    for (index, line) in text.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let record = serde_json::from_str(line).map_err(|e| ChainError::Corrupt {
            path: path.display().to_string(),
            line: index + 1,
            reason: e.to_string(),
        })?;
        records.push(record);
    }
    verify_records(&records)?;
    check_head(head_path, &records)?;
    Ok((records, length))
}

/// Compare the records with the head file.
///
/// The head is written right after its record, so a crash leaves the log one
/// record ahead at most. More than that was not written by Solum.
fn check_head<T>(head_path: &Path, records: &[Record<T>]) -> Result<(), ChainError> {
    let text = match fs::read_to_string(head_path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if !records.is_empty() {
                tracing::warn!(
                    head = %head_path.display(),
                    records = records.len(),
                    "no head file: cannot tell whether the log was cut short or replaced"
                );
            }
            return Ok(());
        }
        Err(e) => return Err(io_error(head_path, e)),
    };
    let head: Head = serde_json::from_str(&text).map_err(|e| ChainError::Corrupt {
        path: head_path.display().to_string(),
        line: 1,
        reason: e.to_string(),
    })?;
    head.is_in(records)?;
    let extra = records.len() as u64 - head.seq;
    if extra > 1 {
        return Err(ChainError::ChainBroken {
            seq: head.seq + 1,
            reason: format!("{extra} records follow the last one that was written"),
        });
    }
    Ok(())
}

fn write_head(path: &Path, head: &Head) -> Result<(), ChainError> {
    let text = serde_json::to_string(head)? + "\n";
    replace(path, text.as_bytes()).map_err(|e| io_error(path, e))
}

/// Replace a file so that a crash leaves either the old or the new content.
fn replace(path: &Path, content: &[u8]) -> io::Result<()> {
    let temporary = lines::suffixed(path, ".tmp");
    let mut file = File::create(&temporary)?;
    file.write_all(content)?;
    file.sync_all()?;
    fs::rename(&temporary, path)?;
    lines::sync_directory(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Log {
        dir: tempfile::TempDir,
    }

    impl Log {
        fn new(events: &[&str]) -> Self {
            let log = Self {
                dir: tempfile::tempdir().unwrap(),
            };
            let mut chain = log.open().unwrap();
            for event in events {
                chain.append(event.to_string()).unwrap();
            }
            log
        }

        fn path(&self) -> PathBuf {
            self.dir.path().join("log.jsonl")
        }

        fn head_path(&self) -> PathBuf {
            ChainFile::<String>::default_head_path(&self.path())
        }

        fn open(&self) -> Result<ChainFile<String>, ChainError> {
            Ok(ChainFile::open(self.path(), self.head_path(), u64::MAX)?.0)
        }

        fn lines(&self) -> Vec<String> {
            let text = fs::read_to_string(self.path()).unwrap();
            text.lines().map(|line| format!("{line}\n")).collect()
        }

        fn is_broken(&self) -> bool {
            matches!(self.open(), Err(ChainError::ChainBroken { .. }))
        }
    }

    #[test]
    fn cut_replaced_or_deleted_logs_are_noticed() {
        let log = Log::new(&["a", "b", "c"]);
        let lines = log.lines();
        fs::write(log.path(), lines[..2].concat()).unwrap();
        assert!(log.is_broken(), "last record cut off");

        let other = Log::new(&["x", "y", "z", "w"]);
        fs::copy(other.path(), log.path()).unwrap();
        assert!(log.is_broken(), "consistent chain, other content");

        fs::remove_file(log.path()).unwrap();
        assert!(log.is_broken(), "deleted");
    }

    #[test]
    fn forged_records_after_the_head_are_noticed() {
        let log = Log::new(&["a"]);
        let head = fs::read(log.head_path()).unwrap();
        let mut chain = log.open().unwrap();
        for event in ["b", "c"] {
            chain.append(event.into()).unwrap();
        }
        fs::write(log.head_path(), head).unwrap();
        assert!(log.is_broken());
    }

    #[test]
    fn a_crash_between_record_and_head_is_fine() {
        let log = Log::new(&["a"]);
        let head = fs::read(log.head_path()).unwrap();
        log.open().unwrap().append("b".into()).unwrap();
        fs::write(log.head_path(), head).unwrap();
        let mut chain = log.open().unwrap();
        assert_eq!(chain.append("c".into()).unwrap().0.seq, 3);
        assert_eq!(log.open().unwrap().read().unwrap().len(), 3);
    }

    #[test]
    fn changes_under_a_running_process_are_refused() {
        let log = Log::new(&["a", "b", "c"]);
        let mut chain = log.open().unwrap();
        fs::write(log.path(), log.lines()[..1].concat()).unwrap();
        assert!(chain.append("d".into()).is_err());
        assert!(chain.read().is_err());
        fs::remove_file(log.path()).unwrap();
        assert!(chain.append("d".into()).is_err());
        assert!(!log.path().exists(), "must not start a new log");
    }

    #[test]
    fn two_writers_share_one_chain() {
        let log = Log::new(&["a"]);
        let (mut one, mut two) = (log.open().unwrap(), log.open().unwrap());
        two.append("b".into()).unwrap();
        two.append("c".into()).unwrap();
        let (record, others) = one.append("d".into()).unwrap();
        assert_eq!(record.seq, 4);
        let others: Vec<String> = others.into_iter().map(|r| r.event).collect();
        assert_eq!(others, ["b", "c"]);
        assert_eq!(two.append("e".into()).unwrap().0.seq, 5);
        assert_eq!(log.open().unwrap().head().seq, 5);
    }

    #[test]
    fn concurrent_appends_stay_in_order() {
        let log = Log::new(&[]);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    let mut chain = log.open().unwrap();
                    for _ in 0..10 {
                        chain.append("x".into()).unwrap();
                        log.open().unwrap();
                    }
                });
            }
        });
        assert_eq!(log.open().unwrap().head().seq, 40);
    }

    #[test]
    fn a_failed_head_write_takes_the_record_back() {
        let log = Log::new(&["a"]);
        let mut chain = log.open().unwrap();
        let blocker = lines::suffixed(&log.head_path(), ".tmp");
        fs::create_dir(&blocker).unwrap();
        assert!(chain.append("b".into()).is_err());
        assert_eq!(log.lines().len(), 1);
        fs::remove_dir(&blocker).unwrap();
        assert_eq!(chain.append("b".into()).unwrap().0.seq, 2);
    }
}
