# Security

toketoke runs on test networks only: Stellar testnet, Bitcoin signet and Starknet Sepolia. The routes of Ethereum and Solana have only run with local nodes of those networks and Stellar testnet. The coins have no value. **Nobody independent has audited the code.** Do not use it with real funds.

What the design trusts and what it does not protect against is in the [threat model](THREAT_MODEL.md).

## How the code has been checked

By automated tests and by security reviews that an AI model did and that we followed up one by one. That finds mistakes, and it is not an audit: no independent person or firm has examined this code, and nothing here is certified.

## Reporting a vulnerability

[Report it in private on GitHub](https://github.com/salazarsebas/toketoke/security/advisories/new). The same form is behind the "Report a vulnerability" button in the Security tab. Only the maintainers can read it.

Please do not open an issue or a pull request about it, and do not make it public before there is a fix.

What helps us most:

- what an attacker could do with it
- the commit, and the steps or a test that show it
- your idea for a fix, if you have one

In scope is everything in this repository: the Stellar contracts, the vaults on Ethereum, Solana and Starknet, the guardian program, the server, the website, the SDK and the crates.

Above all we want to hear about anything that could release bitcoin or the coins of a vault without a matching burn, create a token without a deposit, send money to the wrong place, or stop holders from leaving.

We answer in the report, work on the fix there with you, and name you when we publish it, unless you would rather stay anonymous. There is no bounty.

## Fixes

The contracts cannot be upgraded. A fix in a contract means a new deployment.

## Trying things out

Use a local network, or your own accounts on a test network. Leave other people's accounts and servers alone.
