/**
 * The client and the bridge on Thruput and the escrow on Stellar. Each of them names the others, so their addresses are
 * computed first: both networks derive them from the creator and a number. As in `tools/deploy`, every step looks at the
 * chain first, and a run that was interrupted continues.
 */
import { randomBytes } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

import {
  Asset,
  contract,
  hash,
  scValToNative,
  StrKey,
  type xdr,
} from "@stellar/stellar-sdk";
import {
  gasAmount,
  type Invocation,
  parseUnits,
  toBase58,
} from "@thruputchain/client";
import {
  prepareContractDeployment,
  rv32Contract,
} from "@thruputchain/client/wallet";

import {
  create,
  expect,
  extend,
  sha256,
  type Step,
  stored,
} from "../../../tools/deploy/src/deploy.ts";
import { type Keys, writePrivate } from "../../../tools/deploy/src/keys.ts";
import type { Chain } from "../../../tools/deploy/src/stellar.ts";
import type { Wasm } from "../../../tools/deploy/src/wasm.ts";
import {
  closedAt,
  type Network,
  readQuorum,
} from "../../builder/src/stellar.ts";
import { Bridge } from "../../relay/src/bindings/bridge.ts";
import { Stellar } from "../../relay/src/bindings/client.ts";
import {
  type Client,
  GAS,
  hex,
  settings,
  type Wallet,
  wallet as openWallet,
} from "../../relay/src/thruput.ts";
import { assetId } from "./asset.ts";
import {
  DEPOSITS,
  misfits,
  QUORUM,
  reset,
  RULES,
  SMALLEST,
  type Start,
  VALIDATORS,
} from "./rules.ts";

/**
 * Coins for each contract. Who stores something pays for it, so this is for its settings and for balances that transfers
 * open. Anybody can send more later.
 */
const DEPOSIT = parseUnits("2", 7);
/** What the account has to have before it deploys. The faucet gives 10. */
const NEEDED = 3n * DEPOSIT;

export interface Options {
  chain: Chain;
  /** Stellar's public archive, to compare the validators with. */
  archive: string;
  thruput: { client: Client; rpc: string };
  keys: Keys;
  /** What the deployment of the other routes made, or a rehearsal. */
  base: {
    operators: string;
    cosigners: string;
    council: string;
    treasury: string;
    watchers: string[];
  };
  escrow: Wasm;
  /** Folder with what `thruput build` made. */
  artifacts: string;
  fresh: boolean;
}

interface State {
  nonce: string;
  transactions: Record<string, string>;
  /** Where the relay, the guardians and the server start to read. */
  start?: Start;
}

export function loadEscrow(path: string): Wasm {
  const code = readFileSync(path);
  const spec = contract.Spec.fromWasm(code);
  return {
    code,
    hash: Buffer.from(hash(code)),
    constructorArgs: (args) => spec.funcArgsToScVals("__constructor", args),
    args: (fn, args) => spec.funcArgsToScVals(fn, args),
  };
}

/** Relay and deployment use one account. It can do nothing with the contracts that others cannot. */
export const relayerKey = (keys: Keys): string =>
  keys.account("thruput-relayer");

export async function deploy(o: Options) {
  const { chain, keys, base } = o;
  const { client } = o.thruput;
  const path = keys.path("thruput-state");
  const state: State =
    !o.fresh && existsSync(path)
      ? (JSON.parse(readFileSync(path, "utf8")) as State)
      : { nonce: randomBytes(8).toString("hex"), transactions: {} };
  const save = () => writePrivate(path, state);
  save();
  const salt = (name: string) => sha256(`toketoke/${state.nonce}/${name}`);

  // The client can never learn of other validators, so a mistake here would be found out too late.
  const { sequence, closeTime } = await chain.server.getLatestLedger();
  const stellar: Network = {
    passphrase: chain.network.passphrase,
    rpc: chain.network.rpcUrl,
    archive: o.archive,
  };
  const quorum = await readQuorum(stellar, sequence);
  expect("the validators of Stellar", quorum, {
    threshold: QUORUM,
    validators: [...VALIDATORS].sort(),
  });

  const wallet = openWallet(client, relayerKey(keys));
  const account = wallet.account.address;
  const { blockHeight } = await client.getChainTip();
  const network = Buffer.from(client.network.networkHash);
  if (state.start) {
    const broken = reset(state.start, {
      stellar: sequence,
      closed: await closedAt(stellar, state.start.stellar, sequence),
      thruput: blockHeight,
      network: hex(network),
    });
    if (broken)
      throw new Error(`${broken}. Use --fresh to make everything again`);
  } else {
    state.start = {
      stellar: sequence,
      since: closeTime,
      thruput: String(blockHeight),
      network: hex(network),
    };
    save();
  }

  // Addresses first.
  const artifact = (name: string) =>
    prepareContractDeployment({
      deployer: account,
      contract: rv32Contract(
        readFileSync(join(o.artifacts, `toketoke_thruput_${name}.rv32a`)),
      ),
      deploymentNonce: salt(`thruput-${name}`),
    });
  const made = { client: artifact("client"), bridge: artifact("bridge") };
  const deployer = keys.stellar("deployer");
  const escrow = chain.contractId(deployer.publicKey(), salt("escrow"));
  const token = Asset.native().contractId(chain.network.passphrase);
  const asset = assetId(network, made.bridge.address);
  const id = (contractId: string) =>
    Buffer.from(StrKey.decodeContract(contractId));
  const unpayable = [token, base.operators, base.cosigners]
    .map(id)
    .sort((a, b) => Buffer.compare(a, b));

  const trust = {
    network: Buffer.from(hash(Buffer.from(chain.network.passphrase))),
    quorum: BigInt(QUORUM),
    validators: VALIDATORS.map((key) =>
      Buffer.from(StrKey.decodeEd25519PublicKey(key)),
    ).sort((a, b) => Buffer.compare(a, b)),
    since: BigInt(state.start.since),
    ...DEPOSITS.client,
  };
  const rules = {
    client: made.client.address,
    escrow: id(escrow),
    unpayable,
    minimum: RULES.minimum,
    maximum: RULES.maximum,
    burst: RULES.burst,
    per_day: RULES.per_day,
    ceiling: RULES.ceiling,
    smallest: SMALLEST,
    deposits: DEPOSITS.bridge,
  };
  const config = {
    network,
    thruput: Buffer.from(made.bridge.address),
    asset,
    token,
    operators: base.operators,
    cosigners: base.cosigners,
    treasury: base.treasury,
    council: base.council,
    watchers: base.watchers,
    minimum: RULES.minimum,
    maximum: RULES.maximum,
    ceiling: RULES.ceiling,
    burst: RULES.burst,
    per_day: RULES.per_day,
    fee_ppm: RULES.fee_ppm,
    fee_ceiling: RULES.fee_ceiling,
    fee_delay: RULES.fee_delay,
    stop_length: RULES.stop_length,
    stop_pause: RULES.stop_pause,
  };
  const fit = (bridge: typeof rules, other: typeof config) => {
    const wrong = misfits({
      bridge: {
        ...bridge,
        address: hex(made.bridge.address),
        client: hex(bridge.client),
        escrow: hex(bridge.escrow),
        unpayable: bridge.unpayable.map(hex),
      },
      escrow: {
        ...other,
        address: id(escrow).toString("hex"),
        thruput: hex(other.thruput),
        network: hex(other.network),
        asset: hex(other.asset),
        token: id(other.token).toString("hex"),
        operators: id(other.operators).toString("hex"),
        cosigners: id(other.cosigners).toString("hex"),
      },
      network: hex(network),
      client: hex(made.client.address),
      asset: hex(asset),
    });
    if (wrong.length > 0) throw new Error(wrong.join("; "));
  };
  // Before anything is made, and again below with what the chains say.
  fit(rules, config);

  const isMade = async (name: "client" | "bridge") =>
    (await client.getContractDeployment({ address: made[name].address }))
      .deployment !== null;
  if (!(await isMade("client")) || !(await isMade("bridge")))
    await fund(wallet);

  const place = async (name: "client" | "bridge", initializer: Invocation) => {
    if (await isMade(name)) return;
    // Settings in the same transaction, or a stranger could be faster with others.
    const { transactionHash } = await wallet.deployContractAndWait(made[name], {
      gasLimit: gasAmount(3n * GAS),
      amount: DEPOSIT,
      initializer,
    });
    state.transactions[`create ${name} on Thruput`] = hex(transactionHash);
    save();
    console.log(`${name} on Thruput: ${toBase58(made[name].address)}`);
  };
  await place(
    "client",
    Stellar.v0_1.setUp.invocation(made.client.address, GAS, {
      settings: trust as never,
    }),
  );
  await place(
    "bridge",
    Bridge.v0_1.setUp.invocation(made.bridge.address, GAS, {
      settings: rules as never,
    }),
  );

  const step: Step = async (label, done, operations, signers, footprint) => {
    if (await done()) return;
    state.transactions[label] = await chain.send(
      label,
      operations(),
      signers,
      footprint,
    );
    save();
  };
  const args = o.escrow.constructorArgs({
    config,
    fees: { min_in: RULES.fee_min_in, min_out: RULES.fee_min_out },
  });
  await create(chain, step, deployer, "escrow", o.escrow, escrow, {
    salt: salt("escrow"),
    args,
  });
  await extend(
    chain,
    step,
    deployer,
    "escrow",
    escrow,
    o.escrow.hash,
    state.transactions,
  );

  // Read everything back.
  await stored(chain, escrow, "escrow", "Config", args[0]!);
  const found = await settings(client, made.bridge.address);
  const plain = (value: unknown): unknown =>
    value instanceof Uint8Array
      ? hex(value)
      : Array.isArray(value)
        ? value.map(plain)
        : value;
  const same = (what: string, read: object, intended: object) => {
    for (const [name, value] of Object.entries(intended))
      expect(
        `${what} ${name}`,
        plain((read as Record<string, unknown>)[name]),
        plain(value),
      );
  };
  same("the bridge's", found.rules, rules);
  same("the client's", found.trust, trust);
  fit(
    found.rules as unknown as typeof rules,
    fromChain(await chain.stored(escrow, "Config")) as typeof config,
  );
  for (const { address, contractHash } of Object.values(made)) {
    const { deployment } = await client.getContractDeployment({ address });
    expect(
      `the code at ${toBase58(address)}`,
      deployment && hex(deployment.hash),
      hex(contractHash),
    );
  }
  console.log("everything on both chains is as intended");

  const { protocolVersion } = await chain.server.getLatestLedger();
  return {
    rpc: o.thruput.rpc,
    network: hex(network),
    client: hex(made.client.address),
    client_address: toBase58(made.client.address),
    bridge: hex(made.bridge.address),
    bridge_address: toBase58(made.bridge.address),
    code: {
      client: hex(made.client.contractHash),
      bridge: hex(made.bridge.contractHash),
      escrow: o.escrow.hash.toString("hex"),
    },
    contracts: {
      escrow,
      token,
      operators: base.operators,
      cosigners: base.cosigners,
    },
    asset: hex(asset),
    relayer: toBase58(account),
    start: state.start,
    /** What the client was made with. It can never learn of others. */
    stellar: {
      protocol: Number(protocolVersion),
      quorum: QUORUM,
      validators: VALIDATORS,
    },
    rules: texts({ ...RULES, smallest: SMALLEST }),
    /** What a new entry costs who creates it, in the smallest unit of Thruput's coin. `bridge.burn` is for a user's burn. */
    deposits: {
      client: texts(DEPOSITS.client),
      bridge: texts(DEPOSITS.bridge),
    },
    transactions: state.transactions,
  };
}

/** JSON has no large numbers. */
const texts = <K extends string>(amounts: Record<K, bigint>) =>
  Object.fromEntries(
    Object.entries(amounts).map(([name, value]) => [name, String(value)]),
  ) as Record<K, string>;

/** Asks the faucet if the account cannot pay for both contracts. */
async function fund(wallet: Wallet) {
  const name = toBase58(wallet.account.address);
  if ((await wallet.getBalance()).rawBalance < NEEDED) {
    console.log(`asking the faucet of Thruput for ${name}`);
    await wallet.requestAirdrop();
  }
  const { rawBalance } = await wallet.getBalance();
  if (rawBalance < NEEDED)
    throw new Error(`${name} has ${rawBalance} on Thruput and needs ${NEEDED}`);
}

export type ThruputRecord = Awaited<ReturnType<typeof deploy>>;

const fromChain = (value: xdr.ScVal): unknown => scValToNative(value);
