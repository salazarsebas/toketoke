# Tests of the whole system

The real programs run here: server, ten guardians, database and contracts, on a Bitcoin node with a chain of its own and a Stellar network of its own. The vaults get a node each: anvil, solana-test-validator and starknet-devnet. After each test, the books are compared with both chains. The tokens that exist have to be the ones the bridge issued, the reserve has to cover what was issued and is owed, and the coins of the reserve have to exist on Bitcoin.

| File | What happens to the bridge |
| --- | --- |
| [`e2e/good-paths`](e2e/good-paths.test.ts) | Nothing: a deposit and a withdrawal, while [`count-reserve.ts`](../examples/count-reserve.ts) counts the reserve from outside every few seconds. Then a server that lies about where the coins are. CI runs it for every change to the code |
| [`e2e/routes`](e2e/routes.test.ts) | For Ethereum, Solana and Starknet, side by side: a deposit and a withdrawal, with the exact balances on both sides and each vault holding what exists on Stellar, and a deposit that its depositor takes back. New guardians on Ethereum, a memo and a sign of life on Solana, a recovery on Starknet |
| [`adversarial/money`](adversarial/money.test.ts) | Too few operators, a credit sent again or altered, a recipient without a trustline, a deposit that is too small, the server killed at every step, the database gone, a deposit that a reorganization erased, a cancellation right after the request |
| [`adversarial/chains`](adversarial/chains.test.ts) | Guardians that restart in the middle of a payout, two deposits to one address, a source that lies or is down, a deposit that leaves the chain after it was attested |
| [`adversarial/stops`](adversarial/stops.test.ts) | One watcher stops a direction: what the API says, what stays open, how the council resumes |
| [`adversarial/operations`](adversarial/operations.test.ts) | Server and guardians killed again and again, two servers on one database, a payout that the miners leave behind, a stolen relayer key, ten transfers at once, a refund called directly on Stellar |
| [`adversarial/refund`](adversarial/refund.test.ts) | Nobody helps: the depositor takes a deposit back alone after 4,320 blocks, and not one block earlier |

GitHub runs the adversarial files every Monday, and when a pull request changes them.

## Run them

You need Docker, the PostgreSQL server programs and [rustup](https://rustup.rs). The other tools come from `ci/tools.lock`.

```sh
ci/e2e.sh                                 # both files of e2e, side by side
ci/e2e.sh ./adversarial/money.test.ts     # one file of attacks and failures, up to 20 minutes
```

## What they leave out

- A refund of a vault is called `refunded` only after up to an hour. The test moves that time in the database.
- Moving the vault of Bitcoin to new holders, a deposit that is too old, and a cancellation in the very ledger of the approval. The tests of the contracts cover their rules, nothing covers them with the real programs.
- Payouts on the real signet. The guardian and the light client are compared with real blocks and the deployed contracts by `cargo test -p toketoke-guardian --test live -- --ignored`, which needs no coins.

The rules of the contracts are tested in [`contracts`](../contracts), where [random histories](../contracts/bridge/src/test/property.rs) of users, miners and thieves look for a way to break the books. The parts of the programs have their tests next to the code.
