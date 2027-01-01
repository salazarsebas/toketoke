# 0014. Vaults whose guardians can change, and coins that go back without them

**Context.** The first vaults on Ethereum, Solana and Starknet ([0013](0013-vaults-that-believe-two-groups.md)) named their guardians for good. A leaked key stayed a key of the vault. A deposit for an account that was never created stayed inside, and if the guardians had gone, so would have everything.

**Decision.** Three rules, the same on all three networks.

- **The depositor can take coins back until the vault takes them.** The deposit address also stands for a refund address on the source network. Whoever holds its key takes everything at the deposit address, at any time and whatever the amount. No guardian signs and no server is asked. In exchange, a sweep now needs both groups: coins go in only when the guardians are there to credit them, and they check first that the recipient can receive.
- **The guardians can name others.** Both groups sign a proposal, and the next guardians sign to accept it. Everything signed before counts for nothing afterwards, and a release that was not paid yet is signed again.
- **Recovery holders for when the guardians are gone.** After 182 days without a sweep, a proposal or an acceptance, 2 of 3 recovery holders can name other guardians, who can take over 14 days later. Any sign of the guardians until then ends it. Recovery holders never move a coin.

A release does not count as a sign of life. It never expires, so somebody could keep an old one back and use it to block the recovery holders for ever. Guardians of a quiet vault therefore propose themselves again every 90 days.

**What else was possible.**

- A refund from inside the vault after some months. The vault would have to know what was credited on Stellar, and it cannot.
- An owner who can change keys. One key would hold every coin.
- A vault that is deployed anew when keys change. All deposit addresses would change, and the coins would have to move with the keys that are in doubt.

**What it costs us.** A deposit needs more signatures, and a sweep of Ether about 210,000 gas the first time. Someone who pays from an exchange has to name a refund address of their own, because the exchange's address would give the coins to the exchange. Coins that the vault has taken cannot be taken back any more. Two hostile recovery holders can name guardians of their own if the real ones sleep through 196 days. Signatures for an older proposal stay valid for up to 7 days.

**What would change our mind.** A proof that a vault can check of what happened on Stellar. Then coins could also go back after the sweep.
