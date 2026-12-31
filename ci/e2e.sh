#!/bin/bash
# The end-to-end tests of tests/: a regtest Bitcoin node, a Stellar network of
# our own, the database, the server and the guardians. It needs Docker, the
# PostgreSQL server programs (initdb, pg_ctl) and, outside CI, the tools of
# ci/tools.lock.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ ! -d tests/e2e ]; then
  echo "no end-to-end tests yet"
  exit
fi

# stellar/quickstart, the images that the testnet runs on.
quickstart=docker.io/stellar/quickstart@sha256:ba6e77efbf5fff3496a3498d27ac0008a0bba62b8d6de49c7d9a2b0cc7a669e5
horizon=http://127.0.0.1:${STELLAR_PORT:-8000}

bun=$(ci/tool.sh bun)
bitcoind=$(ci/tool.sh bitcoind)
stellar=$(ci/tool.sh stellar)
PATH=$(dirname "$bun"):$(dirname "$bitcoind"):$(dirname "$stellar"):$PATH
# Where Ubuntu keeps initdb and pg_ctl.
for dir in /usr/lib/postgresql/*/bin; do
  [ ! -d "$dir" ] || PATH=$PATH:$dir
done

network=$(docker run -d --rm -p "127.0.0.1:${STELLAR_PORT:-8000}:8000" "$quickstart" --local --limits unlimited)
trap 'docker stop "$network" > /dev/null' EXIT
export STELLAR_RPC_URL=$horizon/rpc
export STELLAR_HORIZON_URL=$horizon
export STELLAR_FRIENDBOT_URL=$horizon/friendbot
export STELLAR_PASSPHRASE="Standalone Network ; February 2017"
# The second address of the same node, which a guardian insists on.
export E2E_SECOND_RPC=http://localhost:${STELLAR_PORT:-8000}/rpc

echo "waiting for the Stellar network"
ready=
for _ in $(seq 120); do
  # Friendbot comes up last. Without an address it answers 400.
  status=$(curl -s -o /dev/null -w '%{http_code}' "$STELLAR_FRIENDBOT_URL" || true)
  health=$(curl -s -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getHealth"}' "$STELLAR_RPC_URL" || true)
  [[ $status == 400 && $health == *healthy* ]] && ready=yes && break
  sleep 2
done
[ -n "$ready" ] || {
  docker logs --tail 40 "$network"
  echo "the Stellar network did not come up" >&2
  exit 1
}

export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target}
bun ci
cargo build --locked -p toketoke-server -p toketoke-guardian
bun --cwd=tests run e2e
