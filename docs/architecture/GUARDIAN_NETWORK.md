# Guardian network

A guardian is a program that holds keys and signs only what it has checked itself. The full list of checks is in [its README](../../crates/guardian/README.md).

| Group | Number | Needed | Signs |
| --- | --- | --- | --- |
| Operators | 7 | 5 | Deposit attestations and payouts |
| Co-signers | 3 | 2 | Payouts |
| Recovery holders | 3 | 2 | Nothing, unless the others are gone |
| Watchers | the 10 operators and co-signers | 1 | Stops |

On this test network **one party runs all of them**. The co-signers run the same program as the operators, so they are a second set of keys and not a second opinion on the code.

## Keys

| Key | Curve | Used for |
| --- | --- | --- |
| Attestation key (operators) | ed25519 | "This deposit is final and says exactly this" |
| Vault key | secp256k1 | Signing Bitcoin transactions |
| Stellar account | ed25519 | Stops, and membership of a council |

An attestation is a set of typed fields (network, contract, source transaction, output, asset, amount, recipient, signer set, expiry), hashed in the style of EIP-712. The contract fills the fields in from the transaction it has just proven. It expires within 24 hours and can be signed again.

## How a guardian decides

It asks the server what there is to look at and believes nothing it is told. Everything about a payout is read from the bridge, which stores the transaction, the withdrawals it pays and what each deposit address in it stands for.

- **Two pairs of sources.** Each check is made twice, each time with one Stellar RPC server and one Bitcoin server. Both must pass and agree. The clocks of the Stellar servers and the guardian's own must match.
- **Pinned vaults.** It signs only for vaults whose keys its owner has compared and written into its settings, and moves nothing from a newer vault to an older one.
- **Own limits.** Per transfer, per day of attestations and per period of payouts.
- **A journal.** It remembers every transaction it signed. It signs a replacement that shares no coin with an earlier one only when four sources say the old one is dead, and counts it against the limits again.
- **Stops.** While stopped it attests no deposit (stop of credits) or signs no payout of withdrawals (stop of payouts). It still signs refunds and sweeps.

## Stops and councils

| Call | Who | Effect |
| --- | --- | --- |
| `stop_credits` | any watcher | No credit until the council calls `resume_credits` |
| `stop_payouts` | any watcher | No approval for 24 hours. The same watcher can do it again 7 days later. The council can call `resume_payouts` |
| `appoint` | council | Names the relayer and the watchers anew |
| `rotate` | council and co-signer council | New vault keys |

A stop blocks `credit` or `approve` and nothing else.

The **council** is a Stellar account that needs 5 of the 7 operators, the **co-signer council** 2 of 3. After `rotate`, new deposits and change go to the new keys, and the old holders sign the moves of the existing coins. After a theft it also reopens the bridge. Every guardian has to add the new vault to its settings first.

## The registry

It holds the operators' attestation keys.

| Call | Who | Effect |
| --- | --- | --- |
| `rotate` | the current quorum, and every new key signs | New set |
| `resign` | one key | That key never counts again |
| `revoke` | the recovery holders' account | Removes a key, as long as more than a quorum remains |
| `announce_recovery`, `recover` | the recovery holders' account | Installs a new set after 7 days. An attestation of the current set cancels it |
