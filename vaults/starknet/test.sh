#!/usr/bin/env bash
# Everything about the vault on Starknet. Needs on the PATH what `.tool-versions` names, cargo and bun.
set -euo pipefail
cd "$(dirname "$0")"

scarb fmt --check
scarb build
for contract in Vault DepositAddress; do
  built=target/dev/toketoke_vault_$contract
  cmp "$built.contract_class.json" "artifacts/$contract.sierra.json"
  cmp "$built.compiled_contract_class.json" "artifacts/$contract.casm.json"
done
snforge test

cd ../..
(cd tools/deploy && bun test test/starknet.test.ts)
cargo test -p toketoke-chains --lib starknet
cargo test -p toketoke-chains --test starknet -- --ignored
