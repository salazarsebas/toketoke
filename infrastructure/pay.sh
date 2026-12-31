#!/bin/bash
# Pay an address on a network of the lab, for those without a wallet there.
#
#   infrastructure/pay.sh ADDRESS AMOUNT [bitcoin|ethereum|solana|starknet]
#
# AMOUNT is in coins. The network is told apart by the address. TOKETOKE_STATE
# and TOKETOKE_PROJECT name the lab, as for up.sh.
set -euo pipefail

usage() {
  sed -n '2,7p' "$0" >&2
  exit 1
}

[ $# -ge 2 ] || usage
address=$1 amount=$2 network=${3:-}
[[ $address =~ ^[0-9a-zA-Z]+$ && $amount =~ ^[0-9]+(\.[0-9]+)?$ ]] || usage

if [ -z "$network" ]; then
  case "$address" in
    bcrt1*) network=bitcoin ;;
    0x*) [ ${#address} -eq 42 ] && network=ethereum || network=starknet ;;
    [mn2]*) [ ${#address} -le 35 ] && network=bitcoin || network=solana ;;
    *)
      [ ${#address} -ge 32 ] || usage
      network=solana
      ;;
  esac
fi

lab=${TOKETOKE_PROJECT:-toketoke}-lab
state=${TOKETOKE_STATE:-${XDG_STATE_HOME:-$HOME/.local/state}/toketoke}/lab

# The amount in the smallest unit: units <decimals>
units() {
  local whole=${amount%%.*} part=
  [[ $amount != *.* ]] || part=${amount#*.}
  [ ${#part} -le "$1" ] || usage
  while [ ${#part} -lt "$1" ]; do part="${part}0"; done
  local all=$whole$part
  all=${all#"${all%%[!0]*}"}
  echo "${all:-0}"
}

# rpc <service> <url> <method> <params>
rpc() {
  local answer
  answer=$(docker exec "$lab-$1-1" curl -sS -H 'content-type: application/json' \
    -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$3\",\"params\":$4}" "$2")
  echo "$answer"
  [[ $answer != *'"error"'* ]]
}

case "$network" in
  bitcoin)
    # shellcheck disable=SC1091
    . "$state/secrets.env"
    docker exec "$lab-bitcoind-1" bitcoin-cli -regtest -rpcuser=lab \
      -rpcpassword="$RPC_PASSWORD" -rpcwallet=miner sendtoaddress "$address" "$amount"
    ;;
  # From the first account of anvil, which the node signs for.
  ethereum)
    docker exec "$lab-ethereum-1" cast send --unlocked \
      --from 0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266 --value "${amount}ether" "$address"
    ;;
  solana)
    rpc solana http://127.0.0.1:8899 requestAirdrop "[\"$address\",$(units 9)]"
    ;;
  starknet)
    rpc solana http://starknet:5050 devnet_mint \
      "{\"address\":\"$address\",\"amount\":$(units 18),\"unit\":\"FRI\"}"
    ;;
  *) usage ;;
esac
