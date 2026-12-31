# 0005. Tokens are created by a contract without keys and with a fixed speed

**Context.** The contract that reads Bitcoin transactions is new code. If it is wrong, it can be made to create tokens. The limit on that damage should not live in the same code.

**Decision.** A separate, small `issuer` contract is the only administrator of the token. It accepts calls from the `bridge` contract only. It creates at most 3 BTC at once, 25 BTC a day and 100 BTC in total. Nobody can change these numbers.

**What else was possible.** One contract for everything, with one address less to get right. Limits that an administrator can adjust. No limit.

**What it costs us.** A second contract and a call between contracts. The limits cannot be changed without a new deployment. A flaw in `bridge` can still create tokens up to the limits, and nothing in `issuer` can stop it.

**What would change our mind.** Real use that hits the limits, or an incident showing that the speed is too high to react to.
