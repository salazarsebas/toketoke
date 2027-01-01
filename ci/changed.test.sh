#!/bin/bash
# What ci/changed.sh answers for a file of each kind.
set -euo pipefail
cd "$(dirname "$0")/.."

# runs <file> <jobs>
runs() {
  local jobs
  jobs=$(ci/changed.sh - <<< "$1" | sed -n 's/=true$//p' | paste -sd ' ' -)
  [ "$jobs" = "$2" ] || {
    echo "a change of $1 runs \"$jobs\" and should run \"$2\"" >&2
    exit 1
  }
}

all="rust contracts vaults thruput typescript workflows"
runs apps/server/src/main.rs "rust"
runs apps/web/src/lib/states.ts "typescript"
runs packages/sdk/src/index.ts "typescript"
runs contracts/bridge/src/lib.rs "rust contracts"
runs crates/guardian/src/lib.rs "rust contracts"
runs crates/chains/src/lib.rs "rust contracts vaults"
runs vaults/ethereum/src/Vault.sol "rust vaults typescript"
runs thruput/proof/src/lib.rs "thruput typescript"
# The SDK is compared with what the contracts computed.
runs crates/bitcoin/vectors/signet.json "rust contracts vaults typescript"
# Server, website and SDK are compared with the description of the API.
runs docs/api/openapi.yaml "rust typescript"
runs docs/decisions/README.md ""
runs tests/e2e/good-paths.test.ts "rust typescript"
runs infrastructure/Dockerfile "$all"
runs .github/workflows/ci.yml "$all"
runs something/new "$all"
echo "ci/changed.sh answers as expected"
