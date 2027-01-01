# 0015. Smallest fees that follow costs, and memos for exchanges

**Context.** The fees of a gateway were fixed when it was made. The smallest fee of a STRK withdrawal paid a quarter of what the payout cost us. And a deposit could not go to an account that an exchange shares among its customers, because nothing carried the memo.

**Decision.** Each direction has its own smallest fee, set from what a sweep and a release cost when they were measured, with room for a price of gas that triples. The council can change it. A lower fee counts at once, a higher one a day after it was announced, and never above a ceiling that is final and below the smallest deposit. Whoever withdraws names the highest fee they accept, and the contract refuses more.

A deposit can carry a memo of 64 bits. It is part of the deposit address and of what the guardians sign, and the tokens arrive in a transfer whose event names it, as exchanges read it.

**What else was possible.** An oracle for the price of gas: one more party to believe, for small amounts. Fees that the server sets for each transfer: the server would then decide over money.

**What it costs us.** Fees lag behind the market, and while gas is far above what was measured we pay the difference. Smallest deposits went up, to 0.005 ETH and 25 STRK, so that the ceiling fits below them.

**What would change our mind.** Costs that move faster than a council can follow.
