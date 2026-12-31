# Deployment

## What runs

| Piece | Where | Holds |
| --- | --- | --- |
| `bitcoin-client`, `guardian-registry`, `bridge`, `issuer`, tkBTC | Stellar testnet | All state that matters |
| Server (API, worker, website) | One service with a PostgreSQL database | A relayer account that pays Stellar fees and a small signet wallet that pays miner fees. No key of the reserve |
| Guardians | Apart from the server; they connect outwards | Attestation and vault keys |

Public addresses of the deployment are in [`deployments/`](../../deployments/). The API is described in [`docs/api/`](../api/README.md), the server's settings in [its README](../../apps/server/README.md), the guardian's in [its README](../../crates/guardian/README.md), and running it all in the [runbook](../operations/RUNBOOK.md).

A guardian needs two Stellar RPC servers and two Bitcoin servers run by different people. Guardians should not all use the same ones.

`infrastructure/up.sh` starts everything on one machine. A hosting definition for Railway is in `.railway/railway.ts`.

## Order of a deployment

1. Create the asset and its contract.
2. Deploy `bitcoin-client` with a signet checkpoint, then `guardian-registry` with the operator keys.
3. Deploy `issuer` and `bridge`. Their addresses are fixed into each other.
4. Make `issuer` the administrator of the asset and set the issuing account's key weight to 0.
5. Write the public addresses to `deployments/`.

A new version is a new deployment with a new token. Nothing is upgraded in place.

## Builds that can be repeated

The bytes that get deployed are part of the review. `ci/build-contracts.sh --check` builds the contracts again and compares them with the recorded hashes.

`ci/image.sh` builds the container image of the server, the website and the guardians. Two builds of the same commit from an empty cache gave the same image, byte for byte.

## When testnet resets

Stellar testnet is wiped from time to time. Contracts, balances and history go with it, and the bitcoin in the signet vault stays locked to the old keys. A reset needs a new deployment.
