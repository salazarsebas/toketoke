#!/bin/bash
# The tests of tests/ against the real programs: a regtest Bitcoin node, a
# Stellar network of our own, the database, the server and the guardians, and
# for the other networks a node of each. It needs Docker, the PostgreSQL server programs (initdb, pg_ctl) and, outside CI,
# the tools of ci/tools.lock.
#
#   ci/e2e.sh                                 a deposit and a withdrawal of each asset
#   ci/e2e.sh ./adversarial/money.test.ts     one file of attacks and failures
set -euo pipefail
cd "$(dirname "$0")/.."

if [ ! -d tests/e2e ]; then
  echo "no end-to-end tests yet"
  exit
fi

# stellar/quickstart, the images that the testnet runs on.
quickstart=docker.io/stellar/quickstart@sha256:ba6e77efbf5fff3496a3498d27ac0008a0bba62b8d6de49c7d9a2b0cc7a669e5
port=${STELLAR_PORT:-8000}

bun=$(ci/tool.sh bun)
bitcoind=$(ci/tool.sh bitcoind)
stellar=$(ci/tool.sh stellar)
anvil=$(ci/tool.sh anvil)
solana=$(ci/tool.sh solana-test-validator)
devnet=$(ci/tool.sh starknet-devnet)
PATH=$(dirname "$bun"):$(dirname "$bitcoind"):$(dirname "$stellar"):$PATH
PATH=$(dirname "$anvil"):$(dirname "$solana"):$(dirname "$devnet"):$PATH
# Where Ubuntu keeps initdb and pg_ctl.
for dir in /usr/lib/postgresql/*/bin; do
  [ ! -d "$dir" ] || PATH=$PATH:$dir
done

networks=()
second=$(mktemp -d)
trap 'docker stop "${networks[@]}" > /dev/null; rm -rf "$second"' EXIT

# A Stellar network of our own on the port given, and the settings that name it.
network() {
  networks+=("$(docker run -d --rm -p "127.0.0.1:$1:8000" "$quickstart" --local --limits unlimited)")
}
use() {
  local at=http://127.0.0.1:$1
  export STELLAR_RPC_URL=$at/rpc STELLAR_HORIZON_URL=$at STELLAR_FRIENDBOT_URL=$at/friendbot
  export STELLAR_PASSPHRASE="Standalone Network ; February 2017"
}
ready() {
  use "$1"
  for _ in $(seq 120); do
    # Friendbot comes up last. Without an address it answers 400.
    status=$(curl -s -o /dev/null -w '%{http_code}' "$STELLAR_FRIENDBOT_URL" || true)
    health=$(curl -s -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getHealth"}' "$STELLAR_RPC_URL" || true)
    [[ $status == 400 && $health == *healthy* ]] && return
    sleep 2
  done
  docker logs --tail 40 "${networks[${#networks[@]} - 1]}"
  echo "the Stellar network did not come up" >&2
  exit 1
}

# The two files of e2e share nothing, so they run side by side, each on its own network.
network "$port"
[ $# -gt 0 ] || network "$((port + 1))"
echo "waiting for the Stellar network"
[ $# -gt 0 ] || ready "$((port + 1))"
ready "$port"

export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target}
bun ci
cargo build --locked -p toketoke-server -p toketoke-guardian
if [ $# -gt 0 ]; then
  cd tests
  bun test "$@" --timeout 900000
  exit
fi

# Built first, because two builds would write the same files.
stellar contract build --locked --manifest-path contracts/Cargo.toml
export E2E_WASM_DIR=$CARGO_TARGET_DIR/wasm32v1-none/release
cd tests
(
  use "$((port + 1))"
  export E2E_DATA=$second/data TOKETOKE_HOME=$second/keys
  export E2E_PG_PORT=$((${E2E_PG_PORT:-55433} + 1)) E2E_SERVER_PORT=$((${E2E_SERVER_PORT:-8090} + 2))
  export E2E_BITCOIN_PORT=$((${E2E_BITCOIN_PORT:-28443} + 1))
  exec bun test ./e2e/good-paths.test.ts --timeout 900000
) > "$second/log" 2>&1 &
good=$!
status=0
bun test ./e2e/routes.test.ts --timeout 900000 || status=$?
wait "$good" || status=$?
cat "$second/log"
exit "$status"
