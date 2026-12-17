// SPDX-License-Identifier: BUSL-1.1
//! Fields bound to the subject and category they were encrypted for.
//!
//! `EncryptedField::category` travels in clear and the caller names the subject,
//! so neither says whose data the ciphertext holds. A bound field carries both
//! inside the Crypt4GH payload. Decryption compares them with the subject and
//! category that consent was checked for and returns nothing on a mismatch.

use serde::{Deserialize, Serialize};

use crate::{
    decrypt_raw, encrypt_raw, Crypt4ghKeyProvider, CryptoError, EncryptedField, FieldCategoryGate,
    KeyRef, ENVELOPE_ALGORITHM,
};

/// [`EncryptedField::algorithm`] of a bound field.
pub const ENVELOPE_ALGORITHM_BOUND: &str = "crypt4gh-v1+bound-v1";

/// First bytes of the plaintext, before the length and the [`Binding`].
const MAGIC: &[u8; 8] = b"SOLUMBF1";

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Binding {
    subject_id: String,
    category: String,
}

/// Encrypt `plaintext` for `subject_id` and `category`.
pub fn encrypt_bound_field(
    gate: &FieldCategoryGate<'_>,
    provider: &impl Crypt4ghKeyProvider,
    subject_id: &str,
    category: &str,
    plaintext: &[u8],
    key_ref: &KeyRef,
) -> Result<EncryptedField, CryptoError> {
    let binding = serde_json::to_vec(&Binding {
        subject_id: subject_id.to_string(),
        category: category.to_string(),
    })
    .map_err(|e| CryptoError::Encrypt(e.to_string()))?;
    let length = u32::try_from(binding.len())
        .map_err(|_| CryptoError::Encrypt("subject or category too long".into()))?;

    let mut framed = Vec::with_capacity(MAGIC.len() + 4 + binding.len() + plaintext.len());
    framed.extend_from_slice(MAGIC);
    framed.extend_from_slice(&length.to_be_bytes());
    framed.extend_from_slice(&binding);
    framed.extend_from_slice(plaintext);

    encrypt_raw(
        gate,
        provider,
        category,
        &framed,
        key_ref,
        ENVELOPE_ALGORITHM_BOUND,
    )
}

/// Decrypt a field from [`encrypt_bound_field`]. Fails unless it was encrypted
/// for `subject_id` and for the category it is labelled with.
pub fn decrypt_bound_field(
    provider: &impl Crypt4ghKeyProvider,
    field: &EncryptedField,
    key_ref: &KeyRef,
    subject_id: &str,
) -> Result<Vec<u8>, CryptoError> {
    match field.algorithm.as_str() {
        ENVELOPE_ALGORITHM_BOUND => {}
        ENVELOPE_ALGORITHM => return Err(CryptoError::FieldUnbound),
        _ => return Err(CryptoError::InvalidEnvelope),
    }
    let mut framed = decrypt_raw(provider, field, key_ref)?;
    let (binding, start) = split_binding(&framed).ok_or(CryptoError::FieldUnbound)?;
    if binding.subject_id != subject_id || binding.category != field.category {
        return Err(CryptoError::FieldNotBound);
    }
    framed.drain(..start);
    Ok(framed)
}

fn split_binding(framed: &[u8]) -> Option<(Binding, usize)> {
    let rest = framed.strip_prefix(MAGIC.as_slice())?;
    let (length, rest) = rest.split_first_chunk::<4>()?;
    let length = usize::try_from(u32::from_be_bytes(*length)).ok()?;
    let binding = serde_json::from_slice(rest.get(..length)?).ok()?;
    Some((binding, MAGIC.len() + 4 + length))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{encrypt_field, EphemeralTestKeyProvider};

    fn setup() -> (EphemeralTestKeyProvider, KeyRef, Vec<String>) {
        let mut provider = EphemeralTestKeyProvider::new();
        let key_ref = KeyRef::new("test/bound");
        provider.generate_test_keypair(key_ref.clone()).unwrap();
        let categories = vec!["patient_summary".into(), "laboratory_results".into()];
        (provider, key_ref, categories)
    }

    #[test]
    fn opens_only_for_its_subject_and_category() {
        let (provider, key_ref, categories) = setup();
        let gate = FieldCategoryGate::new(&categories);
        for plain in [&b"secret"[..], b"", b"SOLUMBF1 looks like a header"] {
            let field = encrypt_bound_field(
                &gate,
                &provider,
                "patient/B",
                "laboratory_results",
                plain,
                &key_ref,
            )
            .unwrap();
            let open = |f: &EncryptedField, s: &str| decrypt_bound_field(&provider, f, &key_ref, s);
            assert_eq!(open(&field, "patient/B").unwrap(), plain);
            assert!(matches!(
                open(&field, "patient/A"),
                Err(CryptoError::FieldNotBound)
            ));
            let mut relabelled = field.clone();
            relabelled.category = "patient_summary".into();
            assert!(matches!(
                open(&relabelled, "patient/B"),
                Err(CryptoError::FieldNotBound)
            ));
        }
    }

    #[test]
    fn unbound_fields_stay_closed_whatever_their_label() {
        let (provider, key_ref, categories) = setup();
        let gate = FieldCategoryGate::new(&categories);
        let mut field =
            encrypt_field(&gate, &provider, "patient_summary", b"old", &key_ref).unwrap();
        for algorithm in [ENVELOPE_ALGORITHM, ENVELOPE_ALGORITHM_BOUND] {
            field.algorithm = algorithm.into();
            assert!(matches!(
                decrypt_bound_field(&provider, &field, &key_ref, "patient/A"),
                Err(CryptoError::FieldUnbound)
            ));
        }
    }
}
