# toketoke-guardian

The program of an operator or a co-signer. It calls out and nobody calls in. It asks the server what there is to look
at, believes nothing it is told, reads both chains from two sources each, and signs what passes every check. If it does
not sign, it prints why.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/diagrams/guardian-checks-dark.svg">
  <img src="../../docs/diagrams/guardian-checks.svg" alt="The server says what is new and is not believed. The guardian makes every check twice, once with each pair of servers. Only if both arrive at the same result and its journal has nothing against it does it sign.">
</picture>

A check is made once with each pair of sources (one Stellar RPC server and one Bitcoin server). Both pairs have to pass
and arrive at the same result. The two Stellar servers have to give the same time within a minute, the earlier one is
used, and it has to be within 10 minutes of this machine's clock.

## Before an operator attests a deposit

1. The bridge is set up for the Bitcoin network this guardian is on.
2. No watcher has stopped credits.
3. The bridge recorded no loss, its coins cover tokens and open payouts, and the issuer has created no more than the
   books say.
4. The vault of the deposit is one of the `vaults` in the settings, and it asks for at least 5 operators and 2
   co-signers.
5. The guardian reads the Bitcoin transaction itself and builds the deposit address from the terms. The output pays
   exactly that address.
6. The amount is between 5,000 satoshis and 3 BTC.
7. The deposit has 3 confirmations, or 100 if it is a block reward, and is at most 1,008 blocks old.
8. The bridge has not credited or refused it, and it is unspent.
9. This key is in the current guardian set and in that vault.
10. The key never attested the same output with another recipient, amount or destination, and never signed a refund or a
    payout that spends it.
11. It has not attested more than 28 BTC within a day. A deposit whose refund the key signed no longer counts, but all
    that it attests within a day, returned or not, stays below 56 BTC.

## Before a key signs a payout

A record is named by its txid. Everything about it is read from the bridge.

1. The bridge is set up for this Bitcoin network.
2. The bridge has an open record under this txid, with no more than 195 inputs, payees and parts together.
3. If the record pays withdrawals: no watcher has stopped payouts, and the books are sound as above. Refunds and sweeps
   are signed regardless.
4. Every payee is a withdrawal that the bridge marks as approved for this very record, each one once.
5. The amount is what the burned tokens buy, and the fee kept is not above 0.10% (at least 500 satoshis). A withdrawal
   without tokens and fee is a refund that lost its coin and is paid from others.
6. No payment is above 3 BTC, a record pays no more than 6 BTC, and a payment of 1 BTC or more was requested at least 6
   hours ago.
7. Every input is a coin the bridge reserved for this record, with the value and the script Bitcoin shows for it, and 3
   confirmations, or 100 if it is a block reward.
8. A refund returns one deposit, whole, to the key named in its address. Checks 5 and 6 do not apply to it.
9. Every vault that the record spends from or pays to is one of the `vaults` in the settings, and nothing goes from a
   newer one to an older one.
10. The guardian builds the transaction itself from the coins, the withdrawals and the vault keys. Its txid is the one
    the bridge recorded.
11. This key is in that vault, in the group of its role.
12. Every transaction the key signed for the same withdrawal, with the same payee and amount, shares a coin with this
    one, so only one can confirm. An earlier one is no obstacle if both Stellar servers say that the bridge never
    recorded it, or if it is dead: both say that its record is lost, and both Bitcoin servers do not know it and say
    that one of its coins was spent in a block or is gone with its block.
13. It has not signed out more than 6 BTC within 10,368 seconds. A withdrawal that is signed again without a coin in
    common counts again.
14. Refunds have a limit of the same size for themselves, so that they do not hold up payouts. The bridge may have
    created tokens for the deposit, and a co-signer has no record of that. A single refund above 6 BTC does not count,
    because no tokens are ever created for such a deposit.

## Vaults on Ethereum, Solana and Starknet

For these there is no light client. The contracts on Stellar believe 5 operators and 2 co-signers, so what the guardian
reads is all that stands between a lie and the tokens. Each vault is one entry of `routes` in the settings, with two
servers of its network. As above, every check is made once with each pair of sources. Both roles sign here.

Before a key signs the order to take the coins at a deposit address into the vault. Until that happens whoever sent them
can take them back without any guardian:

1. Both servers of the network serve the network of the settings, and the gateway on Stellar is set up for this network,
   vault and asset.
2. No watcher has stopped credits.
3. The address stands for the recipient, the salt, the memo and the refund address that the server names. A contract gets
   no memo.
4. At least the gateway's minimum waits there, and no part that the vault makes of it is above this key's limit for one
   deposit.
5. The recipient can receive the tokens now: an account has an authorized trustline with enough room, a contract exists.
   It is none of the gateway's own contracts.
6. This key is in the vault's current group of its role. The signature is for the set number read from the vault.

An order that is signed within the same half hour is the same for all, and it lasts 60 to 90 minutes.

Before a key attests a deposit:

1. The same as checks 1 and 2 above.
2. The vault has this deposit, and nothing can undo it.
3. The address it was sent to stands for the recipient, the salt, the memo and the refund address that the server names.
   The memo is part of what the key signs.
4. The gateway has not credited it.
5. It is no more than the limit for one deposit.
6. With the tokens for this deposit, the issuer has created no more than the vault holds.
7. The registries of the gateway ask for at least 5 and 2 signatures, and this key is in the one of its role.
8. The key never attested the same deposit with another recipient, memo or amount, and stays within the limit per day.

Before a key signs a release:

1. The same as check 1 for an order.
2. The gateway has a record of the withdrawal, and both Stellar servers have the same one.
3. No watcher has stopped withdrawals.
4. The vault has not paid it.
5. It is no more than the limit for one payout.
6. This key is in the vault's current group of its role. The signature is for the set number read from the vault, and
   after a change of keys the same withdrawal is signed again for the new one.
7. The key never signed the same withdrawal with another recipient or amount, and stays within the limit per day. This
   is written to the journal before the signature is made.

The guardian also looks at the keys of each vault, at least every 10 minutes:

- When the vault saw no sign of its guardians for 90 days, or for half of its `quiet` time if that is shorter, the
  guardian signs a proposal of the groups that the vault has already. That changes nothing and keeps the recovery
  holders out. It signs only for groups whose hash is in the settings, and not while other groups that the guardians
  proposed wait for acceptance, because the proposal would take their place.
- It warns every hour of groups that are not in the settings and of a recovery that the operator did not expect.

A co-signer attests deposits of these vaults and never a deposit of Bitcoin.

## Burns on Thruput

XLM that is locked in the escrow on Stellar is used on Thruput (`thruput/`). The way there needs no guardian. For the way
back the escrow believes 5 operators and 2 co-signers, because it cannot check Thruput. A burn is known by its number. The
server names that and the escrow, and everything else is read. Both roles sign, each for its own registry.

1. Every source of Thruput serves the network of the settings, and the contract there belongs to the escrow of the
   settings.
2. Every one has the burn, with the same amount and recipient. A block of Thruput is final.
3. It is no more than the limit for one payout.
4. Both Stellar servers say that the escrow is set up for this network, contract and asset.
5. No watcher has stopped releases, and the escrow has not paid for this burn.
6. The escrow holds XLM for this burn, for the other burns that it has not paid, and for all tokens that there still are. Of
   the others the newest 32 count. What is locked for an unpaid burn that is older than those could pay for one that never
   happened, up to its amount, so a burn should not wait that long. If the XLM does not suffice, somebody made tokens that
   nobody locked anything for, and no burn is signed until people have looked at it.
7. The registries of the escrow ask for at least 5 and 2 signatures, and this key is in the one of its role.
8. The key never signed the same burn with another recipient or amount, and stays within the limit per day. This is
   written to the journal before the signature is made.

## What these checks do not cover

- The withdrawals and their amounts are read from the bridge. The guardian does not trace each one back to the
  transaction its owner signed.
- It does not count the coins of the whole reserve on Bitcoin, only those a payout spends.
- If both Stellar servers lie together, the amounts in checks 6, 11, 13 and 14 and the list of vaults are what is left.
  The wait of 6 hours does not help then, because the same servers say when a withdrawal was requested. By moving their
  clock they can also shorten a period by up to 20 minutes.
- Somebody who deposits 6 BTC and asks for them back again and again can hold up the refunds of others. They still get
  their deposit back alone after 4 weeks.

## Run it

```sh
toketoke-guardian --config guardian.json --identity operator-1.json --identity cosigner-1.json
```

`guardian.json`:

```json
{
  "server": "https://bridge.example",
  "bridge": "C...",
  "vaults": ["0020..."],
  "stellar_rpc": ["https://soroban-testnet.stellar.org", "https://soroban-rpc.testnet.stellar.gateway.fm"],
  "bitcoin": ["https://mempool.space/signet/api", "https://blockstream.info/signet/api"],
  "state_dir": "/var/lib/toketoke-guardian"
}
```

Optional: `passphrase` (testnet), `bitcoin_genesis` (signet), `interval_seconds` (20) and `policy`, which overrides the
values above (see `src/policy.rs`). A Bitcoin source may also be a node as `http://user:password@host:port`, with
`txindex=1`.

The guardian asks the server for work every 3 seconds and looks at what is new at once. After a refusal it looks again
after 3, 6 and 12 seconds and then every `interval_seconds`, and that is also the pause after a signature. So new work is
signed within seconds, while something that has to wait does not use up the requests that a public node allows. For the
same reason a network gets 40 looks within one such interval, however much the server names. What is new and what has
waited longest take turns, and so do deposits and withdrawals: many of one kind cannot keep the other waiting. Bitcoin
and every vault have a loop of their own, so a server that hangs holds up its network and no other.

With vaults on other networks:

```json
{
  "routes": [
    {
      "kind": "ethereum",
      "gateway": "C...",
      "network": "<64 hex>",
      "vault": "<64 hex>",
      "coin": "",
      "start": 123,
      "rpc": ["https://one.example", "https://two.example"],
      "groups": "<64 hex>"
    }
  ]
}
```

`groups` is the hash of the groups of guardians that this operator has compared. Without the right one the guardian signs
everything but the sign of life, and says so. After the keys changed, replace it with the hash of the new groups.
`expected_recovery` holds the hashes of groups that the recovery holders are expected to name. The guardian neither warns
of those nor stops them.

Take the values from the file of the deployment and compare the vault's settings on its own network. The limits are in
units of the token (7 decimals), and `policy` of a route overrides them:

| `kind` | `deposit` and `payout` | `deposits_per_day` and `payouts_per_day` |
| --- | --- | --- |
| `ethereum` | 2,500,000 | 100,000,000 |
| `solana` | 125,000,000 | 5,000,000,000 |
| `starknet` | 250,000,000,000 | 10,000,000,000,000 |

With the escrow for Thruput:

```json
{
  "thruput": {
    "escrow": "C...",
    "network": "<64 hex>",
    "bridge": "<64 hex>",
    "rpc": ["https://rpc.thruput.network"]
  }
}
```

All are in the deployment's file, under `thruput` (`contracts.escrow`, `network` and `bridge`). All servers in `rpc` have
to say the same. **One is allowed, because Futurenet has only one that is public, and then that one alone is believed
about Thruput**: who runs it, or comes between, could have burns paid that never happened, up to the limits. Name more
as soon as there are more. `policy` overrides `payout` (10,000,000,000 units, 1,000 XLM) and `payouts_per_day`
(400,000,000,000).

An identity file holds the keys of one signer, each 32 bytes in hex, and has to be readable by its owner only
(`chmod 600`):

```json
{ "role": "operator", "bitcoin_key": "...", "attestation_key": "...", "message_key": "..." }
```

`message_key` signs what the vaults of `routes` take and is needed only when there are some. The file of a recovery holder
has nothing but `message_key`. A co-signer needs `attestation_key` only then, or with `thruput`.

## Changing the keys of a vault on another network

People do this at a terminal, and none of it goes to the server. The next groups are in a file that everybody gets from
the holders and compares:

```json
{
  "operators": { "quorum": 5, "names": ["<40 hex>"] },
  "cosigners": { "quorum": 2, "names": ["<40 hex>"] },
  "recovery": { "quorum": 2, "names": ["<40 hex>"] }
}
```

```sh
# Shows what there is to sign: who comes, who goes, the quorums, until when it is good, and the digest.
toketoke-guardian keys propose --config guardian.json --gateway C... --groups next.json
# Signs it. All who sign need the same --expiry.
toketoke-guardian keys propose --config guardian.json --gateway C... --groups next.json --expiry 1800000000 \
  --identity operator-1.json --sign
# Brings enough signatures to the vault, paid by any account of its network.
toketoke-guardian keys propose --config guardian.json --gateway C... --groups next.json --expiry 1800000000 \
  --signature <hex> --signature <hex> --payer payer.key
```

The current guardians sign `propose`, then the next ones sign `accept`. From then on nothing that was signed before is
worth anything. If the guardians are gone, the recovery holders sign `recover` once `quiet` has passed without a sign of
them, and the next ones `accept` after `delay`. An order, or a proposal of the guardians, stops a recovery until then.
`payer.key` holds one key of 32 bytes in hex and nothing else, with `chmod 600`.

## The vaults

`vaults` lists the scriptPubKey, in hex, of every vault this operator accepts, the oldest first. The guardian does not
start without one, and it signs nothing that touches another or that moves coins from a newer one to an older one.
Without this, two servers that lie together could name keys of their own as the new holders and have the reserve moved
to them.

Do not copy the value from the server or from another operator's message alone. Take the public keys of all holders from
the holders themselves, check that your own key is among them, and compare the scriptPubKey built from those keys with
the one of the deployment (`vaults` in its file under `deployments/`) and with the one the bridge shows:

```sh
stellar contract invoke --id C... --source-account <any> --network testnet --send=no -- vault --version 0
```

Before the bridge rotates to new holders, every operator and co-signer adds the new vault at the end and restarts, or
nothing moves to it. Keep the old one in the list as long as it holds coins.

## What it needs

- Two Stellar RPC servers and two Bitcoin servers run by different people, and the address of the server. The program
  only refuses the same address twice. Two spellings of one server, or two servers of one provider, pass, and then a
  single liar is enough to deceive this guardian. The same goes for the two servers of a vault's network.
- A `state_dir` that survives restarts. It holds one journal per key: what the key signed. Do not delete or edit it. A
  guardian that cannot read its journal does not start. The file is written again as a whole for every signature, which
  is fine for a test network and not for a busy one.
- No funds. Nothing it does costs a fee.

## Tests

`cargo test -p toketoke-guardian` covers the refusals against an in-memory bridge, gateway, Bitcoin and vault.
`cargo test -p toketoke-guardian -- --ignored` compares the guardian with a bridge deployed on testnet.
