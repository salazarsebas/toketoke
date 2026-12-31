# 0008. The miner fee of a payout is paid by a child transaction

**Context.** Fee rates change while signatures are being collected. A fee fixed inside the recorded transaction cannot be raised without signing again.

**Decision.** The payout is a version 3 transaction that pays no fee and has an anchor output. Whoever wants it mined spends the anchor in a second, small transaction that pays for both.

**What else was possible.** A fee inside the payout, taken from the change. Replace-by-fee, which needs new signatures and a new transaction id.

**What it costs us.** The payout depends on nodes and miners that relay such packages, which needs recent software. The server needs a small wallet of its own with confirmed coins, and if it is empty, payouts wait. We tested the relay between two nodes of one version on a local network ([E37](../experiments/README.md)).

What it gains: the reserve never pays a miner fee, so it only drops by what was burned for.

**What would change our mind.** A payout that stays stuck in practice because miners do not take such packages.
