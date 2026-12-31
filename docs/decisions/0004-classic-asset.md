# 0004. A classic asset with a contract as administrator and a locked issuer

**Context.** On Stellar a token can be a classic asset, which contracts reach through its built-in contract (the Stellar Asset Contract), or a contract of our own that follows the token interface (SEP-41).

**Decision.** tkBTC is a classic asset with 7 decimals. Its administrator is a contract. Its issuing account gets key weight zero, so it can never sign again, before the first token exists.

**What else was possible.** A custom token with 8 decimals, like Bitcoin. In our measurements it used 65% more instructions to mint and 3.5 times as many to transfer, and it does not work with classic payments or the built-in exchange ([E29, E04](../experiments/README.md)). Fees did not separate the two.

**What it costs us.** 7 decimals: a deposit can leave up to 9 satoshis that cannot be represented. An account needs a trustline before it can receive, which locks 0.5 XLM of its own. An issuer that keeps a key could create tokens with a plain payment that no contract sees ([E27, E28](../experiments/README.md)), so the lock is not optional.

**What would change our mind.** An asset that needs more than 7 decimals, or rules on transfers that a classic asset cannot express.
