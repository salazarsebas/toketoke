# Asset accounting

## Units

Bitcoin counts in satoshis (8 decimals). tkBTC has 7 decimals, so its smallest unit is 10 satoshis.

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
