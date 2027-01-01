#!/bin/bash
# Formatting, lints and tests of every Rust crate.
set -euo pipefail
cd "$(dirname "$0")/.."

# Compiler, clippy and Cargo: a warning from any of them is an error.
export CARGO_BUILD_WARNINGS=deny
# One folder for all workspaces, so that they share what they compile.
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target}

# Start from the crates and not from the workspaces. Nothing would ever build a
# crate that its workspace does not list, and here Cargo refuses it.
workspaces=$(
  # Not thruput/, which has a compiler of its own and ci/thruput.sh.
  for manifest in $(git ls-files ':!.*' ':!thruput/' '*Cargo.toml'); do
    grep -q '^\[package\]' "$manifest" || continue
    cargo locate-project --workspace --message-format plain --manifest-path "$manifest" || exit
  done | sort -u
)

for workspace in $workspaces; do
  echo "== $workspace"
  cargo fmt --all --check --manifest-path "$workspace"
  cargo clippy --workspace --all-targets --all-features --locked --manifest-path "$workspace"
  cargo test --workspace --all-features --locked --manifest-path "$workspace"
done
[ -n "$workspaces" ] || echo "no crates yet"
