# License Compatibility

Solum is licensed under BUSL-1.1 (aligned with Ferrum / Ferrum Lab Kit). Dependencies must be compatible with that posture.

## Allowed dependency licenses

- MIT
- Apache-2.0
- BSD-2-Clause, BSD-3-Clause
- ISC
- Unicode-DFS-2016 / Unicode-3.0
- Zlib, OpenSSL, CC0-1.0
- CDLA-Permissive-2.0 (transitive webpki-roots via ferrum-core / reqwest)
- BUSL-1.1 (workspace crates and git-pinned `ferrum-core`)

## Explicitly forbidden dependency licenses

GPL-2.0, GPL-3.0, AGPL-3.0, LGPL (all versions)

These are enforced via [`deny.toml`](deny.toml) (`cargo deny check licenses`).

## Allowed git sources

Only `https://github.com/SynapticFour/Ferrum.git` (pinned `ferrum-core`). Other git dependencies require an explicit policy update.

## Accepted advisories

Explicit `cargo deny` ignore entries (see [`deny.toml`](deny.toml) `[advisories].ignore`).
Each row is an accepted-risk record — not a silent suppress.

| Advisory | Crate | Accepted | Reason | Revisit when |
|----------|-------|----------|--------|--------------|
| [RUSTSEC-2026-0258](https://rustsec.org/advisories/RUSTSEC-2026-0258) (h2 unbounded empty DATA frames) | `h2` 0.3.27 | 2026-08-25 | Only on the `aws-kms` feature, via `hyper` 0.14. No 0.3 release exists. | `aws-sdk` test-util drops `hyper` 0.14. |
| [RUSTSEC-2026-0459](https://rustsec.org/advisories/RUSTSEC-2026-0459) (SQLite page-cache leak) | `libsqlite3-sys` 0.30 | 2026-12-06 | `sqlx` 0.9 via Ferrum v0.3.18. Patched line is 0.39. | Ferrum moves to a sqlx that bundles SQLite ≥ 3.54. |
| [RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543) (chrono unmaintained) | `chrono` 0.4 | 2026-12-06 | Via Ferrum v0.3.18. The advisory names no patched release. | Ferrum leaves chrono, or the advisory names a patched release. |

Resolved in this tree, no longer ignored: RUSTSEC-2023-0071 (`rsa` 0.10, `jsonwebtoken` 12, Ferrum `v0.3.18`), and RUSTSEC-2026-0104 / 0098 / 0099 (`rustls` 0.23 only; the AWS `rustls` feature is `default-https-client`). `atty` is gone; the vendored Crypt4GH CLI uses clap 4 and `env_logger` 0.11.

Analogous posture to the SynapticFour `crypt4gh` fork replacing unmaintained `rust-crypto` ([RUSTSEC-2022-0011](https://rustsec.org/advisories/RUSTSEC-2022-0011)): document the blast radius, keep the ignore narrow, and track upstream rather than vendoring a one-off JWT stack in Solum.

## Verification

```bash
cargo deny check licenses
cargo deny check sources
cargo deny check advisories
```
