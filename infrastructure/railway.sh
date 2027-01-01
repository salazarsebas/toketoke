#!/bin/bash
# Put the testnet release on Railway. This creates services that cost money:
# run it only when the owner of the Railway account has agreed.
#
#   infrastructure/railway.sh
#
# Needs the Railway CLI, logged in, bun, and the keys of the testnet deployment
# in ~/.config/toketoke/testnet. No secret is printed or passed as an argument.
# Stop whatever else runs with these keys first: docs/operations/RUNBOOK.md says why.
set -euo pipefail
cd "$(dirname "$0")/.."

keys=${TOKETOKE_HOME:-$HOME/.config/toketoke}/testnet
[ -f deployments/testnet.json ] || {
  echo "deployments/testnet.json is missing: deploy the contracts first" >&2
  exit 1
}
for name in relayer fee-wallet operator-{1..7} cosigner-{1..3}; do
  [ -f "$keys/$name.json" ] || {
    echo "$keys/$name.json is missing" >&2
    exit 1
  }
done

# The networks beside Bitcoin that the deployment has a vault on: eth, sol, strk.
routes=$(bun -e 'console.log(((await Bun.file("deployments/testnet.json").json()).routes ?? []).map((r) => r.asset).join(" "))')
for asset in $routes; do
  [ -f "$keys/$asset-relayer.json" ] || {
    echo "$keys/$asset-relayer.json is missing" >&2
    exit 1
  }
done

thruput=$(bun -e 'console.log((await Bun.file("deployments/testnet.json").json()).thruput ? "yes" : "")')
[ -z "$thruput" ] || [ -f "$keys/thruput-relayer.json" ] || {
  echo "$keys/thruput-relayer.json is missing" >&2
  exit 1
}

# field <file> <name>
field() {
  bun -e 'const [f, n] = process.argv.slice(-2); process.stdout.write((await Bun.file(f).json())[n])' "$1" "$2"
}
# put <service> <variable>, the value on standard input
put() {
  railway variable set --service "$1" --skip-deploys --stdin "$2" > /dev/null
}

railway status > /dev/null 2>&1 || railway init --name toketoke
(cd .railway && bun install)
railway config apply

field "$keys/relayer.json" stellar_secret | put server RELAYER_SECRET
field "$keys/fee-wallet.json" bitcoin_key | put server FEE_WALLET_SECRET
for asset in $routes; do
  field "$keys/$asset-relayer.json" key | put server "$(tr '[:lower:]' '[:upper:]' <<< "$asset")_KEY"
done
n=1
for name in operator-{1..7} cosigner-{1..3}; do
  put guardians "GUARDIAN_IDENTITY_$n" < "$keys/$name.json"
  n=$((n + 1))
done
[ -z "$thruput" ] || put relay RELAY_KEY < "$keys/thruput-relayer.json"

# The address first: the website is built with it.
railway domain --service server --port 8080
railway redeploy --service server --from-source --yes
railway redeploy --service guardians --from-source --yes
[ -z "$thruput" ] || railway redeploy --service relay --from-source --yes
