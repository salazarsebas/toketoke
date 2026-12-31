# Threat model

This is a testnet release. The coins have no value, one party runs every signer, and nobody independent has audited the code. It was checked with tests and with AI-assisted reviews, which is not the same. This page says what the design protects against and what it does not.

## The short version

Five of seven operators and two of three co-signers release the reserve together. **If both groups are compromised, it can be stolen.** If they disappear, a third group can return it after about six months. No single key can close the way out.

## What you have to trust

1. That not both groups are compromised. Today they are one party, so you have to trust that party.
2. That the contracts, the proof code and the guardian program are correct. They are not audited, the contracts cannot be upgraded, and the co-signers run the same program as the operators.
3. That the sources a guardian reads are not wrong together.
4. That signet's two block signing keys are not used to rewrite the chain.
5. That Stellar testnet and signet keep running. A reset erases the deployment.
6. That the website shows the truth, unless you check the address and the transaction yourself.

## Case by case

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
| Too many requests | Reads, writes and wrong signatures are limited per address. A large attack from many addresses can still make the server slow or unreachable |
| Draining fast | Release limit, 6 hour delay from 1 BTC, stops, and the guardians' own limits. A thief with enough vault keys ignores the contract |
| A theft by the signers | Not prevented. Anybody can `report` the spend, which closes the bridge until both councils name new holders |
| 2 hostile recovery holders | They can spend coins that have not moved for 26,280 blocks, and after 7 days without any attestation replace the operators' attestation keys |

## Also not covered

No independent co-signer program, contract upgrades, second light client, or bond from signers. No privacy: every transfer is public on both chains. One server and public RPC and explorer services. Keys are files on servers, not hardware.
