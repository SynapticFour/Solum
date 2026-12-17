//! File-backed subject bridge store (H3.3) — Crypt4GH JSONL.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use solum_core::crypto::{Crypt4ghKeyProvider, KeyRef};
use solum_openehr::ehr_id_is_safe;

use crate::store_crypto::{append_record, read_records, SUBJECT_LINK_CATEGORY};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubjectLink {
    /// Canonical Solum clinical subject pseudonym.
    pub solum_subject_id: String,
    /// Optional Ferrum DRS object id (genomic).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ferrum_drs_id: Option<String>,
    /// Optional BRA Phenopacket id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phenopacket_id: Option<String>,
    /// Optional openEHR EHR id when Track B is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ehr_id: Option<String>,
}

impl SubjectLink {
    /// A link without any partner ids yet.
    pub fn new(solum_subject_id: impl Into<String>) -> Self {
        Self {
            solum_subject_id: solum_subject_id.into(),
            ferrum_drs_id: None,
            phenopacket_id: None,
            ehr_id: None,
        }
    }
}

/// Why a link was not stored.
#[derive(Debug, PartialEq, Eq)]
pub enum SubjectLinkError {
    /// The EHR id is malformed.
    InvalidEhrId,
    /// The subject already has another EHR.
    SubjectHasEhr,
    /// The EHR belongs, or once belonged, to another subject.
    EhrTaken,
    Store(String),
}

#[derive(Debug)]
pub struct SubjectLinkStore {
    path: PathBuf,
    current: HashMap<String, SubjectLink>,
    /// EHR id → the first subject it was linked to. Never reassigned.
    ehr_owner: HashMap<String, String>,
    key_ref: KeyRef,
    categories: Vec<String>,
}

impl SubjectLinkStore {
    pub fn open(
        path: impl AsRef<Path>,
        provider: &impl Crypt4ghKeyProvider,
        key_ref: KeyRef,
        categories: Vec<String>,
    ) -> Result<Self, String> {
        let mut store = Self {
            path: path.as_ref().to_path_buf(),
            current: HashMap::new(),
            ehr_owner: HashMap::new(),
            key_ref,
            categories,
        };
        let links: Vec<SubjectLink> =
            read_records("subject-link", &store.path, provider, &store.key_ref)?;
        for link in links {
            store.remember(link);
        }
        Ok(store)
    }

    fn remember(&mut self, link: SubjectLink) {
        if let Some(ehr_id) = &link.ehr_id {
            self.ehr_owner
                .entry(ehr_id.clone())
                .or_insert_with(|| link.solum_subject_id.clone());
        }
        self.current.insert(link.solum_subject_id.clone(), link);
    }

    /// Merge `link` into the stored one: an absent field keeps its value. A
    /// subject keeps its EHR, and an EHR keeps its subject.
    pub fn upsert(
        &mut self,
        provider: &impl Crypt4ghKeyProvider,
        link: &SubjectLink,
    ) -> Result<SubjectLink, SubjectLinkError> {
        let subject = &link.solum_subject_id;
        let mut merged = self
            .current
            .get(subject)
            .cloned()
            .unwrap_or_else(|| SubjectLink::new(subject));
        if let Some(ehr_id) = &link.ehr_id {
            if !ehr_id_is_safe(ehr_id) {
                return Err(SubjectLinkError::InvalidEhrId);
            }
            if self.ehr_owner.get(ehr_id).is_some_and(|o| o != subject) {
                return Err(SubjectLinkError::EhrTaken);
            }
            if merged.ehr_id.as_ref().is_some_and(|own| own != ehr_id) {
                return Err(SubjectLinkError::SubjectHasEhr);
            }
            merged.ehr_id = Some(ehr_id.clone());
        }
        for (field, new) in [
            (&mut merged.ferrum_drs_id, &link.ferrum_drs_id),
            (&mut merged.phenopacket_id, &link.phenopacket_id),
        ] {
            if new.is_some() {
                field.clone_from(new);
            }
        }
        append_record(
            "subject-link",
            &self.path,
            provider,
            &self.categories,
            &self.key_ref,
            SUBJECT_LINK_CATEGORY,
            &merged,
        )
        .map_err(SubjectLinkError::Store)?;
        self.remember(merged.clone());
        Ok(merged)
    }

    /// EHR of a subject, if one is linked.
    pub fn ehr_id(&self, solum_subject_id: &str) -> Option<&str> {
        self.current.get(solum_subject_id)?.ehr_id.as_deref()
    }

    pub fn get(&self, solum_subject_id: &str) -> Option<&SubjectLink> {
        self.current.get(solum_subject_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use solum_core::crypto::EphemeralTestKeyProvider;

    fn link(subject: &str, ehr_id: Option<&str>) -> SubjectLink {
        SubjectLink {
            ehr_id: ehr_id.map(str::to_string),
            ..SubjectLink::new(subject)
        }
    }

    #[test]
    fn an_ehr_never_changes_hands_and_survives_rotation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("links.jsonl");
        let key_ref = KeyRef::new("test/links");
        let mut keys = EphemeralTestKeyProvider::new();
        keys.generate_test_keypair(key_ref.clone()).unwrap();
        let open = || {
            let categories = vec![SUBJECT_LINK_CATEGORY.to_string()];
            SubjectLinkStore::open(&path, &keys, key_ref.clone(), categories).unwrap()
        };

        let mut store = open();
        store.upsert(&keys, &link("b", Some("ehr-b"))).unwrap();
        std::fs::rename(&path, dir.path().join("links.jsonl.1")).unwrap();

        let mut store = open();
        assert_eq!(store.ehr_id("b"), Some("ehr-b"));
        // A later upsert without the id keeps it.
        let kept = store.upsert(&keys, &link("b", None)).unwrap();
        assert_eq!(kept.ehr_id.as_deref(), Some("ehr-b"));
        for (candidate, error) in [
            (link("a", Some("ehr-b")), SubjectLinkError::EhrTaken),
            (link("b", Some("ehr-c")), SubjectLinkError::SubjectHasEhr),
            (link("a", Some("../x")), SubjectLinkError::InvalidEhrId),
        ] {
            assert_eq!(store.upsert(&keys, &candidate).unwrap_err(), error);
        }
        assert_eq!(store.ehr_id("a"), None);
    }
}
