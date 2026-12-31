# Guardian network

A guardian is a program that holds keys and signs only what it has checked itself. The full list of checks is in [its README](../../crates/guardian/README.md).

| Group | Number | Needed | Signs |
| --- | --- | --- | --- |
| Operators | 7 | 5 | Deposit attestations, Bitcoin payouts and vault releases |
| Co-signers | 3 | 2 | Bitcoin payouts, vault releases, and deposit attestations of Ethereum, Solana and Starknet |
| Recovery holders | 3 | 2 | Nothing, unless the others are gone |
| Watchers | the 10 operators and co-signers | 1 | Stops |

On this test network **one party runs all of them**. The co-signers run the same program as the operators, so they are a second set of keys and not a second opinion on the code.

## Keys

| Key | Curve | Used for |
| --- | --- | --- |
| Attestation key (operators, and co-signers if there are routes) | ed25519 | "This deposit is final and says exactly this" |
| Message key | secp256k1 | Releases of the vaults on Ethereum, Solana and Starknet |
| Vault key | secp256k1 | Signing Bitcoin transactions |
| Stellar account | ed25519 | Stops, and membership of a council |

An attestation is a set of typed fields (network, contract, source transaction, output, asset, amount, recipient, signer set, expiry), hashed in the style of EIP-712. The contract fills the fields in from the transaction it has just proven. It expires within 24 hours, always at midnight or noon UTC, so that the signatures of several guardians fit together, and it can be signed again.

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

Each gateway has `stop_credits` and `stop_withdrawals` under the same rules, with the same watchers and council, and its own `resume_credits` and `resume_withdrawals`. The council of a gateway names its watchers anew with `appoint`, so a stolen watcher key can be taken out. Nothing else of a gateway's settings can change. A stop blocks `credit` or `withdraw` on that gateway. Guardians also sign nothing for a stopped direction. The vault itself has no stop.

The **council** is a Stellar account that needs 5 of the 7 operators, the **co-signer council** 2 of 3. After `rotate`, new deposits and change go to the new keys, and the old holders sign the moves of the existing coins. After a theft it also reopens the bridge. Every guardian has to add the new vault to its settings first.

## Vaults on other networks

No contract on Stellar checks Ethereum, Solana or Starknet, so what a guardian reads is all that stands between a lie and the tokens. Each check is made with two pairs of sources, one Stellar RPC server and one server of the other network, and both have to agree.

Before it attests a deposit, a guardian checks that the vault has it and nothing can undo it, that the address stands for the named recipient, that the gateway has not credited it, that it is within the limit for one deposit and for a day, and that the tokens would not exceed what the vault holds. Before it signs a release, it checks that the gateway has the record at both Stellar servers, that withdrawals are not stopped, that the vault has not paid it, and that it is within its limits. It writes both kinds to its journal and never signs the same id with another recipient or amount. The full list is in [its README](../../crates/guardian/README.md#vaults-on-ethereum-solana-and-starknet).

The names of 7 operators and 3 co-signers in a vault are fixed for good. Rotating a registry changes who can attest a deposit, not who can release from a vault.

## The registries

There are two. The operators' registry holds their attestation keys, and the bridge and every gateway use it. The co-signers' registry holds theirs, and only the gateways use it. What follows holds for each, except that the account that revokes and recovers is the recovery holders' for the operators' registry and the co-signers' own council (2 of 3) for theirs.

| Call | Who | Effect |
| --- | --- | --- |
| `rotate` | the current quorum, and every new key signs | New set |
| `resign` | one key | That key never counts again |
| `revoke` | the registry's account | Removes a key, as long as more than a quorum remains |
| `announce_recovery`, `recover` | the registry's account | Installs a new set after 7 days. An attestation of the current set cancels it |
