# Vision

toketoke moves assets between Stellar and other networks, in both directions, and lets anyone check the result.

Moving a coin to another chain means trusting somebody with it for a while. Every bridge asks for that trust. Few of them say plainly who gets it, how much they could take, and what happens if they disappear. We think a bridge should answer those three questions on its front page, in words a normal person understands, and then make the answers easy to verify.

## What we are building

The route between Bitcoin and Stellar came first. You send bitcoin to an address and receive a token on Stellar that stands for it. You give the token back and receive bitcoin. Ether, SOL and STRK followed in the same way, and an experiment takes XLM to Thruput. Around that sit the parts that make it usable by others: an API, a TypeScript SDK, Rust crates, and a page that compares what is held with what was issued.

Everything runs on test networks only. The coins there have no value.

## What we hold ourselves to

**Check first, then trust what is left.** Stellar can verify a Bitcoin payment by itself, so it does. Operators confirm the same payment on their own. Neither is enough alone. Where Stellar cannot check the other network, as with Ethereum, Solana and Starknet, we say so and ask two groups instead of one.

**Nobody holds the only key.** Not to the reserve, not to the contracts, and not to the way out. If a single person can stop you from leaving, the design is wrong.

**Limits that hold when everything else fails.** People get tricked and software has bugs. How much can be created or paid out in a day should not depend on either.

**Say who can steal.** There is always a group large enough to do it. We publish how large, who they are, and what they would have to do.

**No numbers we did not read from a chain.** If we cannot verify something right now, the page says so and shows since when.

**Failure is part of the product.** Transfers get stuck. When yours does, you should see where the money is, what happens next, and what you can do about it.

## What we do not claim

We do not call this trustless. The other networks have no way to check what happened on Stellar, so somebody has to sign when coins leave the reserve. On the test network, one party runs all the operators, which proves that the software works and says nothing about decentralization. No independent firm has audited the code.

## Where this could go

A few routes, done properly, are worth more than ten that nobody can check. If ours earn that description, the next steps are operators who do not know each other, routes that an issuer runs with its own operators and limits, and other networks where the same rules can be kept.

The parts are useful without us, too. A Stellar contract that needs to know whether something happened on Bitcoin can use the same code we do.
