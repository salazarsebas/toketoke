# Asset accounting

## Units

Bitcoin counts in satoshis (8 decimals). tkBTC has 7 decimals, so its smallest unit is 10 satoshis.

tkETH, tkSOL and tkSTRK have 7 decimals too. Their vaults count in the same units as the tokens: 1 unit is 10^11 wei, 100 lamports or 10^11 fri. What is below one unit is not credited. The rest of this page is about Bitcoin unless it says otherwise.

## The books

The `bridge` contract keeps a list of the Bitcoin outputs (coins) behind the token. It learns about each one from an inclusion proof, or from a payout it wrote itself. From that list:

```
reserve = issued + owed + surplus        surplus >= 0
```

| Term | Meaning |
| --- | --- |
| `reserve` | The listed coins, including those reserved for a payout |
| `issued` | Tokens created and not burned, including those waiting in escrow and collected fees |
| `owed` | Payouts and refunds that are recorded and not yet proven on Bitcoin |
| `surplus` | What is left: fractions below 10 satoshis, and coins somebody added |

Every coin that a payout or move spends has to be in Bitcoin's best chain. When `surplus` is negative, or a coin left the vault without a record, the contract refuses new credits and new payouts. It decides this from the books, with no administrator.

## Each operation

| Operation | reserve | issued | owed | Tokens |
| --- | --- | --- | --- | --- |
| Credit a deposit of `g` satoshis | + g | + whole units of g | | Recipient gets the units less the fee; the fee stays in the bridge |
| Request a withdrawal | | | | Move into escrow |
| Cancel | | | | Back from escrow |
| Approve | | - payout | + payout | Payout burned, fee stays in the bridge |
| Payout proven on Bitcoin | - inputs, + change | | - payout | |
| Refund of a refused deposit | + g, then - g | | + g, then - g | None are ever created |

Collected fees go to the treasury with `pay_fees`, which anybody can call. It is a call of its own, so a treasury that cannot receive blocks nobody.

Change from a payout is listed again when the payout is proven.

## Fees and limits

| Value | On this testnet |
| --- | --- |
| Fee in each direction | 0.10%, at least 500 satoshis, taken in tokens |
| Smallest deposit, smallest payout, smallest change | 5,000 satoshis |
| Created by `issuer` | at most 3 BTC at once, 25 BTC a day, 100 BTC in total. Fixed for good |
| Paid out | at most 3 BTC at once, refilled over 10,368 seconds |
| Payouts of 1 BTC or more | wait 6 hours before they can be approved |

The miner fee of a payout is not paid by the reserve. A separate child transaction pays it, from a small wallet of the server.

## Checking it yourself

1. Read the totals from the `bridge` contract.
2. Read the supply of tkBTC from the Stellar network. Use the network's own figure: holders can destroy tokens without telling the contract, which only helps the reserve.
3. Ask a Bitcoin signet node which of the listed outputs are unspent.

[`count-reserve.ts`](../../examples/count-reserve.ts) does this from the outside. It believes the explorer and the two Stellar servers you name, and our server only for the list of addresses.

The answer lags behind reality by the confirmations needed and by the time until somebody reports a spend. It shows a shortfall. It does not prevent one, and it is not a proof of reserves in any audited sense.

## Ethereum, Solana and Starknet

Each vault holds one coin and has one token. The books are two chains read side by side:

```
held >= issued + coming + leaving
```

| Term | Meaning |
| --- | --- |
| `held` | What the vault holds, in units, read on its network |
| `issued` | Tokens created and not burned, from the issuer of that token, collected fees included |
| `coming` | Deposits the vault recorded whose tokens do not exist yet |
| `leaving` | Withdrawals whose tokens are burned and that the vault has not paid |

`/v1/reserves` reports these per asset, as `covered`, `short` or `unknown`. No contract enforces this equation: Stellar cannot read the vault. A guardian signs no sweep while the vault holds less than was issued, and refuses to attest a deposit if the tokens for it would be more than the vault holds.

| Operation | held | issued | Tokens |
| --- | --- | --- | --- |
| `sweep` | + what was at the address | | None yet. It counts as `coming` |
| `credit` | | + the deposit | The recipient gets it less the fee, the fee stays in the gateway |
| `withdraw` | | - the payout | The payout is burned at once, the fee stays in the gateway |
| `release` | - the payout | | None |
| `refund` | | | None. The coins were at the deposit address and never in the vault |

`gateway.collect` sends the fees to the treasury, and anybody can call it.

### Fees and limits of the test settings

The fee is 0.10% in each direction, at least the value below. The council can change the two smallest fees up to the ceiling, and a rise counts after a day ([decision](../decisions/0015-fees-that-follow-costs.md)). Everything else is fixed when the vault and the gateway are made.

| Value | tkETH | tkSOL | tkSTRK |
| --- | --- | --- | --- |
| Smallest deposit and smallest payout | 0.005 | 0.01 | 25 |
| Smallest fee, in and out | 0.000064 and 0.00012 | 0.0016 and 0.0011 | 6.2 and 6.2 |
| Ceiling of the smallest fee | 0.004 | 0.009 | 20 |
| Largest deposit (a larger one is split) and largest payout | 0.25 | 12.5 | 25,000 |
| Created by the issuer: at once, a day | 1 and 10 | 50 and 500 | 100,000 and 1,000,000 |
| Created by the issuer: in total | 100 | 5,000 | 10,000,000 |
| Paid out by the vault: at once, refilled a day | 1 and 10 | 50 and 500 | 100,000 and 1,000,000 |

One transfer takes at most a quarter of the bucket, so that the ones before it do not make it wait. The deploy tool refuses numbers that do not fit together (`checkRules`).

They come from [`tools/deploy/src/config.ts`](../../tools/deploy/src/config.ts) and [`routes.ts`](../../tools/deploy/src/routes.ts).
