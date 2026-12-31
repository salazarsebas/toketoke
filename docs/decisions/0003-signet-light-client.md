# 0003. A light client that checks signet's block signatures

**Context.** Signet's difficulty is very low. Its blocks are secured by a signature, defined in [BIP 325](https://github.com/bitcoin/bips/blob/master/bip-0325.mediawiki), and not by work. We forged two blocks in 3.3 seconds, and a client on Stellar testnet that read only headers accepted a proof of a payment of 1,000 BTC that did not exist ([E38](../experiments/README.md)).

**Decision.** Our light client has no administrator, and on signet it also checks each block's signature. This takes the block's first transaction as an extra input and about 3.1 million instructions per block.

**What else was possible.** Headers only, with submission restricted to one trusted account. Using a client somebody else deployed, whose administrator could then stop our deposits. Testnet4, which has real work but lets anybody mine a minimum-difficulty block after 20 minutes.

**What it costs us.** More code to get right, and support for one signet challenge only. The signature does not make signet final: the holders of the signing keys can rewrite the chain.

**What would change our mind.** Moving to a network secured by work, where this check has no meaning. A maintained, audited Bitcoin client on Stellar that nobody can switch off.
