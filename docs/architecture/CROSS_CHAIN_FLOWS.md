# Cross-chain flows

"Server" below means our server, but the contract calls on this page do not depend on it: somebody else can make them with their own account. The exception is `relocate`, described below.

## Into Stellar

```mermaid
stateDiagram-v2
  [*] --> waiting_for_deposit
  waiting_for_deposit --> seen
  seen --> confirming
  confirming --> attesting: 3 confirmations
  attesting --> issuing: 5 of 7 operators signed
  issuing --> completed
  attesting --> action_required
  action_required --> refunding: refuse
  refunding --> refunded
  waiting_for_deposit --> expired
```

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

```mermaid
stateDiagram-v2
  [*] --> requested: your wallet signs
  requested --> cancelled: you cancel
  requested --> approved: tokens burned, transaction recorded
  approved --> signing
  signing --> broadcast
  broadcast --> confirming
  confirming --> completed: 3 confirmations, settle
```

| State | What is happening, who acts | When it fails |
| --- | --- | --- |
| `requested` | You call `bridge.request` with your own wallet. Your tokens go into escrow; fee and payout are fixed | You can `cancel` at any time before approval, also while everything is stopped |
| `stopped` | A stop is active or the books do not balance. Approval is blocked | Cancel, or wait for the stop to end |
| `approved` | `approve` builds the exact Bitcoin transaction, burns the tokens and reserves the coins. The server does it first, with up to 50 withdrawals in one transaction; after 2 hours anybody can. 1 BTC or more waits 6 hours | It cannot be cancelled from here on |
| `signing` | Each guardian rebuilds the transaction from what Stellar records and signs only if it matches | Fewer than 5 operators or 2 co-signers: the payout waits. After about six months without a move, the recovery holders can move the coins |
| `broadcast`, `confirming` | The server sends the transaction with a child that pays the miner | Not mined after three blocks: a new child with a higher fee, no new signatures. If the server's fee wallet is empty, it reports itself as unavailable |
| `completed` | `settle` proves the transaction to the contract | A recorded coin is spent by another transaction: somebody calls `report`, and the withdrawal can be approved again with other coins |

A payout or credit is shown as `completed` only after the destination chain is final.
