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
  await deploy();
}
if (!existsSync(deploymentFile))
  throw new Error(`there is no ${deploymentFile}`);
const deployment = read<Deployment>(deploymentFile);
const { rpc, passphrase } = deployment.stellar;
const bridge = deployment.contracts.bridge;

write(
  `${state}/server.env`,
  [
    `STELLAR_RPC_URL=${rpc}`,
    `STELLAR_PASSPHRASE='${passphrase}'`,
    `BITCOIN_URL=${lab ? rpcUrl : "https://mempool.space/signet/api"}`,
    `BITCOIN_NETWORK=${lab ? "regtest" : "signet"}`,
    `BRIDGE_CONTRACT=${bridge}`,
    `RELAYER_SECRET=${read<{ stellar_secret: string }>(`${keys}/relayer.json`).stellar_secret}`,
    `FEE_WALLET_SECRET=${read<{ bitcoin_key: string }>(`${keys}/fee-wallet.json`).bitcoin_key}`,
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
  };
  write(
    `${state}/${group}/config.json`,
    `${JSON.stringify(config, null, 2)}\n`,
  );
}
if (lab) await fundFeeWallet(deployment.fee_wallet_public_key);
