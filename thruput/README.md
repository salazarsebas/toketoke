# XLM on Thruput

tkXLM: XLM that is locked in our escrow on Stellar (`contracts/escrow`) and used on Thruput. Two contracts, made once: no
owner, no upgrade, no pause.

- **Client** (`client/`) knows ledgers of Stellar. It checks the signatures of Stellar's validators itself.
- **Bridge** (`bridge/`) is the token, with the interface of an ERC-20 and 7 decimals. It makes tokens for a lock that the
  client can prove, and destroys them for a payment on Stellar.

`proof/` reads Stellar's bytes for both, `builder/` turns the hash of a Stellar transaction into the calls to make, `relay/`
makes them, and `deploy/` makes all three contracts.

## Stellar to Thruput, without guardians

1. Somebody locks XLM in the escrow. Its event names the recipient on Thruput.
2. Anybody brings the ledger with `submit`: its header, `quorum` signed statements that closed it, and its transaction
   set. The client checks that different known validators signed for this network, that they all decided on this ledger,
   and that the set hashes to what they signed. A set that does not fit into one call goes on with `resume`.
3. Anybody calls `mint` with the results of the ledger and what the transaction returned. The bridge checks that they
   belong to that ledger, that the transaction succeeded and that the event is the escrow's. Each lock id pays once.
   Results that are too long go in with `begin`, `resume` and `mint_resumed`.

Nobody can change who gets the tokens, so it does not matter who makes the calls. `link` reaches an older ledger from the
one after it, without signatures. Nothing that was signed for a time before `since` counts: a test network that starts again
has the same passphrase and validators, and what they signed before is still signed.

Tokens are made no faster than a bucket refills (`burst`, `per_day`), and never more than `ceiling`. A lock that does not
fit now can be proven again later. The escrow takes in no more than its own `ceiling`, so what is locked can always be made.

## Thruput to Stellar, with guardians

`burn(units, recipient)` destroys tokens, records what is owed and emits `Burned`. The guardians see it and sign a
`release` of the escrow. **This direction is the weaker one**: the escrow cannot check Thruput, it trusts the signatures.

The recipient is `{ kind, key }`: kind 0 is an account (`G...`) and its ed25519 key, kind 1 a contract (`C...`) and its
id. The XDR of that `ScAddress` is `kind`, then for an account 4 zero bytes, then `key`. The bridge refuses what the
escrow never pays: itself, its token, its registries, an unknown kind and a key of zeros. It cannot see whether an
account exists on Stellar, so a program that burns has to check that first.

Burns are numbered. What the guardians sign names the burn by the hash of the Thruput network, the bridge, that number as 32
bytes, big-endian, which is topic 1 of `Burned`, and index 0. They sign only what they read themselves, and nothing at all
while there are more tokens than locked XLM ([guardian](../crates/guardian/README.md#burns-on-thruput)).

Futurenet has one public RPC, so there every guardian asks the same one. Whoever runs it could show them a burn that never
happened. Their limits and the escrow's bound what this could cost. A guardian with a node of its own should add it.

## What it trusts

- **Stellar's validators**: `quorum` of those in the settings. On the test network that is 2 of the 3 of the Stellar
  Development Foundation. They could make tokens out of nothing, at most what the bucket lets through.
- **The settings**, which are final. If the validators change their keys, or Stellar's protocol adds a value or a result
  that `proof/` does not know, nothing can be proven any more, and the escrow needs a new bridge. Unknown bytes are
  refused and never skipped.
- **The guardians**, for everything that goes back.

## Making it

The client, the bridge and the escrow name each other, so the order matters:

1. Compute the address of the escrow from network, creator and salt.
2. Deploy the client, then the bridge with the address of the client and of the escrow.
3. Create the escrow with the address of the bridge.

One command does it, after `tools/deploy` made the guardians' registries:

    for c in client bridge; do thruput build -p toketoke-thruput-$c; done
    bun deploy/src/cli.ts testnet

It compares the validators of the settings with what the validators say themselves, sends `set_up` in the transaction that
deploys, or a stranger could do it first, reads everything back, and writes the `thruput` part of
`deployments/<network>.json`. An interrupted run goes on where it stopped. It does not if one of the networks was reset since
it began: then everything has to be made again, with `--fresh`. The account that pays on Thruput is made in the
folder of the keys.

`set_up` checks what it can, but it cannot see the escrow. The command compares these:

| Bridge       | Escrow                                      |
| ------------ | ------------------------------------------- |
| `minimum`    | above `fee_ceiling`                         |
| `maximum`    | at most `maximum` and `burst`               |
| `burst`      | at least `maximum`                          |
| `unpayable`  | its token and both registries, ascending    |
| `ceiling`    | at least `ceiling`                          |
| `smallest`   | at most `minimum` less `fee_ceiling`        |

`tools/watch` compares every day what the client was made with and what Stellar has: protocol, validators and quorum. It also
says when one of our two contracts has few coins left.

## Costs

Measured on the local node of CLI 0.48.0. Thruput has no gas price, but one transaction may use 1,000 million,
and the account that sends it has to hold as many of the smallest units of Thruput's coin as the gas it allows.

| Call                                                      | Gas                      |
| --------------------------------------------------------- | ------------------------ |
| `submit`, set of 15,856 bytes, 2 signatures               | 388,990                  |
| the same with 3, after the ledger was stored              | 333,618                  |
| largest set seen, 105,944 bytes, in 3 calls               | 9.4 million              |
| `begin` and `resume`, results in two pieces               | 231,131 and 63,369       |
| `mint_resumed`                                            | 335,016                  |
| `submit` with the two calls for its deposit, by the relay | 502,790                  |
| `mint` with the same                                      | 379,382                  |

### Who pays for what is stored

Thruput keeps a deposit for every entry, 12,000 of the coin's smallest units and 10 per byte, and takes it from the contract
that holds the entry, never from the caller. So our contracts take a fixed amount from whoever creates one. It is final, about
twice the deposit, and the other half is there for prices that go up:

| Entry                            | Deposit | Costs  | Who pays                                     | Comes back                          |
| -------------------------------- | ------- | ------ | -------------------------------------------- | ----------------------------------- |
| a ledger                         | 13,050  | 26,000 | `submit`, `link` or the last `resume`        | `forget`, after a day, to anybody   |
| a set that is not complete       | 14,430  | 29,000 | the first `submit`                           | last `resume`; `abandon`, as next   |
| results in pieces                | 14,310  | 29,000 | `begin`, if the caller has none here         | `abandon`, after a day, to anybody  |
| a lock that was paid             | 12,010  | 25,000 | `mint`                                       | never                               |
| the recipient's first balance    | 12,080  | 25,000 | `mint`, on top                               | never                               |
| a burn                           | 12,800  | 26,000 | `burn`                                       | never                               |
| an allowance of tkXLM            | 12,000  | 25,000 | the first `adjust_allowance` for a spender   | `delete_allowance`, to the owner    |

A coin has 10 million of these units. What comes back is exactly what was paid, and goes to whoever deletes the entry.
So expect ledgers to be gone soon after a day; a later proof brings its ledger again. The amounts are in `settings()` of
both contracts and in `deposits` of the deployment file.

The contract takes the amount with an allowance, which has to be in the same transaction. `paying` in `relay/src/paying.ts`
makes the three calls: allow exactly that amount, our call, delete the allowance. **The third one matters.** An allowance is
an entry of the coin's own contract, which may have nothing left to pay for it, and then the transaction never gets into a
block. What is made and deleted in one transaction needs no deposit. It also takes back what was not used. A wallet should
have no other allowance for our contracts, because this one ends it. Of two such transactions of one account in one block,
one has to be sent again.

Transfers are free, so that every wallet works. They would be a way to make entries for nothing, so an address holds nothing
or at least `smallest`, 1 tkXLM: a transfer after which the sender has less, or the receiver, fails with `TooSmall`. An emptied
balance has no entry. `burn` may leave a remainder, because it is paid for and nobody should have to stay for one.

Whoever empties a balance, by a transfer or a burn, can be held up: if somebody sends a unit in the same block, one of the two
has to come again, and then the balance is another one. This goes on for as long as somebody pays for it in each block. It
does not stop who leaves at least 1 tkXLM behind, but a burn is at least 2, so a holder of less than 3 cannot burn that way.

**Known limit.** A holder can still open one balance for each tkXLM, and each keeps about 12,080 units of the bridge's coins.
So 1,000 tkXLM on 1,000 addresses keep 1.2 coins. They stay the holder's, and come free when the balances end. A burn of a whole
balance less one unit leaves an entry for nothing, but costs at least 2 tkXLM that leave, the fee of the release, and 26,000
units, which is more than both entries need. If the bridge runs out, transfers to new addresses and refunds of allowances
stop. Locks and burns go on, because they pay for themselves. Anybody can send the contract coins, and then all of it works
again.

One call holds 65,536 bytes, and its memory holds less: about 47,000 bytes of a set. The builder cuts at 40,000.

All calls of a block see the state before it. Two that write the same entry cannot both happen: the second gets the
status `retry` and has to be sent again. So there is one mint and one burn per block, and of two relays
with the same ledger or lock in one block only one pays and the other looks again.

## The builder

    bun install
    bun builder/src/cli.ts TRANSACTION --escrow C...

It prints the locks of that transaction and the calls to make. It reads Stellar's public archive and RPC, and it is not
trusted: the contracts check everything again. `--quorum`, `--validator`, `--rpc`, `--archive` and `--passphrase` are for
another network than the test network.

## The relay

    bun relay/src/cli.ts --key FILE

It looks for locks of the escrow on Stellar and proves each on Thruput, after the public archive has the ledger, which takes up
to five minutes or so. The bridge says what was paid, so anybody can run another one, and it does not matter who is first. Its
key, a file as `deploy/` makes it, pays for the calls and can do nothing else.

Stellar's RPC forgets events and transactions after about a week, and a lock may have to wait longer. So the relay writes what
a transaction returned into a file as soon as it sees a lock, and a restart goes on from there. The file is beside the key
(`FILE-locks-` and the start of the bridge's id), or where `--waiting` says. A lock that no relay saw in that week is still
good: `--transaction HASH` proves it with an RPC that remembers the transaction.

## Could the way back work without guardians?

Not today. On 31 December 2026, on Futurenet:

- All of 600 blocks that were looked at, out of the last 900,000, came from one proposer. It looks like one validator.
- Neither the RPC nor the firehose gives the signatures of validators, only hashes and the value they agreed on.

The header of a block does hold a hash over its events, and Stellar can check ed25519 and SHA-256. So the escrow could check
a burn as soon as there are several independent validators with known keys, their signed statements are public and kept, and
the format of what they sign and of the proof from the hash to one event is documented.

## Test

    ./test.sh

It checks format and lints, reads real ledgers of Stellar's test network (`fixtures/`), runs both contracts as native code
and as the guests that are deployed, tests the programs in TypeScript, and then takes the contracts to a local node. The locks
in it come from a Stellar of our own, with our keys.

    bun deploy/test/rehearse.ts local|futurenet

makes throwaway registries and the real escrow on Stellar's test network, client and bridge on Thruput, locks XLM, lets the
relay prove it with what Stellar's validators signed, and burns. It takes about ten minutes. On 31 December 2026 it passed on a
local node and on Futurenet, where guardians then signed the burn and the escrow paid it. That set was made to be thrown away. The one that stays is in
[deployments](../deployments/README.md#xlm-on-thruput).
