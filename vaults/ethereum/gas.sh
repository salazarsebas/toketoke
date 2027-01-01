#!/usr/bin/env bash
# What each call of the vault costs on a node of its own, with the messages of vault.json. Every call has to work, also a
# second one for the same deposit address, which `forge test` can only imitate. An argument names other rules than the
# ones of Sepolia: `./gas.sh prague`. Needs `anvil` and `cast` 1.11 or newer, and `jq`.
set -euo pipefail
cd "$(dirname "$0")"

VECTORS=../../crates/chains/vectors/vault.json
# The most gas that the server pays for in a release.
RELEASE_LIMIT=600000
# The first accounts of anvil. The first contract of the first one has the address of the vault in the vectors, and
# the second one is the recipient and the owner of the deposits there.
MAKER=0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266
USER=0x70997970C51812dc3A010C7d01b50e0d17dc79C8
SIGNERS='(uint256,bytes)'

port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
export ETH_RPC_URL=http://127.0.0.1:$port
vector() { jq -er "$1" "$VECTORS"; }
of() { vector ".cases[0].$1"; }

anvil --port "$port" --hardfork "${1:-amsterdam}" --chain-id 11155111 --timestamp "$(vector .now)" >/dev/null &
node=$!
trap 'kill $node' EXIT
for _ in $(seq 100); do cast chain-id >/dev/null 2>&1 && break || sleep 0.1; done

# send <from> <limit> <arguments of cast send>: the gas it took. It fails if the transaction does.
send() {
  local receipt
  receipt=$(cast send --unlocked --from "$1" --gas-limit "$2" --json "${@:3}")
  jq -e '.status == "0x1"' <<<"$receipt" >/dev/null || { echo "failed: ${*:3}" >&2; return 1; }
  cast to-dec "$(jq -r .gasUsed <<<"$receipt")"
}
call() { send "$MAKER" "${LIMIT:-3000000}" "$VAULT" "$@"; }
show() {
  local gas
  gas=$("${@:2}")
  printf '%-55s %9s\n' "$1" "$gas"
}
# The first `count` signatures of a list of the vectors, as the vault takes them.
signers() { echo "($(((1 << $2) - 1)),0x$(of "$1" | jq -r ".[:$2] | join(\"\")"))"; }
pay() { send "$MAKER" 1000000 --value 0.001ether "$at"; }

# Of the vectors' settings only quiet differs: one second, so that a recovery is possible here.
settings="(0x$(of stellar_network),0x$(of gateway),0x$(vector .groups),10000,10000000,20000000,100000000,1,86400)"
arguments=$(cast abi-encode 'f((bytes32,bytes32,bytes,uint256,uint256,uint256,uint256,uint256,uint256))' "$settings")
gas=$(send "$MAKER" 16000000 --create "$(jq -r .bytecode artifact.json)${arguments:2}")
VAULT=$(cast to-check-sum-address "0x$(of vault | tail -c 41)")
show "the vault itself" echo "$gas"

commit=0x$(of 'deposits[0].commit')
inner=0x$(of 'deposits[0].inner')
refund=0x$(of 'deposits[0].refund')
expiry=$(of sweep.expiry)
next=0x$(vector .next.groups)
at=$(cast call "$VAULT" 'depositAddress(bytes32)(address)' "$commit")

sweep() {
  call "sweep(bytes32,uint64,$SIGNERS,$SIGNERS)" "$commit" "$expiry" "$(signers sweep.operator_signatures 5)" \
    "$(signers sweep.cosigner_signatures 2)"
}
recover() { call "recover(bytes,uint64,$SIGNERS)" "$next" "$expiry" "$(signers recover.recovery_signatures 3)"; }
propose() {
  call "propose(bytes,uint64,$SIGNERS,$SIGNERS)" "$next" "$expiry" "$(signers propose.operator_signatures 5)" \
    "$(signers propose.cosigner_signatures 2)"
}
accept() {
  call "accept(uint64,$SIGNERS,$SIGNERS)" "$expiry" "$(signers accept.operator_signatures 3)" \
    "$(signers accept.cosigner_signatures 3)"
}
release() {
  LIMIT=$RELEASE_LIMIT call "release(bytes32,bytes32,uint256,$SIGNERS,$SIGNERS)" "0x$(of release.id)" \
    "0x$(of release.recipient)" "$(of release.units)" "$(signers operator_signatures 5)" \
    "$(signers cosigner_signatures 2)"
}
give_back() { send "$USER" 1000000 "$VAULT" 'refund(bytes32,bytes32)' "$inner" "$refund"; }

show "payment to a deposit address, by whoever sends it" pay
show "first sweep of a vault, 5 + 2 signatures" sweep
pay >/dev/null
show "later sweep" sweep
pay >/dev/null
show "refund" give_back
pay >/dev/null
show "refund of the same address again" give_back

cast rpc anvil_setBalance "$VAULT" 0x8ac7230489e80000 >/dev/null
before=$(cast rpc evm_snapshot | tr -d '"')
show "release, 5 + 2 signatures" release
cast rpc evm_revert "$before" >/dev/null

# An account without coins that never sent anything is one that nobody has used.
fresh() {
  cast rpc anvil_setBalance "$USER" 0x0 >/dev/null
  cast rpc anvil_setNonce "$USER" 0x0 >/dev/null
}
before=$(cast rpc evm_snapshot | tr -d '"')
fresh
show "release to an address that nobody has used" release
cast rpc evm_revert "$before" >/dev/null

# The proposal and the recovery both start with nobody pending.
before=$(cast rpc evm_snapshot | tr -d '"')
show "propose, 5 + 2 signatures, 12 names" propose
show "accept, 3 + 3 signatures" accept
cast rpc evm_revert "$before" >/dev/null
cast rpc evm_increaseTime 5 >/dev/null
show "recover, 3 signatures, 12 names" recover
