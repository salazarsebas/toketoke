# Contributing

The project is young and large parts of it are still moving. For anything bigger than a small fix, please open an issue first, so that your work does not end up in a part that is about to change.

A vulnerability does not belong in an issue or a pull request. See [SECURITY.md](SECURITY.md).

## Setup

- [rustup](https://rustup.rs). It reads `rust-toolchain.toml` and installs the right compiler.
- [bun](https://bun.sh) 1.5 or later.
- Docker, only to build the contracts the way they get deployed.

## Checks

CI runs these scripts, and so can you:

| Script | What it checks |
| --- | --- |
| `ci/rust.sh` | Formatting, lints and tests of the crates and contracts |
| `ci/typescript.sh` | Formatting, lints, types and tests of the apps and packages |
| `ci/build-contracts.sh --check` | The contracts still compile to the recorded bytes |
| `ci/security.sh` | Leaked secrets, and vulnerable or unapproved dependencies. Needs gitleaks and cargo-deny |
| `ci/workflows.sh` | The workflows and these scripts. Needs actionlint, shellcheck, zizmor and gh-actions-lock |

`cargo fmt` and `bun fmt` repair the formatting.

## Pull requests

- One change each, with a branch name like `feat/deposit-limits` or `fix/fee-rounding`.
- The title becomes the commit on `main`. It follows [Conventional Commits](https://www.conventionalcommits.org), on one line and in lowercase: `fix: round the fee up`.
- A fix comes with a test that fails without it.
- A new package needs the scripts `typecheck` and `test`.

## Dependencies

Every dependency is code that we have to trust, so say in the pull request why it is worth it. A version has to be public for a week before cargo or bun will use it, and its license has to be on the list in `deny.toml`.

## Contracts

The bytes that get deployed are part of the review. When a change alters them, run `ci/build-contracts.sh` and commit the new hashes. The log of the failed check shows them as well.

## License

What you contribute is licensed under the [Apache License 2.0](LICENSE), as its section 5 says.
