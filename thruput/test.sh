#!/usr/bin/env bash
# Everything that tests this folder: the reading of Stellar's bytes, both contracts as native code and as the guests that
# are deployed, the programs in TypeScript, and the contracts on a local node. Needs the `thruput` CLI 0.48.0, Rust and bun.
set -euo pipefail
cd "$(dirname "$0")"

# The SDK's test library looks for OpenSSL where Homebrew would put it. The node that the CLI brings has the same one.
if [ "$(uname)" = Darwin ] && [ ! -e /opt/homebrew/opt/openssl@3/lib/libcrypto.3.dylib ]; then
  libraries=$(mktemp -d)
  trap 'rm -rf "$libraries"' EXIT
  cp "$(dirname "$(thruput toolchain which)")"/lib/lib{crypto,ssl}.3.dylib "$libraries"
  export DYLD_LIBRARY_PATH=$libraries
fi

cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
for contract in client bridge; do
  thruput build -p "toketoke-thruput-$contract" --non-interactive
done
cargo test --workspace
THRUPUT_GUEST=1 cargo test -p toketoke-thruput-tests

cd ..
bun install --frozen-lockfile
# What the relay and the deployment know about both contracts is made from what was just built.
artifacts=${CARGO_TARGET_DIR:-$PWD/thruput/target}/thruput
for contract in client bridge; do
  known=thruput/relay/src/bindings/$contract.ts
  thruput codegen ts "$artifacts/toketoke_thruput_$contract.spec.xdr" | bun fmt --stdin-filepath="$known" | cmp - "$known"
done

for package in builder relay deploy; do
  bun --cwd="thruput/$package" run typecheck
  bun --cwd="thruput/$package" run test
done
bun thruput/builder/test/node.ts
