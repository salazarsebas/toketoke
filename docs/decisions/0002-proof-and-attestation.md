# 0002. A proof on Stellar and an attestation by operators, both required

**Context.** A deposit can be believed because a contract checked a proof, or because a group of operators says so.

**Decision.** A credit needs both: proof that the transaction is in a block the light client accepts, and signatures of 5 of 7 operators over the fields the contract has just read from that transaction.

| | Operators only | Proof only | Both |
| --- | --- | --- | --- |
| To create tokens without bitcoin takes | 5 dishonest or hacked operators | one flaw in the proof code | both at once |
| Who can hold up a deposit | 3 operators | nobody | 3 operators, until the refund opens |

**What else was possible.** Operators only, which is cheaper and simpler. Proof only, which nobody can censor.

**What it costs us.** Three operators can refuse one person. The depositor's way out is the refund branch of the deposit address, open after 4,320 blocks (about 30 days). The proof code is new and not audited, and somebody has to keep sending block headers.

**What would change our mind.** After an audit of the proof code, operators could sign block hashes instead of single deposits. Their nodes would still check the chain, and they could no longer single out a user.

The proof protects the creation of tokens, not the reserve. Whoever can sign for the reserve can take it, with or without a proof.
