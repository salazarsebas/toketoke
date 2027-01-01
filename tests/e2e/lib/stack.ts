/** The database, the deployment, the server and the guardians of one test run. */
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

import { configDir, writePrivate } from "../../../tools/deploy/src/keys.ts";
import { build, load } from "../../../tools/deploy/src/wasm.ts";
import { DATA } from "./regtest.ts";
import { type Route, UNWATCHED } from "./routes.ts";
import { groupsHash } from "./vaults.ts";

export const REPOSITORY = resolve(import.meta.dir, "../../..");
const PG_PORT = Number(process.env.E2E_PG_PORT ?? 55433);
export const SERVER = `http://127.0.0.1:${process.env.E2E_SERVER_PORT ?? 8090}`;
const TARGET =
  process.env.CARGO_TARGET_DIR ?? join(homedir(), ".cache/toketoke/target-e2e");
/** E2E_BIN_DIR pins the programs under test while the tree is being worked on. */
export const binary = (name: string) =>
  join(process.env.E2E_BIN_DIR ?? join(TARGET, "debug"), name);

async function run(
  command: string[],
  env?: Record<string, string>,
): Promise<void> {
  const child = Bun.spawn(command, {
    cwd: REPOSITORY,
    env: { ...process.env, ...env },
    stdout: "inherit",
    stderr: "inherit",
  });
  if ((await child.exited) !== 0)
    throw new Error(`${command.join(" ")} failed`);
}

export async function postgres() {
  const dir = join(DATA, "postgres");
  if (!existsSync(dir))
    await run(["initdb", "-D", dir, "-U", "e2e", "--auth=trust"]);
  const ctl = (...args: string[]) => run(["pg_ctl", "-D", dir, "-w", ...args]);
  const start = () =>
    ctl(
      "-l",
      join(DATA, "postgres.log"),
      "-o",
      `-p ${PG_PORT} -k ${DATA} -h 127.0.0.1`,
      "start",
    );
  // An interrupted run may have left it running.
  await ctl("status").catch(start);
  const database = `run_${Date.now()}`;
  await run([
    "createdb",
    "-h",
    "127.0.0.1",
    "-p",
    String(PG_PORT),
    "-U",
    "e2e",
    database,
  ]);
  return {
    url: `postgres://e2e@127.0.0.1:${PG_PORT}/${database}`,
    start,
    stop: () => ctl("-m", "immediate", "stop"),
  };
}

/** A new regtest chain needs a new light client, hence --fresh. */
export async function deployLab(
  bitcoinUrl: string,
  fresh: boolean,
  /** The nodes of the other networks. */
  env: Record<string, string> = {},
) {
  const output = join(DATA, "lab.json");
  // E2E_WASM_DIR pins the contracts under test, like E2E_BIN_DIR the programs.
  const wasm = process.env.E2E_WASM_DIR;
  const options = [
    ...(fresh ? ["--fresh"] : []),
    ...(wasm ? ["--wasm-dir", wasm] : []),
  ];
  await run(
    ["bun", "tools/deploy/src/cli.ts", "lab", "--output", output, ...options],
    {
      BITCOIN_RPC_URL: bitcoinUrl,
      ...env,
    },
  );
  return JSON.parse(readFileSync(output, "utf8")) as Deployment;
}

/** The contracts that `deployLab` put on the network, for their interface. */
export const contracts = async () =>
  load(process.env.E2E_WASM_DIR ?? (await build(REPOSITORY)));

export interface Deployment {
  stellar: { passphrase: string; rpc: string };
  contracts: Record<
    "guardian_registry" | "bitcoin_client" | "issuer" | "bridge",
    string
  >;
  asset: { code: string; issuer: string; contract: string };
  fee_wallet_public_key: string;
  vaults: string[];
  /** The vaults on other networks, if their nodes were named. */
  routes?: (Route & { network: string; vault: string; coin: string })[];
}

export function server(
  deployment: Deployment,
  options: {
    bitcoinUrl: string;
    databaseUrl: string;
    rpc?: string;
    /** More or other settings. BIND moves a second server to another port. */
    env?: Record<string, string>;
    name?: string;
  },
) {
  const secret = (name: string): Record<string, string> =>
    JSON.parse(
      readFileSync(join(configDir("lab"), `${name}.json`), "utf8"),
    ) as Record<string, string>;
  // The accounts that paid for the vaults. On Starknet an account has to be made first.
  const accounts = Object.fromEntries(
    (deployment.routes ?? []).map(({ asset }) => [
      `${asset.toUpperCase()}_KEY`,
      secret(`${asset}-relayer`).key!,
    ]),
  );
  let child: ReturnType<typeof Bun.spawn> | undefined;
  const start = async () => {
    child = Bun.spawn([binary("toketoke-server")], {
      env: {
        ...process.env,
        BIND: new URL(SERVER).host,
        DATABASE_URL: options.databaseUrl,
        STELLAR_RPC_URL: options.rpc ?? deployment.stellar.rpc,
        STELLAR_PASSPHRASE: deployment.stellar.passphrase,
        BITCOIN_URL: options.bitcoinUrl,
        BITCOIN_NETWORK: "regtest",
        BRIDGE_CONTRACT: deployment.contracts.bridge,
        DEPLOYMENT_FILE: join(DATA, "lab.json"),
        RELAYER_SECRET: secret("relayer").stellar_secret,
        FEE_WALLET_SECRET: secret("fee-wallet").bitcoin_key,
        ...accounts,
        WRITES_PER_MINUTE: "100000",
        READS_PER_MINUTE: "100000",
        ...options.env,
      },
      stdout: Bun.file(join(DATA, `${options.name ?? "server"}.log`)),
      stderr: Bun.file(join(DATA, `${options.name ?? "server"}.err`)),
    });
    const up = () =>
      fetch(`${SERVER}/v1/status`).then(
        (r) => r.ok,
        () => false,
      );
    for (let i = 0; !(await up()); i++) {
      if (i > 150 || child.exitCode !== null)
        throw new Error(`no server, see ${DATA}/server.err`);
      await Bun.sleep(200);
    }
  };
  return {
    start,
    /** SIGKILL, as a crash would. */
    async kill() {
      child?.kill(9);
      await child?.exited;
    },
  };
}

/**
 * The guardians of all ten identities: one process for all, which asks a public
 * RPC server far less, or one per identity for a test that stops one of them.
 */
export function guardians(
  deployment: Deployment,
  options: {
    bitcoinUrl: string;
    secondRpc: string;
    genesis: string;
    server?: string;
    separate?: boolean;
    /** The node of each network that has a route. */
    nodes?: Record<string, { url: string }>;
  },
) {
  const dir = join(DATA, "guardians");
  mkdirSync(dir, { recursive: true });
  const names = [
    ...Array.from({ length: 7 }, (_, i) => `operator-${i + 1}`),
    ...Array.from({ length: 3 }, (_, i) => `cosigner-${i + 1}`),
  ];
  const running = new Map<string, ReturnType<typeof Bun.spawn>>();
  const start = (name: string, identities: readonly string[] = [name]) => {
    const config = join(dir, `${name}.config.json`);
    writePrivate(config, {
      server: options.server ?? SERVER,
      bridge: deployment.contracts.bridge,
      stellar_rpc: [deployment.stellar.rpc, options.secondRpc],
      passphrase: deployment.stellar.passphrase,
      bitcoin: [
        options.bitcoinUrl,
        options.bitcoinUrl.replace("127.0.0.1", "localhost"),
      ],
      bitcoin_genesis: options.genesis,
      vaults: deployment.vaults,
      state_dir: join(dir, name),
      interval_seconds: 2,
      // Two spellings of one node, because the two sources have to differ.
      ...(options.nodes && {
        routes: deployment.routes!.map((route) => {
          const { url } = options.nodes![route.kind]!;
          return {
            kind: route.kind,
            gateway: route.contracts.gateway,
            network: route.network,
            vault: route.vault,
            coin: route.coin,
            start: route.start,
            rpc: [url, url.replace("127.0.0.1", "localhost")],
            groups:
              route.asset === UNWATCHED
                ? "0".repeat(64)
                : groupsHash(route.asset),
          };
        }),
      }),
    });
    const child = Bun.spawn(
      [
        binary("toketoke-guardian"),
        "--config",
        config,
        ...identities.flatMap((i) => [
          "--identity",
          join(configDir("lab"), `${i}.json`),
        ]),
      ],
      {
        stdout: Bun.file(join(dir, `${name}.log`)),
        stderr: Bun.file(join(dir, `${name}.err`)),
      },
    );
    running.set(name, child);
  };
  const stop = async (name: string) => {
    const child = running.get(name);
    running.delete(name);
    child?.kill();
    await child?.exited;
  };
  return {
    names,
    start,
    stop,
    startAll: () =>
      options.separate ? names.forEach((n) => start(n)) : start("all", names),
    stopAll: () => Promise.all([...running.keys()].map(stop)),
  };
}
