#!/usr/bin/env bash
# Everything about the vault: the program, then the client against a validator of our own.
set -euo pipefail
cd "$(dirname "$0")"

cargo fmt --check
cargo clippy --all-targets -- -D warnings

# Into an empty folder, so that nothing old is part of the program.
fresh=$(mktemp -d)
trap 'rm -rf "$fresh"' EXIT
CARGO_TARGET_DIR="$fresh" cargo build-sbf --sbf-out-dir target/deploy

# The committed program is what this source builds.
shasum -a 256 -c vault.so.sha256
cmp vault.so target/deploy/toketoke_solana_vault.so

cargo test -- --nocapture
cargo test --manifest-path ../../Cargo.toml -p toketoke-chains --test solana -- --ignored
