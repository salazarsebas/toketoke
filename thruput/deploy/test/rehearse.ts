/**
 * bun test/rehearse.ts local|futurenet
 *
 * The whole way with throwaway keys: registries of guardians and the real escrow on Stellar's test network, client and
 * bridge on Thruput, a lock that the relay proves with what Stellar's validators signed, and a burn. Takes some minutes,
 * because the public archive gets ledgers in files of 64.
 *
 * Needs `thruput` in the PATH for a local node, and what `thruput build` made.
 */
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

import { Networks, Operation, StrKey } from "@stellar/stellar-sdk";
import { FUTURENET_RPC_URL } from "@thruputchain/client";
import { spawn, spawnSync, type Subprocess } from "bun";

import { REGISTRY_RULES } from "../../../tools/deploy/src/config.ts";
import { create, sha256, type Step } from "../../../tools/deploy/src/deploy.ts";
import { ed25519PublicKey, Keys } from "../../../tools/deploy/src/keys.ts";
import { Chain } from "../../../tools/deploy/src/stellar.ts";
import { build, load } from "../../../tools/deploy/src/wasm.ts";
import { TESTNET } from "../../builder/src/stellar.ts";
import { Bridge, ERC20 } from "../../relay/src/bindings/bridge.ts";
import { Relay } from "../../relay/src/relay.ts";
import {
  address,
  connect,
  GAS,
  hex,
  pay,
  reason,
  wallet,
} from "../../relay/src/thruput.ts";
import { deploy, loadEscrow, relayerKey } from "../src/deploy.ts";

const where = process.argv[2];
if (where !== "local" && where !== "futurenet") {
  console.error("usage: rehearse.ts local|futurenet");
  process.exit(2);
}
const repository = resolve(import.meta.dir, "../../..");
const folder = mkdtempSync(join(tmpdir(), "thruput-rehearsal-"));
// Keys of a public network are kept, or what they made there could never be used again.
if (where === "local") process.env.TOKETOKE_HOME = folder;
const XLM = 10_000_000n;

function check(ok: boolean, what: string) {
  if (!ok) throw new Error(`failed: ${what}`);
  console.log(`ok: ${what}`);
}

async function localNode(): Promise<{ node: Subprocess; rpc: string }> {
  const port = await new Promise<number>((done) => {
    const server = createServer().listen(0, "127.0.0.1", () => {
      const { port } = server.address() as { port: number };
      server.close(() => done(port));
    });
  });
  const options = {
    cwd: folder,
    env: { ...process.env, XDG_CONFIG_HOME: join(folder, "config") },
  };
  writeFileSync(
    join(folder, "thruput.toml"),
    '[profile.local]\nnetwork = "local"\n',
  );
  spawnSync(
    ["thruput", "keys", "generate", "node", "--non-interactive"],
    options,
  );
  const node = spawn(
    ["thruput", "node", "--port", String(port), "--key", "node"].concat(
      "--non-interactive",
    ),
    { ...options, stdout: "ignore", stderr: "ignore" },
  );
  const rpc = `http://127.0.0.1:${port}`;
  for (let i = 0; i < 120; i++) {
    if (await connect(rpc).catch(() => undefined)) return { node, rpc };
    await Bun.sleep(500);
  }
  node.kill();
  throw new Error("the node did not start");
}

const local = where === "local" ? await localNode() : undefined;
try {
  const rpc = local?.rpc ?? FUTURENET_RPC_URL;
  const client = await connect(rpc);
  const keys = new Keys("thruput-rehearsal");
  const chain = new Chain({
    rpcUrl: TESTNET.rpc,
    passphrase: Networks.TESTNET,
    friendbotUrl: "https://friendbot.stellar.org",
  });
  const [deployer, council, treasury, user] = [
    "deployer",
    "council",
    "treasury",
    "user",
  ].map((name) => keys.stellar(name)) as [Key, Key, Key, Key];
  for (const key of [deployer, council, treasury, user])
    await chain.fund(key.publicKey());

  const folderOfWasm = process.env.WASM_DIR ?? (await build(repository));
  const registry = load(folderOfWasm).guardian_registry;
  const send: Step = async (label, done, operations, signers, footprint) => {
    if (!(await done()))
      await chain.send(label, operations(), signers, footprint);
  };
  const made: string[] = [];
  for (const role of ["operator", "cosigner"] as const) {
    const salt = sha256(`rehearsal/${role}`);
    const id = chain.contractId(deployer.publicKey(), salt);
    const group = [1, 2, 3].map((i) =>
      ed25519PublicKey(keys.identity(`${role}-${i}`, role).attestation_key!),
    );
    await create(chain, send, deployer, `${role} registry`, registry, id, {
      salt,
      args: registry.constructorArgs({
        config: { council: council.publicKey(), ...REGISTRY_RULES },
        keys: group.sort((a, b) => Buffer.compare(a, b)),
        threshold: 2,
      }),
    });
    made.push(id);
  }

  const escrow = loadEscrow(join(folderOfWasm, "escrow.wasm"));
  const options = {
    chain,
    archive: TESTNET.archive,
    thruput: { client, rpc },
    keys,
    base: {
      operators: made[0]!,
      cosigners: made[1]!,
      council: council.publicKey(),
      treasury: treasury.publicKey(),
      watchers: [council.publicKey()],
    },
    escrow,
    artifacts: join(
      process.env.CARGO_TARGET_DIR ?? join(repository, "thruput/target"),
      "thruput",
    ),
    fresh: false,
  };
  const record = await deploy(options);
  const again = await deploy(options);
  check(
    JSON.stringify(again) === JSON.stringify(record),
    "a second run changes nothing",
  );
  if (process.env.RECORD)
    writeFileSync(process.env.RECORD, `${JSON.stringify(record, null, 2)}\n`);

  const bridge = address(record.bridge);
  const relayer = wallet(client, relayerKey(keys));
  const reader = wallet(client, keys.account("thruput-user"));
  const recipient = reader.account.address;
  const before = await balance();
  const sent = 5n * XLM;
  const locked = await chain.send(
    "lock",
    Operation.invokeContractFunction({
      contract: record.contracts.escrow,
      function: "lock",
      args: escrow.args("lock", {
        owner: user.publicKey(),
        salt: crypto.getRandomValues(Buffer.alloc(32)),
        units: sent,
        recipient: Buffer.from(recipient),
        max_fee: XLM,
      }),
    }),
    [user],
  );

  // Two that do not know of each other. Whoever comes second finds the work done.
  await reader.requestAirdrop();
  const [relay, other] = await Promise.all(
    [relayer, reader].map((wallet, i) =>
      Relay.open({
        client,
        wallet,
        bridge,
        stellar: { ...TESTNET },
        file: join(folder, `locks-${i}`),
        log: (line) => console.log(`relay ${i + 1}: ${line}`),
      }),
    ) as [Promise<Relay>, Promise<Relay>],
  );
  const started = Date.now();
  while ((await balance()) === before) {
    if (Date.now() - started > 15 * 60_000)
      throw new Error("the relay did not prove the lock");
    await Bun.sleep(10_000);
    await Promise.all([relay.round(), other.round()]);
  }
  const fee = BigInt(record.rules.fee_min_out);
  check(
    (await balance()) === before + sent - fee,
    `lock ${locked} is paid after ${Math.round((Date.now() - started) / 1000)} s`,
  );
  check(
    (await relay.pay(locked)) === undefined &&
      (await other.pay(locked)) === undefined &&
      (await balance()) === before + sent - fee,
    "and only once",
  );

  const burns = await Bridge.v0_1.burns.view({ client, address: bridge });
  // The website does the same: the price is in the deployment file, and the three calls come from `paying`.
  const { transactionHash } = await pay(
    reader,
    bridge,
    BigInt(record.deposits.bridge.burn),
    Bridge.v0_1.burn.invocation(bridge, GAS, {
      units: 2n * XLM,
      recipient: {
        kind: 0n,
        key: StrKey.decodeEd25519PublicKey(user.publicKey()) as never,
      },
    }),
  );
  check(
    (await balance()) === before + sent - fee - 2n * XLM,
    `burn ${burns.value} in ${hex(transactionHash)}`,
  );

  async function balance(): Promise<bigint> {
    const { value } = await ERC20.v0_1.getBalanceOf.view({
      client,
      address: bridge,
      args: { addr: recipient },
    });
    return value;
  }
} catch (error) {
  console.error(reason(error));
  process.exitCode = 1;
} finally {
  local?.node.kill();
  await local?.node.exited;
  rmSync(folder, { recursive: true, force: true });
}

type Key = ReturnType<Keys["stellar"]>;
