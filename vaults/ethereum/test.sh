#!/usr/bin/env bash
# Everything that tests the Ethereum vault. `--check` only compares artifact.json with a fresh build, and
# `--update` writes it again.
set -euo pipefail
cd "$(dirname "$0")"

build() {
  forge build --force >/dev/null
  jq '{solc: .metadata.compiler.version, abi, bytecode: .bytecode.object}' out/Vault.sol/Vault.json
}

case "${1:-}" in
--update)
  build >artifact.json
  ;;
--check)
  diff <(build | jq -S .) <(jq -S . artifact.json) || {
    echo "artifact.json is not what the source builds. Run $0 --update" >&2
    exit 1
  }
  ;;
"")
  forge fmt --check
  ./test.sh --check
  forge test
  ./gas.sh
  cargo test -p toketoke-chains --test ethereum -- --ignored
  ;;
*)
  echo "usage: $0 [--check | --update]" >&2
  exit 2
  ;;
esac
