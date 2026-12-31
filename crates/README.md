# Crates

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../docs/diagrams/crates-map-dark.svg">
  <img src="../docs/diagrams/crates-map.svg" alt="Guardian and server use toketoke-chains. It uses toketoke-bitcoin and toketoke-attestation, which stand alone. The contracts on Stellar use toketoke-bitcoin.">
</picture>

| Crate | What it is for | Uses |
| --- | --- | --- |
| [`toketoke-attestation`](attestation) | The message a guardian signs, byte by byte | nothing of ours |
| [`toketoke-bitcoin`](bitcoin) | Headers, proofs, scripts and payouts. No allocation and no `std`, because the contracts run it too | nothing of ours |
| [`toketoke-chains`](chains) | Reads and writes Stellar, Bitcoin, Ethereum, Solana and Starknet, with typed views of our contracts and one interface for all vaults | `attestation`, `bitcoin` |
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

[`toketoke-bitcoin`](bitcoin) and [`toketoke-attestation`](attestation) are on crates.io ([bitcoin](https://crates.io/crates/toketoke-bitcoin), [attestation](https://crates.io/crates/toketoke-attestation)), because they stand alone and are of use to others. The other crates belong to this system, and `publish = false` prevents that they get there by accident.

A release needs no key, only a tag. [`release.yml`](../.github/workflows/release.yml) checks it and sends the crate, and crates.io trusts exactly that file in this repository, for tags of releases:

1. In a pull request: set the version, and write what changed into the `CHANGELOG.md` next to the crate.
2. On `main`: `ci/release.sh <crate>-v<version>` says whether something is missing and lists the files that would be sent.
3. `git tag <crate>-v<version>` and push the tag.

The first version of a new crate is sent by a person with `cargo publish -p <crate>`. Then an owner tells crates.io whom to trust, in the settings of the crate: this repository, `release.yml`, environment `crates-io`.

The [TypeScript SDK](../packages/sdk) follows the same rules on npm, where it is not published yet.
