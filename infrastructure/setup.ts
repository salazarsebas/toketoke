// Run by up.sh inside a container, so that the machine needs nothing but Docker.
// Makes what compose.yml reads: keys and contracts for the lab, and the settings
// of the server and the guardians in both modes. Nothing secret is printed.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";

const MATURE_HEIGHT = 101;
const FEE_WALLET_BTC = 1;
const DEPLOY_ATTEMPTS = 3;
const REGTEST_GENESIS =
  "0f9188f13cb7b2c71f2a335e3a4fc328bf5beb436012afca590b1a11466e2206";

/** Two Stellar testnet servers run by different people. */
const TESTNET_RPC = [
  "https://soroban-testnet.stellar.org",
  "https://soroban-rpc.testnet.stellar.gateway.fm",
];

/** The nodes of the lab for the vaults on other networks, by symbol. */
const LAB_NODES = {
  ETH: "http://ethereum:8545",
  SOL: "http://solana:8899",
  STRK: "http://starknet:5050",
};

const mode = process.env.MODE!;
const lab = mode === "lab";
const state = "/state";
const keys = `/keys-home/${mode}`;
const rpcUrl = `http://lab:${process.env.RPC_PASSWORD}@bitcoind:18443`;
const deploymentFile = lab
  ? `${state}/deployment.json`
  : "/repo/deployments/testnet.json";

interface Deployment {
  stellar: { rpc: string; passphrase: string };
  contracts: { bridge: string };
  vaults: string[];
  fee_wallet_public_key: string;
  routes?: Route[];
}
/** An entry of `routes`, as far as the settings need it. */
interface Route {
  asset: string;
  symbol: string;
  kind: string;
  network: string;
  vault: string;
  coin: string;
  start: number;
  contracts: { gateway: string };
}
const read = <T>(path: string) => JSON.parse(readFileSync(path, "utf8")) as T;
const write = (path: string, text: string) =>
  writeFileSync(path, text, { mode: 0o600 });

async function bitcoin<T>(
  method: string,
  params: unknown[] = [],
  wallet = "",
): Promise<T> {
  const response = await fetch(
    `http://bitcoind:18443${wallet && `/wallet/${wallet}`}`,
    {
      method: "POST",
      headers: {
        authorization: `Basic ${btoa(`lab:${process.env.RPC_PASSWORD}`)}`,
      },
      body: JSON.stringify({ id: 1, method, params }),
    },
  );
  const body = (await response.json()) as {
    result: T;
    error: { message: string } | null;
  };
  if (body.error) throw new Error(`${method}: ${body.error.message}`);
  return body.result;
}

async function prepareChain() {
  for (let tries = 0; ; tries++) {
    try {
      await bitcoin("getblockcount");
      break;
    } catch (error) {
      if (tries > 60) throw error;
      await Bun.sleep(1000);
    }
  }
  const wallets = await bitcoin<string[]>("listwallets");
  if (!wallets.includes("miner")) {
    await bitcoin("createwallet", ["miner"]).catch(() =>
      bitcoin("loadwallet", ["miner"]),
    );
  }
  const height = await bitcoin<number>("getblockcount");
  if (height < MATURE_HEIGHT) {
    const address = await bitcoin<string>("getnewaddress", [], "miner");
    await bitcoin("generatetoaddress", [MATURE_HEIGHT - height, address]);
  }
}

async function node(url: string, method: string, params: unknown = []) {
  const response = await fetch(url, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
  });
  const body = (await response.json()) as {
    result: unknown;
    error?: { message: string };
  };
  if (body.error) throw new Error(`${method}: ${body.error.message}`);
  return body.result;
}

async function prepareNodes() {
  const probes = {
    ETH: "eth_blockNumber",
    SOL: "getSlot",
    STRK: "starknet_blockNumber",
  };
  for (const [symbol, url] of Object.entries(LAB_NODES)) {
    for (let tries = 0; ; tries++) {
      try {
        await node(url, probes[symbol as keyof typeof probes]);
        break;
      } catch (error) {
        if (tries > 60) throw error;
        await Bun.sleep(1000);
      }
    }
    process.env[`${symbol}_RPC_URL`] = url;
  }
  await loadProgram(LAB_NODES.SOL);
}

/** Our Solana program at its own address, which no key of ours could deploy it to. */
async function loadProgram(url: string) {
  const id = readFileSync("/repo/vaults/solana/program-id.txt", "utf8").trim();
  const account = (await node(url, "getAccountInfo", [
    id,
    { encoding: "base64", dataSlice: { offset: 0, length: 0 } },
  ])) as { value: unknown };
  if (account.value) return;
  await node(url, "surfnet_setAccount", [
    id,
    {
      lamports: 10_000_000_000,
      data: readFileSync("/repo/vaults/solana/vault.so").toString("hex"),
      owner: "BPFLoader2111111111111111111111111111111111",
      executable: true,
    },
  ]);
}

/**
 * The deployment keeps a note of what is done, so it can simply run again when
 * the public testnet turns a transaction away.
 */
async function deploy() {
  for (let attempt = 1; attempt <= DEPLOY_ATTEMPTS; attempt++) {
    const child = Bun.spawn(
      [
        "bun",
        `${import.meta.dir}/src/cli.ts`,
        "lab",
        "--wasm-dir",
        `${state}/wasm`,
        "--output",
        deploymentFile,
      ],
      {
        env: { ...process.env, BITCOIN_RPC_URL: rpcUrl },
        stdout: "inherit",
        stderr: "inherit",
      },
    );
    if ((await child.exited) === 0) return;
    await Bun.sleep(10_000);
  }
  throw new Error("the deployment failed, run up.sh again");
}

async function fundFeeWallet(publicKey: string) {
  const { descriptor } = await bitcoin<{ descriptor: string }>(
    "getdescriptorinfo",
    [`wpkh(${publicKey})`],
  );
  const [address] = await bitcoin<string[]>("deriveaddresses", [descriptor]);
  const scan = await bitcoin<{ total_amount: number }>("scantxoutset", [
    "start",
    [`addr(${address})`],
  ]);
  if (scan.total_amount === 0) {
    await bitcoin("sendtoaddress", [address, FEE_WALLET_BTC], "miner");
    // The server should find the coins when it starts.
    const own = await bitcoin<string>("getnewaddress", [], "miner");
    await bitcoin("generatetoaddress", [1, own]);
  }
}

if (lab) {
  await prepareChain();
  await prepareNodes();
  await deploy();
}
if (!existsSync(deploymentFile))
  throw new Error(`there is no ${deploymentFile}`);
const deployment = read<Deployment>(deploymentFile);
const { rpc, passphrase } = deployment.stellar;
const bridge = deployment.contracts.bridge;

// The vaults on other networks whose node this machine knows.
const routes = (deployment.routes ?? []).filter(
  (route) => process.env[`${route.symbol}_RPC_URL`],
);
const routeSettings = routes.flatMap(({ asset, symbol }) => [
  `${symbol}_RPC_URL=${process.env[`${symbol}_RPC_URL`]}`,
  `${symbol}_KEY=${read<{ key: string }>(`${keys}/${asset}-relayer.json`).key}`,
]);
const guardianRoutes = routes.map((route) => {
  const url = process.env[`${route.symbol}_RPC_URL`]!;
  // A second name of the one node in the lab.
  const second = lab
    ? url.replace(/:(\d+)$/, "2:$1")
    : process.env[`${route.symbol}_RPC_URL_2`];
  if (!second)
    throw new Error(
      `the guardians read two nodes: set ${route.symbol}_RPC_URL_2`,
    );
  return {
    kind: route.kind,
    gateway: route.contracts.gateway,
    network: route.network,
    vault: route.vault,
    coin: route.coin,
    start: route.start,
    rpc: [url, second],
  };
});

write(
  `${state}/server.env`,
  [
    `STELLAR_RPC_URL=${rpc}`,
    `STELLAR_PASSPHRASE='${passphrase}'`,
    `BITCOIN_URL=${lab ? rpcUrl : "https://mempool.space/signet/api,https://blockstream.info/signet/api"}`,
    `BITCOIN_NETWORK=${lab ? "regtest" : "signet"}`,
    `BRIDGE_CONTRACT=${bridge}`,
    `RELAYER_SECRET=${read<{ stellar_secret: string }>(`${keys}/relayer.json`).stellar_secret}`,
    `FEE_WALLET_SECRET=${read<{ bitcoin_key: string }>(`${keys}/fee-wallet.json`).bitcoin_key}`,
    ...routeSettings,
    "",
  ].join("\n"),
);
for (const group of ["operators", "cosigners"]) {
  mkdirSync(`${state}/${group}`, { recursive: true });
  const config = {
    server: "http://server:8080",
    bridge,
    // Our own deployment, so the value of its file will do. Whoever runs a
    // guardian for somebody else's compares it first, as its README says.
    vaults: deployment.vaults,
    stellar_rpc: TESTNET_RPC,
    passphrase,
    bitcoin: lab
      ? [rpcUrl, rpcUrl.replace("@bitcoind:", "@bitcoind2:")]
      : [
          "https://mempool.space/signet/api",
          "https://blockstream.info/signet/api",
        ],
    ...(lab && { bitcoin_genesis: REGTEST_GENESIS }),
    state_dir: "/state/journals",
    ...(guardianRoutes.length && { routes: guardianRoutes }),
  };
  write(
    `${state}/${group}/config.json`,
    `${JSON.stringify(config, null, 2)}\n`,
  );
}
if (lab) await fundFeeWallet(deployment.fee_wallet_public_key);
