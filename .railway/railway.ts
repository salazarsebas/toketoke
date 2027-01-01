// The hosted testnet release: the server with the website, the test operators
// and co-signers, the relay for Thruput, and PostgreSQL.
// infrastructure/railway.sh applies it.
//
// Memory is what Railway bills most, file cache included, so the limits below
// are the budget: 96 + 96 + 128 + 256 MB held all month is 5.63 USD at 10 USD per GB.
// docs/operations/RAILWAY_COST_ANALYSIS.md has the rest.
import { defineRailway, image, preserve, project, service, volume } from "railway/iac";

import deployment from "../deployments/testnet.json" with { type: "json" };

/** An entry of `routes` in the deployment, as far as the settings need it. */
interface Route {
  symbol: keyof typeof NODES;
  kind: string;
  network: string;
  vault: string;
  coin: string;
  start: number;
  contracts: { gateway: string };
}

/** XLM on Thruput, as far as the settings need it. */
interface Thruput {
  rpc: string;
  network: string;
  bridge: string;
  contracts: { escrow: string };
}

// For each network beside Bitcoin two servers, run by different people, that answer ten guardians at once without a
// key. The guardians compare them, and the server uses the first, which on Ethereum has to keep the logs of the vault
// since it was made. A vault is served as soon as the deployment names it.
const NODES = {
  ETH: ["https://rpc.sepolia.ethpandaops.io", "https://ethereum-sepolia-rpc.publicnode.com"],
  SOL: ["https://api.devnet.solana.com", "https://rpc.magicblock.app/devnet"],
  STRK: ["https://starknet-sepolia-rpc.publicnode.com", "https://starknet-sepolia.drpc.org"],
};
// The guardians of each vault, as we compared them: the hash that a guardian logs for the groups it finds there. After a
// change of keys it is another one, and until it is replaced here no guardian gives its sign of life for that vault.
const GROUPS = {
  ETH: "615fe9a8282c2e1ede97c7ecd8fc6b853fb9e67b74ed54a9463acab0332f68bc",
  SOL: "5ad418e92b26a06d0263665767343131533998c234e61986e645acbfd192cf3a",
  STRK: "2f6b749eda35c0442a8aed528d819f8c4f1bacb203666e335d9ec5d381553e92",
};
const { routes = [], thruput } = deployment as { routes?: Route[]; thruput?: Thruput };

const MB = 1024 * 1024;
const region = "us-east4-eqdc4a";
const source = { repo: "salazarsebas/toketoke", branch: "main" };
const build = {
  builder: "DOCKERFILE" as const,
  dockerfilePath: "infrastructure/Dockerfile",
  watchPatterns: ["apps/**", "crates/**", "packages/**", "infrastructure/**", "deployments/**", "Cargo.lock", "bun.lock"],
};
const relayBuild = {
  builder: "DOCKERFILE" as const,
  dockerfilePath: "infrastructure/relay.Dockerfile",
  watchPatterns: ["thruput/relay/**", "thruput/builder/**", "infrastructure/relay*", "deployments/**", "bun.lock"],
};
const limits = (mb: number) => ({ containers: { memoryBytes: mb * MB, cpu: 1 } });

export default defineRailway(() => {
  const databaseData = volume("postgres-data", { region, sizeMB: 1024 });
  const journals = volume("guardian-journals", { region, sizeMB: 512 });
  const locks = volume("relay-locks", { region, sizeMB: 512 });

  // An image of our choosing and not the database product of the platform,
  // which takes no memory limit from this file.
  const postgres = service("postgres", {
    source: image("postgres:17-alpine@sha256:84962f84a57fd2e6333de040999ad81cb6497e10bbf428579955fec06c5db325"),
    start: "docker-entrypoint.sh postgres -c shared_buffers=48MB -c max_connections=20 -c max_wal_size=256MB",
    replicas: { [region]: 1 },
    // No domain and no TCP proxy: reachable on the private network only.
    volumeMounts: {
      "/var/lib/postgresql/data": { ...databaseData, backupSchedules: ["DAILY", "WEEKLY"] },
    },
    env: {
      POSTGRES_PASSWORD: { generator: "${{secret(48, \"abcdefghijklmnopqrstuvwxyz0123456789\")}}", isSealed: true },
      POSTGRES_DB: "toketoke",
      // The volume has a lost+found folder, and initdb wants an empty one.
      PGDATA: "/var/lib/postgresql/data/pgdata",
    },
    deploy: { limitOverride: limits(256), restartPolicyType: "ALWAYS", drainingSeconds: 30 },
  });

  const server = service("server", {
    source: { type: "github", ...source },
    build,
    replicas: { [region]: 1 },
    // Passes when the database answers and the schema is current.
    healthcheck: "/readyz",
    healthcheckTimeout: 120,
    env: {
      DATABASE_URL: "postgres://postgres:${{postgres.POSTGRES_PASSWORD}}@${{postgres.RAILWAY_PRIVATE_DOMAIN}}:5432/toketoke",
      DATABASE_CONNECTIONS: "4",
      // Also IPv6, which is what the private network speaks.
      BIND: "[::]:8080",
      PORT: "8080",
      TRUST_PROXY: "true",
      BRIDGE_CONTRACT: deployment.contracts.bridge,
      // Names the guardians. The image holds the files of deployments/.
      DEPLOYMENT_FILE: "/srv/deployments/testnet.json",
      STELLAR_RPC_URL: deployment.stellar.rpc,
      // Built into the sitemap of the website.
      SITE_URL: "https://${{RAILWAY_PUBLIC_DOMAIN}}",
      // Set once by infrastructure/railway.sh. They pay fees and can move nothing else.
      RELAYER_SECRET: preserve(),
      FEE_WALLET_SECRET: preserve(),
      ...Object.fromEntries(
        routes.flatMap(({ symbol }) => [
          [`${symbol}_RPC_URL`, NODES[symbol][0]],
          [`${symbol}_KEY`, preserve()],
        ]),
      ),
      // The website reads balances on Thruput itself, so the browser has to be allowed to.
      ...(thruput ? { THRUPUT_RPC_URL: thruput.rpc, CONNECT_SOURCES: new URL(thruput.rpc).origin } : {}),
    },
    deploy: { limitOverride: limits(96), restartPolicyType: "ALWAYS", drainingSeconds: 40 },
  });

  const guardians = service("guardians", {
    source: { type: "github", ...source },
    build,
    start: "/usr/local/bin/guardians",
    replicas: { [region]: 1 },
    // What each key has signed. It must survive a restart.
    volumeMounts: { "/state": { ...journals, backupSchedules: ["DAILY"] } },
    env: {
      // The volume belongs to root. The start script takes it over and drops to
      // an unprivileged user before the program starts.
      RAILWAY_RUN_UID: "0",
      GUARDIAN_CONFIG: JSON.stringify({
        server: "http://${{server.RAILWAY_PRIVATE_DOMAIN}}:8080",
        bridge: deployment.contracts.bridge,
        // Our own deployment, so the value of its file will do.
        vaults: deployment.vaults,
        // Run by different people.
        stellar_rpc: [deployment.stellar.rpc, "https://soroban-rpc.testnet.stellar.gateway.fm"],
        passphrase: deployment.stellar.passphrase,
        bitcoin: ["https://mempool.space/signet/api", "https://blockstream.info/signet/api"],
        state_dir: "/state",
        routes: routes.map(({ symbol, kind, network, vault, coin, start, contracts }) => ({
          kind,
          gateway: contracts.gateway,
          network,
          vault,
          coin,
          start,
          rpc: NODES[symbol],
          groups: GROUPS[symbol],
        })),
        // Futurenet has one public server, so that one is believed.
        ...(thruput
          ? {
              thruput: {
                escrow: thruput.contracts.escrow,
                network: thruput.network,
                bridge: thruput.bridge,
                rpc: [thruput.rpc],
              },
            }
          : {}),
      }),
      ...Object.fromEntries(Array.from({ length: 10 }, (_, i) => [`GUARDIAN_IDENTITY_${i + 1}`, preserve()])),
    },
    deploy: { limitOverride: limits(96), restartPolicyType: "ALWAYS" },
  });

  // Proves locks of XLM on Thruput. It holds no right over anything, and anybody can run another one.
  const relay = service("relay", {
    source: { type: "github", ...source },
    build: relayBuild,
    replicas: { [region]: 1 },
    // Locks that wait for their proof. Stellar's RPC forgets them after a week.
    volumeMounts: { "/state": locks },
    env: {
      // As for the guardians: the start script takes the volume over and drops to an unprivileged user.
      RAILWAY_RUN_UID: "0",
      // A file for each bridge, because the relay refuses one that is about another.
      WAITING: `/state/locks-${thruput?.bridge.slice(0, 8)}.json`,
      // Pays for the calls, with the coin of Futurenet.
      RELAY_KEY: preserve(),
    },
    // It uses 22 MB, and 62 MB while it proves a large ledger.
    deploy: { limitOverride: limits(128), restartPolicyType: "ALWAYS" },
  });

  return project("toketoke", {
    resources: [databaseData, journals, postgres, server, guardians, ...(thruput ? [locks, relay] : [])],
  });
});
