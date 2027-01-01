# Cross-chain flows

"Server" below means our server, but the contract calls on this page do not depend on it: somebody else can make them with their own account. The exception is `relocate`, described below.

The first two parts are Bitcoin. The routes of Ethereum, Solana and Starknet [follow](#ethereum-solana-and-starknet). The picture of all statuses the API reports is [at the end](#the-statuses-of-a-transfer).

## Into Stellar

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../diagrams/bitcoin-in-dark.svg">
  <img src="../diagrams/bitcoin-in.svg" alt="Sequence into Stellar from Bitcoin. You ask for a deposit address, compute it again and pay it. The server brings block headers to bitcoin-client, which checks the work and signet's block signature. After 3 confirmations 5 of 7 operators sign. Credit is called with a proof, the bridge asks bitcoin-client whether the payment is in a block, and creates tkBTC through the issuer.">
</picture>

| State | What is happening, who acts | When it fails |
| --- | --- | --- |
| `waiting_for_deposit` | You have a deposit address. It contains your Stellar address and your refund key, so nobody can redirect the money. Your wallet pays it | Nothing is sent: the transfer ends as `expired`. It goes on if the payment comes after all |
| `seen`, `confirming` | The server sees the payment and waits for 3 confirmations, or 100 for a block reward. It relays block headers to `bitcoin-client` | A reorganization removes the payment: it goes back to waiting |
| `attesting` | Each operator reads the transaction from its own sources and signs | 3 or more operators refuse or are offline: the credit cannot happen. After 4,320 blocks (about 30 days) you take the bitcoin back with your refund key |
| `issuing` | Anybody calls `bridge.credit` with the transaction, its proof and the signatures. The contract checks all of it and mints | The recipient has no trustline: the call fails, nothing is spent, and it can be repeated once the trustline exists |
| `completed` | The token is in your account | |
| `action_required` | The deposit cannot be credited as it is: no trustline, too small, or older than 1,008 blocks | Fix the cause, or ask for a refund |
| `refunding`, `refunded` | `refuse` records a Bitcoin payment of exactly this deposit to your refund key. The signers sign it like a payout. The recipient can call it at any time; anybody can if the deposit is too small or too old | The server pays the miner for a refund only from the smallest deposit (5,000 satoshis) upwards; below that, somebody else has to attach the fee. If the signers are gone, the refund branch of the address still opens after 4,320 blocks |

Deposits that stay unspent for a while are moved into the vault (`relocate`), because a deposit address lets the depositor take the coin back after 4,320 blocks. The server's relayer account records these moves after 432 blocks. A deposit older than 1,008 blocks can be swept by anybody, one at a time. In both cases the signers still have to sign.

## Out of Stellar

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../diagrams/bitcoin-out-dark.svg">
  <img src="../diagrams/bitcoin-out.svg" alt="Sequence out of Stellar to Bitcoin. You request a withdrawal. Approve burns the tokens and writes the exact Bitcoin transaction. Operators and co-signers sign that transaction and no other. It is sent, pays you, and a proof that it was mined settles it on Stellar.">
</picture>

| State | What is happening, who acts | When it fails |
| --- | --- | --- |
| `requested` | You call `bridge.request` with your own wallet. Your tokens go into escrow; fee and payout are fixed | You can `cancel` at any time before approval, also while everything is stopped |
| `stopped` | A stop is active or the books do not balance. Approval is blocked | Cancel, or wait for the stop to end |
| `approved` | `approve` builds the exact Bitcoin transaction, burns the tokens and reserves the coins. The server does it first, with up to 50 withdrawals in one transaction; after 2 hours anybody can. 1 BTC or more waits 6 hours | It cannot be cancelled from here on |
| `signing` | Each guardian rebuilds the transaction from what Stellar records and signs only if it matches | Fewer than 5 operators or 2 co-signers: the payout waits. After about six months without a move, the recovery holders can move the coins |
| `broadcast`, `confirming` | The server sends the transaction with a child that pays the miner | Not mined after three blocks: a new child with a higher fee, no new signatures. If the server's fee wallet is empty, it reports itself as unavailable |
| `completed` | `settle` proves the transaction to the contract | A recorded coin is spent by another transaction: somebody calls `report`, and the withdrawal can be approved again with other coins |

A payout or credit is shown as `completed` only after the destination chain is final.

## Ethereum, Solana and Starknet

The whole-system test passed for all three networks in both directions on 31 December 2026, with local nodes of Ethereum, Solana and Starknet and the contracts on the public Stellar testnet. No contract on Stellar checks these networks: the gateway believes the two groups.

What counts as final: the block tag `finalized` on Ethereum (about a quarter of an hour on Sepolia), the commitment `finalized` on Solana, `ACCEPTED_ON_L2` in a closed block on Starknet, which its sequencers can still undo until Ethereum has the block.

### Into Stellar

The deposit address follows from the vault and from 32 bytes, the commit, so it can be computed again by anybody who knows your account, the memo if there is one, your refund address and the number.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../diagrams/deposit-address-dark.svg">
  <img src="../diagrams/deposit-address.svg" alt="The Stellar network, the gateway, your account with its memo, a number and your refund address are hashed into 32 bytes, the commit. With the vault it gives one address: CREATE2 on Ethereum, a program address on Solana, a contract address on Starknet. On all three it can only go into the vault or back to your refund address.">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../diagrams/into-stellar-dark.svg">
  <img src="../diagrams/into-stellar.svg" alt="Sequence into Stellar. You ask for a deposit address and compute it again. You pay it. The guardians check it and sign the sweep, the server, or anybody, brings it, and the vault records a deposit. When it is final 5 of 7 operators and 2 of 3 co-signers sign. The gateway checks both groups and the issuer creates the tokens once.">
</picture>

| Status | Who does what | Who can stop it | How it goes on |
| --- | --- | --- | --- |
| `awaiting_funds` | You get an address and pay it from any wallet | Nobody can stop a payment on the other network | Nothing arrives: the transfer ends as `expired`, and goes on if the coins come after all |
| `confirming` | Coins are at the address. Both groups check that they can be credited and sign a sweep. The server, or anybody, brings it, the vault records a deposit, and everybody waits until it is final | You, with a refund, until the sweep. 3 operators or 2 co-signers who do not sign. A recipient that cannot receive (`action_required`). Less than the minimum (`on_hold`) | Create the account or the trustline, or send more to the same address. Or take the coins back |
| `authorizing` | Each guardian reads the vault from two servers, checks that the address stands for your account, and signs | 3 operators or 2 co-signers who refuse or are offline. A watcher with `stop_credits` (`on_hold`, `stopped`) | When enough of them sign again. The council (5 of 7) calls `resume_credits` |
| `settling` | The server, or anybody, calls `gateway.credit` with both quorums | A missing account or trustline (`action_required`). The issuer's limit (`on_hold`, `limit_reached`) | Create the account or the trustline. The limit refills with time. Nothing is spent by a failed call |
| `completed` | The token is in your account | | |

**Taking coins back.** As long as the vault has not taken them, whoever holds the key of the refund address calls `refund` and gets everything at the deposit address, whatever the amount. It needs nobody else. The website offers it on Ethereum, and [`take-back-vault.ts`](../../examples/take-back-vault.ts) does it on all three networks. The transfer ends as `refunded`. After the sweep there is no refund.

A deposit of more than the maximum, a quarter of the bucket, becomes several deposits, and so several transfers.

### Out of Stellar

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../diagrams/out-of-stellar-dark.svg">
  <img src="../diagrams/out-of-stellar.svg" alt="Sequence out of Stellar. You call withdraw on the gateway, which burns the tokens at once and records the withdrawal. 5 of 7 operators and 2 of 3 co-signers read the record and sign. The server, or anybody, hands the signatures to the vault, which checks them, that this withdrawal was never paid and its limit, and pays you.">
</picture>

| Status | Who does what | Who can stop it | How it goes on |
| --- | --- | --- | --- |
| `awaiting_funds` | You call `gateway.withdraw` with your wallet | A watcher with `stop_withdrawals`: no new withdrawal for 24 hours | It ends by itself, or the council calls `resume_withdrawals`. If you never sign, `expired`. The API refuses a recipient that cannot receive (`recipient_cannot_receive`). A call to the gateway made without it does not check that |
| `authorizing` | The tokens are burned and the withdrawal is recorded. Guardians read it at two Stellar servers and sign | 3 operators or 2 co-signers who refuse or are offline. Guardians also sign nothing while withdrawals are stopped | When enough of them sign again. You cannot cancel: the tokens are gone |
| `settling` | The server, or anybody, calls `release` on the vault | The vault refuses: above what its bucket holds now, or a recipient that does not take the coins (`on_hold`, `vault_refused`) | The server tries again, taking turns between sweeps and releases. The bucket refills with time. The signatures do not expire, but after a change of guardians the new ones have to sign again |
| `completed` | The vault paid and nothing can undo it | | |

A stop on the gateway does not stop the vault. Signatures that exist already can still be used.

## The statuses of a transfer

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../diagrams/transfer-states-dark.svg">
  <img src="../diagrams/transfer-states.svg" alt="Into Stellar a transfer goes from awaiting_funds to confirming, authorizing, settling and completed. It can end as expired, wait as on_hold or action_required, or on Bitcoin go back through refunding to refunded. Out of Stellar it goes from awaiting_funds to authorizing, settling and completed. It can end as expired, wait as on_hold, or on Bitcoin end as refunded when you cancel.">
</picture>
