import { readFileSync } from "node:fs";

import sitemap from "@astrojs/sitemap";
import { defineConfig } from "astro/config";

import { pin } from "./src/lib/thruput/pin.ts";

// The mock build points at the stand-in server and never goes to `dist`.
const mock = process.env.MOCK_BUILD === "1";

// Public addresses of the deployment: the content of DEPLOYMENT_JSON, else the file in
// DEPLOYMENT, else the testnet one. Everything the pages sign or vouch for is pinned here at
// build time and never taken from the API.
const read = (path) => JSON.parse(readFileSync(new URL(path, import.meta.url), "utf8"));
const keys = mock ? read("../../packages/sdk/test/keys.json") : null;
// What the stand-in server reports, so that the mock site pins it.
const standIn = () => ({
  contracts: {
    bridge: keys.bridge,
    bitcoin_client: keys.attackerContract,
    guardian_registry: keys.attackerContract,
    issuer: keys.attackerContract,
  },
  asset: { code: "tkBTC", issuer: keys.attacker, contract: keys.attackerContract },
  // Invented, in the shape of `routes` in a deployment file.
  routes: read("./mock/routes.json"),
  thruput: read("./mock/thruput.json"),
});
const deployment = mock
  ? standIn()
  : process.env.DEPLOYMENT_JSON
    ? JSON.parse(process.env.DEPLOYMENT_JSON)
    : read(process.env.DEPLOYMENT ?? "../../deployments/testnet.json");

// Signet, or the regtest chain of a local lab, as the deployment file says.
const bitcoinNetwork =
  (mock ? process.env.PUBLIC_BITCOIN_NETWORK : deployment.bitcoin?.network) || "signet";
if (!["signet", "regtest"].includes(bitcoinNetwork)) throw new Error(`unknown Bitcoin network: ${bitcoinNetwork}`);

const rules = deployment.rules?.bridge ?? {};
const vault = deployment.vault ?? {};
// The networks beside Bitcoin. A deployment without them shows Bitcoin alone.
const routes = deployment.routes ?? [];

const settings = {
  routes,
  // XLM on Thruput. Without it there is no page and no menu entry.
  thruput: pin(deployment.thruput),
  bitcoinNetwork,
  bridge: deployment.contracts?.bridge ?? "",
  rpc: mock ? "/rpc" : (process.env.PUBLIC_RPC ?? deployment.stellar?.rpc ?? "https://soroban-testnet.stellar.org"),
  horizon: mock ? "/horizon" : (process.env.PUBLIC_HORIZON ?? "https://horizon-testnet.stellar.org"),
  recoveryKeys: vault.recovery ?? [],
  contracts: { ...deployment.contracts, token: deployment.asset?.contract },
  asset: deployment.asset ?? null,
  vault: {
    refundAfter: rules.refund_after ?? 4320,
    recoverAfter: rules.recover_after ?? 26280,
    fresh: rules.fresh ?? 1008,
    quorum: vault.quorum ?? 5,
    operators: vault.operators?.length ?? 7,
    cosign: vault.cosign ?? 2,
    cosigners: vault.cosigners?.length ?? 3,
    recover: vault.recover ?? 2,
  },
};

export default defineConfig({
  site: process.env.SITE_URL ?? "http://localhost:8080",
  outDir: mock ? "./dist-mock" : "./dist",
  redirects: { "/overview": "/" },
  integrations: [sitemap({ filter: (page) => !/\/(overview|404)\/$/.test(page) })],
  // A content security policy without 'unsafe-inline': nothing may be inlined.
  build: { inlineStylesheets: "never" },
  devToolbar: { enabled: false },
  vite: {
    define: { __SETTINGS__: JSON.stringify(settings) },
    build: { assetsInlineLimit: 0 },
  },
});
