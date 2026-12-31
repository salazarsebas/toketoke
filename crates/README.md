# Crates

| Crate | What it is for | Uses |
| --- | --- | --- |
| [`toketoke-attestation`](attestation) | The message a guardian signs, byte by byte | nothing of ours |
| [`toketoke-bitcoin`](bitcoin) | Headers, proofs, scripts and payouts. No allocation and no `std`, because the contracts run it too | nothing of ours |
| [`toketoke-chains`](chains) | Reads and writes Bitcoin (Esplora or a node) and Stellar (RPC), with a typed view of the bridge contract | `bitcoin` |
| [`toketoke-guardian`](guardian) | The program of operators and co-signers: what it checks and what it signs | the three above |

A crate only uses those above it in this list. Nothing here depends on the server, and the server does not depend on the guardian, so a guardian can be built, read and run without it.

Rules about money are in `bitcoin` or in the contracts and never in `chains`, which only carries data. A rule that two parts need is written once and tested against the vectors in `bitcoin/vectors` and `attestation/vectors`, which the contracts computed.

## Versions

The crates follow [semantic versioning](https://semver.org). While they are below 1.0, a new minor version may break something and a patch version may not.

These count as breaking, even if every signature stays the same:

- another address, message, transaction or txid for the same input
- a refusal of the guardian that is dropped
- a new minimum Rust version

A change of the first kind also needs new contracts, because the deployed ones cannot be changed. A deployment therefore names the hashes of its contracts, and its crates are the ones of the same commit.

## Maintenance

- Only the newest version gets fixes. There are no long lived branches.
- What is going to be removed is marked `#[deprecated]` for one minor version first, with what to use instead. Something unsafe goes at once.
- A vulnerability is reported as [SECURITY.md](../SECURITY.md) says, and its fix comes with a test that failed before.
- Dependencies are checked against the advisory database on every pull request and once a day.

## Publication

None of these crates is on crates.io, and `publish = false` prevents it from happening by accident. A crate is published when its interface has stopped moving and somebody outside this repository has a use for it. `toketoke-bitcoin` and `toketoke-attestation` come first, because they stand alone. Then, from a clean `main`:

1. set the version, remove `publish = false`, and write what changed into a `CHANGELOG.md` next to the crate, in the form of [ours](../CHANGELOG.md)
2. `cargo publish --dry-run -p <crate>` and read the list of files it would send
3. an owner of the crate runs `cargo publish -p <crate>`; no key for it is stored in CI
4. tag the commit `<crate>-v<version>`

The [TypeScript SDK](../packages/sdk) follows the same rules on npm.
