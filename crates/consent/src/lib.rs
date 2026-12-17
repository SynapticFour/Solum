//! Consent and access-rights engine for Solum.
//!
//! `solum_profiles::ConsentPolicy` declares **what** a jurisdiction profile
//! requires (workflow variant, required purposes). This crate implements
//! the **runtime state machine**: recording grants and revocations per
//! `(subject, purpose)`, answering "is this access currently consented?",
//! and persisting full history — not just current state — so the EEHRxF
//! individual rights referenced in `docs/roadmap.md` (access, who accessed,
//! onward sharing, rectification) are answerable, not merely enforced.
//!
//! Consent changes should also be emitted as `solum_audit::AuditEvent`s by
//! the caller (e.g. `solum-core`); this crate owns consent *state*, not
//! audit *storage* — see `docs/architecture.md` for the crate boundary.
//!
//! No clinical interpretation happens here — this is purpose/subject
//! bookkeeping only (MDCG boundary, see `CONTRIBUTING.md`).

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use solum_chain::{lines, ChainError, ChainFile};
use solum_profiles::{ConsentWorkflow, JurisdictionProfile};
use thiserror::Error;
use uuid::Uuid;

/// One purpose-scoped consent decision by a data subject.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConsentRecord {
    pub id: Uuid,
    pub subject_id: String,
    pub purpose: String,
    /// Data categories this decision covers (typically a subset of a
    /// jurisdiction profile's `encryption.required_field_categories`).
    #[serde(default)]
    pub scope: Vec<String>,
    pub status: ConsentStatus,
    pub recorded_at: DateTime<Utc>,
    /// Who recorded this decision: the subject themself, or an authorised
    /// actor (e.g. emergency-access override). Callers are responsible for
    /// also emitting a `consent.granted` / `consent.revoked` audit event —
    /// this crate does not write to `solum-audit` itself, to keep the two
    /// concerns independently testable.
    pub actor: String,
}

impl ConsentRecord {
    /// Build a grant for [`ConsentStore::commit`].
    pub fn grant(
        subject_id: impl Into<String>,
        purpose: impl Into<String>,
        scope: Vec<String>,
        actor: impl Into<String>,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            subject_id: subject_id.into(),
            purpose: purpose.into(),
            scope,
            status: ConsentStatus::Granted,
            recorded_at: Utc::now(),
            actor: actor.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsentStatus {
    Granted,
    Revoked,
}

#[derive(Debug, Error)]
pub enum ConsentError {
    #[error(
        "purpose '{purpose}' is not among the jurisdiction profile's required_purposes/optional_purposes {allowed:?}"
    )]
    PurposeNotRecognised {
        purpose: String,
        allowed: Vec<String>,
    },
    #[error("consent store: {0}")]
    Store(#[from] ChainError),
}

/// `SOLUM_CONSENT_HEAD`, or `<store>.head`.
fn head_path(path: &Path) -> PathBuf {
    std::env::var_os("SOLUM_CONSENT_HEAD")
        .filter(|value| !value.is_empty())
        .map_or_else(
            || ChainFile::<ConsentRecord>::default_head_path(path),
            PathBuf::from,
        )
}

#[derive(Debug)]
enum Backing {
    Chained(ChainFile<ConsentRecord>),
    /// A store from Solum 0.1.4 or older, without a chain. The first write
    /// converts it.
    Plain(PathBuf),
}

/// Append-only, hash-chained consent history ([`solum_chain::ChainFile`]) with an
/// in-memory index of the last decision per `(subject_id, purpose)`.
///
/// Editing the file by hand, for example to take out a revocation, breaks the
/// chain or its head, and the store refuses to open. Decisions that another
/// process appends are picked up by [`Self::refresh`].
#[derive(Debug)]
pub struct ConsentStore {
    backing: Backing,
    /// subject_id → purpose → last decision. Nested maps avoid allocating a
    /// `(String, String)` key on every lookup.
    current: HashMap<String, HashMap<String, ConsentRecord>>,
    history: Vec<ConsentRecord>,
}

impl ConsentStore {
    /// Open a consent history file at `path`, replaying all prior decisions to
    /// rebuild current state. Does not write; the first decision creates a
    /// missing file.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, ConsentError> {
        let path = path.as_ref();
        let head_path = head_path(path);
        let (backing, records) = match plain_records(path, &head_path)? {
            Some(records) => (Backing::Plain(path.to_path_buf()), records),
            None => {
                let (chain, records) = ChainFile::open(path, head_path, u64::MAX)?;
                let records = records.into_iter().map(|r| r.event).collect();
                (Backing::Chained(chain), records)
            }
        };
        let mut store = Self {
            backing,
            current: HashMap::new(),
            history: Vec::new(),
        };
        for record in records {
            store.remember(record);
        }
        Ok(store)
    }

    fn remember(&mut self, record: ConsentRecord) {
        self.current
            .entry(record.subject_id.clone())
            .or_default()
            .insert(record.purpose.clone(), record.clone());
        self.history.push(record);
    }

    /// Pick up decisions that another process recorded since the last call.
    /// Call it before relying on a grant: a revocation may have come in.
    pub fn refresh(&mut self) -> Result<(), ConsentError> {
        if let Backing::Chained(chain) = &mut self.backing {
            for record in chain.refresh()? {
                self.remember(record.event);
            }
        }
        Ok(())
    }

    /// Store a decision from [`ConsentRecord::grant`] or [`Self::revocation`]. It
    /// takes effect when this returns `Ok`.
    pub fn commit(&mut self, record: ConsentRecord) -> Result<(), ConsentError> {
        if let Backing::Plain(path) = &self.backing {
            let chain = convert(path, &self.history)?;
            self.backing = Backing::Chained(chain);
        }
        let Backing::Chained(chain) = &mut self.backing else {
            unreachable!("converted above");
        };
        let (_, others) = chain.append(record.clone())?;
        for other in others {
            self.remember(other.event);
        }
        self.remember(record);
        Ok(())
    }

    /// Record a grant. Returns the new record.
    pub fn grant(
        &mut self,
        subject_id: impl Into<String>,
        purpose: impl Into<String>,
        scope: Vec<String>,
        actor: impl Into<String>,
    ) -> Result<ConsentRecord, ConsentError> {
        let record = ConsentRecord::grant(subject_id, purpose, scope, actor);
        self.commit(record.clone())?;
        Ok(record)
    }

    /// Record a revocation (EEHRxF individual right). Idempotent by design:
    /// revoking an already-revoked or never-granted purpose still writes a
    /// history entry, because Annex II expects a complete trail of the
    /// *attempt*, not just the resulting state.
    pub fn revoke(
        &mut self,
        subject_id: impl Into<String>,
        purpose: impl Into<String>,
        actor: impl Into<String>,
    ) -> Result<ConsentRecord, ConsentError> {
        let record = self.revocation(subject_id, purpose, actor);
        self.commit(record.clone())?;
        Ok(record)
    }

    /// Build a revocation for [`Self::commit`]. It keeps the scope of the grant.
    pub fn revocation(
        &self,
        subject_id: impl Into<String>,
        purpose: impl Into<String>,
        actor: impl Into<String>,
    ) -> ConsentRecord {
        let subject_id = subject_id.into();
        let purpose = purpose.into();
        let scope = self
            .current
            .get(subject_id.as_str())
            .and_then(|m| m.get(purpose.as_str()))
            .map(|r| r.scope.clone())
            .unwrap_or_default();
        ConsentRecord {
            id: Uuid::new_v4(),
            subject_id,
            purpose,
            scope,
            status: ConsentStatus::Revoked,
            recorded_at: Utc::now(),
            actor: actor.into(),
        }
    }

    /// Current status, if any decision has been recorded for this
    /// `(subject_id, purpose)` pair.
    pub fn status(&self, subject_id: &str, purpose: &str) -> Option<ConsentStatus> {
        self.current
            .get(subject_id)
            .and_then(|m| m.get(purpose))
            .map(|r| r.status)
    }

    /// Whether access for `purpose` is currently consented for `subject_id`.
    /// Absence of any record is treated as **not granted** — fail closed.
    pub fn is_granted(&self, subject_id: &str, purpose: &str) -> bool {
        matches!(
            self.status(subject_id, purpose),
            Some(ConsentStatus::Granted)
        )
    }

    /// Current decision record for `(subject_id, purpose)`, if any.
    pub fn current_record(&self, subject_id: &str, purpose: &str) -> Option<&ConsentRecord> {
        self.current.get(subject_id).and_then(|m| m.get(purpose))
    }

    /// Active grant covers `category` when status is Granted and either the
    /// grant's `scope` is empty (purpose-level consent) or contains `category`.
    pub fn is_granted_for_category(&self, subject_id: &str, purpose: &str, category: &str) -> bool {
        match self.current_record(subject_id, purpose) {
            Some(r) if r.status == ConsentStatus::Granted => {
                r.scope.is_empty() || r.scope.iter().any(|s| s == category)
            }
            _ => false,
        }
    }

    /// Full decision history for one subject, in recorded order — backs the
    /// EEHRxF "access, who accessed, onward sharing" transparency right.
    pub fn history_for_subject(
        &self,
        subject_id: &str,
    ) -> Result<Vec<ConsentRecord>, ConsentError> {
        Ok(self
            .history
            .iter()
            .filter(|r| r.subject_id == subject_id)
            .cloned()
            .collect())
    }
}

/// Records of a store without a chain, or `None` if it is chained, empty or new.
fn plain_records(
    path: &Path,
    head_path: &Path,
) -> Result<Option<Vec<ConsentRecord>>, ConsentError> {
    if head_path.exists() || !path.exists() {
        return Ok(None);
    }
    let io = |source| ChainError::Io {
        path: path.display().to_string(),
        source,
    };
    let mut records = Vec::new();
    for (index, line) in lines::read(path).map_err(io)?.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str(line) {
            Ok(record) => records.push(record),
            // Not even the first line is a bare record: leave it to the chain.
            Err(_) if records.is_empty() => return Ok(None),
            Err(e) => {
                return Err(ConsentError::Store(ChainError::Corrupt {
                    path: path.display().to_string(),
                    line: index + 1,
                    reason: e.to_string(),
                }))
            }
        }
    }
    Ok((!records.is_empty()).then_some(records))
}

/// Give a plain store a chain. The old file stays next to it as
/// `<store>.before-chain`.
fn convert(
    path: &Path,
    history: &[ConsentRecord],
) -> Result<ChainFile<ConsentRecord>, ConsentError> {
    let mut backup = path.as_os_str().to_owned();
    backup.push(".before-chain");
    std::fs::copy(path, &backup).map_err(|source| ChainError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let head_path = head_path(path);
    ChainFile::convert(path, &head_path, history.to_vec())?;
    tracing::warn!(
        store = %path.display(),
        records = history.len(),
        "consent store from an older Solum: added a hash chain"
    );
    Ok(ChainFile::open(path, head_path, u64::MAX)?.0)
}

/// Validate that `purpose` is one the active jurisdiction profile
/// recognises (`required_purposes` ∪ `optional_purposes`). Call before
/// [`ConsentStore::grant`] so an unrecognised purpose fails before it is
/// persisted, not after.
pub fn validate_purpose(profile: &JurisdictionProfile, purpose: &str) -> Result<(), ConsentError> {
    let recognised = profile
        .consent
        .required_purposes
        .iter()
        .chain(profile.consent.optional_purposes.iter())
        .any(|p| p == purpose);
    if recognised {
        Ok(())
    } else {
        let allowed: Vec<String> = profile
            .consent
            .required_purposes
            .iter()
            .chain(profile.consent.optional_purposes.iter())
            .cloned()
            .collect();
        Err(ConsentError::PurposeNotRecognised {
            purpose: purpose.to_string(),
            allowed,
        })
    }
}

/// Whether this crate's record-keeping model can back a given
/// [`ConsentWorkflow`] variant. Grant/revoke + purpose binding is the
/// shared state machine for all four variants; workflow-specific UX
/// (witness capture, dynamic re-consent prompts) remains a caller concern.
pub fn supports_workflow(_workflow: &ConsentWorkflow) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store() -> (tempfile::TempDir, ConsentStore) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("consent.jsonl");
        let store = ConsentStore::open(&path).unwrap();
        (dir, store)
    }

    #[test]
    fn grant_then_query() {
        let (_dir, mut store) = temp_store();
        store
            .grant(
                "patient/42",
                "care_provision",
                vec!["patient_summary".into()],
                "practitioner/7",
            )
            .unwrap();
        assert!(store.is_granted("patient/42", "care_provision"));
        assert!(!store.is_granted("patient/42", "secondary_use_hdab"));
    }

    #[test]
    fn revoke_flips_status() {
        let (_dir, mut store) = temp_store();
        store
            .grant("patient/42", "care_provision", vec![], "patient/42")
            .unwrap();
        assert!(store.is_granted("patient/42", "care_provision"));

        store
            .revoke("patient/42", "care_provision", "patient/42")
            .unwrap();
        assert!(!store.is_granted("patient/42", "care_provision"));
        assert_eq!(
            store.status("patient/42", "care_provision"),
            Some(ConsentStatus::Revoked)
        );
    }

    #[test]
    fn unknown_subject_purpose_is_not_granted() {
        let (_dir, store) = temp_store();
        assert!(!store.is_granted("patient/999", "care_provision"));
    }

    #[test]
    fn revoking_ungranted_purpose_still_records_history() {
        let (_dir, mut store) = temp_store();
        store
            .revoke("patient/42", "care_provision", "practitioner/7")
            .unwrap();
        let history = store.history_for_subject("patient/42").unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].status, ConsentStatus::Revoked);
    }

    #[test]
    fn state_survives_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("consent.jsonl");
        {
            let mut store = ConsentStore::open(&path).unwrap();
            store
                .grant("patient/42", "care_provision", vec![], "patient/42")
                .unwrap();
        }
        let store = ConsentStore::open(&path).unwrap();
        assert!(store.is_granted("patient/42", "care_provision"));
    }

    #[test]
    fn a_revocation_cannot_be_taken_out() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("consent.jsonl");
        let mut store = ConsentStore::open(&path).unwrap();
        store.grant("p", "care_provision", vec![], "a").unwrap();
        let granted = std::fs::read(&path).unwrap();
        store.revoke("p", "care_provision", "a").unwrap();
        std::fs::write(&path, granted).unwrap();
        assert!(store.refresh().is_err());
        assert!(ConsentStore::open(&path).is_err());
    }

    #[test]
    fn revocation_by_another_process_is_picked_up() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("consent.jsonl");
        let mut one = ConsentStore::open(&path).unwrap();
        one.grant("p", "care_provision", vec![], "a").unwrap();
        let mut two = ConsentStore::open(&path).unwrap();
        two.revoke("p", "care_provision", "a").unwrap();
        one.refresh().unwrap();
        assert!(!one.is_granted("p", "care_provision"));
    }

    #[test]
    fn old_store_gets_a_chain_with_the_first_decision() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("consent.jsonl");
        let old: String = ["p", "q"]
            .map(|s| ConsentRecord::grant(s, "care_provision", vec![], "a"))
            .map(|record| serde_json::to_string(&record).unwrap() + "\n")
            .concat();
        std::fs::write(&path, &old).unwrap();

        let mut store = ConsentStore::open(&path).unwrap();
        assert!(store.is_granted("p", "care_provision"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
        store.revoke("p", "care_provision", "a").unwrap();

        let store = ConsentStore::open(&path).unwrap();
        assert!(!store.is_granted("p", "care_provision"));
        assert!(store.is_granted("q", "care_provision"));
        let backup = dir.path().join("consent.jsonl.before-chain");
        assert_eq!(std::fs::read_to_string(backup).unwrap(), old);
        // Putting the old file back does not work any more.
        std::fs::write(&path, old).unwrap();
        assert!(ConsentStore::open(&path).is_err());
    }

    #[test]
    fn history_orders_multiple_decisions() {
        let (_dir, mut store) = temp_store();
        store
            .grant("patient/42", "care_provision", vec![], "patient/42")
            .unwrap();
        store
            .revoke("patient/42", "care_provision", "patient/42")
            .unwrap();
        store
            .grant("patient/42", "care_provision", vec![], "patient/42")
            .unwrap();

        let history = store.history_for_subject("patient/42").unwrap();
        assert_eq!(history.len(), 3);
        assert_eq!(history[0].status, ConsentStatus::Granted);
        assert_eq!(history[1].status, ConsentStatus::Revoked);
        assert_eq!(history[2].status, ConsentStatus::Granted);
        assert!(store.is_granted("patient/42", "care_provision"));
    }

    #[test]
    fn validate_purpose_against_profile() {
        let toml = r#"
schema_version = 1
[meta]
profile = "test"
jurisdiction = "EU"
description = "test"
[encryption]
required_field_categories = ["patient_summary"]
allowed_key_custody = ["customer_held"]
[audit]
mandatory_events = ["access.granted"]
[retention]
default_retention_days = 3650
audit_log_retention_days = 3650
[storage]
allowed_regions = ["EU"]
enforce_residency = true
[consent]
workflow = "gdpr_granular"
required_purposes = ["care_provision"]
"#;
        let profile = solum_profiles::parse_profile_str(toml, "test").unwrap();
        assert!(validate_purpose(&profile, "care_provision").is_ok());
        let err = validate_purpose(&profile, "marketing").expect_err("must reject");
        assert!(matches!(err, ConsentError::PurposeNotRecognised { .. }));
    }
}
