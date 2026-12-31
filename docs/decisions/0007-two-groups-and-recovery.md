# 0007. Two groups of signers and a late recovery group

**Context.** The reserve sits in Bitcoin outputs. Their script decides who can spend them.

**Decision.** Plain multisig (P2WSH): 5 of 7 operators **and** 2 of 3 co-signers. Once a coin has not moved for 26,280 blocks, about six months, 2 of 3 recovery holders can spend it. There is no branch for the operators alone.

**What else was possible.**

| Alternative | Why not |
| --- | --- |
| One threshold signature (FROST) | It saves 82 vbytes per input against a 3-of-5 multisig ([E35](../experiments/README.md)), but nobody outside the group can tell who signed, and removing a member means moving the coins to a new key ([E65](../experiments/README.md)). With multisig a contract could name the signers of a theft we staged ([E39](../experiments/README.md)) |
| A branch for the operators alone after a delay | The delay counts from the age of the coin, so it is open for every coin that has rested long enough |
| Operators only | One group is enough to take everything |

**What it costs us.** Larger and more expensive spends. Two co-signers together can block every payout until recovery opens. In this release the co-signers run the same program as the operators, so a flaw in it affects both groups.

**What would change our mind.** A second, independent program for the co-signers is the better state and is not built. Much larger groups, or much higher fees, would reopen threshold signatures.
