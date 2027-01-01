# Deployment

## What runs

| Piece | Where | Holds |
| --- | --- | --- |
| `bitcoin-client`, `guardian-registry`, `bridge`, `issuer`, tkBTC | Stellar testnet | All state that matters |
| Server (API, worker, website) | One service with a PostgreSQL database | A relayer account that pays Stellar fees and a small signet wallet that pays miner fees. No key of the reserve |
| Guardians | Apart from the server; they connect outwards | Attestation and vault keys |

Public addresses of the deployment are in [`deployments/`](../../deployments/). The API is described in [`docs/api/`](../api/README.md), the server's settings in [its README](../../apps/server/README.md), the guardian's in [its README](../../crates/guardian/README.md), and running it all in the [runbook](../operations/RUNBOOK.md).

With the routes of Ethereum, Solana and Starknet there are also, per network, a vault there and on Stellar a gateway, an issuer and a token, plus one registry of co-signers for all gateways. The server has an account on each network that pays for `sweep` and `release` (`<ASSET>_RPC_URL`, `<ASSET>_KEY`). That account holds no coins of the reserve and has no rights on a vault. Each guardian holds a message key besides its other keys. Three recovery keys per vault belong to people who run no guardian, kept offline.

All three are deployed on their public test networks, and `deployments/testnet.json` names the routes. The lab of `infrastructure/up.sh` has a node and a vault of each.

For XLM on Thruput there is an `escrow` on Stellar, and a client and a bridge, which is also the token, on Futurenet. The same guardians attest the burns. A relay with an account of its own on Futurenet brings the proofs of locks there. It has no rights on a contract. `deployments/testnet.json` names the contracts under `thruput`, and [the page of the route](../../thruput/README.md) says how they are deployed.

A guardian needs two Stellar RPC servers and two Bitcoin servers run by different people, and two servers of each network it has a route for. Guardians should not all use the same ones.

`infrastructure/up.sh` starts everything on one machine. Our own server, guardians, relay and database run on Railway, as `.railway/railway.ts` defines, and the website is at [toketoke.up.railway.app](https://toketoke.up.railway.app). One party runs all of it, so the guardians are not independent of the server there.

## Order of a deployment

1. Create the asset and its contract.
2. Deploy `bitcoin-client` with a signet checkpoint, then `guardian-registry` with the operator keys.
3. Deploy `issuer` and `bridge`. Their addresses are fixed into each other.
4. Make `issuer` the administrator of the asset and set the issuing account's key weight to 0.
5. Write the public addresses to `deployments/`.

A route is deployed when `<ASSET>_RPC_URL` names a node of its network (`ETH_RPC_URL`, `SOL_RPC_URL`, `STRK_RPC_URL`): the co-signers' registry first, then per route the asset, the vault (made for the address the gateway will have), the issuer and the gateway, and at last the issuing account is locked.

A new version is a new deployment with a new token. Nothing is upgraded in place.

## Builds that can be repeated

The bytes that get deployed are part of the review. `ci/build-contracts.sh --check` builds the contracts again and compares them with the recorded hashes.

`ci/image.sh` builds two container images: one with the server, the website and the guardians, and one with the relay for Thruput. For the first, two builds of the same commit from an empty cache gave the same image, byte for byte.

## When testnet resets

Stellar testnet is wiped from time to time. Contracts, balances and history go with it, and the bitcoin in the signet vault stays locked to the old keys. A reset needs a new deployment.
