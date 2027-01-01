# 0016. Thruput checks Stellar's validators, and Stellar believes the guardians

**Context.** Project Thruput is an experimental chain of the Stellar Development Foundation with a public test network, Futurenet. XLM should get there and back.

**Decision.** XLM is locked in an escrow on Stellar and used as tkXLM on Thruput. The two directions trust different things.

- **To Thruput, no guardian takes part.** A contract there knows three validators of Stellar's test network. It checks the signed statements of two of them for a ledger, and then the hashes from that ledger down to the event of the lock. Anybody can bring the proof.
- **Back, both groups of guardians sign**, as on the other routes. Stellar cannot check Thruput today: on Futurenet we saw blocks of one proposer only, and no signatures of validators are published.

Limits hold in both directions, and the escrow takes no more than can exist on Thruput.

**What else was possible.**

- Guardians in both directions. Less code, and one more bridge that asks for trust where a proof would do.
- Waiting for a main network. Nobody has announced one.

**What it costs us.** The list of validators, the quorum and the protocol version are fixed in the contract. When Stellar changes them, nothing can be proven until there is a new contract and a new escrow. `tools/watch` compares them every day. When Futurenet is reset, the tokens there are gone and the XLM of the test network stays in the escrow.

**What would change our mind.** Several independent validators on Thruput whose signatures are public. Then the escrow could check a burn itself.
