//! Persistent, tamper-evident audit storage.
//!
//! [`crate::AuditLog`] is in-memory only and loses everything on process
//! exit — not sufficient for Annex II "comprehensive access log" retention
//! (the `eu-ehds` profile requires a 10-year audit floor). [`FileAuditStore`]
//! appends every event to a hash-chained JSON-lines log and keeps the head of
//! the chain in a second file ([`solum_chain::ChainFile`]). Editing, deleting or
//! reordering records breaks the chain; a log that was cut short, replaced or
//! deleted no longer matches the head.
//!
//! This is **tamper-evidence**, not a cryptographic signature — there is no
//! private key and no non-repudiation claim, and whoever can write both files
//! can forge a matching pair. `SOLUM_AUDIT_HEAD` puts the head elsewhere.
//! Signing / attestation is HELIOS's job (see `docs/helios.md`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use solum_chain::{ChainFile, Head, Record};

use crate::AuditEvent;

pub use solum_chain::{ChainError as AuditStoreError, GENESIS_HASH};

/// One persisted, hash-chained audit record.
pub type AuditRecord = Record<AuditEvent>;

/// Default audit-file cap (512 MiB). Override with `SOLUM_AUDIT_MAX_BYTES`.
pub const DEFAULT_AUDIT_MAX_BYTES: u64 = 512 * 1024 * 1024;

fn audit_max_bytes() -> u64 {
    std::env::var("SOLUM_AUDIT_MAX_BYTES")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| n > 0)
        .unwrap_or(DEFAULT_AUDIT_MAX_BYTES)
}

/// `SOLUM_AUDIT_HEAD`, or `<log>.head`.
fn head_path(path: &Path) -> PathBuf {
    std::env::var_os("SOLUM_AUDIT_HEAD")
        .filter(|value| !value.is_empty())
        .map_or_else(
            || ChainFile::<AuditEvent>::default_head_path(path),
            PathBuf::from,
        )
}

/// Append-only, hash-chained audit log.
#[derive(Debug)]
pub struct FileAuditStore {
    chain: ChainFile<AuditEvent>,
}

impl FileAuditStore {
    /// Open an audit log, check its chain and compare it with the head file.
    /// Does not write; the first [`Self::append`] creates a missing log.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, AuditStoreError> {
        Self::open_with_limit(path, audit_max_bytes())
    }

    /// Same as [`Self::open`] with an explicit byte cap (tests / operators).
    pub fn open_with_limit(
        path: impl AsRef<Path>,
        max_bytes: u64,
    ) -> Result<Self, AuditStoreError> {
        let path = path.as_ref();
        let (chain, _) = ChainFile::open(path, head_path(path), max_bytes)?;
        Ok(Self { chain })
    }

    /// Append one event to the chain. Fsync'd before returning, so a
    /// successful return means the record survives a process crash. On an error
    /// the log is as before.
    pub fn append(&mut self, event: AuditEvent) -> Result<AuditRecord, AuditStoreError> {
        Ok(self.chain.append(event)?.0)
    }

    /// [`Self::verify_chain`], returning number and hash of the last record.
    /// Compare it with a copy kept elsewhere to detect a log that was replaced
    /// together with its head file.
    pub fn verified_head(&self) -> Result<Head, AuditStoreError> {
        Ok(self
            .read_all()?
            .pop()
            .map_or_else(Head::default, |last| Head {
                seq: last.seq,
                hash: last.hash,
            }))
    }

    /// Read every record back, in append order, after checking the chain.
    pub fn read_all(&self) -> Result<Vec<AuditRecord>, AuditStoreError> {
        self.chain.read()
    }

    /// Replay the full chain from disk and confirm no record was altered,
    /// reordered, or deleted since it was appended. This is the "log
    /// review" capability Annex II expects an operator to be able to run.
    ///
    /// [`Self::open`] already runs this check; calling it again re-reads the file.
    pub fn verify_chain(&self) -> Result<(), AuditStoreError> {
        self.read_all().map(|_| ())
    }

    /// Export the full chain as a HELIOS-oriented JSON envelope. The chain
    /// (`prev_hash`/`hash` per record) is included so a downstream evidence
    /// tool can verify integrity without re-deriving it from `AuditEvent`
    /// alone.
    pub fn export_helios_json(&self) -> Result<String, AuditStoreError> {
        let records = self.read_all()?;
        let envelope = HeliosChainEnvelope {
            format: "solum-audit-helios-chain-v1",
            generator: "solum-audit",
            record_count: records.len(),
            records,
        };
        Ok(serde_json::to_string_pretty(&envelope)?)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HeliosChainEnvelope {
    format: &'static str,
    generator: &'static str,
    record_count: usize,
    records: Vec<AuditRecord>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AuditOutcome;
    use chrono::Utc;

    fn sample_event(kind: &str) -> AuditEvent {
        AuditEvent {
            event_type: kind.into(),
            timestamp: Utc::now(),
            actor: "practitioner/123".into(),
            data_category: Some("patient_summary".into()),
            outcome: AuditOutcome::Success,
            details: Default::default(),
        }
    }

    #[test]
    fn appends_and_chains_records() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audit.jsonl");
        let mut store = FileAuditStore::open(&path).unwrap();

        let r1 = store.append(sample_event("access.granted")).unwrap();
        let r2 = store.append(sample_event("data.read")).unwrap();

        assert_eq!(r1.seq, 1);
        assert_eq!(r1.prev_hash, GENESIS_HASH);
        assert_eq!(r2.seq, 2);
        assert_eq!(r2.prev_hash, r1.hash);
        assert!(store.verify_chain().is_ok());
    }

    #[test]
    fn recovers_chain_state_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audit.jsonl");

        {
            let mut store = FileAuditStore::open(&path).unwrap();
            store.append(sample_event("access.granted")).unwrap();
        }

        let mut store = FileAuditStore::open(&path).unwrap();
        let r2 = store.append(sample_event("data.read")).unwrap();
        assert_eq!(r2.seq, 2, "sequence must continue across reopen");
        assert!(store.verify_chain().is_ok());
    }

    #[test]
    fn detects_tampering() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audit.jsonl");
        let mut store = FileAuditStore::open(&path).unwrap();
        store.append(sample_event("access.granted")).unwrap();
        store.append(sample_event("data.read")).unwrap();

        // Tamper: rewrite the file with an altered actor on the first record.
        let contents = std::fs::read_to_string(&path).unwrap();
        let tampered = contents.replacen("practitioner/123", "practitioner/999", 1);
        std::fs::write(&path, tampered).unwrap();

        let err = FileAuditStore::open(&path).expect_err("tampering must be detected on open");
        assert!(matches!(err, AuditStoreError::ChainBroken { .. }));
    }

    #[test]
    fn detects_deleted_record() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audit.jsonl");
        let mut store = FileAuditStore::open(&path).unwrap();
        store.append(sample_event("access.granted")).unwrap();
        store.append(sample_event("data.read")).unwrap();
        store.append(sample_event("data.export")).unwrap();

        let contents = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = contents.lines().collect();
        // Drop the middle record, keep first and last — seq/prev_hash both break.
        let tampered = format!("{}\n{}\n", lines[0], lines[2]);
        std::fs::write(&path, tampered).unwrap();

        let err = FileAuditStore::open(&path).expect_err("deleted record must be detected on open");
        assert!(matches!(err, AuditStoreError::ChainBroken { .. }));
    }

    #[test]
    fn detects_missing_end_and_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audit.jsonl");
        let mut store = FileAuditStore::open(&path).unwrap();
        for kind in ["access.granted", "data.read", "data.export"] {
            store.append(sample_event(kind)).unwrap();
        }
        let contents = std::fs::read_to_string(&path).unwrap();
        let first = contents.lines().next().unwrap();
        std::fs::write(&path, format!("{first}\n")).unwrap();
        assert!(store.verify_chain().is_err());
        assert!(FileAuditStore::open(&path).is_err());
        std::fs::remove_file(&path).unwrap();
        assert!(FileAuditStore::open(&path).is_err());
    }

    #[test]
    fn exports_helios_chain_envelope() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audit.jsonl");
        let mut store = FileAuditStore::open(&path).unwrap();
        store.append(sample_event("access.granted")).unwrap();

        let json = store.export_helios_json().unwrap();
        assert!(json.contains("solum-audit-helios-chain-v1"));
        assert!(json.contains("access.granted"));
    }

    #[test]
    fn refuses_append_when_over_byte_cap() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audit.jsonl");
        {
            let mut store = FileAuditStore::open_with_limit(&path, u64::MAX).unwrap();
            store.append(sample_event("access.granted")).unwrap();
        }
        let len = std::fs::metadata(&path).unwrap().len();
        let mut store = FileAuditStore::open_with_limit(&path, len).unwrap();
        let err = store
            .append(sample_event("data.read"))
            .expect_err("append must fail when file is already at the byte cap");
        assert!(matches!(err, AuditStoreError::Capacity { .. }));
        assert!(store.verify_chain().is_ok());
    }
}
