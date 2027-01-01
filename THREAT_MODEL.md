# Threat model

This is a testnet release. The coins have no value, one party runs every signer, and nobody independent has audited the code. It was checked with tests and with AI-assisted reviews, which is not the same. This page says what the design protects against and what it does not.

## The short version

Five of seven operators and two of three co-signers release the reserve together. **If both groups are compromised, it can be stolen.** If they disappear, a third group can return it after about six months. No single key can close the way out.

That is Bitcoin. **The routes of Ethereum, Solana and Starknet trust the two groups for more**: see [below](#ethereum-solana-and-starknet). All four run on test networks only, where the coins have no value.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/who-can-do-what-dark.svg">
  <img src="docs/diagrams/who-can-do-what.svg" alt="Who can do what. Only both groups together can take coins from a vault: from the Bitcoin vault all of it, from the other vaults no faster than their limit. Only both together can create unbacked tkETH, tkSOL or tkSTRK. A group can stop either direction by not signing, one watcher can stop for a while, nobody can change a contract or raise a fee above its ceiling, both groups together can replace the guardians of a vault, and the server can show a wrong address to somebody who does not check it.">
</picture>

## What you have to trust

1. That not both groups are compromised. Today they are one party, so you have to trust that party.
2. That the contracts, the proof code and the guardian program are correct. They are not audited, the contracts cannot be upgraded, and the co-signers run the same program as the operators.
3. That the sources a guardian reads are not wrong together.
4. That signet's two block signing keys are not used to rewrite the chain.
5. That Stellar testnet and signet keep running. A reset erases the deployment.
6. That the website shows the truth, unless you check the address and the transaction yourself.

## Case by case

This table is about Bitcoin.

"Council" means the Stellar account that needs 5 of the 7 operators. The co-signer council needs 2 of the 3 co-signers. A "watcher" is one of the ten operator and co-signer accounts that can stop the bridge.

| Case | What happens | What stops it | What remains |
| --- | --- | --- | --- |
| Stolen relayer key (the server's Stellar key) | The thief can approve payouts without the 2 hour head start and record moves inside the vault, which reserves coins and holds up payouts | It cannot sign Bitcoin or choose where money goes. Large payouts still wait 6 hours. Pieces of a move have a minimum size. The council names a new relayer with `appoint` | Delay until the council acts and the recorded moves are signed and mined. The key's own balance is lost |
| Stolen watcher key | The thief stops credits, or payouts for 24 hours | The council resumes, and removes the key with `appoint`. A stop never blocks cancelling, refusing, settling or reporting | Credits can be stopped again until the key is removed. Seven watchers taking turns could keep payouts stopped unless the council ends each stop |
| One source lies (one Stellar RPC or one Bitcoin server) | A guardian checks with two pairs of sources and needs the same result, so it does not sign | Nothing else is needed | No signature from that guardian while its sources disagree |
| Two Stellar RPC servers lie together | A guardian can be shown a record or a stop state that does not exist, and be led to sign a payout nobody asked for | The contracts on the real chain are unaffected. The guardian still reads Bitcoin itself, signs only for vaults it has pinned, checks the time against its own clock, and keeps limits: 3 BTC per payment, 6 BTC of payouts and 6 BTC of refunded deposits per 10,368 seconds, 28 BTC attested per day | The limits are all that is left, per key and again each period, until somebody notices. The 6 hour wait is not, because the same servers say when a withdrawal was requested. Guardians should not all use the same two servers |
| Two Bitcoin servers lie together | A guardian can attest a deposit that does not exist | Creating tokens still needs a proof that the light client accepts, with signet's block signature | Guardians can be kept from signing |
| 5 operators, without the co-signers | They can attest, replace the operators' attestation keys, and, as the council, end stops and name the relayer and watchers. 3 operators suffice to stop signing | They cannot move the reserve. Tokens still need an inclusion proof and are limited by the issuer: 3 BTC at once, 25 a day | Credits and payouts can be refused |
| 2 co-signers, without the operators | They block every payout | They cannot take anything or create tokens | Payouts wait. Coins that do not move for 26,280 blocks can be moved by 2 of 3 recovery holders |
| A deposit older than 4,320 blocks (about 30 days) | Its depositor can take it back alone, also if it was credited and never moved into the vault. That would leave tokens without backing | The server moves credited deposits into the vault after 432 blocks, about 3 days. After 1,008 blocks anybody can record that move | The move needs the signers. If they are gone for about three weeks, the loss can happen. A rule that stops credits in that case is not built |
| A reorganization deeper than 3 blocks | A credited deposit can disappear, or a settled payout can fall out of the chain. Tokens already created stay | For a deposit: anybody calls `discount`, and credits and payouts stop while coins are missing. `restore` counts it again if it is mined again; otherwise somebody has to add coins | The loss is spread over all holders until it is covered. A settled payout is not reopened; its signed transaction can be sent again. A payout that was going to spend the erased deposit can never be mined, and the contract has no proof for that, so its payees keep a claim that nobody can pay |
| The server lies | Wrong status, held back messages, a wrong page or address | Guardians believe nothing it says. It holds no reserve key. The website computes the deposit address in your browser, but the server also serves the website: check the address with [`examples/check-address.ts`](examples/check-address.ts) | Somebody who does not check can be sent to a wrong address |
| The explorer or the Stellar server that our server reads lies | Our server shows a wrong number of confirmations, or hands out a wrong deposit address | It decides nothing about funds. The website and the SDK compute the address again and refuse one that differs | "Completed" on the website is as good as that explorer. Every transfer links to both transactions, so you can look yourself |
| The server disappears | No website, no API, no collection of signatures, so no credits or payouts | An open request can be cancelled and calls can be made directly. Anybody can run the server program. A deposit can be taken back after 4,320 blocks | A payout already approved waits for a server, because the tokens are burned |

## Other attacks

| Attack | Protection |
| --- | --- |
| The same deposit twice | The contract computes the transaction id itself and keeps a permanent record |
| Replay on another network or contract | Both are part of what is signed |
| Payout sent elsewhere, or paid twice | The contract writes the transaction before anybody signs. A guardian signs a replacement that shares no coin only when four sources say the old ones are dead |
| Tiny payments to somebody else's deposit address | A payment below the minimum gets a transfer of its own and never holds up the one its owner is waiting for |
| A deposit paid by a block reward | It counts after 100 confirmations, because Bitcoin lets nobody spend it earlier |
| A webhook address that points into our own network | Only https on port 443 is called, and only at a public address that was checked after the name was resolved. No redirects, no proxy, and the answer is not read or stored |
| A forged webhook | Each one is signed with a secret of its transfer. A receiver that does not check the signature can be lied to. A webhook moves nothing |
| Too many requests | Reads, writes and wrong signatures are limited per address. A large attack from many addresses can still make the server slow or unreachable |
| Draining fast | Release limit, 6 hour delay from 1 BTC, stops, and the guardians' own limits. A thief with enough vault keys ignores the contract |
| A theft by the signers | Not prevented. Anybody can `report` the spend, which closes the bridge until both councils name new holders |
| 2 hostile recovery holders | They can spend coins that have not moved for 26,280 blocks, and after 7 days without any attestation replace the operators' attestation keys, never those of the co-signers |

## Ethereum, Solana and Starknet

### What is weaker than on Bitcoin

- **Stellar cannot check these chains.** A gateway believes 5 of 7 operators and 2 of 3 co-signers. There is no proof and no light client behind a deposit.
- **Both groups together can create tokens or take coins**, without any deposit or withdrawal behind it. The limit is a bucket that refills, in the test settings 1 ETH, 50 SOL or 100,000 STRK at once, and ten times that a day. One honest transfer takes at most a quarter of that, but thieves are not bound to make honest transfers. The issuer of a token also stops at 100, 5,000 or 10,000,000 in total. A vault has no total: thieves can go on until it is empty.
- **A vault has no pause.** A stop on a gateway does not reach it. The guardians can be replaced, but only by a quorum of both groups: a thief who has both can also take the vault over for good.
- **The way back ends with the sweep.** Until the vault takes the coins, the owner of the refund address can take them back alone. Afterwards a deposit that is never credited stays in the vault. Guardians sign no sweep for a recipient that cannot receive, or while the vault holds less than was issued, so this should be rare.
- **If the guardians are gone, it takes half a year.** After 182 days without a sign of them, 2 of 3 recovery holders can name other guardians, who take over 14 days later. Those holders could do the same for themselves if the guardians slept through 196 days. Each guardian program shows a sign of life after 90 quiet days and warns of a recovery that its operator did not expect.
- **A refund address of an exchange gives the coins to the exchange.** Nobody can see from an address who holds its key. The website says so before it takes one.
- **Two lost co-signers cannot be replaced on Stellar.** Only two of the same three can name new keys in their registry. Without them nothing is credited any more. The vaults have recovery holders, the registry of the co-signers has none.
- **Starknet is only as final as its sequencers.** A transaction counts at `ACCEPTED_ON_L2` in a closed block (`WANTED` in [`starknet.rs`](crates/chains/src/starknet.rs)). Until Ethereum has the block, hours later, they could still undo it, after the tokens were created.
- **A recipient that refuses coins.** On Ethereum, a contract that does not take Ether, or needs more gas than our server gives, is not paid by it, and the tokens are already burned. The signatures stay valid, so it can be paid once it takes them. The API refuses such a recipient before anything is burned (`recipient_cannot_receive`). Whoever calls the gateway directly has no such help.
- **Coins below the minimum wait** at the deposit address. They move when more arrives and the sum reaches the minimum, or their depositor takes them back.
- **Signatures of an order live for up to 7 days.** Anybody can bring an older proposal again until it expires, in the place of a newer one. Guardians sign to accept only the groups they want.
- **Ethereum deposit addresses use `SELFDESTRUCT`** in the transaction that creates the contract. Ethereum still allows that there and discourages the opcode. If it stopped working, coins could not leave a deposit address, and another vault would have to be in use before.
- **STRK is a token that its own governance can upgrade.**

### What an attacker can do

| With | What they can do | What stops it | What remains |
| --- | --- | --- | --- |
| One group (5 operators, or 2 co-signers) | Refuse to sign, so nothing is credited or released. The operators, as the council, can also keep naming new watchers and have each of them stop the gateway | Gateways and vaults need both quorums | Both directions wait. Coins that were not swept can be taken back. After 182 days the recovery holders can name others |
| Both groups | Create tokens and release coins | The buckets and, for tokens, the total. Stops do not stop a vault | Everything in the vault, at the speed of the limit. They can also name guardians of their own |
| 2 recovery holders | After 7 days without any attestation, replace the operators' attestation keys | Every gateway also asks the co-signers, and their registry answers to their own council, not to the recovery holders | They create nothing alone. With 2 co-signers they could create tokens |
| 2 recovery holders of a vault | After 182 days without a sign of the guardians, name others, who can move the coins 14 days later | One sweep or one proposal ends it. Guardian programs give a sign by themselves and warn | A vault whose guardians are really gone |
| The key of one watcher | Stop credits of a gateway, or its withdrawals for 24 hours | The council (5 of 7) resumes, and takes the key out with `gateway.appoint` | Stops until the council has acted |
| One RPC server, of Stellar or of another network | Show one guardian something false | Every check is made with two pairs of sources that have to agree | That guardian does not sign while they disagree |
| Both servers of a network | Show a guardian a deposit that does not exist | The limit per deposit and per day of each guardian's key, and the issuer's limits | Tokens without coins, up to those limits |
| Both Stellar servers | Show a guardian a withdrawal nobody made | The limit per payout and per day of each key, and the vault's bucket | Coins paid from the vault, up to those limits |
| Our server | Hold back messages, show wrong status or a wrong deposit address | It holds no key of a guardian, and guardians check what it names. The SDK computes each address again | Somebody who does not compute the address can be sent to a wrong one |
| Our account on another network | Spend what that account holds | It has no rights on a vault: both calls need the signatures of the guardians | The account's balance, and waiting until it is funded again |

If our server disappears, nobody's coins are lost. Coins at a deposit address go back with the depositor's key alone. Anybody can bring a signed `sweep`, `credit` or `release`, but collecting the signatures needs a server, and anybody can run one.

## XLM on Thruput

An escrow on Stellar holds XLM, and tkXLM on Futurenet, the test network of Project Thruput, stands for it ([why this way](docs/decisions/0016-thruput-believes-stellars-validators.md)).

| Who | Could | What limits it |
| --- | --- | --- |
| 2 of the 3 validators of Stellar's test network that the contract knows | Create tkXLM that no XLM stands for | A bucket and a ceiling. Guardians sign no way back while there are more tokens than locked XLM |
| Both groups of guardians | Take XLM out of the escrow | The limits of the escrow, and never more than was locked |
| Whoever runs the only public server of Futurenet | Show the guardians a burn that never happened | The limits of each guardian and of the escrow. A guardian with a node of its own is not fooled |
| The makers of Futurenet | Reset it. Then tkXLM is gone, and the XLM stays in the escrow | Nothing |
| Anybody | Bring a proof for somebody else, which only helps them. Use up what a contract on Thruput set aside for storage, by spreading tkXLM over many addresses | Each address costs them tkXLM that stays there. Anybody can refill, and `tools/watch` reads the balances |

- **If Stellar changes its validators or its protocol**, no lock can be proven until there is a new contract. What is locked and not proven by then waits for the guardians' help, which the contracts do not provide for.
- **A burn cannot be undone.** If the recipient does not exist on Stellar, it waits until it does.

## Also not covered

No independent co-signer program, contract upgrades, second light client, or bond from signers. No privacy: every transfer is public on both chains. One server and public RPC and explorer services. Keys are files on servers, not hardware.
