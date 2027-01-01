#!/bin/bash
# Everything that vaults/<network>/test.sh checks, with the tools of tools.lock.
#
#   ci/vault.sh ethereum
set -euo pipefail
cd "$(dirname "$0")/.."

case "${1:-}" in
  ethereum) tools=(forge anvil cast) ;;
  solana) tools=(cargo-build-sbf solana solana-test-validator) ;;
  starknet) tools=(scarb snforge starknet-devnet universal-sierra-compiler) ;;
  *)
    echo "name a network: ethereum, solana or starknet" >&2
    exit 1
    ;;
esac
for tool in "${tools[@]}" bun; do
  path=$(ci/tool.sh "$tool")
  PATH=$(dirname "$path"):$PATH
done

# For the tests of the deployment.
bun ci
"vaults/$1/test.sh"
