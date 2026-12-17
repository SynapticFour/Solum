//! Crypt4GH envelopes for façade JSONL lines (FHIR / subject-link / dead-letter).

use serde::de::DeserializeOwned;
use serde::Serialize;
use solum_core::crypto::{
    decrypt_field, encrypt_field, Crypt4ghKeyProvider, EncryptedField, FieldCategoryGate, KeyRef,
};
use solum_core::{jsonl_segments, rotate_jsonl_if_needed};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;

pub const FHIR_STORE_CATEGORY: &str = "fhir_resource";
pub const SUBJECT_LINK_CATEGORY: &str = "subject_link";

/// Read every record of an encrypted JSONL store, rotated segments first.
/// Creates the live file if there is none.
pub fn read_records<T: DeserializeOwned>(
    store: &str,
    path: &Path,
    provider: &impl Crypt4ghKeyProvider,
    key_ref: &KeyRef,
) -> Result<Vec<T>, String> {
    let failed = |e: std::io::Error| format!("{store} {}: {e}", path.display());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(failed)?;
    }
    let mut records = Vec::new();
    for segment in jsonl_segments(path).map_err(failed)? {
        for line in BufReader::new(File::open(&segment).map_err(failed)?).lines() {
            let line = line.map_err(failed)?;
            if line.trim().is_empty() {
                continue;
            }
            let field: EncryptedField = serde_json::from_str(&line).map_err(|e| {
                format!("{store}: plaintext or corrupt line (Crypt4GH envelope required): {e}")
            })?;
            records.push(decrypt_store_json(provider, &field, key_ref)?);
        }
    }
    if !path.exists() {
        File::create(path).map_err(failed)?;
    }
    Ok(records)
}

/// Encrypt `value` and append it durably.
pub fn append_record(
    store: &str,
    path: &Path,
    provider: &impl Crypt4ghKeyProvider,
    categories: &[String],
    key_ref: &KeyRef,
    category: &str,
    value: &impl Serialize,
) -> Result<(), String> {
    let field = encrypt_store_json(provider, categories, key_ref, category, value)?;
    let line = serde_json::to_string(&field).map_err(|e| e.to_string())?;
    rotate_jsonl_if_needed(path, line.len() as u64 + 1)?;
    let failed = |e: std::io::Error| format!("{store} append {}: {e}", path.display());
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(failed)?;
    writeln!(file, "{line}").map_err(failed)?;
    file.sync_all().map_err(failed)
}

pub fn encrypt_store_json(
    provider: &impl Crypt4ghKeyProvider,
    categories: &[String],
    key_ref: &KeyRef,
    category: &str,
    value: &impl Serialize,
) -> Result<EncryptedField, String> {
    let gate = FieldCategoryGate::new(categories);
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    encrypt_field(&gate, provider, category, &bytes, key_ref).map_err(|e| e.to_string())
}

pub fn decrypt_store_json<T: DeserializeOwned>(
    provider: &impl Crypt4ghKeyProvider,
    field: &EncryptedField,
    key_ref: &KeyRef,
) -> Result<T, String> {
    let bytes = decrypt_field(provider, field, key_ref).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}
