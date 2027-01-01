# 0013. Vaults for other networks, and Stellar believes both groups

**Context.** Ether, SOL and STRK should reach Stellar too. A light client for Bitcoin checks proof of work and one block signature. Checking Ethereum, Solana or Starknet inside a Stellar contract is a project of its own for each of them.

**Decision.** One vault per network holds the coins and one gateway on Stellar per vault creates and burns its token. A gateway creates tokens when 5 of 7 operators and 2 of 3 co-signers attest a deposit. A vault pays when the same two groups sign. No contract on Stellar checks the other network. A deposit goes to an address that commits to the recipient, and anybody can have the vault take it. The vaults have no owner, no upgrade and no pause, their guardians are fixed, and they pay no faster than a bucket refills.

**What else was possible.**

- Light clients of the three networks on Stellar. The trust would be close to that of the Bitcoin route. It is the most work, and not built.
- An existing messaging network between chains. We would believe its signers instead of ours, and depend on its contracts.
- A wallet in the browser and a `deposit` call on the vault instead of deposit addresses. Simpler vaults, but no deposit from an exchange or from another device.
- One shared vault contract with an owner who can add assets and change keys. Less to deploy, and whoever holds the owner's key holds every coin.

**What it costs us.** These three routes are weaker than the Bitcoin one: both groups together can create tokens or take coins, limited only by the buckets and, for tokens, a total. A vault's keys cannot be changed. There is no way back that does not need the guardians.

**What would change our mind.** A light client or a proof of one of these chains that a Stellar contract can afford to check. Keys that can be changed and a way back came with [0014](0014-keys-that-change-and-a-way-back.md).
