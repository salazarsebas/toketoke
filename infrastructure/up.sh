#!/bin/bash
# Start the whole bridge on this machine. It needs Docker with Compose and
# Buildx, and the internet for Stellar testnet.
#
#   infrastructure/up.sh            lab: own node of each network, throwaway keys
#   infrastructure/up.sh testnet    signet, with the keys of deployments/testnet.json
#   infrastructure/up.sh down [lab|testnet]    stop, and keep keys and data
#   infrastructure/up.sh reset                 stop the lab and delete it
#
# TOKETOKE_STATE, TOKETOKE_PROJECT and PORT make a second lab next to the first.
set -euo pipefail
cd "$(dirname "$0")/.."

command=${1:-lab}
mode=$command
[ "$command" != down ] || mode=${2:-lab}
[ "$command" != reset ] || mode=lab
case "$mode" in lab | testnet) ;; *)
  sed -n '2,11p' "$0" >&2
  exit 1
  ;;
esac

for plugin in compose buildx; do
  docker "$plugin" version > /dev/null 2>&1 && continue
  echo "\"docker $plugin\" does not work on this machine. With Homebrew, run" >&2
  echo "  brew install docker-$plugin" >&2
  echo 'and add this to ~/.docker/config.json:' >&2
  echo '  "cliPluginsExtraDirs": ["/opt/homebrew/lib/docker/cli-plugins"]' >&2
  exit 1
done

# Keys and settings of this machine, outside the repository: a clean checkout or
# `git clean` must not take the only copy of a vault's keys with it.
# TOKETOKE_STATE names another folder.
state_home=${TOKETOKE_STATE:-${XDG_STATE_HOME:-$HOME/.local/state}/toketoke}
export MODE=$mode STATE=$state_home/$mode
keys_home=$STATE/keys
[ "$mode" = lab ] || keys_home=${TOKETOKE_HOME:-$HOME/.config/toketoke}
export KEYS=$keys_home/$mode HOST_USER PORT=${PORT:-8080}
export DEPLOYMENT=$PWD/deployments/testnet.json
[ "$mode" != lab ] || DEPLOYMENT=$STATE/deployment.json
HOST_USER=$(id -u):$(id -g)

umask 077
mkdir -p "$STATE/operators" "$STATE/cosigners" "$KEYS"
chmod 700 "$STATE"
if [ ! -f "$STATE/secrets.env" ]; then
  printf 'POSTGRES_PASSWORD=%s\nRPC_PASSWORD=%s\n' \
    "$(openssl rand -hex 16)" "$(openssl rand -hex 16)" > "$STATE/secrets.env"
fi
set -a
# shellcheck disable=SC1091
. "$STATE/secrets.env"
set +a
# The website has the addresses built in. Known once the contracts are there.
export DEPLOYMENT_JSON=

project=${TOKETOKE_PROJECT:-toketoke}-$mode
compose() {
  docker compose --project-name "$project" --profile "$mode" -f infrastructure/compose.yml "$@"
}

case "$command" in
  down | reset)
    # Compose reads this file even to stop.
    [ -f "$STATE/server.env" ] || : > "$STATE/server.env"
    if [ "$command" = down ]; then
      compose down
    else
      compose down --volumes
      rm -rf "$STATE"
    fi
    exit
    ;;
esac

[ -f "$STATE/server.env" ] || : > "$STATE/server.env"
network=()
if [ "$mode" = lab ]; then
  compose up -d bitcoind ethereum solana starknet
  network=(--network "${project}_default")
  [ -f "$STATE/wasm/gateway.wasm" ] || ci/build-contracts.sh --out "$STATE/wasm"
fi

# The deployment tool and its dependencies go into the container, so that
# nothing is installed into the checkout.
docker run --rm ${network[@]+"${network[@]}"} --user "$HOST_USER" \
  -e HOME=/tmp -e MODE -e RPC_PASSWORD -e TOKETOKE_HOME=/keys-home \
  -e ETH_RPC_URL -e ETH_RPC_URL_2 -e SOL_RPC_URL -e SOL_RPC_URL_2 -e STRK_RPC_URL -e STRK_RPC_URL_2 \
  -v "$PWD:/repo:ro" -v "$STATE:/state" -v "$keys_home:/keys-home" \
  oven/bun:1.5.0-slim@sha256:87bb0c95059d336a4f0eeb75385e4035a6027e7323ac0d91587c2fa83e44123d \
  sh -ec 'mkdir /tmp/work && cd /repo
    cp --parents package.json bun.lock bunfig.toml */package.json */*/package.json /tmp/work/
    cd /tmp/work && bun install --frozen-lockfile --filter @toketoke/deploy > /tmp/install.log 2>&1 || { cat /tmp/install.log >&2; exit 1; }
    cp -r /repo/vaults .
    cp -r /repo/tools/deploy/src /repo/tools/deploy/tsconfig.json tools/deploy/
    cp /repo/infrastructure/setup.ts tools/deploy/
    cd tools/deploy && bun setup.ts'

# Public addresses only, and the server runs as another user.
[ "$mode" != lab ] || chmod 644 "$DEPLOYMENT"
DEPLOYMENT_JSON=$(tr -d '\n' < "$DEPLOYMENT")
compose up -d --build --wait
echo "Website and API: http://localhost:$PORT"
[ "$mode" != lab ] || echo "Pay an address: infrastructure/pay.sh ADDRESS AMOUNT"
[ "$mode" != lab ] || echo "Bitcoin: docker compose -p $project exec bitcoind bitcoin-cli -regtest -rpcuser=lab -rpcpassword=(see $STATE/secrets.env) -rpcwallet=miner"
