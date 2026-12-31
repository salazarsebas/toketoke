#!/usr/bin/env bash
# Everything about the vault: the program, then the client against a validator of our own.
set -euo pipefail
cd "$(dirname "$0")"

cargo fmt --check
cargo clippy --all-targets -- -D warnings

# Into an empty folder, so that nothing old is part of the program. Clusters take no older format than v3.
fresh=$(mktemp -d)
trap 'rm -rf "$fresh"' EXIT
CARGO_TARGET_DIR="$fresh" cargo build-sbf --arch v3 --sbf-out-dir target/deploy

# The committed program is what this source builds on Linux x86-64. Solana's tools bring a compiled standard
# library that is not the same on other systems, and so the program is not either.
shasum -a 256 -c vault.so.sha256
if [ "$(uname -sm)" = "Linux x86_64" ]; then
  cmp vault.so target/deploy/toketoke_solana_vault.so
else
  echo "vault.so was not compared with the source: only Linux x86-64 gives the same bytes"
  export VAULT_SO=$PWD/target/deploy/toketoke_solana_vault.so
fi

cargo test -- --nocapture
cargo test --manifest-path ../../Cargo.toml -p toketoke-chains --test solana -- --ignored
