# The website

Static pages built with Astro and a little TypeScript, no framework in the browser. The server of the bridge serves them, and they talk to its API, to a Stellar RPC and to the Varial wallet, which was called Freighter until October 2026.

![The transfer page](../../docs/images/address.webp)

## Run it

You need [bun](https://bun.sh). From the root of the repository:

```sh
bun install
bun run --cwd apps/web mock      # http://localhost:8788, invented data, no money moves
```

With real test chains it runs as part of the whole system: see the [runbook](../../docs/operations/RUNBOOK.md).

## Build it

```sh
bun run --cwd apps/web build     # writes apps/web/dist
```

| Variable | Default | What it does |
|---|---|---|
| `DEPLOYMENT_JSON` | none | The content of a deployment file |
| `DEPLOYMENT` | `../../deployments/testnet.json` | The path of a deployment file, when `DEPLOYMENT_JSON` is empty |
| `SITE_URL` | `http://localhost:8080` | The public address, for the sitemap and for previews of links |
| `PUBLIC_RPC` | the one in the deployment file | The Stellar RPC that the browser asks |
| `PUBLIC_HORIZON` | `https://horizon-testnet.stellar.org` | The Horizon server that the browser asks |

The contracts, the tokens, the recovery keys and the networks beside Bitcoin (`routes` of the deployment file) are fixed when the site is built. Without `routes` the site shows Bitcoin alone. A page never takes them from the API. A missing deployment file stops the build.

## What the browser checks itself

A page has to stay honest when the server behind it is not:

- It computes the deposit address again from the keys in the bridge contract and shows it only if both agree.
- It builds the one contract call that the wallet signs, shows it first, checks what the wallet returns and sends it to Stellar itself.
- It keeps what is needed to take a deposit back in the browser and as a file, before anything is paid.
- It explains states and errors in its own words and does not show sentences or links that the server sends.

The state of a transfer does come from the API. The page says so and links both transactions, so that anybody can look for themselves.

## Look

`styles/tokens.css` has the colours and type, `styles/toketoke.css` the base parts, with their class names listed at its top. The marks of the assets are in `src/lib/marks.ts`, the networks the site knows in `src/lib/networks.ts`.

## Tests

```sh
bun run --cwd apps/web test            # units
ci/browser.sh                          # every flow in a real browser, accessibility, page weight
```

`e2e/live.ts` walks through both directions on a running lab with real programs behind it. In all of these a stand-in answers for the wallet. `WALLET=dir bun e2e/live.ts` uses the wallet itself, from a folder with the unpacked extension. Run it when a new version of the wallet comes out.
