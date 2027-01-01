# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.7] - 2026-12-27

### Changed
- **Ferrum pinned at v0.5.16.** That release brings the byte-access policy to both doors
  -- htsget asked a different question from DRS about the same object bytes, in three
  ways -- plus the sync queue refusing strangers. Solum consumes `ferrum-core` and
  `ferrum-storage` by git rev, so the bump is the pin. Ten places held the old commit
  across six files and one Rust constant; the repo's own
  `ferrum_revision_matches_the_pin` test caught the one that was missed.
- **One version for the workspace.** `[workspace.package].version` sat at 0.1.5 while
  v0.1.6 was released. Nothing here answers with `CARGO_PKG_VERSION`, so no user was
  told a wrong number -- unlike Ferrum, where every GA4GH service-info did. Bumped, and
  `scripts/check-version-pins.sh` now refuses a tag that disagrees with it.

## [Unreleased]

## [0.1.9] - 2027-01-01

- **Security: a composition id could lead into another patient's record.** With Track B on, a user with `solum:cdr:read` and one consenting patient could ask for `…/composition/..%5C..%5C<other EHR>%5Ccomposition%5C<id>` and read that document. `/` was escaped, `\` was not, and URL libraries read it as `/`. The log named the consenting patient. Every id is now one fully escaped path segment. Look for `%5C` or `\` in the `object` field of `data.read` events.
- **Security: the end of another reference counted as the patient.** For patient `1`, Solum accepted `Patient/42/_history/1` and `Patient/site-b/1` as theirs. The whole reference has to match now: the id, `Patient/<id>`, or an absolute URL that ends in it.

## [0.1.6] - 2026-12-26

- Pin Ferrum v0.5.7 (`9fde0000`).

- Pin Ferrum v0.5.6 (`6d32cd11`).

- **Ferrum v0.5.4.** `ferrum-core` and `ferrum-storage` pin tag v0.5.4 (`7b3ff918`); `VERSIONS.lock` and `config/ci/ferrum-revision.txt` follow. The Ferrum types Solum uses (`AuthClaims`, `PassportClaims`, `FerrumError`, `LocalStorage`) are unchanged.

- **Pin: Ferrum v0.5.1** (`d82e0da6`) for `ferrum-core` and `ferrum-storage`, `VERSIONS.lock`, `config/ci/ferrum-revision.txt` and `FERRUM_GIT_REV`. No Solum code change.

## [0.1.5] - 2026-12-17

Tag `v0.1.5`, a security release with breaking changes. Upgrade from every earlier tag; the entries marked "breaking" say what to change.

- **Security, breaking: an encrypted field opens only for its own patient.** `decrypt` checked consent for the subject in the request, not for the subject of the field, and trusted the field's `category` label. With one consenting patient, a user with `solum:crypto:decrypt` could read any field, also after a revocation, and the log named the wrong patient. Subject and category are now inside the ciphertext (`crypt4gh-v1+bound-v1`). **Fields from 0.1.4 and older are refused; encrypt them again.** See [docs/CRYPTO.md](docs/CRYPTO.md#a-field-belongs-to-one-subject).
- **Security: AQL is limited to the consented patient's EHR.** A query only had to mention the subject, so `WHERE … != 'A'` returned everyone else. Solum now adds the `ehr_id` filter itself and refuses queries it cannot limit. The subject needs a linked EHR.
- **Security, breaking: an EHR stays with its patient.** `POST /v1/cdr/subject-link` could point a consenting patient at someone else's EHR. A link is now permanent, and attaching an existing EHR needs the new capability `solum:cdr:link` (role `solum-link-ops` in `config/org-iam/`). `POST /v1/cdr/ehr` returns the existing EHR instead of creating a second one.
- **Security: a FHIR id cannot be taken over.** Writing `Condition/c-1` for one patient replaced another patient's `Condition/c-1`.
- **Security, breaking: the consent scope applies to FHIR, openEHR and subject links.** A grant limited to `laboratory_results` opened everything there. Add `fhir_resource`, `clinical_cdr` or `subject_link` to the scope, or leave it empty.
- **Security: the consent store is hash-chained**, like the audit log. Taking a revocation out of the file brought the consent back. A store from an older version gets its chain with the next decision; the old file stays as `<store>.before-chain`.
- **Security: a cut, replaced or deleted log is noticed.** The chain only compared the file with itself. Number and hash of the last record are now also in `<file>.head` (`SOLUM_AUDIT_HEAD`, `SOLUM_CONSENT_HEAD`). **Back up, restore and archive the head files together with the logs.** `GET /v1/audit/verify` also returns `records` and `head`.
- **Security: log lines name the patient.** Reads through FHIR, openEHR, AQL and subject links only said `cdr_read`. They now write `data.read` with subject, purpose and object, and refused objects, exports, verifications and status reads write `access.denied`.
- **A consent grant is logged before it takes effect.** With a full log the caller got an error and the grant was in force without a log line.
- **A full disk no longer ruins the log.** A half-written line stayed in the file, the next record was glued to it, and the sidecar did not start again. A failed append is now undone, and a torn line from a crash is set aside as `<file>.torn.<n>`.
- **The CLI can run next to the sidecar.** Appends take a file lock and continue the other process's chain. The sidecar sees a consent revoked through the CLI at once.
- Solum warns if a private key file is readable by others and it cannot change that.
- `checks.yml` runs fmt, clippy and the workspace tests on pull requests and `main`.
- libsodium is no longer named as a prerequisite or installed in the images; nothing links it since 0.1.3. `FERRUM_GIT_REV` named an old Ferrum revision; a test now compares it with the pin.
- **Fixed:** a `Patient` write cleared the subject link's `ehr_id`. After a size rotation, records in the rotated FHIR and subject-link files were missing after a restart.
- **Ferrum v0.5.0 and crypt4gh-rs v0.4.1-s4.4.** `ferrum-core` / `ferrum-storage` move to Ferrum tag v0.5.0 (`32515ba`); Ferrum's breaking change in v0.5.0 removes deprecated HTTP paths and does not touch these crates. crypt4gh-rs s4.4 (`9bd5460`) fixes the library (full input on short reads, low-order keys refused, every key tried); Solum passes `None` for the whole input, so the new "empty span is an error" rule does not apply. No Solum code change.

## [0.1.4] - 2026-12-16

Tag `v0.1.4`, for the suite 2026.12 update. Brings `main` into a tag: Ferrum v0.4.1, crypt4gh-rs v0.4.1-s4.3, the ecdsa fix and the release workflow fixes. No Solum API change.

- **Ferrum v0.4.1 (suite 2026.12, updated 16 December 2026).** `ferrum-core` and `ferrum-storage` move to Ferrum tag v0.4.1 (`dfadea35`) with no Solum code change. `VERSIONS.lock` names Ferrum v0.4.1, ga4gh-infra-v0.2.16 and BRA v0.2.17. Solum uses those two crates only; Ferrum's ADR-042 path move (Ferrum-only HTTP endpoints under `/api/v1`) does not touch them.
- **crypt4gh-rs v0.4.1-s4.3** (`9d690c4`, was s4.2 `f0abd8b`), the revision Ferrum v0.4.1 pins.
- **Security: ecdsa 0.17.1** (RUSTSEC-2026-0675). P-521 prehash signing could disclose the private key; Solum gets `ecdsa` only through `p256` via `jsonwebtoken`. `Cargo.lock` only.
- **Release workflow.** The x86_64-macOS build adds the cross target to the toolchain from `rust-toolchain.toml` (it failed on every tag v0.1.0–v0.1.3, so no tag had a GitHub Release with binaries). `workflow_dispatch` can release an existing `v*` tag, and each release asset is uploaded once.

## [0.1.3] - 2026-12-13

Tag `v0.1.3`, cut for suite 2026.12. `ferrum-core` and `ferrum-storage` move to Ferrum tag v0.3.25 (from the v0.3.18 revision `df8c113`) with no Solum code change. `VERSIONS.lock` names Ferrum v0.3.25, ga4gh-infra-v0.2.15 and BRA v0.2.14 (it still named v0.3.2, v0.2.3 and v0.2.1). The crypt4gh-rs move and the CSPRNG key-buffer fix below are in this cut. `v0.1.2` is not retagged.

- **Security: crypt4gh from the shared repository.** `[patch.crates-io]` pins [SynapticFour/crypt4gh-rs](https://github.com/SynapticFour/crypt4gh-rs) at the revision Ferrum, HelixTest, Helix and Synaptic Core pin, instead of the vendored `third_party/crypt4gh` (libsodium fork). That fork decrypted passphrase-protected private keys with `seal` instead of `open`, so a wrong passphrase gave a wrong key; Solum never loads key files, so the path was not reachable. `sodiumoxide` and `libsodium-sys` leave the lockfile, and CI, CodeQL and release no longer install libsodium. `generate_private_key()` now returns a `Result`, and `get_public_key_from_private_key` takes exactly the 32-byte secret (`&privkey[..32]`); the four call sites in `solum-crypto` and two in `ferrum-companion` are updated. `deny.toml` allows the new repository next to Ferrum. The gitleaks allowlist for the old `keys.rs` path stays, because gitleaks scans history.

## [0.1.2] - 2026-12-10

- **Security: `serde_json` 1.0.157.** Closes RUSTSEC-2026-0649, RUSTSEC-2026-0650, and RUSTSEC-2026-0659 (RawValue validation, nesting depth, map-key error text). The sidecar image for this tag is built from this lockfile.
- Toolchain is rustc 1.100. `ferrum-core` 0.3.18 declares that rust-version. rustc 1.91.1 cannot compile the pin.
- **Release SBOM.** `cargo-cyclonedx` 0.5.9 is pinned (`--version 0.5.9 --locked`). It has no `--workspace` or `--output-file` flag. `cargo cyclonedx --format json` writes one file per workspace member. The release attaches `solum-core.cdx.json` and `solum-sidecar.cdx.json`, the two crates whose binaries ship. A failed SBOM job does not create the GitHub Release.

## [0.1.1] - 2026-10-03

- **Broker-fronted login.** [AUTH-BROKER.md](docs/AUTH-BROKER.md) records that Solum trusts the broker issuer and JWKS, accepts `groups` such as `data-steward@demo.invalid` only when `aud` matches, and still stores `standalone:<sub>`. No visa decoder and no Passport minting.

### Security

- **Internal bind (ADR 0004).** `SOLUM_ALLOW_INTERNAL_BIND=1` / `--allow-internal-bind` is off by default. It refuses to start unless the sidecar token, profile `eu-ehds` or `kenya-dpa`, and `--keys-dir` are all set. `--ephemeral` and `dev-local` stay refused. `SOLUM_ALLOW_PLAINTEXT_HTTP` stays `dev-local` only.
- **`GET /health` and `GET /ready`.** Outside the sidecar token. Status flags only. `/ready` is 503 when the audit file is not writable.

### Fixed

- **h2 0.4.16+** — cargo-deny RUSTSEC-2026-0258 (unbounded empty DATA frames). Transitive via hyper; lockfile bump only. Remaining `h2` 0.3.27 (AWS SDK / hyper 0.14) has no patch; ignored in `deny.toml` with the same AWS-stack record as the rustls 0.21 advisories.
- **rustls 0.23.45** — RUSTSEC-2026-0285 (TLS 1.3 handshake messages accepted across encryption-level boundaries, rustls 0.23.13 through 0.23.44). The 0.23 line in the lockfile moved from 0.23.42 to 0.23.45, with `rustls-webpki` 0.103.15 and `aws-lc-rs` 1.18.1. `rustls` 0.21.12 on the AWS SDK path is outside that range and stays.
- **CI** — push to `main` and pull requests run the secret scan and dependency review. Product CI and CodeQL are `workflow_dispatch`. `make verify-release` is the local gate before `v*`. A `v*` tag publishes the GitHub Release binaries and the GHCR sidecar image.

### Changed

- Commercial path: [COMMERCIAL.md](docs/COMMERCIAL.md). Solum stays a separate license; no combo SKU.
- Ferrum git pin **v0.3.2** (`2bd147c9…`). Not Ferrum `main`.

### Added

- **Hospital IdP pack (M3)** — `--idp-profile` (`keycloak-hospital`, `entra`, `smart-backend`) fills org-IAM from `config/idp-profiles/`. Consent/audit bind `standalone:<sub>` (clinic OIDC / SMART Backend Services, not App Launch, not Ferrum Passports). Docs: [AUTH-HOSPITAL.md](docs/AUTH-HOSPITAL.md). Compose: `docker-compose.keycloak-hospital.yml`.
- **KIS Patient adapter** — `solum_fhir::to_kis_patient_adapter` (identifier/name/birthDate, optional KVID-10, tag `kis-patient-v0`, no IG `meta.profile`). Not ISiK/TI. [examples/de-adapter/README.md](examples/de-adapter/README.md).
- **`connectors/`** — Track A `KisConnector` trait plus `MockKisConnector`. Template only: no socket, no named KIS, unknown or empty input fails closed.
- **`make prove`** — workspace tests without Docker (same command as CI). `make verify` remains the maintainer gate.

### Security

- **Sidecar AuthZ** — pilot profiles (`eu-ehds`, `kenya-dpa`) require org-IAM (issuer + audience). Body `capability[]` is not an authorization source except `dev-local`. Ferrum `GET /v1/consent/status` on those profiles needs a Bearer JWT mapped to `solum:consent:read` (token alone is 403).
- **Object-bound consent** — FHIR GET, subject-link GET, composition GET, and AQL must bind to the consented subject (fail-closed IDOR).
- **Encryption at rest** — FHIR façade, subject-link, and dual-write dead-letter JSONL are Crypt4GH envelopes; leftover plaintext lines refuse to load.
- **Audit/consent GET** — `/v1/audit/export`, `/v1/audit/verify`, `/v1/consent/status` require the matching capability (no token-only export).
- **Listen policy** — non-loopback HTTP bind is refused; terminate TLS at a reverse proxy in front of `127.0.0.1`. `SOLUM_ALLOW_PLAINTEXT_HTTP=1` is honoured only with `dev-local` (Docker eval).
- **JWKS** — stale URL refresh failure is fail-closed (503), not silent reuse of old keys.
- **`link_cdr`** — refused (no EHRbase example compositions as patient data). CDR commit defaults `use_example=false`.
- **Residency attestation** — pilot CLI/sidecar require explicit `SOLUM_STORAGE_REGION`; EU/EEA attestation refuses a contradictory `AWS_REGION`.
- **JSONL budget** — façade files rotate at `SOLUM_JSONL_MAX_BYTES` (default 256 MiB). Audit hash-chain **refuses** appends above `SOLUM_AUDIT_MAX_BYTES` (default 512 MiB) instead of rotating evidence.

### Changed

- Kenya profile status **EVALUATION-ONLY** (was incorrectly labelled a production candidate). Docs no longer claim “EU and Africa as equal cores.”
- Org-IAM JWTs must carry `iss` and `aud`.
- CONTRIBUTING: no direct pushes to `main`; focused commits; no self-merge.
- CodeQL on pull_request; dependency-review is fail-closed.
- `deny.toml` default graph: `all-features = false`, `exclude-dev = true`.
- CI `feature-paths` job: `ferrum-storage-backend` and mocked `aws-kms` on rustc 1.94.1 (AWS SDK MSRV); vendored crypt4gh tests on 1.91.1 (Alice/Bob key fixtures generated in CI; they are gitignored).
- Release workflow: `workflow_dispatch` dry-run; builds `solum-sidecar` alongside `solum`.

### Fixed

- Vendored crypt4gh on-disk fixtures restored to the Ferrum copies (`testfile.abcd` / `testfile.abbbc` without a trailing newline; edit-list expected spaces) so `feature-paths` can run the fork’s suite. Pre-commit `end-of-file-fixer` / `trailing-whitespace` skip those files.
- **H3 Demo Dockerfile** — `deploy/h3-ehrbase/Dockerfile.sidecar` drops local `.cargo/config.toml` Ferrum path-patch so `make up-h3` builds without a sibling mount.
- **IPS Bundle HL7 Validator** — deterministic UUID v5 `fullUrl`s, LOINC display **Patient Summary**, AllergyIntolerance `clinicalStatus` (ait-1), generated narratives → Validator + `hl7.fhir.uv.ips#2.0.0` **Success** (0 errors / 0 warnings).
- **Composition.author** — Organization Bundle entry + `reference` (closes display-only author ANNAHME).

### Changed

- **Roadmap / PRODUCT-DEFINITION** — Track B H3 engineering exit reflected; open gates pointed at Showcase [HORIZON-OPEN-GATES](https://github.com/SynapticFour/SynapticFour-Showcase/blob/main/docs/pilots/HORIZON-OPEN-GATES.md).
- **Kenya / HELIOS / FHIR honesty** — SECURITY-OVERVIEW Kenya status aligned to provisional; HELIOS remains export-envelope only.
- **Legacy `&str` Deployment APIs** — `grant_consent` / `revoke_consent` / `encrypt_field` / `decrypt_field` marked `#[deprecated]` in favour of `*_as`.

### Added

- **Consent-gated crypto (Deny B)** — `encrypt_field_as` / `decrypt_field_as` require active consent covering the field category (`consent.denied`); CLI `--subject`/`--purpose`; sidecar JSON parity; worked example enforces post-revoke decrypt refusal ([WORKED-EXAMPLE.md](docs/WORKED-EXAMPLE.md)).
- **Proof path** — Track A [WORKED-EXAMPLE.md](docs/WORKED-EXAMPLE.md) + [`examples/compliance-worked-example/`](examples/compliance-worked-example/); `verify.sh` §8; Track B [H3-WORKED-EVIDENCE.md](docs/H3-WORKED-EVIDENCE.md); IPS export + [FHIR-VALIDATION.md](docs/FHIR-VALIDATION.md); DE dossier [DE-FHIR-GAP.md](docs/DE-FHIR-GAP.md); pilot-gated [DE-ADAPTER-SPIKE.md](docs/DE-ADAPTER-SPIKE.md).
- **Planned profile scaffolds** — Nigeria NDPA + South Africa POPIA under `config/profiles/planned/` (not auto-loaded; not counsel-reviewed).
- **Claims proof trail** — [CLAIMS-PROOF-TRAIL.md](docs/CLAIMS-PROOF-TRAIL.md) maps every allowed Stage‑1 claim to a demo/command; `./scripts/demo-claims-proof.sh` runs Track A + FHIR structural + Kenya fail-closed checks; [PRIORITIES.md](docs/PRIORITIES.md) living priority list.
- **KMS EncryptionContext** — new `wrap-seed` / unwrap paths bind `solum:purpose` + `solum:key_ref`; legacy empty-context files still load.
- **`solum fhir export-ips`** — thin CLI Bundle export; `Deployment::encrypt_patient_summary_as` / `decrypt_patient_summary_as` for audited typed crypto.
- **Passport SolumActor tests** — Jwt + Passport fixtures in `solum_actor_auth`.
- **Migration dry rehearsal** — `./scripts/migration-rehearsal-dry-run.sh`.
- **BASELINE honesty refresh** — corrects stale openEHR-scaffold / KMS-unwired freeze text against HEAD ([BASELINE.md](docs/BASELINE.md)).
- **H5 preparedness (optional)** — `SOLUM_TENANT_ID` audit stamp (metadata only); [H5-KEY-CUSTODY-MANAGED.md](docs/H5-KEY-CUSTODY-MANAGED.md) for managed single-tenant custody + TEE sketch.
- **H4 Kenya K2** — KE `validate_transfer` fail-closed tests; sidecar `kenya-dpa` refuse ephemeral / wrong region + CustomerHeld+KE start; [H4-OFFLINE-SYNC-POLICY.md](docs/H4-OFFLINE-SYNC-POLICY.md); `solum check` Kenya docs in [profiles.md](docs/profiles.md).
- **H3 depth harden** — live dual-write webhook `POST /v1/migrate/dual-write` (201 / 202+dead-letter); Patient FHIR → auto subject-link; [H3-CLINICAL-MODELLING.md](docs/H3-CLINICAL-MODELLING.md); [H3-EHRBASE-BACKUP.md](docs/H3-EHRBASE-BACKUP.md); H3-MDCG-SEND-CHECKLIST.md (removed from public tree).
- **H3.1–H3.6 Track B MVP slices** — AQL proxy + FHIR façade (`/v1/fhir/*`, `/v1/cdr/aql`); `solum migrate fhir-import` / `dual-write-stub` + [MIGRATION-CUTOVER-CHECKLIST.md](docs/MIGRATION-CUTOVER-CHECKLIST.md); [ADR 0003 subject bridge](docs/adr/0003-subject-bridge.md) + `/v1/cdr/subject-link`; [PARTNER-EHR-API.md](docs/customer/PARTNER-EHR-API.md); H3-MDCG-INTERNAL-REVIEW.md (removed from public tree).
- **H3.0 EHRbase Track B spike** — `VERSIONS` pins (`ehrbase:2.34.0`, `ehrbase-v2-postgres:16.2`); `solum-openehr` EHRbase REST client; sidecar `--ehrbase-url` + `/v1/cdr/*` façade; audit events `cdr.*`; Solum-Demo compose overlay; [docs/H3-EHRBASE-SPIKE.md](docs/H3-EHRBASE-SPIKE.md).
- **H2.2 Org CAP** — sidecar `--org-iam-config` + JWKS maps OIDC groups to `CAP_*` (body `capability[]` ignored); `config/org-iam/pilot-groups.toml`; `solum-identity` mapper + `solum-auth-verify` groups claims.
- **H2.1 Ferrum consumer** — document that Ferrum may poll `GET /v1/consent/status` for purpose-bound DRS/WES deny ([SIDECAR-INTEGRATION.md](docs/customer/SIDECAR-INTEGRATION.md), [ferrum.md](docs/ferrum.md)).
- **H2 spine — zeroize** — best-effort `ZeroizeOnDrop` for CustomerHeld / AwsKms held Crypt4GH seeds.
- **ADR 0002 — CDR engine** — front EHRbase (Apache 2.0) as Track B default; Solum keeps compliance/façade/migration ([docs/adr/0002-cdr-engine-ehrbase.md](docs/adr/0002-cdr-engine-ehrbase.md)).
- **H2.4 AWS KMS CLI/sidecar** — feature `aws-kms`: `crypto wrap-seed` / `--wrapped-keypair`; sidecar `--wrapped-keys-dir`; env credentials; rustc ≥ 1.94.1 for this feature; envelope honesty (not HSM).
- **Kenya K1 Vorprüfung applied** — non-counsel engineering review → profile **PROVISIONAL-PRODUCTION-CANDIDATE**; `optional_purposes`; honesty on retention/transfer/HDB (docs/counsel/KENYA-K1-VORPRUEFUNG.md (removed from public tree)). **Real counsel still required.**
- **Kenya K1 send checklist** — operator steps to package and email the counsel brief (docs/counsel/KENYA-K1-SEND-CHECKLIST.md (removed from public tree)).
- **Kenya K1 counsel brief** — external-review package for `kenya-dpa` retention/transfer/HDB/offline questions (docs/counsel/KENYA-K1-BRIEF.md (removed from public tree)).
- **ADR 0001 + migration strangler** — optional openEHR clinical data plane (Track B) and wrap→mirror→prefer→cut-over path ([docs/adr/0001-openehr-cdr-and-migration.md](docs/adr/0001-openehr-cdr-and-migration.md), [docs/MIGRATION-STRANGLER.md](docs/MIGRATION-STRANGLER.md)).
- **Phase C evaluation pack — CustomerHeld CLI crypto** — `solum crypto keygen` writes operator keypair files; encrypt/decrypt require `--keypair` for CustomerHeld custody (pilot / paid-evaluation path).
- **Ephemeral gate** — `--ephemeral` requires `SOLUM_ALLOW_EPHEMERAL=1` and a profile that allows `ephemeral_test` (`config/profiles/dev-local.toml`). Pilot profiles (`eu-ehds`, `kenya-dpa`) refuse `EphemeralTest` custody at startup.
- **Release workflow** — `.github/workflows/release.yml` builds `solum` CLI tarballs on `v*` tags and attaches them to a GitHub Release (verify green before cutting a production SemVer tag; see [RELEASING.md](RELEASING.md)).
- **Release docs** — [CHANGELOG.md](CHANGELOG.md), [RELEASING.md](RELEASING.md); customer runbook documents from-source vs future GitHub Release assets.

### Changed

- Consent CLI paths use an empty `CustomerHeldKeyProvider` (no accidental ephemeral custody for pilot profiles).
- Customer docs ban ephemeral keys for paid-evaluation language; HELIOS live signing marked deferred / not productized ([docs/helios.md](docs/helios.md), [docs/roadmap.md](docs/roadmap.md)).

### Notes

- Kenya profile is **PROVISIONAL-PRODUCTION-CANDIDATE** after non-counsel Vorprüfung; send checklist (removed from public tree) + brief (removed from public tree) still required for real counsel; portfolio H4 names Kenya as first non-EU pack ([Showcase H4 decision](https://github.com/SynapticFour/SynapticFour-Showcase/blob/main/docs/pilots/H4-GEOGRAPHY-DECISION.md)).
- Stage-1 evaluation language unchanged for the frozen tag; **Track B H3 engineering exit** (CDR façade + MVP slices) is available post-baseline — open gates (counsel/OPT/MDR) remain in Showcase [HORIZON-OPEN-GATES](https://github.com/SynapticFour/SynapticFour-Showcase/blob/main/docs/pilots/HORIZON-OPEN-GATES.md).
- `v0.1.1` is the first product SemVer tag. The Release workflow builds the binaries and the sidecar image when that tag is pushed.

[Unreleased]: https://github.com/SynapticFour/Solum/compare/v0.1.1...HEAD
[0.1.1]: https://github.com/SynapticFour/Solum/compare/stage1-baseline-website-2026-07-30...v0.1.1
