# Contracts

Six contracts on Stellar. None of them can be upgraded and none has an administrator. A new version is a new deployment. Four carry the Bitcoin route. The fifth, `gateway`, carries the routes of Ethereum, Solana and Starknet, once per asset, each with an `issuer` of its own. The sixth, `escrow`, is for the way to Thruput: it creates nothing and keeps an asset that exists on Stellar. `shared` is no contract. It is the code that `gateway` and `escrow` have in common.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../docs/diagrams/contracts-calls-dark.svg">
  <img src="../docs/diagrams/contracts-calls.svg" alt="The bridge asks bitcoin-client whether a deposit is proven and the registry of the operators whether it is signed. A gateway asks the registries of both groups. Each has an issuer of its own that creates and burns one token. The escrow asks both registries too and has no issuer. Watchers and council can stop and resume them.">
</picture>

**`bitcoin-client`** follows the Bitcoin chain with the most work, from a checkpoint that is fixed at deployment. It checks the link, the proof of work, the difficulty and the time of every header, and on signet the signature of the block. Anybody may call `submit`. A competing branch arrives in one call and has to carry more work than what it replaces. `verify` says whether a transaction is in the chain and how deep. It trusts its checkpoint, including the time at which the difficulty period began, and whoever makes the blocks: miners on mainnet, two known signers on signet. It cannot see whether a block's transactions are valid. A reorganization is limited by the number of headers that fit in one transaction.

**`guardian-registry`** is deployed twice with the same code: for the seven operators, of whom five make a quorum, and, when there are routes, for the three co-signers, of whom two do. It knows its set and threshold. `check` answers whether a quorum signed a given transfer. Anybody may ask, and it records nothing, so nobody can use up an attestation. A quorum may replace the set with `rotate`. Each guardian may `resign`. The council may `revoke` a key as long as more than a quorum remains, and may announce new guardians and install them after a delay with `recover`, unless the current ones show in the meantime that they still work. It trusts the quorum to read Bitcoin correctly, and the council not to abuse a long silence of the guardians.

**`issuer`** administers one token. Only its bridge, or the gateway of its asset, can call it, and that address is fixed for good. Each deposit creates tokens once, never faster than the limit and never more than the ceiling. It trusts the bridge to say who receives tokens, and limits the damage if the bridge is wrong.

**`bridge`** holds the rules for the vault on Bitcoin. A deposit becomes tokens with `credit` when it is proven and a quorum has attested it, or goes back with `refuse`. A withdrawal starts with `request`, can be taken back with `cancel`, and becomes a Bitcoin transaction that the contract writes itself in `approve`. The holders of the vault sign what is on record and nothing else, and the record has all they need for that: the transaction, whom it pays, and what the address of every deposit in it stands for. `settle` completes a record with a proof. `report` proves that a coin was spent without a record, and then the bridge closes until both councils name new holders. Whether a depositor can have done it depends on the age of the coin, so after a reorganization `restore` has to show it in its new block first. It trusts `bitcoin-client` for what happened on Bitcoin and the holders of the vault not to sign anything else: five of seven operators and two of three co-signers can steal the reserve together.

**`gateway`** belongs to one vault on another network. `credit` creates tokens for a deposit that a quorum of each registry attests: the issuer uses each deposit id once. `withdraw` takes the tokens of their owner, burns what the vault is to pay, keeps the fee and records the withdrawal for the guardians to sign. It cannot see the other network: it believes the two quorums, and nothing else stands behind a credit. Of its settings only the watchers and the two smallest fees can change, and no smallest fee can exceed a ceiling that is fixed for good. A lower fee counts at once, a higher one after a delay, and `fees` shows it from the start. `withdraw` refuses a fee above the owner's `max_fee`.

An exchange has one account for many customers and tells them apart by a memo. A `credit` with a memo sends the tokens to the multiplexed address of that account, so the token's own event carries the memo. The registries know no memo. So the guardians attest `sha256(id || memo)` in place of the id, with index 1 in place of 0. Without the other index, the same signatures would pass for a second deposit without a memo.

**`escrow`** keeps one asset while a token on Thruput stands for it. `lock` takes the asset, keeps the fee and announces id, recipient and units in an event. The contract on Thruput checks a proof of that event and believes nobody. The other direction is the weaker one: `release` pays for a burn on Thruput that a quorum of each registry attests, as `gateway` does, and no proof stands behind it. It pays each id once, never faster than its limit, and never more than was locked. The fees are what it has beyond that.

The two contracts name each other, and both addresses are fixed for good. The address of a contract on Stellar follows from network, creator and salt, and not from its settings. So compute the address of the escrow, create the contract on Thruput with it, then create the escrow with the address on Thruput. Nobody can change either later.

## Who may call what on a gateway

| Call | Who |
| --- | --- |
| `credit` | Anybody, with the attestations of both groups |
| `withdraw` | The owner of the tokens. It cannot be cancelled |
| `collect` | Anybody. Fees go to the treasury |
| `stop_credits` | Any watcher. Lasts until the council calls `resume_credits` |
| `stop_withdrawals` | Any watcher, for 24 hours, and the same one again after 7 days. The council can end it with `resume_withdrawals` |
| `appoint` | The council. Names the watchers anew. A watcher who stays has not earned another stop by that |
| `set_fees` | The council. Lower at once, higher after the delay, never above the ceiling |

A stop blocks `credit` or `withdraw`. It does not reach the vault.

## Who may call what on the escrow

| Call | Who |
| --- | --- |
| `lock` | The owner of the asset. It cannot be cancelled |
| `release` | Anybody, with the attestations of both groups |
| `collect` | Anybody. Fees go to the treasury, and nothing that is locked |
| `stop_locks` | Any watcher. Lasts until the council calls `resume_locks` |
| `stop_releases` | Any watcher, for a fixed time, and the same one again only after a longer pause. The council can end it with `resume_releases` |
| `appoint`, `set_fees` | The council, as on a gateway |

A stop of locks does not reach what is already locked: it can always be proven on Thruput.

## Who may call what on the bridge

| Call | Who |
| --- | --- |
| `credit`, `settle`, `report`, `list`, `discount`, `restore`, `pay_fees` | Anybody. The arguments are proofs |
| `refuse` | The recipient, or anybody if the deposit is too small or too old to be credited |
| `request`, `cancel` | The owner of the tokens |
| `approve` | The relayer at once, anybody after two hours. Large amounts wait six hours for both. Coins of holders who were replaced twice, or after a theft, pay nobody and can only be moved |
| `relocate` | The relayer. Anybody for a single deposit that is too old for a payout. Pieces are at least 1/32 of the payout window, or of the reserve if that is smaller, so that the largest payout still fits into one transaction |
| `stop_credits` | Any watcher. Lasts until the council calls `resume_credits` |
| `stop_payouts` | Any watcher, for 24 hours, and the same one again after 7 days. The council can end it with `resume_payouts` |
| `rotate` | Both councils together |
| `appoint` | The council. Names the relayer and the watchers anew |

A stop blocks `credit` or `approve` and nothing else. Whoever has an open request can cancel it, a deposit can be refused, and records are completed. Somebody whose tokens are burned and whose payout was lost on Bitcoin has to wait for the stop to end. One watcher can close payouts for one day in seven. Seven who take turns can close them for good, unless the council ends each stop. A watcher who misuses this, or a stolen key of a watcher or of the relayer, loses its rights with `appoint`.

## What always holds

`reserve = issued + owed + surplus`, in satoshis, with a surplus of zero or more unless a loss on Bitcoin was proven. While the surplus is negative, nothing is credited or approved. `bridge/src/test/property.rs` checks this after every step of random histories with thieves, reorganizations and stops.

## Known limits

- A reorganization deeper than the confirmations we wait for is not undone. If it erases a deposit, `discount` shows the loss. If an open record already spends that deposit, the record stays open and its payees wait, because nothing proves that the deposit will never come back. What `settle` and `report` concluded stays as well.
- Four weeks after a deposit its depositor can take it back alone. If it was credited and nobody moved it into the vault, that is a loss. The relayer moves deposits after three days, and after a week anybody can.
- A refused deposit that is older than that may be taken by the depositor or by the holders of the vault, and the bridge cannot tell which. It assumes the depositor.
- After a `rotate`, only addresses of the current and the previous keys are accepted, and after a theft only the current ones. Money sent to an older address goes back with its refund key, after about 30 days. If the previous holders are under suspicion and nothing was stolen yet, call `rotate` twice, or they can still take new deposits to their old addresses.
- `rotate` cannot tell whether the new holders have their keys. Let each of them sign something first.
- `report` and `list` read transactions of up to 100,000 bytes without witness data. Nodes do not relay larger ones, a miner could still include one.
- While coins are missing, nobody is paid, also not those whose tokens were burned before the loss.
- The last user needs a coin that is not theirs: change below 5,000 satoshis cannot exist. A new deployment therefore starts with a small coin of its own, added with `list`.

## Cost

The tables below are of the four contracts of the Bitcoin route. `gateway` and `escrow` are not in them.

One transaction may use 400 million instructions, 40 MB of memory, 200 written entries and 132,096 written bytes. Measured with the compiled contracts on the local host. Signatures of the Stellar transaction itself are not included.

| Call | Instructions, millions | Memory, MB | Entries written | Bytes written |
| --- | --- | --- | --- | --- |
| `bitcoin_client.submit`, one header without signature | 0.6 | 1.2 | 2 | 744 |
| `bitcoin_client.submit`, one signet header | 3.8 | 1.2 | 2 | 816 |
| `bitcoin_client.submit`, 3 signet headers | 9.9 | 1.3 | 4 | 1,120 |
| `bridge.credit` | 7.9 | 2.7 | 7 | 1,972 |
| `bridge.list`, three coins | 2.6 | 2.4 | 4 | 1,276 |
| `bridge.request` | 0.9 | 1.3 | 4 | 908 |
| `bridge.cancel` | 0.9 | 1.3 | 4 | 908 |
| `bridge.approve`, one deposit and one payee | 4.4 | 2.7 | 7 | 2,424 |
| `bridge.settle` | 1.3 | 2.4 | 3 | 1,160 |
| `bridge.approve`, 33 deposits and one payee | 23.9 | 7.1 | 39 | 15,512 |
| `bridge.approve`, one coin and 190 payees | 57.9 | 12.8 | 196 | 94,468 |
| `bridge.relocate`, 34 deposits | 26.8 | 8.4 | 36 | 14,420 |
| `bridge.refuse` | 6.3 | 2.9 | 7 | 2,052 |
| `bridge.list` from a transaction of 53 kB | 6.5 | 2.5 | 2 | 612 |
| `bridge.report` of a transaction of 53 kB | 6.3 | 2.7 | 2 | 612 |
| `bridge.rotate` | 2.2 | 1.7 | 4 | 3,904 |
| `bridge.pay_fees` | 1.6 | 1.6 | 3 | 728 |
| `bridge.stop_payouts` | 1.4 | 1.5 | 2 | 3,552 |
| `bridge.stop_credits` | 1.2 | 1.4 | 2 | 3,552 |
| `bridge.resume_payouts` | 1.2 | 1.4 | 2 | 3,552 |
| `bridge.resume_credits` | 1.2 | 1.4 | 2 | 3,552 |
| `bridge.discount` | 1.5 | 2.5 | 2 | 612 |
| `bridge.restore` | 2.8 | 2.5 | 2 | 612 |
| `guardian_registry.check` | 4.4 | 1.2 | 0 | 0 |
| `guardian_registry.rotate` | 10.0 | 1.2 | 3 | 1,284 |
| `guardian_registry.revoke` | 0.7 | 1.2 | 3 | 688 |
| `guardian_registry.resign` | 1.4 | 1.2 | 2 | 616 |
| `guardian_registry.announce_recovery` | 0.7 | 1.2 | 2 | 784 |
| `guardian_registry.recover` | 6.2 | 1.2 | 4 | 1,356 |

| Contract | Size as deployed, bytes |
| --- | --- |
| `bitcoin_client` | 26,544 |
| `bridge` | 63,773 |
| `guardian_registry` | 18,676 |
| `issuer` | 7,330 |

## Build and test

```text
cargo test --workspace                          against the Rust code
WASM=<folder> cargo test --workspace            against compiled contracts
CASES=5000 cargo test -p bridge every_history   more random histories, 300 by default
UPDATE_VECTORS=1 cargo test -p bridge vectors   write crates/bitcoin/vectors again
```

`ci/build-contracts.sh` compiles what is deployed.
