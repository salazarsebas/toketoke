# Technical feasibility: what we tested before designing

We ran experiments before we fixed the design. They used throwaway prototypes, not the code in this repository, and often smaller operator sets (for example 3 of 5) and short delays. They answer "can it work, and what breaks". They are not tests of the released system.

Each one says where it ran:

| Label | Meaning |
| --- | --- |
| **testnet** | Transactions on Stellar testnet, a public test network. Links stop working when testnet is reset |
| **signet** | Data from Bitcoin signet, a public test network |
| **local** | A local node or a local program (Bitcoin regtest, containers, benchmarks). No public evidence |
| **simulated** | A model or invented data. It shows that logic or arithmetic holds, nothing about a network |

Fees marked "computed" were calculated from a testnet transaction with the public network's settings of 30 December 2026. Nothing was sent to a main network. How to repeat them is in the [experiment log](../experiments/README.md).

## Stellar contracts and tokens

### E01. Deploying contracts
**testnet.** *Question:* what does it cost to deploy and keep a contract? *Done:* uploaded and created contracts. *Result:* uploading 9,858 bytes of code cost 1.49 XLM (12.5 XLM computed for the public network), and keeping it alive 38 XLM a year (computed). *What broke:* the first version extended its own lifetime inside `mint`. The first mint after deployment [cost 23.76 XLM](https://stellar.expert/explorer/testnet/tx/85f732cc3886f0f51b8b49816e1105db26306a969e8d948465894467014d7f01), the next one 0.0035, because one caller paid months of rent for the code. A contract should not extend itself in a user's call.

### E03 and E04. Registering and issuing an asset
**testnet.** *Question:* can a contract alone control the supply of a classic Stellar asset? *Done:* made a contract the administrator of the asset, then set the issuer's key weight to 0. *Result:* [a contract minted it](https://stellar.expert/explorer/testnet/tx/51304b17b74a9cd2c2d26ec0bcd96c14fcae8f9d6a973e31cd18b4c7334fbf61), a holder [paid it on](https://stellar.expert/explorer/testnet/tx/a9cb49100b6cb100b45afbacfad10e8fa3dfb544142e102fe19fe145e900cd5b) with an ordinary payment and [offered it](https://stellar.expert/explorer/testnet/tx/a244639f135a228d665ff165e375ce5ef0dd1e72f66c22dba106a891c41b9b0b) on the built-in exchange. Registering an asset the contract did not administer was refused. Being administrator is not enough on its own, see E27.

### E05. Burn or lock on the way out
**testnet.** *Question:* burn the tokens at the request, or hold them until the payout is done? *Done:* built both. *Result:* cost does not decide it (0.00080 against 0.00072 plus 0.00040 XLM). Holding them means a second transaction; burning means that a failed payout needs a second way to create tokens. The design that followed holds them in escrow until approval and burns then, so an unapproved request can be cancelled.

### E27 and E28. Supply that changes without the bridge
**testnet.** *Question:* can the supply change without the contract? *Done:* tried every route. *Result:* holders can burn. An issuer with a working key [created 7.0 units with a plain payment](https://stellar.expert/explorer/testnet/tx/a15c67bc07a7792113957a845c269d99cb886e8f92833f40bd94e4c1fcc2f3e0) that no contract saw. After its key weight was set to 0, the same was refused. So the issuer is locked before the first token exists, and a supply check reads the network's own figure, not a contract's counter.

### E29. Classic asset or custom token
**testnet.** *Question:* which form of token? *Done:* ran mint, transfer and redeem on both. *Result:* fees are close. The custom token needed 65% more instructions to mint and 3.5 times as many to transfer.

## Operators and replay protection

### E02. Replacing the operator set
**testnet.** *Question:* can a set be replaced, reduced and recovered without a gap and without leaving an old set alive? *Done:* 49 checks together with E06, E07 and E09, 49 as expected. *Result:* rotation with every new key signing, removal and recovery after an announced delay all worked, for example [a rotation](https://stellar.expert/explorer/testnet/tx/1e2f4c27068fe306a17624bfebbbccd34db9a348666ffd93e9ee8bb7ec00909d) and [a recovery](https://stellar.expert/explorer/testnet/tx/fe9440935b352f5a3f68636414d763b05d8b371af283724b53b3bc365e28e23d). *What broke:* in the first build a valid recovery call [failed on the network](https://stellar.expert/explorer/testnet/tx/90806bf741ef39197310609575a644308a3e16228d9f5d1b3142e13718c00797), because the contract decided what to write by looking at the clock, and the writes of a Soroban transaction are fixed when it is simulated.

### E06. Who can get an attestation accepted
**testnet.** *Question:* can anybody but the current operators? *Done:* wrong keys, wrong network, wrong deployment, a removed operator. *Result:* all refused. The account that submits has no power; [an unknown relayer](https://stellar.expert/explorer/testnet/tx/f3503a8b00f93ea4185139b4f5fd453f55313aa3473132c771c1a390d2859f3e) with valid signatures is accepted.

### E07. The quorum check
**testnet.** *Question:* exactly the threshold, and nothing that looks like it? *Done:* too few, too many, one key twice, wrong order. *Result:* all refused. An accepted 3-of-5 check used 3.2 million instructions of the 400 million a transaction may use.

### E08. One deposit, credited twice?
**testnet, with an invented deposit.** *Question:* can a deposit mint twice? *Done:* same attestation, another quorum, other amounts, two relayers in one ledger, after a rotation and after an upgrade. *Result:* all refused. *What broke:* the same transaction id with its bytes reversed, which is how most Bitcoin tools print it, [was accepted as a new deposit](https://stellar.expert/explorer/testnet/tx/18ef61dd6656c8b7ff7d93913cd5346b14055831a41de73bdecb79799c53328e). The contract cannot know better if it is told the id. It has to compute it from the transaction itself.

### E09. Replayed and altered attestations
**testnet.** *Question:* can a signed statement be reused? *Done:* replayed, altered, expired and presented as another kind of message. *Result:* all refused. A spent event stays spent whatever is signed afterwards.

### E23. Replay markers that expire
**testnet.** *Question:* can the "already credited" marker live in cheap temporary storage? *Result:* no. After the marker expired, [the same deposit minted again](https://stellar.expert/explorer/testnet/tx/2790ed44e393d6e35517becb66f26e000eab53ce8f1da4e6244c66a03961e297). Markers are persistent entries.

## Submitting transactions

### E10. Many deposits at once
**testnet.** *Question:* what happens under load? *Done:* bursts of up to 60 transactions. *Result:* one account gets one transaction into each ledger, so parallel work needs several accounts. 60 landed in one ledger. *What broke:* records keyed by a shared counter: of 10 concurrent calls 1 succeeded and 9 failed with a fee. Keys must come from the request's own content.

### E11. How failures look
**testnet.** *Question:* what does the RPC server say when a transaction fails? *Done:* 23 cases. *Result:* all 23 came back with HTTP status 200. "Already credited" and "our code is wrong" give the same result code after a ledger, so the program reads the marker instead of the error text. A time limit under 10 seconds is always refused.

### E12. Killed between sending and confirming
**testnet.** *Question:* how does a restarted program finish without doing the work twice? *Done:* killed it 100 times at four points, with a contract that had no replay marker on purpose. *Result:* sending the same signed transaction again until it can no longer apply: 0 of 20 credited twice. Looking up the hash once and then sending a new one: 10 of 20. Sending a new one without looking: 15 of 20.

### E13. Stopping and resuming
**testnet.** *Question:* what stops and what must go on? *Result:* a single pause switch also blocked a user who wanted an untouched withdrawal back. Stops for creating tokens and for paying out have to be separate, and cancelling must work during both.

### E14. Supply against reserves
**testnet contract and supply, simulated reserves.** *Question:* does a comparison of supply and reserve raise the alarm when it should, and say "unknown" when it cannot tell? *Done:* 17 injected situations. *Result:* a forged but validly signed deposit left the contract's own books consistent; only the comparison with custody showed it, 1.9 seconds after the ledger. Reading the other chain before Stellar gave a false alarm. **No Bitcoin was read; this says nothing about real backing.**

### E15. What it costs
**testnet; public network figures computed.** *Result:* a mint without any proof verification cost 0.0035 XLM (0.022 computed), almost all of it rent for the replay marker. It used under 1% of the instruction limit, leaving room to verify a proof.

## Bitcoin

### E30. A deposit and a withdrawal, end to end
**testnet for Stellar, local (regtest) for Bitcoin.** *Question:* can bitcoin go in and out with every step checked by a contract? *Done:* deposit, [credit](https://stellar.expert/explorer/testnet/tx/7373158b36ece7c88c9eb594a0ba7fed2669c516cbdc5b7005ae112cb46688a2), sweep, [burn](https://stellar.expert/explorer/testnet/tx/20bd50534c1ffadc49c9cb3f65b73b76f9aeb7916832d8c3f6138391b4aa9513), payout. *Result:* yes; too few confirmations, another recipient and a second credit were refused, and the contract's count of the reserve equalled the node's to the satoshi. All signing keys were on one machine.

### E31 and E32. Deposit addresses on chain
**testnet; Bitcoin addresses checked against a local node.** *Question:* can a contract rebuild a deposit address from a Stellar recipient? *Result:* yes, 15 of 15 matched Bitcoin Core, at about 0.5 million instructions for the chosen form (P2WSH). Taproot forms also work, at about 3 million.

### E33. A light client on Stellar
**testnet, with real Bitcoin mainnet headers.** *Question:* what does it cost to follow Bitcoin and prove a transaction? *Done:* 588 headers, including a difficulty change, and proofs from blocks with 3,950 and 5,267 transactions, such as [this one](https://stellar.expert/explorer/testnet/tx/3a4ebd9570003c98a748b25e101410e8b241b19d82fa1f89eca48fffafd826de). *Result:* 0.0034 to 0.0039 XLM per header. Somebody has to keep sending headers.

### E34. A fake proof from a 64-byte transaction
**Attack simulated in a unit test; cost measured on testnet.** *Question:* Bitcoin's Merkle tree does not say how deep it is (CVE-2017-12842). What is a cheap defence? *Result:* a form of proof that hashes leaves differently cannot be forged that way, for about 0.1 million instructions more. Refusing all 64-byte transactions would be wrong: a theft could have exactly that size and then never be proven.

### E36. A credited deposit that disappears
**testnet for Stellar, local (regtest) for Bitcoin.** *Question:* what if a reorganization removes a deposit after the mint? *Result:* the tokens cannot be taken back. In the prototype, anybody could report the lost coin, which [closed minting](https://stellar.expert/explorer/testnet/tx/5513e432e01d84cf192ec2688ab275e5d9207ab6897b570980189f840165c790) until the gap was covered. It does not happen by itself. The defence is before the mint: confirmations and limits.

### E37. Payouts that do not confirm
**local (regtest).** *Question:* how to raise a fee without paying twice? *What broke:* a retry that spent another coin was mined together with the first, and the user got 2,000,000 satoshis for 1,000,000. A recipient could also pin a batch with a large child transaction. *Result:* a version 3 payout with no fee and an anchor output, paid for by a child, can be re-priced without new signatures, and large pinning children were refused.

### E128. Three attempts
**local (regtest).** *Question:* is it enough that each retry conflicts with the one before? *What broke:* no. Attempts 1 and 3 did not conflict, and a withdrawal of 1 BTC paid 2 BTC. Every attempt has to spend one same recorded coin.

### E38. What a light client proves on signet
**testnet and signet; forged blocks made locally.** *Question:* what do headers alone prove where difficulty is tiny? *What broke:* everything. Two forged blocks took 3.3 seconds, and a client that reads headers only [accepted a payment of 1,000 BTC](https://stellar.expert/explorer/testnet/tx/9455f3218c80abe96a45368e8f7930b01d8a884bad5ee8152bc81d029501e672) that does not exist. A client that also checks signet's block signature [on real blocks](https://stellar.expert/explorer/testnet/tx/e25bfe4b28de609dd6b1715a3a24cf65adfe97fa9c91d266d2f5a1bb9c7b466c) refused them. The signature can be checked in a contract for about 3.1 million instructions per block.

### E39. Seeing a theft
**testnet for Stellar, local (regtest) for Bitcoin.** *Question:* if the signers take the reserve, can it be proven? *Done:* staged the theft with enough keys. *Result:* a watcher [proved the spend](https://stellar.expert/explorer/testnet/tx/47077b79b129907c73a41efa3d75c7798fd193fd973ac9a36cd055110b948602), minting closed, and the contract [named the three signers](https://stellar.expert/explorer/testnet/tx/ec0cb72650eaaadf5b079b6903ede1e4a6200efd06520aa91fc9c781c8f6c3f1) from the Bitcoin witness. **It brings no money back.** This was a 3-of-5 prototype.

## Choosing sizes and software

### E60. Cost of a quorum
**testnet.** *Result:* accepting one attestation used 3.2 million instructions for 3 of 5 and 4.8 million for 5 of 7. One threshold signature would save 0.7% of the fee.

### E63. How large a set
**simulated (a probability model with assumed failure rates).** *Result:* if each operator is compromised with 5% probability a year, independently, the chance of a forged attestation within a year is 0.1% for 3 of 5 and 0.0006% for 5 of 7. One shared failure at 1% a year dominates both. The inputs are assumptions, not measurements.

### E80 to E90. The server
**local.** Rust and bun servers were about level in speed; memory was 5 MB against 50 MB with chain libraries loaded. PostgreSQL lost none of 41,389 acknowledged writes in five crashes. Redis was slower than asking PostgreSQL at 300 requests a second. A small PostgreSQL configuration with a 256 MB cap kept a 219 MB database within 253 MB.

### E124. What public services keep
**testnet.** *Result:* the public RPC server keeps events and transactions for 7 days. A server that has not stored its events by then has lost them.

## What is still unknown

- Whether independent operators can run this together. Every test had all keys on one machine or with one party.
- How it behaves on a real network with fees and contention. Regtest has no fee market, and signet has no real proof of work.
- Whether miners at large accept a payout whose fee is paid by a child. We tested nodes of one version.
- Costs on Stellar's public network, which are computed and not measured.
- Whether the proof code is correct. Nobody independent has reviewed it.
