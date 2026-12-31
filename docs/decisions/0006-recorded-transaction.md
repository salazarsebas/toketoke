# 0006. The contract writes the exact Bitcoin transaction before anybody signs

**Context.** A payout is a Bitcoin transaction that signers build. If they build it freely, a retry can pay the same person twice. We reproduced that on a local Bitcoin node: three attempts, each conflicting only with the one before it, paid 2 BTC for a withdrawal of 1 BTC ([E128](../experiments/README.md)).

**Decision.** When a withdrawal is approved, the contract builds the transaction from its own list of coins, burns the tokens, reserves the coins and stores the transaction, together with whom it pays and what each deposit address in it stands for. Signers rebuild the transaction and sign only what is recorded. A record permits a signature. It does not order one.

**What else was possible.** Signers agree among themselves off chain and report afterwards.

**What it costs us.** Signers now depend on the contract being right: a flaw there could make honest signers release bitcoin. More logic and storage on Stellar. An approved withdrawal cannot be cancelled.

**What would change our mind.** Volumes that do not fit into one Stellar transaction, or a way for Stellar to check something better than one exact transaction.
