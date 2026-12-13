# Synaptic Four — common local verbs (fmt/lint/test).
# No generic product Docker image in this repo. Track B evaluation image:
# deploy/h3-ehrbase/Dockerfile.sidecar (dev-local + SOLUM_ALLOW_PLAINTEXT_HTTP;
# consumed by Solum-Demo compose). Production: reverse-proxy TLS in front of 127.0.0.1.

.PHONY: help fmt clippy test check deny verify prove verify-release

fmt:
	cargo fmt --all

clippy:
	cargo clippy --workspace --all-targets -- -D warnings

test:
	cargo test --locked --workspace

# Zero-risk product proof (CI unit tests). Maintainer gate: make verify.
prove: test
	@echo "Solum prove OK. Maintainer: make verify. Interactive: Solum-Demo make up"

deny:
	cargo deny check licenses
	cargo deny check sources

check: fmt clippy test

verify:
	./scripts/verify.sh

verify-release:
	./scripts/verify-release.sh

help: ## List the make targets
	@echo "Solum — local verbs"
	@echo "  make fmt              cargo fmt --all"
	@echo "  make clippy           cargo clippy --workspace --all-targets -D warnings"
	@echo "  make test             cargo test --locked --workspace"
	@echo "  make check            fmt + clippy + test"
	@echo "  make prove            Product proof (CI unit tests)"
	@echo "  make deny             cargo deny: licenses and sources"
	@echo "  make verify           Maintainer gate (scripts/verify.sh)"
	@echo "  make verify-release   Release checks (scripts/verify-release.sh)"
	@echo "No up/down/destroy here: the interactive stack lives in Solum-Demo (make up there)."
