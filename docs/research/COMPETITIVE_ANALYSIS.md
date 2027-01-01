# How existing systems move assets across chains

*Written on 30 December 2026, before toketoke ran anywhere. It now runs on [test networks](../../deployments/README.md). This document describes other systems, based on what their operators and public incident reports say about them. It is not an audit, and we have not tested any of these systems.*

Every system here gets the same four questions, with Bitcoin and Stellar in mind. Then come the public losses since 2021, counted by cause, and what both parts imply for a new design.

**Labels.** *Verified* means that we read the statement in a primary source: documentation, code, a post-mortem, a named firm's technical analysis, or the chain itself. It does not mean that we saw the system do it. *Reported* means that the source is the press or a dataset. A statement without a label is verified.

## Four questions

1. How does the destination chain learn that a deposit happened?
2. Who can release the money?
3. What limits a release?
4. What can a user check without asking anybody?

The first two belong together. When the same group answers both, compromising that group is enough to invent a deposit and be paid for it.

## How each kind of system answers them

**The issuer burns and mints.** Circle's CCTP moves USDC without a liquidity pool. The coins are burned on one chain and minted on another after Circle's attestation service has signed the message that links the two [1][2]. Whoever holds USDC already depends on Circle, so the transfer adds no new party. The model needs an issuer with authority on both chains, and Bitcoin has none.

**Chosen verifiers check messages.** On LayerZero, each application picks its own verifier networks [3]; USDT0 uses three and needs all of them to agree [4]. Axelar gives a connected chain its own verifier set, and for Stellar two thirds of it must agree [5][6]. What protects a given token is therefore its configuration as much as the protocol underneath. CCTP, USDT0 and Axelar have all been announced as live on Stellar [7][8][9].

**A custodian holds the coins.** WBTC is minted after an authorised custodian has verified the BTC, and the custodian releases the BTC on redemption [10]. An outsider can compare reserves with supply. Circle's cirBTC page, for example, lists its Bitcoin addresses next to the supply on each network [11].

**A committee holds the key.** tBTC, sBTC, ckBTC, THORChain and Unit split the Bitcoin key among several parties. The size varies widely, from 51 of 100 randomly drawn seats in tBTC [12] to two of three named guardians in Unit [13]. In tBTC the first two questions also have different answers. Its Ethereum contract accepts a swept deposit only with a proof of inclusion in Bitcoin [14], so on that path the signers cannot invent one.

**Rules outside the committee restrain it.** Rootstock's PowPeg keeps its keys in hardware modules that sign only payouts built by its Bridge contract. Its documentation says that not even a majority of members can release BTC otherwise [15][16]. Liquid's watchmen pay only addresses under an authorised key [17].

**Exits are signed in advance and can be challenged.** Citrea's Clementine and Babylon's vaults, the latter on public testnet, fix the permitted Bitcoin spends when the deposit is made, and a claim on the money can be disputed before it pays [18][19]. Both keep a council for emergencies. Citrea's threat model says that its council can spend every vault directly [20]. Babylon's can block a payout but not redirect it [21].

Explicit limits on amounts appear mostly in messaging systems. CCIP enforces rate limits per chain in its token pools [22]. Axelar offers a cap on the net flow of a token, off by default [23]. Wormhole tracks the supply of each asset on all chains and blocks transfers that would break the total [24].

## Comparison

The table shows the documented normal path. It leaves out administrative and upgrade rights, which can override that path and have to be read from the contracts.

| System | How the destination learns of a deposit | Who can release | What limits a release | What a user can check alone |
|---|---|---|---|---|
| CCTP (Circle, USDC) | Circle signs the burn message after a set number of confirmations: 1 on Stellar, about 65 on Ethereum [2][25] | No pool; the destination contract mints on Circle's signature [1][2] | Each message works once; the faster mode has a global allowance [2][25] | The burn, the signed message and the mint [2] |
| USDT0 (LayerZero) | Three verifier networks must all confirm the message [4] | The Ethereum contract that holds the USDT, on a confirmed message; other chains burn and mint [4] | No cap described in the pages we read | USDT held against supply per chain [26] |
| Axelar (token service) | The verifier set of the source chain votes; two thirds for Stellar [5][6] | Destination contracts, once the verifier set has signed; two thirds for Stellar [5][6] | Optional cap on net flow per token and six-hour window, off by default; an account Axelar controls can set it [23] | Thresholds, in the published configuration [6] |
| WBTC | The custodian verifies BTC that arrives through an authorised merchant [10] | The custodian [10] | Not described in the pages we read | Reserves, which the operator says can be verified on chain [27] |
| tBTC | An Ethereum contract accepts a swept deposit on a Bitcoin inclusion proof [14]. Faster path: one minter asks, and any guardian can cancel during a delay, three hours by default in the source [28] | A wallet of 100 randomly drawn seats; 51 sign [12] | Payouts answer requests on Ethereum and need an inclusion proof [29]; anyone can challenge a signature [30]; new wallet every 14 days [31] | Requests, proofs and challenges on Ethereum [29][30] |
| sBTC (Stacks) | Signers verify the Bitcoin deposit; 70 percent must approve [32] | The same signers at the same threshold [32] | Six Bitcoin blocks before signers act on a withdrawal [33] | The names of the signers and the one address that holds the reserve [34] |
| ckBTC (Internet Computer) | The network's own nodes follow Bitcoin [35]; a deposit counts after four confirmations [36] | The nodes of one subnet, by threshold signature, when the minter contract asks [36] | The minter never mints more than it controls; network governance controls the contracts [36] | Balances, mints and burns, on the token's ledger [36] |
| PowPeg (Rootstock) | The Bridge contract follows Bitcoin headers and accepts an inclusion proof after 100 blocks; users can register their own deposit [15] | Five of nine hardware modules [37] | Modules sign only what the Bridge built, after about 4,000 Rootstock blocks [15][16] | Members and threshold, by querying the contract; firmware attestations [38] |
| Liquid | Federation servers run Bitcoin nodes; 102 confirmations [17] | More than two thirds of the watchmen; three emergency keys after a long outage [17] | Only to addresses under an authorised key; three days to change the list [17] | The chain, with a full node; amounts are hidden by default [17] |
| Clementine (Citrea) | A contract checks the deposit with a Bitcoin light client [18] | Spends pre-signed by all ten signers [39]; an operator pays the user, then claims [18]; a 3-of-5 council has its own spending path [40] | Deposits of exactly 10 BTC; about 1.5 days to challenge a claim [18] | The signers' keys, and that they combine into the vault key [39] |
| Babylon's vaults (public testnet) | The depositor reveals a secret on Ethereum, which also unlocks the matching Bitcoin transaction [19] | Spends pre-signed at deposit; a claim carries a proof [19] | About three days to challenge [19]; a council can block but not redirect [21] | The depositor keeps the data needed to claim without help [19] |
| THORChain | Nodes watch each chain; 67 percent must agree [41] | A vault shared by about 20 nodes; a supermajority signs [41] | Large payouts wait up to 720 blocks, about an hour; a chain halts if a third of the nodes report a vault short [42] | Delayed payouts, on a public tracker [42] |
| Unit (Hyperliquid) | Guardians watch Bitcoin: three or more confirmations and at least 30 minutes [43] | Two of three named guardians, by threshold signature [13] | Each guardian's own checks; operations can be paused [44] | Guardian signatures over the deposit address [45] |

## What public incidents teach

We started from DefiLlama's public incident dataset [46]. On 30 December 2026 it held 173 entries of 10 million dollars or more dated from 1 January 2021 to 29 December 2026. A case stays in if the operator held assets or keys for other people, issued a token that stands for an asset on another chain, or made the wallet that failed. That covers bridges, swap vaults, exchanges, custodians and payment processors, and leaves 75 cases and 15.1 billion dollars. We left out lending and trading contracts, trading firms and trading losses, projects that lost their own token or treasury, faults that hit only a chain's own coin, rug pulls, governance attacks and thefts from a single user. Amounts come from the dataset, so they are reported, and they are rounded. They count the gross loss, before anything was recovered. Each case has one cause, assigned by hand.

| Cause | Cases | Gross loss, million USD | Share | Examples |
|---|---|---|---|---|
| A valid approval was obtained without taking a key | 16 | 9,425 | 62% | Binance [47], Bybit [48] |
| Keys were stolen | 36 | 2,653 | 18% | Ronin 2022 [49], Multichain (reported) [50] |
| Verification or accounting code accepted something false | 9 | 1,952 | 13% | BNB Chain bridge [51], Liquid [52], Syscoin [53] |
| A verifier was fed false data | 1 | 293 | 2% | Kelp [54] |
| An upgrade set or left a trust value at zero | 2 | 202 | 1% | Nomad [55], Ronin 2024 [56] |
| A flaw in a signing or messaging library | 2 | 23 | under 1% | THORChain [57], Chainflip [58] |
| Other: weak randomness, tampered wallets, deposit accounting, a lost key, no published cause | 9 | 594 | 4% |  |
| **Total** | **75** | **15,141** | **100%** |  |

The Binance loss of October 2026 alone is 42 percent of the money. Without it, misused approvals and stolen keys are close, at 35 and 30 percent, and moving one unclear case from the first group to the second reverses their order. Among the 22 cases at bridges, swap vaults and issuers of wrapped assets, faulty code leads with 55 percent and stolen keys follow with 30. For 24 cases, with 78 percent of the money, we read an account of the cause by the operator, a security firm or, in four cases, only the press. The other 51 rest on the dataset's short description, so their cause is reported and not verified. Where a recent case has no account from its operator, we count it without describing it.

In the first group the signatures were valid. Binance says that attackers reached an internal signing service and started transactions outside the normal withdrawal process [47]. Bybit's signers approved a transfer on a web page whose code had been altered [48]. The missing step is an independent comparison between what is about to be signed and what was meant.

Stolen keys raise the question of who holds them. Ronin needed five of nine signatures in 2022. One company ran four of those validators, and an old permission that nobody had revoked let it sign for a fifth [49]. At Multichain, the servers behind the multi-party scheme ran under one person's cloud account (reported) [50].

Faulty code paid out on false evidence. The BNB Chain bridge accepted a forged Merkle proof [51]. Two cases from 2026 came from bytes that could be read in two ways: Liquid's software joined fields without recording their lengths, so one checked proof could stand in for another [59], and two components of Syscoin's bridge read the same duplicate entries differently [53]. Liquid's own report says that no key was compromised and that the payout mechanism worked as designed, yet the reserve fell from about 4,205 BTC to 197, part of it through other payouts made before the halt [52]. Later, 3,400 BTC came back [59].

The remaining causes are smaller in money. Kelp's bridge relied on a single verifier network, run by LayerZero. LayerZero says that attackers had poisoned the nodes it read chain data from, and that this setup went against its advice to use several verifiers [54]. It later said that letting its network be the only verifier for high-value transfers had been a mistake (reported) [60]. At Nomad an upgrade set the trusted root to zero, the value that every unproven message also carried [55]. At Ronin in 2024 an upgrade left the minimum number of votes at zero [56]. THORChain traced its loss to three small flaws in its signing library that together leaked a vault key [57]. Chainflip traced its own to a memory fault in the messaging library its validators use [58].

Four of the systems named here used threshold or multi-party signing: Binance, Multichain, THORChain and Chainflip. It removed the single key. As far as is known, the losses came through a signing service, a cloud account, a signing library and a messaging library. That is no argument against such schemes: a list of losses cannot show the attacks they stopped.

## What follows for a new design

These are our inferences. None of them is a claim about toketoke; what it does and does not do is in the [architecture](../../ARCHITECTURE.md) and the [threat model](../../THREAT_MODEL.md).

If the destination chain can check a deposit itself, it should. tBTC, PowPeg and Clementine have contracts that do so for Bitcoin, with block headers and a proof of inclusion [14][15][18]. Where observers are needed, two that read the same data source count as one, and losing a source should stop the bridge instead of lowering the number of votes.

The way back to Bitcoin is harder, because Bitcoin cannot unlock coins on arbitrary conditions [15]. Proposals that would let its scripts check more are drafts (BIPs 119, 348 and 443) or closed (BIP 345) [61]. Stellar's validators choose which organisations they trust, and the top group, called Tier 1, changes as members join and leave [62], so a verifier on another chain needs a list that somebody keeps current. A BTC payout for a burn on Stellar therefore rests on signers, or on pre-signed spends with a challenge period. Either way, each signer should rebuild the payout from final chain data and refuse what it cannot match to a request. The number to publish is how many independent operators have to fail, not how many keys exist.

Some limits have to hold when the signers are wrong: supply never above reserves, a cap per period, a delay for large payouts. Bitcoin offers timelocks but no contract that could count payouts over a period, so a cap belongs where withdrawals are requested, and again in every signer's own checks.

Whatever is signed or proven needs one encoding with explicit lengths. Thresholds and trusted roots need a check after each upgrade that rejects zero. Key shares should live apart from processes that talk to the network. Proof systems can fail as well. RISC Zero published two critical advisories in November and December 2026, both since fixed, under which false statements could verify [63][64]. On 6 December the Ethereum Foundation wrote that the BN254 curve "should now be treated as insecure" [65]. A proof needs a second check beside it that shares none of its code.

An exit should not depend on one key, nor on the operator staying open. Bitlayer's notice of 27 May 2026 stopped deposits the next day and the normal exit on 3 June, leaving the rest to its council and to manual redemption [66]. Users can check only what is published: how supply is defined, the reserve addresses, the signers and their threshold, the limits, and who can pause or upgrade.

## Limits of this document

Documentation can lag behind deployed code, and the comparison is not a complete list of systems. The 75 cases are not listed here, so a reader can repeat the method but cannot check every label.

## Sources

All pages were opened on 30 December 2026. "Verified" and "reported" are used as defined at the top.

| No. | Source | Opened | What it supports | Label |
|---|---|---|---|---|
| 1 | https://developers.circle.com/cctp | 2026-12-30 | CCTP burns and mints without liquidity pools | verified |
| 2 | https://developers.circle.com/cctp/references/technical-guide | 2026-12-30 | Circle signs each message; a message nonce works once | verified |
| 3 | https://docs.layerzero.network/v2/concepts/modular-security/security-stack-dvns | 2026-12-30 | Each application configures its own verifiers | verified |
| 4 | https://docs.tenet.network/technical-documentation/developer | 2026-12-30 | USDT0: three verifier networks must agree; USDT unlocked on Ethereum, burned and minted elsewhere | verified |
| 5 | https://docs.axelar.dev/infrastructure/verifiers | 2026-12-30 | Verifier set per connected chain, which votes and signs | verified |
| 6 | https://github.com/axelarnetwork/axelar-contract-deployments/blob/main/axelar-chains-config/info/mainnet.json | 2026-12-30 | Voting and signing thresholds of two thirds for Stellar | verified |
| 7 | https://stellar.org/blog/foundation-news/circle-cctp-is-live-on-stellar | 2026-12-30 | CCTP live on Stellar, 19 May 2026 | verified |
| 8 | https://stellar.org/blog/foundation-news/usdt0-is-now-live-on-stellar | 2026-12-30 | USDT0 live on Stellar, 2 September 2026 | verified |
| 9 | https://axelar.network/blog/axelar-stellar-integration | 2026-12-30 | Axelar on Stellar, 16 February 2026 | verified |
| 10 | https://www.wbtc.network/faq | 2026-12-30 | WBTC minted and redeemed through an authorised merchant and custodian | verified |
| 11 | https://www.circle.com/cirbtc | 2026-12-30 | cirBTC reserve addresses and supply per network | verified |
| 12 | https://docs.threshold.network/tbtc-v2/wallet-signing | 2026-12-30 | tBTC: 51 of 100 signers | verified |
| 13 | https://docs.hyperunit.xyz/architecture/components | 2026-12-30 | Unit: three named guardians, 2-of-3 threshold signing | verified |
| 14 | https://github.com/threshold-network/tbtc-v2/blob/main/solidity/contracts/bridge/DepositSweep.sol | 2026-12-30 | tBTC: a deposit sweep needs an SPV proof | verified |
| 15 | https://dev.rootstock.io/concepts/foundations/powpeg/ | 2026-12-30 | PowPeg: proof of deposits, payout built by the contract, signing delay, limits of Bitcoin script | verified |
| 16 | https://dev.rootstock.io/concepts/foundations/powpeg/security-model/ | 2026-12-30 | PowPeg: a majority of members is not enough | verified |
| 17 | https://docs.liquid.net/docs/technical-overview | 2026-12-30 | Liquid: confirmations, watchmen threshold, authorised keys, emergency keys, hidden amounts | verified |
| 18 | https://docs.citrea.xyz/essentials/clementine-trust-minimized-bitcoin-bridge | 2026-12-30 | Clementine: deposit check, pre-signed spends, fixed size, challenge window | verified |
| 19 | https://docs.babylonlabs.io/trustless-bitcoin-vault/start-here/how-it-works/ | 2026-12-30 | Babylon vaults: deposit secret, pre-signed spends, challenge period | verified |
| 20 | https://github.com/chainwayxyz/clementine/blob/main/THREAT_MODEL.md | 2026-12-30 | Council can spend every vault directly | verified |
| 21 | https://docs.babylonlabs.io/trustless-bitcoin-vault/start-here/safety-and-trust-assumptions/ | 2026-12-30 | Babylon council can block, not redirect; public testnet | verified |
| 22 | https://docs.chain.link/ccip/concepts/architecture/overview | 2026-12-30 | CCIP token pools and rate limits | verified |
| 23 | https://docs.axelar.dev/its/how-it-works/flow-limits | 2026-12-30 | Optional flow limit per token and six-hour window, managed by an Axelar account | verified |
| 24 | https://wormhole.com/docs/protocol/security/ | 2026-12-30 | Wormhole supply accounting across chains | verified |
| 25 | https://developers.circle.com/cctp/concepts/finality-and-block-confirmations | 2026-12-30 | Confirmations per chain; global allowance for the faster mode | verified |
| 26 | https://docs.tenet.network/overview/analytics | 2026-12-30 | USDT0 backing and supply can be followed on chain | verified |
| 27 | https://wbtc.network/ | 2026-12-30 | Operator states that reserves can be verified on chain | verified |
| 28 | https://github.com/threshold-network/tbtc-v2/blob/main/solidity/contracts/vault/TBTCOptimisticMinting.sol | 2026-12-30 | tBTC: faster minting path, guardians, three-hour delay | verified |
| 29 | https://docs.threshold.network/app-development/tbtc-contracts-api/tbtc-v2-api/redemption | 2026-12-30 | tBTC: redemptions are requested on Ethereum and need an SPV proof | verified |
| 30 | https://docs.threshold.network/app-development/tbtc-contracts-api/tbtc-v2-api/fraud | 2026-12-30 | tBTC: anyone can challenge a wallet signature | verified |
| 31 | https://docs.threshold.network/tbtc-v2/wallet-generation | 2026-12-30 | tBTC: a new wallet every 14 days | verified |
| 32 | https://docs.stacks.co/learn/sbtc/security-model-of-sbtc | 2026-12-30 | sBTC: signers approve deposits and withdrawals at 70 percent | verified |
| 33 | https://docs.stacks.co/learn/sbtc/sbtc-operations/withdrawal | 2026-12-30 | sBTC: six Bitcoin blocks before a withdrawal is signed | verified |
| 34 | https://docs.stacks.co/learn/sbtc/sbtc-signers | 2026-12-30 | sBTC: named signers and the reserve address | verified |
| 35 | https://docs.internetcomputer.org/concepts/chain-fusion/bitcoin/ | 2026-12-30 | ckBTC: network nodes follow Bitcoin directly | verified |
| 36 | https://docs.internetcomputer.org/concepts/chain-fusion/chain-key-tokens/ | 2026-12-30 | ckBTC: confirmations, threshold signing by a subnet, minter rule, governance | verified |
| 37 | https://public-node.rsk.co | 2026-12-30 | Read-only calls `getFederationSize` and `getFederationThreshold` to 0x0000000000000000000000000000000001000006 at block 9,542,203: 9 and 5 | verified |
| 38 | https://dev.rootstock.io/concepts/foundations/powpeg/hsm-firmware-attestation/ | 2026-12-30 | PowPeg: how to query members and threshold; firmware attestation | verified |
| 39 | https://docs.citrea.xyz/advanced/clementine-signers | 2026-12-30 | Clementine: ten signers and their keys | verified |
| 40 | https://docs.citrea.xyz/advanced/security-council | 2026-12-30 | Citrea council: 3 of 5, controls one spending path | verified |
| 41 | https://docs.thorchain.org/technical-documentation/technology/bifrost-tss-and-vaults | 2026-12-30 | THORChain: observation at 67 percent, vault size, supermajority signing | verified |
| 42 | https://docs.thorchain.org/technical-documentation/technical-deep-dive/security | 2026-12-30 | THORChain: delayed payouts, public tracker, automatic halt | verified |
| 43 | https://docs.hyperunit.xyz/developers/api | 2026-12-30 | Unit: Bitcoin confirmations and waiting time | verified |
| 44 | https://docs.hyperunit.xyz/architecture/security | 2026-12-30 | Unit: checks by each guardian, pause | verified |
| 45 | https://docs.hyperunit.xyz/developers/api/generate-address/guardian-signatures | 2026-12-30 | Unit: checking guardian signatures over an address | verified |
| 46 | https://api.llama.fi/hacks | 2026-12-30 | Incident dataset: dates, amounts, short descriptions | reported |
| 47 | https://www.binance.com/square/post/384314395829022 | 2026-12-30 | Binance account of October 2026: signing service, multi-party wallets | verified |
| 48 | https://www.sygnia.co/blog/sygnia-investigation-bybit-hack/ | 2026-12-30 | Bybit: altered web code in the signing interface | verified |
| 49 | https://www.halborn.com/blog/post/explained-the-ronin-hack-march-2022 | 2026-12-30 | Ronin 2022: five of nine signatures, permission not revoked | verified |
| 50 | https://www.theblock.co/post/239589 | 2026-12-30 | Multichain: the servers behind the signing scheme ran under one personal cloud account | reported |
| 51 | https://www.halborn.com/blog/post/explained-the-bnb-chain-hack-october-2022 | 2026-12-30 | BNB Chain bridge: forged Merkle proof | verified |
| 52 | https://t.me/s/liquid/107 | 2026-12-30 | Liquid's incident report: keys, payout mechanism, reserve before and after | verified |
| 53 | https://syscoin.org/news/technical-postmortem-syscoin-bridge-incident-recovery-and-remediation | 2026-12-30 | Syscoin: two readings of duplicate entries | verified |
| 54 | https://layerzero.network/blog/kelpdao-incident-statement | 2026-12-30 | Kelp: single verifier network, poisoned data nodes, and that the setup went against its advice | verified |
| 55 | https://www.halborn.com/blog/post/explained-the-nomad-hack-august-2022 | 2026-12-30 | Nomad: trusted root set to zero in an upgrade | verified |
| 56 | https://www.halborn.com/blog/post/explained-the-ronin-network-hack-august-2024 | 2026-12-30 | Ronin 2024: vote weight left at zero | verified |
| 57 | https://blog.thorchain.org/thorchain-exploit-report-2 | 2026-12-30 | THORChain: three flaws in the signing library | verified |
| 58 | https://chainflip.io/blog/incident-report-vault-exploit-21-november-2026-part-2 | 2026-12-30 | Chainflip: memory fault in the messaging library, key shares copied | verified |
| 59 | https://www.certik.com/blog/liquid-network-incident-analysis | 2026-12-30 | Liquid: field lengths missing from the cache key; 3,400 BTC returned | verified |
| 60 | https://www.theblock.co/news/ecosystems/2026-05-09-layerzero-issues-public-apology-for-kelp-dao-exploit-response-admits-fault-in-single-verifier-setup-400629 | 2026-12-30 | LayerZero calls it a mistake to have let its network be the only verifier for high-value transfers | reported |
| 61 | https://github.com/bitcoin/bips | 2026-12-30 | Status lines of BIPs 119, 345, 348 and 443 | verified |
| 62 | https://developers.stellar.org/docs/validators/tier-1-orgs | 2026-12-30 | Stellar validators choose whom they trust; the Tier 1 set changes | verified |
| 63 | https://github.com/risc0/risc0/security/advisories/GHSA-g6qg-9j8p-7j87 | 2026-12-30 | RISC Zero advisory, 11 November 2026 | verified |
| 64 | https://github.com/risc0/risc0/security/advisories/GHSA-2hwm-f3w3-mqh4 | 2026-12-30 | RISC Zero advisory, 15 December 2026 | verified |
| 65 | https://blog.ethereum.org/2026/12/06/bn254-security-warning | 2026-12-30 | Warning about the BN254 curve | verified |
| 66 | https://blog.bitlayer.org/bitvm-bridge-service-discontinuation/ | 2026-12-30 | Bitlayer notice: dates, council withdrawal, manual redemption | verified |
