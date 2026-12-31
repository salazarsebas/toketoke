# 0001. Stellar and Bitcoin first, on test networks only

**Context.** Each chain added brings its own proof, its own signing code and its own way to fail. A Stellar contract can follow Bitcoin's block headers and verify that a transaction is in a block ([E33](../experiments/README.md)). Bitcoin cannot check anything that happened on Stellar.

**Decision.** The first release connects Bitcoin signet and Stellar testnet, in both directions, and nothing else. There is no mainnet deployment.

**What else was possible.** Ether, where a contract on the other side could enforce limits on the way out. Solana, where we know of no way to prove a deposit on Stellar. Other chains we have not tested. Publishing only the proof libraries, with no token.

**What it costs us.** The way back to Bitcoin rests on people who sign. Test coins have no value, so nothing here shows how the system behaves under real incentives.

**What would change our mind.** Mainnet needs at least an independent audit and operators who are really independent of each other. Evidence that Bitcoin custody cannot be made acceptable would move the first route elsewhere.
