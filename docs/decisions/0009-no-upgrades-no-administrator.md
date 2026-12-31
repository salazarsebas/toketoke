# 0009. No upgrades and no administrator in this release

**Context.** Whoever can change a contract can change who owns the money.

**Decision.** No contract has an upgrade function and there is no administrator account. A new version is a new deployment. Two accounts with several signers, a council (5 of 7) and a co-signer council (2 of 3), have narrow powers: resuming after a stop, naming the relayer and the watchers, and, both together, new vault keys.

**What else was possible.** Upgrades behind a delay, approved by both groups.

**What it costs us.** A bug cannot be fixed in place. Holders would have to withdraw from the old deployment and deposit into a new one. If the bug breaks withdrawals, only the recovery branch of the Bitcoin script is left.

**What would change our mind.** Real value at stake. Then a delayed, visible upgrade that leaves time to leave is probably better than none.
