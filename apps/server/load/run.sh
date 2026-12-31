#!/bin/bash
# How fast the server answers the three most used reads: 50 clients, 15 seconds
# each, 200 stored transfers. The chains are made up, so that the numbers belong
# to the server and not to somebody's node.
#
#   PGHOST=127.0.0.1 PGUSER=postgres apps/server/load/run.sh
#
# It needs cargo, k6, jq, curl and a PostgreSQL server on which it may create and
# drop the database "toketoke_load". It prints the rows of the table in
# apps/server/README.md.
set -euo pipefail
cd "$(dirname "$0")/../../.."

port=${PORT:-8095}
api=http://127.0.0.1:$port
work=$(mktemp -d)
server=
finish() {
  [ -z "$server" ] || kill "$server" 2> /dev/null || true
  [ -z "$server" ] || wait "$server" 2> /dev/null || true
  dropdb --if-exists toketoke_load
  rm -r "$work"
}
trap finish EXIT

cargo build --quiet --locked --release -p toketoke-server --features fake
dropdb --if-exists toketoke_load
createdb toketoke_load

FAKE_CHAINS=1 BIND=127.0.0.1:$port READS_PER_MINUTE=100000000 WRITES_PER_MINUTE=100000000 RUST_LOG=error \
  DATABASE_URL="postgres://${PGUSER:-$USER}@${PGHOST:-127.0.0.1}:${PGPORT:-5432}/toketoke_load" \
  "${CARGO_TARGET_DIR:-target}/release/toketoke-server" &
server=$!
for _ in $(seq 60); do
  curl -sf -o /dev/null "$api/v1/status" && break
  sleep 0.5
done

recipient=GA3W6VXMAOFVPJDIIGSJC7VWMFRDJX3OZF66PATDKDV7HYK26CND6T6J
transfer='{"asset":"btc","source_chain":"bip122:00000008819873e925422c1ff0f99f7c","destination_chain":"stellar:testnet",
  "amount":{"units":"150000","decimals":8},"recipient":"'$recipient'",
  "refund_address":"tb1qw508d6qejxtdg4y5r3zarvary0c5xw7kxpjzsx"}'
for i in $(seq 200); do
  curl -sf -o /dev/null -H 'content-type: application/json' -H "idempotency-key: load-$i" -d "$transfer" "$api/v1/transfers"
done
# Only transfers that were paid are listed.
psql -q -d toketoke_load \
  -c "UPDATE transfers SET source_tx = decode(md5(id::text) || md5(id::text), 'hex'), source_index = 0" -c ANALYZE
id=$(curl -sf "$api/v1/transfers?limit=1" | jq -r '.data[0].id')

echo '| Read | Requests per second | p50 | p95 | p99 | Memory | CPU of one core |'
echo '|---|---|---|---|---|---|---|'
for path in /v1/status "/v1/transfers/$id" "/v1/transfers?address=$recipient"; do
  (sleep 8 && ps -o rss=,%cpu= -p "$server" > "$work/ps") &
  sampler=$!
  URL=$api$path k6 run --quiet --summary-export "$work/k6.json" apps/server/load/read.js > "$work/k6.log" 2>&1
  wait "$sampler"
  read -r memory cpu < "$work/ps"
  failed=$(jq '.metrics.checks.fails' "$work/k6.json")
  [ "$failed" = 0 ] || echo "$failed answers were wrong" >&2
  name=${path/$id/\{id\}}
  jq -r --arg path "${name/$recipient/}" --arg memory "$((memory / 1024)) MB" --arg cpu "${cpu%.*}%" '
    .metrics | .http_req_duration as $d
    | def ms: (. * 10 | round) / 10 | tostring + " ms";
    "| `\($path)` | \(.http_reqs.rate | round) | \($d.med | ms) | \($d["p(95)"] | ms) | \($d["p(99)"] | ms) | \($memory) | \($cpu) |"
  ' "$work/k6.json"
done
