# Cryptography: Crypt4GH across Ferrum and Solum

Crypt4GH is a **universal envelope encryption scheme** (X25519 header packets + ChaCha20-Poly1305 payload segments). Synaptic Four uses it as the shared at-rest envelope for both genomic objects (Ferrum) and clinical field categories (Solum).

## Why Crypt4GH here (not a custom AEAD blob)

1. **One envelope across the portfolio** — same format, same key tooling, same threat model as Ferrum.
2. **No FHIR at-rest field standard** — HL7 FHIR security labels are metadata, not encryption. JWE (JOSE) appears in **SMART Health Links** and experimental bulk-export key delivery for *sharing* FHIR files; it is not a general “encrypt every PHI category at rest in a compliance layer” standard for EHDS Annex II–style deployments.
3. **Grain size is not a format veto** — Crypt4GH works for small payloads as well as BAM-scale streams; Ferrum’s DRS use case does not reserve the format for genomics alone.

## Layout

| Layer | Owner |
|-------|--------|
| Crypt4GH format + SynapticFour `crypt4gh` fork (RustCrypto, no `rust-crypto`, no libsodium) | [SynapticFour/crypt4gh-rs](https://github.com/SynapticFour/crypt4gh-rs), pinned by revision in the workspace `[patch.crates-io]` (the same revision as Ferrum). Fork of EGA-archive/crypt4gh-rust, Apache-2.0. Author statements and changes: see its [NOTICE](https://github.com/SynapticFour/crypt4gh-rs/blob/main/NOTICE). |
| Genomic DRS encrypt / re-wrap / proxy | [Ferrum `ferrum-crypt4gh`](https://github.com/SynapticFour/Ferrum/blob/main/docs/CRYPT4GH.md) |
| Clinical category encrypt + custody policy | `solum-crypto` (`crypt4gh-v1+bound-v1` on [`EncryptedField`](../crates/crypto/src/lib.rs)) |

## A field belongs to one subject

Consent is checked for a subject and a category that the caller names. Solum therefore writes both into the encrypted payload (`algorithm: "crypt4gh-v1+bound-v1"`) and compares them after decryption. A field encrypted for patient B does not open with patient A's consent, and changing its `category` label does not help.

The plaintext inside Crypt4GH is `SOLUMBF1`, a 4-byte big-endian length, the JSON object `{"subject_id", "category"}`, then the data. Any Crypt4GH tool with the key can read it.

Fields from Solum 0.1.4 and older (`crypt4gh-v1`) name no subject. `Deployment::decrypt_field_as`, the CLI and the sidecar refuse them; encrypt the data again. The sidecar's own FHIR and subject-link files keep the old format, because no caller hands them in.

## Customer-held keys (default / target)

**On-prem CustomerHeld files are the default and the product target.** Solum does not require AWS, Azure, Alibaba, Hetzner, or any public cloud. Operators who run Solum on bare metal, private cloud, or a custom VPC use the same path.

Under `KeyCustody::CustomerHeld`, Solum does not mint keys *during encrypt* for regulated custody. Operators supply material via:

| Path | Use |
|------|-----|
| CLI `solum crypto keygen` + `--keypair` | **Default** Stage‑1 evaluation / pilot / on-prem path (file-based CustomerHeld) |
| Sidecar `--keys-dir` | Same JSON layout as `crypto keygen`; production sidecar default |
| `CustomerHeldKeyProvider::register_customer_keypair` | Library integrators |
| Optional `AwsKmsKeyProvider` (`aws-kms` feature) | **Vendor-specific** envelope for AWS CMKs only — not the default |

`generate_operator_keypair` / `crypto keygen` produce bytes for the operator to persist and register — Solum does not retain them after write.

### Multi-cloud / custom cloud honesty

| Environment | Custody today |
|-------------|----------------|
| On-prem / air-gapped / Hetzner / Azure / Alibaba / custom | **CustomerHeld** file keys (`--keypair` / `--keys-dir`) or library registration |
| AWS (optional) | Same CustomerHeld files, **or** feature-gated `aws-kms` envelope if the buyer requires an AWS CMK |
| Azure Key Vault / Alibaba KMS / other HSMs | **Not wired** as first-class providers; use CustomerHeld files (or HSM-exported material registered as CustomerHeld) until a future provider lands |

The product story is **cloud-agnostic**: AWS KMS is one optional adapter, not a platform dependency. Do not market Solum as “AWS-only” because the `aws-kms` feature exists.

## Ephemeral / test keys (dev only)

`EphemeralTestKeyProvider` and CLI `--ephemeral` may mint keys **only** for local demos:

1. Set `SOLUM_ALLOW_EPHEMERAL=1`, and
2. Use a profile that lists `ephemeral_test` (e.g. `config/profiles/dev-local.toml`).

Pilot profiles (`eu-ehds`, `kenya-dpa`) allow **only** `customer_held` and refuse `EphemeralTest` at startup. **Paid evaluations must not use ephemeral keys.**

## SMART Health Links / JWE (out of scope for stage-1 at-rest)

If Solum later **exports** FHIR via SMART Health Links or similar share manifests, a JWE adapter can sit *beside* Crypt4GH at-rest storage. That is an interchange concern, not a reason to replace Crypt4GH for residency-bound clinical fields.

## Related

- [ferrum.md](ferrum.md)
- Ferrum: [CRYPT4GH.md](https://github.com/SynapticFour/Ferrum/blob/main/docs/CRYPT4GH.md)
