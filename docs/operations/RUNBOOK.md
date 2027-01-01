# Runbook

How to run the testnet release, and what to do when part of it fails.

## Parts

| Part | What it does | Keys it holds |
| --- | --- | --- |
| Contracts on Stellar testnet | Hold every rule. Nobody can upgrade or pause them as a whole | none |
| `server` | API, website, worker that relays headers and sends transactions | relayer account, a small Bitcoin fee wallet, and an account on each network it has a route to |
| `guardians` | Seven operators and three co-signers that check both chains and sign | vault, attestation and message keys |
| PostgreSQL | Jobs, transfers, collected signatures | none |

On the test network one party runs all of them.

## Run it on one machine

Docker with Compose and Buildx is enough. Stellar testnet has to be reachable.

```sh
infrastructure/up.sh            # own node of each network, new throwaway keys, new deployment
infrastructure/up.sh testnet    # signet, keys and contracts of deployments/testnet.json. Not while Railway runs with them
infrastructure/up.sh down lab   # stop, keep keys and data
infrastructure/up.sh reset      # delete the lab
```

The website and the API are on `http://localhost:8080`. Keys and settings are
outside the repository, in `~/.local/state/toketoke/<lab|testnet>/`
(`$XDG_STATE_HOME/toketoke` if that is set, or the folder that `TOKETOKE_STATE`
names), readable only by you. `infrastructure/up.sh reset` deletes the lab's
folder and its data, keys included. Do that after the contracts or the database
schema changed. The testnet keys stay in
`~/.config/toketoke/testnet`, which no script deletes. The first start builds the
contracts and the image, which took seven to ten minutes on an ARM Mac. Later
starts take seconds.

The lab has a node of Bitcoin, Ethereum (anvil), Solana (surfpool) and Starknet
(devnet), and a vault on each. Pay a deposit address, or give a user of the lab
coins, with

```sh
infrastructure/pay.sh ADDRESS AMOUNT [bitcoin|ethereum|solana|starknet]
```

Every node keeps its state in a volume, so `down` and `up.sh` continue where the
lab stopped. Devnet writes its state when it is stopped and every 30 seconds in
between: after a machine that was switched off, its last half minute is lost. If
the volume of one node is lost, start again with `reset`.

On signet, a vault of the deployment file is served when `<SYMBOL>_RPC_URL` and
`<SYMBOL>_RPC_URL_2` (`ETH`, `SOL`, `STRK`) name two nodes of its network.

`TOKETOKE_STATE`, `TOKETOKE_PROJECT` and `PORT` run a second lab next to the
first.

Logs: `docker compose -p toketoke-lab logs -f server operators cosigners`.

## Routes to Ethereum, Solana and Starknet

All three run on their public test networks, and the lab of `infrastructure/up.sh` has a node of each.

The server turns a route on when the deployment file names it and both variables are set. The guardians need the route in their settings, see [their README](../../crates/guardian/README.md#run-it).

| Network | Server of the network | Key of our account there | It should hold at least |
| --- | --- | --- | --- |
| Ethereum | `ETH_RPC_URL` | `ETH_KEY` | 0.03 ETH |
| Solana | `SOL_RPC_URL` | `SOL_KEY` | 0.2 SOL |
| Starknet | `STRK_RPC_URL` | `STRK_KEY` | 20 STRK |

Each key is 32 bytes in hex. The account pays for `sweep` and `release`, and the deploy tool deploys the vault with it (`eth-relayer`, `sol-relayer`, `strk-relayer` among its keys). It has no rights on a vault, so another funded account can take its place: set the variable and restart the server. On Starknet an account is a contract. The deploy tool makes it once its address holds STRK, and a key whose account was never made pays for nothing.

The account also pays for making the vault, once. On 31 December 2026 that cost 0.0015 ETH on Ethereum Sepolia (14.5 million gas), 0.13 SOL on Solana devnet, nearly all of it rent of the program, and 17.4 STRK on Starknet Sepolia, nearly all of it for the class. An account with 0.05 ETH, 1 SOL or 100 STRK has enough for both.

The node of `ETH_RPC_URL` has to keep the logs of the vault since it was made. At every start the server reads there who guards the vault, and it serves the route only once it could. Ten guardians that share one address send about 40 requests at the same moment for each transfer. Measured without a key on 31 December 2026:

| Node | 40 requests at once | Logs of old blocks |
| --- | --- | --- |
| `https://rpc.sepolia.ethpandaops.io` | All answered | There, also 3,000,000 blocks back |
| `https://ethereum-sepolia-rpc.publicnode.com` | All answered | Often missing from 40,000 blocks back. Good for guardians, who read none |
| `https://sepolia.drpc.org` | All answered | At most 100 blocks in one request. Good for guardians |
| `https://api.devnet.solana.com` | All answered | Not needed |
| `https://rpc.magicblock.app/devnet` | All answered | Not needed |
| `https://starknet-sepolia-rpc.publicnode.com` | All answered | There, also 3,000,000 blocks back |
| `https://starknet-sepolia.drpc.org` | All answered | There, also 3,000,000 blocks back |

Of other free nodes for Solana devnet, `tatum.io` stops at five requests a minute and `onfinality.io` answered 3 of 40. An operator who takes part for real belongs on a node of their own.

To stop a direction of a route, a watcher calls `stop_credits` or `stop_withdrawals` on that gateway, as below for the bridge, with the gateway's id from `deployments/`. The council ends it with `resume_credits` or `resume_withdrawals`. A stop does not reach the vault.

If a watcher key of a gateway leaks, the council signs `gateway.appoint` with the new list of watchers, the ones who stay included, as for the bridge below (`-- appoint --watchers '["G...", "G...", ...]'`, without `--relayer`).

The smallest fees of a gateway should cover what our account pays. `bun tools/deploy/src/cli.ts fees testnet` measures a sweep and a release and proposes them, and `cli.ts set-fees testnet <asset> <in> <out>` has the council set them. A rise counts after a day.

A Bitcoin node of your own needs `txindex=1`. From version 32 on, Bitcoin Core answers only 16 connections at once, and the rest get no answer. If all guardians and the server of a test share one node, set `rpcmaxconnections=128` there.

We limit the fees we pay: 20 gwei per gas on Ethereum and 10 STRK for one transaction on Starknet. While a network asks more, sweeps and releases wait.

## XLM on Thruput

Three programs take part, and each reads the `thruput` part of the deployment file:

| Program | Setting | What it does |
| --- | --- | --- |
| The relay, `bun thruput/relay/src/cli.ts --key FILE` | A key with coins of Futurenet, as `thruput/deploy` makes it (`thruput-relayer`) | Proves each lock on Thruput. Anybody can run another one |
| The server | `THRUPUT_RPC_URL`, and the same origin in `CONNECT_SOURCES`, because the website reads balances there | Shows locks and burns, collects the signatures and calls `release` |
| The guardians | `thruput` in [their settings](../../crates/guardian/README.md#run-it) | Sign burns |

Keep the relay's file of waiting locks (`--waiting`). Stellar's RPC forgets a lock after about a week, and the file does not.

**Wallets and contracts of different versions.** Since 1 January 2027 we know that Thruput Wallet 0.1.1 shows our `burn` as "Unknown call". It reads the description of a contract only in format 2. Our contracts have format 1, which is what the tools for Futurenet 0.1.38 write (CLI 0.48.0). We built them with SDK 0.67.1 and CLI 0.49.1, which write format 2, and Futurenet refused to deploy them (`ExecResultTxValidationFailure`), while it took the old ones in the same minute. So the page shows selector and calldata of the burn, to compare with the wallet. Once the workflow `networks` reports another version of Futurenet, build with the tools that go with it and deploy again.

| What | What users see | What to do |
| --- | --- | --- |
| The relay is down or out of coins | Locks stay `proving` | Start it, or ask https://faucet.thruput.network for coins for its address. It goes on from its file |
| Futurenet was reset | tkXLM is gone, and the XLM stays in the escrow | Stop locks with `stop_locks` on the escrow. Then deploy again with `--fresh`. Nothing gives the old XLM back |
| Stellar changed its validators or its protocol | Locks can no longer be proven | The same. `tools/watch` says so when it is announced or has happened |

## Deploy

Contracts: see `docs/architecture/DEPLOYMENT.md`. The tool is `tools/deploy`, and
its result is the file in `deployments/`, which the server, the guardians and the
website read. A new contract version is a new deployment with a new address.

After a change to a contract or to `crates/bitcoin`, record the hashes of the
contracts and commit them, or CI fails:

```sh
ci/build-contracts.sh
```

It builds in the pinned container image and takes about five minutes on an ARM
Mac, where the image is emulated.

Server, guardians, relay and PostgreSQL run on Railway since 1 January 2027, as
`.railway/railway.ts` describes, at <https://toketoke.up.railway.app>.

While Railway runs, do not start `infrastructure/up.sh testnet` or any other
server or guardian with these keys.

To set it up anew, first stop everything else that runs with the same keys, and
leave it stopped. A guardian keeps a journal so that it never signs two versions of one withdrawal,
and two programs with the same key have two journals. The accounts of the server
cannot be shared either. The journals on Railway start empty, so wait until no
withdrawal is open. Then, from a clean `main`:

```sh
infrastructure/railway.sh
```

Later changes of `main` build and deploy by themselves. A change to
`.railway/railway.ts` is applied with `railway config plan` and then
`railway config apply`.

## Roll back

Server, guardians and relay: revert the commit on `main`, or in the Railway dashboard
redeploy the previous deployment of the service. Database migrations only go
forward, so check that the older program can read the newer schema before going
back across one.

Contracts cannot be rolled back. Stop both directions (below) and deploy anew.

## Stop both directions

Any watcher, one of the seven operators or three co-signers, can do this alone,
without the server. Set `BRIDGE` to the bridge id in `deployments/`, `WATCHER` to
that watcher's Stellar address, and put its secret in `STELLAR_ACCOUNT` without
typing it into the shell history:

```sh
export STELLAR_ACCOUNT=$(jq -r .stellar_secret ~/.config/toketoke/testnet/operator-1.stellar.json)
stellar contract invoke --id "$BRIDGE" --network testnet -- stop_credits --by "$WATCHER"
stellar contract invoke --id "$BRIDGE" --network testnet -- stop_payouts --by "$WATCHER"
unset STELLAR_ACCOUNT
```

* A stop of credits holds until the council resumes it.
* A stop of payouts ends after 24 hours. The same watcher can stop payouts again
  only 7 days later.
* A stop blocks `credit` and `approve`. It never blocks cancelling a withdrawal
  or settling a payout.
* Check it: `stellar contract invoke --id "$BRIDGE" --network testnet --source-account "$WATCHER" --send=no -- stops`.

Resuming needs 5 of the 7 council signatures. The council is a Stellar account,
so the transaction has it as its source and is signed once per member:

```sh
COUNCIL=$(jq -r .accounts.council deployments/testnet.json)
stellar contract invoke --id "$BRIDGE" --network testnet --source-account "$COUNCIL" \
  --build-only -- resume_credits |
  stellar tx simulate --network testnet --source-account "$COUNCIL" > resume.xdr
for n in 1 2 3 4 5; do
  STELLAR_SIGN_WITH_KEY=$(jq -r .stellar_secret ~/.config/toketoke/testnet/operator-$n.stellar.json) \
    stellar tx sign --network testnet < resume.xdr > signed.xdr && mv signed.xdr resume.xdr
done
stellar tx send --network testnet < resume.xdr
```

`resume_payouts` works the same way. With five people, the file is passed on
from one to the next, and each one signs it.

These commands were tried on a lab deployment: both stops, both resumes.

## Rotate a key

| Key | How |
| --- | --- |
| Relayer account (`RELAYER_SECRET`) | Create and fund a new account, have the council name it with `appoint`, set the variable, restart the server, move the old balance |
| Bitcoin fee wallet (`FEE_WALLET_SECRET`) | Set the variable to a new key, restart, send the old coins to the new address |
| Database password | Change it in PostgreSQL (`ALTER ROLE`), then in the variable, restart the server |
| A watcher's account | `appoint` with the new list of watchers |
| Guardian keys of a vault on Ethereum, Solana or Starknet | [`keys propose` and `keys accept`](../../crates/guardian/README.md#changing-the-keys-of-a-vault-on-another-network). **Start the programs of the new guardians first**: from the moment of `accept` only they can release, and withdrawals wait for them. Afterwards put the new hash into `groups` (on Railway in `.railway/railway.ts`) |
| Operator or co-signer keys of the Bitcoin vault, or that vault | Every operator and co-signer adds the new vault at the end of `vaults` in its settings and restarts. Then `rotate(keys)` on the bridge, signed by both councils, and the old holders sign the moves of the coins. No script does this yet |
| Contract constants, councils | Not possible. New deployment |

`appoint` is signed by the council like `resume_credits` above. It names the
relayer and all watchers at once, so list the ones who stay as well:

```sh
-- appoint --relayer G... --watchers '["G...", "G...", ...]'
```

If a watcher key leaks, the worst it can do is stop a direction. A leaked relayer
key can approve payouts without the two hour head start and record moves inside
the vault, which holds up payouts. It cannot choose where money goes. Name
another relayer at once. A leaked fee wallet key costs the wallet's balance.

## When something fails

| What | What users see | What to do |
| --- | --- | --- |
| Server down | No website and no API. Money is safe: contracts and vault do not depend on it | Read its log, restart. Jobs continue from the database |
| PostgreSQL down | `/readyz` answers 503 | Restart it. If the volume is lost, restore the last backup. Deposits can be found again from the chains |
| `relayer` out of XLM | Credits and approvals stay pending | Fund it with friendbot |
| Fee wallet empty | Withdrawals are `unavailable`, and a payout that is already approved waits | Send signet coins to it |
| Stellar RPC or Bitcoin explorer down | `/v1/status` shows the chain as degraded, then down | Wait, or point the variable at another provider |
| Light client behind by more than 4 hours | Both directions unavailable | Check that the worker runs and the relayer is funded. It catches up by itself |
| Fewer than 5 operators or 2 co-signers | Deposits stay in `attesting`, withdrawals in `signing` | Restart the guardians, read their log: every refusal says why |
| A payout stays in `signing`, and guardians log that it is "more than this operator signs at once" | That withdrawal waits | A single payout is above what a guardian signs in one period. If it is a real one, each signer raises `policy.max_window_sats` in its settings, restarts, and sets it back once the payout is signed |
| A guardian lost its journal | Nothing at once. It may sign again what it signed before | Do not start it with an empty journal unless you know what it signed |
| `/v1/status` says `fee_account_low` | Both directions of that asset are `unavailable` | Fund the server's account on that network, see the table above. The log names it. What waits goes on by itself |
| `/v1/status` says `chain_unread` | Both directions of that asset are `unavailable` | The server could not read that network or the route's contracts for a while. Check `<ASSET>_RPC_URL` and the log, then `STELLAR_RPC_URL`. It catches up by itself |
| A withdrawal is `on_hold` with `vault_refused` | The tokens are burned and the coins have not arrived | The vault does not take the release yet, and it is tried again. Usually the amount is above what the bucket holds now: wait, it refills. A withdrawal made at the gateway directly can also name a recipient that cannot take the coins, which the API would have refused. Otherwise the account or network has a fault: read the server's log. The signatures stay valid |
| Guardians' keys of a vault leaked | | Stop both directions of the gateway. A vault has no stop. While a quorum of both groups is still yours, replace the keys at once: [`keys propose` and `keys accept`](../../crates/guardian/README.md#changing-the-keys-of-a-vault-on-another-network). Then `rotate` the registries. If both groups are lost, the coins cannot be protected |
| A guardian warns that recovery holders named groups | They can take over that vault after the delay | If nobody planned it, the guardians end it with their next sign of life. Find out who signed |
| A guardian warns that the vault's groups are not what its settings say | It gives no sign of life for that vault | Compare the groups with the other operators, then put their hash into `groups` |
| Signet or testnet reset | Everything stops | New deployment |
| Suspected theft, or books that do not add up | | Stop both directions first, then investigate |

## When everything is gone

A depositor whose deposit is never credited takes it back with their own key
after 4,320 blocks (about 30 days), without any of the parts above. They need the
recovery file that the transfer page saves and the key of their return address:

```sh
cd examples
bun take-back.ts toketoke-recovery-<id>.txt --key toketoke-rescue-key.txt --to tb1q...          # shows the transaction
bun take-back.ts toketoke-recovery-<id>.txt --key toketoke-rescue-key.txt --to tb1q... --send   # sends it
```

The key is read from a file and never leaves the machine.
