//! File-backed FHIR resource store for H3.1 façade (encrypted JSONL).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use solum_core::crypto::{Crypt4ghKeyProvider, KeyRef};
use solum_core::fhir::{fhir_resource_type_allowed, ALLOWED_FHIR_RESOURCE_TYPES};

use crate::store_crypto::{append_record, read_records, FHIR_STORE_CATEGORY};

/// IPS-aligned resource types allowed on the H3.1 façade.
pub const ALLOWED_FHIR_TYPES: &[&str] = ALLOWED_FHIR_RESOURCE_TYPES;

pub fn fhir_type_allowed(resource_type: &str) -> bool {
    fhir_resource_type_allowed(resource_type)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredFhirResource {
    pub resource_type: String,
    pub id: String,
    pub resource: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ehr_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composition_uid: Option<String>,
}

#[derive(Debug)]
pub struct FhirStore {
    path: PathBuf,
    current: HashMap<String, HashMap<String, StoredFhirResource>>,
    key_ref: KeyRef,
    categories: Vec<String>,
}

impl FhirStore {
    pub fn open(
        path: impl AsRef<Path>,
        provider: &impl Crypt4ghKeyProvider,
        key_ref: KeyRef,
        categories: Vec<String>,
    ) -> Result<Self, String> {
        let path = path.as_ref().to_path_buf();
        let mut current: HashMap<String, HashMap<String, StoredFhirResource>> = HashMap::new();
        for entry in read_records::<StoredFhirResource>("fhir store", &path, provider, &key_ref)? {
            current
                .entry(entry.resource_type.clone())
                .or_default()
                .insert(entry.id.clone(), entry);
        }
        Ok(Self {
            path,
            current,
            key_ref,
            categories,
        })
    }

    pub fn upsert(
        &mut self,
        provider: &impl Crypt4ghKeyProvider,
        entry: &StoredFhirResource,
    ) -> Result<(), String> {
        append_record(
            "fhir store",
            &self.path,
            provider,
            &self.categories,
            &self.key_ref,
            FHIR_STORE_CATEGORY,
            entry,
        )?;
        self.current
            .entry(entry.resource_type.clone())
            .or_default()
            .insert(entry.id.clone(), entry.clone());
        Ok(())
    }

    pub fn get(&self, resource_type: &str, id: &str) -> Result<Option<StoredFhirResource>, String> {
        Ok(self
            .current
            .get(resource_type)
            .and_then(|m| m.get(id))
            .cloned())
    }
}
