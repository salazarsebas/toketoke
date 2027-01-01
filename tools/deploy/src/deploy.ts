/**
 * Every step looks at the chain first and does only what is missing, so a
 * deployment that was interrupted continues where it stopped.
 */
import { randomBytes } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";

import {
  Address,
  Asset,
  hash,
  Keypair,
  Operation,
  scValToNative,
  StrKey,
  xdr,
} from "@stellar/stellar-sdk";

import {
  type BitcoinSource,
  type Checkpoint,
  checkpointHeight,
  readCheckpoint,
} from "./bitcoin.ts";
import {
  ASSET_CODE,
  BRIDGE_RULES,
  type Environment,
  GROUPS,
  ISSUER_RULES,
  REGISTRY_RULES,
} from "./config.ts";
import {
  bitcoinPublicKey,
  ed25519PublicKey,
  type Identity,
  Keys,
  scriptAddress,
  walletAddress,
  writePrivate,
} from "./keys.ts";
import { deployRoutes, type RouteRecord } from "./routes.ts";
import type { Chain } from "./stellar.ts";
import { type ContractName, CONTRACTS, type Files, type Wasm } from "./wasm.ts";

export interface Options {
  environment: Environment;
  chain: Chain;
  /** Absent on a network without Horizon. */
  horizonUrl?: string;
  bitcoin: BitcoinSource[];
  wasm: Files;
  /** Where the public record goes. */
  output: string;
  /** Start a new deployment although one exists. */
  fresh: boolean;
}

interface State {
  nonce: string;
  checkpoint?: Checkpoint;
  transactions: Record<string, string>;
  /** By asset. Kept, so that a later run without a network's node does not drop it from the record. */
  routes?: Record<string, RouteRecord>;
}

/** Sends a transaction unless the chain shows that it is done. */
export type Step = (
  label: string,
  done: () => Promise<boolean>,
  operations: () => xdr.Operation | xdr.Operation[],
  signers: Keypair[],
  footprint?: xdr.LedgerKey[],
) => Promise<void>;

/** Enough for some tens of payouts at a few sats per byte. */
const FEE_WALLET_SATS = 50_000;
/** Ledgers close every five seconds or so. */
const LEDGERS_PER_DAY = 17_280;
const TTL_DAYS = 30;

export const sha256 = (text: string) => Buffer.from(hash(Buffer.from(text)));
const address = (id: string) => new Address(id).toScVal();

export function expect(what: string, found: unknown, intended: unknown): void {
  const show = (v: unknown) =>
    JSON.stringify(v, (_, x: unknown) =>
      typeof x === "bigint" ? String(x) : x,
    );
  if (show(found) !== show(intended)) {
    throw new Error(
      `${what} is ${show(found)} on chain and was meant to be ${show(intended)}`,
    );
  }
}

export async function deploy(options: Options) {
  const { environment, chain, wasm } = options;
  const keys = new Keys(environment.name);
  const statePath = keys.path("state");

  const state: State =
    !options.fresh && existsSync(statePath)
      ? (JSON.parse(readFileSync(statePath, "utf8")) as State)
      : { nonce: randomBytes(8).toString("hex"), transactions: {} };
  const save = () => writePrivate(statePath, state);
  save();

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

  // Identities.
  const operators = keys.group("operator", "operator", GROUPS.operators.size);
  const cosigners = keys.group("cosigner", "cosigner", GROUPS.cosigners.size);
  const recovery = keys.group("recovery", "recovery", GROUPS.recovery.size);
  const publicKey = (identity: { account: Keypair }) =>
    identity.account.publicKey();
  const deployer = keys.stellar("deployer");
  const relayer = keys.stellar("relayer");
  const treasury = keys.stellar("treasury");
  // A locked account can issue nothing and hand over nothing: one per deployment.
  const issuing = keys.stellar(`issuing-${state.nonce}`);
  const councils = {
    council: {
      key: keys.stellar("council"),
      members: operators,
      ...GROUPS.operators,
    },
    cosigner_council: {
      key: keys.stellar("cosigner-council"),
      members: cosigners,
      ...GROUPS.cosigners,
    },
    recovery_council: {
      key: keys.stellar("recovery-council"),
      members: recovery,
      ...GROUPS.recovery,
    },
  };
  const feeWallet = keys.wallet("fee-wallet");

  const accounts = [
    ...[deployer, relayer, treasury, issuing].map((k) => k.publicKey()),
    ...Object.values(councils).map((c) => c.key.publicKey()),
    ...[...operators, ...cosigners, ...recovery].map(publicKey),
  ];
  // A few at a time: friendbot refuses a burst.
  for (let at = 0; at < accounts.length; at += 4) {
    await Promise.all(accounts.slice(at, at + 4).map((id) => chain.fund(id)));
  }
  console.log(`${accounts.length} accounts exist`);

  // Councils: several signers and no master key, all in one transaction.
  for (const [name, { key, members, threshold }] of Object.entries(councils)) {
    await step(
      `set up ${name}`,
      async () =>
        (await chain.account(key.publicKey()))!.signers.length ===
        members.length,
      () => [
        ...members.map((member) =>
          Operation.setOptions({
            signer: { ed25519PublicKey: publicKey(member), weight: 1 },
          }),
        ),
        Operation.setOptions({
          masterWeight: 0,
          lowThreshold: threshold,
          medThreshold: threshold,
          highThreshold: threshold,
        }),
      ],
      [key],
    );
  }

  // The asset and the contract that exposes it.
  const asset = new Asset(ASSET_CODE, issuing.publicKey());
  const token = asset.contractId(chain.network.passphrase);
  await step(
    "create the asset contract",
    async () => (await chain.contractCode(token)) !== undefined,
    () => Operation.createStellarAssetContract({ asset }),
    [deployer],
  );
  await step(
    "treasury trusts the asset",
    async () => await chain.trusts(treasury.publicKey(), asset),
    () => Operation.changeTrust({ asset }),
    [treasury],
  );

  // Addresses first: the bridge and the issuer name each other.
  const salt = (name: string) => sha256(`toketoke/${state.nonce}/${name}`);
  const id = Object.fromEntries(
    CONTRACTS.map((name) => [
      name,
      chain.contractId(deployer.publicKey(), salt(name)),
    ]),
  ) as Record<ContractName, string>;

  if (!state.checkpoint) {
    const tips = await Promise.all(
      options.bitcoin.map((source) => source.tipHeight()),
    );
    const height = checkpointHeight(
      Math.min(...tips),
      environment.checkpointDepth,
    );
    state.checkpoint = await readCheckpoint(options.bitcoin, height);
    save();
  }
  const checkpoint = state.checkpoint;

  const groupKeys = (members: Identity[]) =>
    Buffer.concat(members.map((m) => bitcoinPublicKey(m.bitcoin_key)));
  const attestationKeys = operators
    .map((o) => ed25519PublicKey(o.attestation_key!))
    .sort((a, b) => Buffer.compare(a, b));
  const watchers = [...operators, ...cosigners].map(publicKey);

  const intended = {
    guardian_registry: {
      config: {
        council: councils.recovery_council.key.publicKey(),
        ...REGISTRY_RULES,
      },
      keys: attestationKeys,
      threshold: GROUPS.operators.threshold,
    },
    bitcoin_client: {
      params: {
        ...environment.light,
        challenge: Buffer.from(environment.light.challenge, "hex"),
      },
      start_height: checkpoint.startHeight,
      headers: Buffer.from(checkpoint.headers, "hex"),
      period: checkpoint.period,
    },
    issuer: { rules: { bridge: id.bridge, token, ...ISSUER_RULES } },
    bridge: {
      config: {
        spv: id.bitcoin_client,
        token,
        issuer: id.issuer,
        registry: id.guardian_registry,
        treasury: treasury.publicKey(),
        relayer: relayer.publicKey(),
        council: councils.council.key.publicKey(),
        cosigner_council: councils.cosigner_council.key.publicKey(),
        watchers,
        bitcoin_network: Buffer.from(environment.genesis, "hex"),
        ...BRIDGE_RULES,
      },
      keys: {
        quorum: GROUPS.operators.threshold,
        operators: groupKeys(operators),
        cosign: GROUPS.cosigners.threshold,
        cosigners: groupKeys(cosigners),
        recover: GROUPS.recovery.threshold,
        recovery: groupKeys(recovery),
      },
    },
  };

  const args = Object.fromEntries(
    CONTRACTS.map((name) => [name, wasm[name].constructorArgs(intended[name])]),
  ) as Record<ContractName, xdr.ScVal[]>;

  for (const name of CONTRACTS) {
    await create(chain, step, deployer, name, wasm[name], id[name], {
      salt: salt(name),
      args: args[name],
    });
  }

  await handOver(options, step, {
    asset,
    issuing,
    issuer: id.issuer,
    label: "",
  });

  for (const name of CONTRACTS) {
    await extend(
      chain,
      step,
      deployer,
      name,
      id[name],
      wasm[name].hash,
      state.transactions,
    );
  }

  // Read everything back and compare it with what was intended.
  const same = (name: ContractName, variant: string, argument: number) =>
    stored(chain, id[name], name, variant, args[name][argument]!);
  await same("guardian_registry", "Config", 0);
  await same("bitcoin_client", "Params", 0);
  await same("issuer", "Rules", 0);
  await same("bridge", "Config", 0);

  const set = scValToNative(
    await chain.read(id.guardian_registry, "guardian_set", xdr.ScVal.scvU32(1)),
  ) as { keys: Uint8Array[]; threshold: number };
  expect(
    "the guardian set",
    [
      set.keys.map((k: Uint8Array) => Buffer.from(k).toString("hex")),
      set.threshold,
    ],
    [attestationKeys.map((k) => k.toString("hex")), GROUPS.operators.threshold],
  );
  const vault = scValToNative(
    await chain.stored(id.bridge, "Vault", xdr.ScVal.scvU32(0)),
  ) as {
    keys: Record<string, number | Uint8Array>;
    script_pubkey: Uint8Array;
  };
  for (const [name, value] of Object.entries(intended.bridge.keys)) {
    const found = vault.keys[name]!;
    expect(
      `the vault's ${name}`,
      typeof value === "number"
        ? found
        : Buffer.from(found as Uint8Array).toString("hex"),
      typeof value === "number" ? value : value.toString("hex"),
    );
  }
  const block = scValToNative(
    await chain.read(
      id.bitcoin_client,
      "hash_at",
      xdr.ScVal.scvU32(checkpoint.height),
    ),
  ) as Uint8Array | undefined;
  const onChain = block && Buffer.from(block).reverse().toString("hex");
  expect("the checkpoint block", onChain, checkpoint.hash);
  expect(
    "the checkpoint block according to Bitcoin",
    await options.bitcoin[0]!.blockHash(checkpoint.height),
    checkpoint.hash,
  );
  for (const [name, { key, members, threshold }] of Object.entries(councils)) {
    const account = (await chain.account(key.publicKey()))!;
    expect(
      `${name} thresholds`,
      [...account.thresholds.toXdr()],
      [0, threshold, threshold, threshold],
    );
    expect(
      `${name} signers`,
      account.signers
        .map(
          (s) =>
            `${StrKey.encodeEd25519PublicKey(signerBytes(s.key))}:${s.weight}`,
        )
        .sort(),
      members.map((m) => `${publicKey(m)}:1`).sort(),
    );
  }
  const routes = await deployRoutes({
    ...options,
    transactions: state.transactions,
    keys,
    nonce: state.nonce,
    records: (state.routes ??= {}),
    save,
    step,
    deployer,
    treasury,
    council: councils.council.key.publicKey(),
    cosignerCouncil: councils.cosigner_council.key.publicKey(),
    operators,
    cosigners,
    operatorsRegistry: id.guardian_registry,
  });
  console.log("everything on chain is as intended");

  const record = {
    environment: environment.name,
    stellar: {
      passphrase: chain.network.passphrase,
      rpc: chain.network.rpcUrl,
    },
    contracts: id,
    wasm: Object.fromEntries(
      [...CONTRACTS, ...(routes.length ? ["gateway" as const] : [])].map(
        (n) => [n, wasm[n].hash.toString("hex")],
      ),
    ),
    asset: { code: ASSET_CODE, issuer: issuing.publicKey(), contract: token },
    accounts: {
      deployer: deployer.publicKey(),
      relayer: relayer.publicKey(),
      treasury: treasury.publicKey(),
      council: councils.council.key.publicKey(),
      cosigner_council: councils.cosigner_council.key.publicKey(),
      recovery_council: councils.recovery_council.key.publicKey(),
      operators: operators.map(publicKey),
      cosigners: cosigners.map(publicKey),
      recovery: recovery.map(publicKey),
    },
    guardians: {
      set: 1,
      threshold: GROUPS.operators.threshold,
      attestation_keys: attestationKeys.map((k) => k.toString("hex")),
    },
    vault: {
      version: 0,
      ...Object.fromEntries(
        Object.entries(intended.bridge.keys).map(([name, value]) => [
          name,
          typeof value === "number"
            ? value
            : value.toString("hex").match(/.{66}/g),
        ]),
      ),
    },
    /** Who holds which key, so that a signature or a stop can be given a name. */
    members: (
      [
        ["operator", operators],
        ["cosigner", cosigners],
        ["recovery", recovery],
      ] as const
    ).flatMap(([role, group]) =>
      group.map((member, i) => ({
        name: `${role}-${i + 1}`,
        role,
        account: publicKey(member),
        // The server matches it with the operators' registry, so co-signers list none.
        ...(role === "operator" && member.attestation_key
          ? {
              attestation_key: ed25519PublicKey(
                member.attestation_key,
              ).toString("hex"),
            }
          : {}),
        bitcoin_key: bitcoinPublicKey(member.bitcoin_key).toString("hex"),
      })),
    ),
    /** Script public key of every vault, which the guardians are told. */
    vaults: [Buffer.from(vault.script_pubkey).toString("hex")],
    fee_wallet_public_key: bitcoinPublicKey(feeWallet).toString("hex"),
    /** Has to hold coins, or no payout can pay its miner. */
    fee_wallet_address: walletAddress(
      feeWallet,
      environment.name === "lab" ? "bcrt" : "tb",
    ),
    rules: {
      bridge: BRIDGE_RULES,
      issuer: ISSUER_RULES,
      registry: REGISTRY_RULES,
    },
    bitcoin: {
      network: environment.name === "lab" ? "regtest" : "signet",
      checkpoint: {
        height: checkpoint.height,
        hash: checkpoint.hash,
        period: checkpoint.period,
        sources: options.bitcoin.map((s) => s.name),
      },
    },
    ...(routes.length ? { routes } : {}),
    // Written by the deployment in thruput/.
    ...kept(options.output, "thruput"),
    transactions: state.transactions,
  };
  mkdirSync(dirname(options.output), { recursive: true });
  writeFileSync(
    options.output,
    `${JSON.stringify(record, (_, v: unknown) => (typeof v === "bigint" ? String(v) : v), 2)}\n`,
  );
  console.log(`written ${options.output}`);
  if (environment.name === "testnet") {
    const program = Buffer.from(vault.script_pubkey).subarray(2);
    // No signet faucet answers a program, so a person has to send these.
    console.log(
      [
        "",
        "Signet coins that only a person can send (every faucet asks for a human):",
        `  ${record.fee_wallet_address}: at least ${FEE_WALLET_SATS} sats. It pays the miner of each payout, without it none goes out.`,
        `  ${scriptAddress("tb", program)}: optional, a first coin of the vault of at least ${BRIDGE_RULES.min_coin} sats, listed with bridge.list.`,
        "Deposits work without them.",
      ].join("\n"),
    );
  }
  return record;
}

/** What another program wrote into the file before, if it is there. */
export function kept(path: string, name: string): Record<string, unknown> {
  if (!existsSync(path)) return {};
  const before = JSON.parse(readFileSync(path, "utf8")) as Record<
    string,
    unknown
  >;
  return name in before ? { [name]: before[name] } : {};
}

/** Uploads the code and makes the contract, at an address that `salt` fixed before. */
export async function create(
  chain: Chain,
  step: Step,
  deployer: Keypair,
  label: string,
  { code, hash: wasmHash }: Wasm,
  id: string,
  { salt, args }: { salt: Buffer; args: xdr.ScVal[] },
): Promise<void> {
  const running = await chain.contractCode(id);
  if (running !== undefined && running !== wasmHash.toString("hex")) {
    throw new Error(
      `${label} at ${id} runs other code. Use --fresh for a new deployment`,
    );
  }
  await step(
    `upload ${label}`,
    () => chain.hasCode(wasmHash),
    () => Operation.uploadContractWasm({ wasm: code }),
    [deployer],
  );
  await step(
    `create ${label}`,
    () => Promise.resolve(running !== undefined),
    () => chain.createContract(deployer.publicKey(), wasmHash, salt, args),
    [deployer],
  );
}

/** Makes the issuer contract the admin of the asset, then closes the issuing account for good. */
export async function handOver(
  { chain, horizonUrl }: Pick<Options, "chain" | "horizonUrl">,
  step: Step,
  {
    asset,
    issuing,
    issuer,
    label,
  }: { asset: Asset; issuing: Keypair; issuer: string; label: string },
): Promise<void> {
  const token = asset.contractId(chain.network.passphrase);
  const admin = async () =>
    scValToNative(await chain.read(token, "admin")) as string;
  await step(
    `${label}make the issuer contract admin of the asset`,
    async () => (await admin()) === issuer,
    () =>
      Operation.invokeContractFunction({
        contract: token,
        function: "set_admin",
        args: [address(issuer)],
      }),
    [issuing],
  );
  const account = async () => (await chain.account(issuing.publicKey()))!;
  const locked = async () => (await account()).thresholds.toXdr()[0] === 0;
  if (!(await locked())) await expectNoSupply(horizonUrl, asset);
  await step(
    `${label}lock the issuing account`,
    locked,
    () => Operation.setOptions({ masterWeight: 0 }),
    [issuing],
  );
  expect("the administrator of the asset", await admin(), issuer);
  expect("the issuing account is locked", await locked(), true);
  expect(
    "the signers of the issuing account",
    (await account()).signers.length,
    0,
  );
}

export async function extend(
  chain: Chain,
  step: Step,
  deployer: Keypair,
  label: string,
  id: string,
  wasmHash: Buffer,
  /** Of the state file: nothing on chain says when this was last done. */
  transactions: Record<string, string>,
): Promise<void> {
  await step(
    `extend ${label}`,
    () => Promise.resolve(transactions[`extend ${label}`] !== undefined),
    () =>
      Operation.extendFootprintTtl({ extendTo: TTL_DAYS * LEDGERS_PER_DAY }),
    [deployer],
    chain.codeAndInstance(id, wasmHash),
  );
}

/** Compares what a contract keeps in its instance with the argument it was made with. */
export async function stored(
  chain: Chain,
  id: string,
  label: string,
  variant: string,
  argument: xdr.ScVal,
): Promise<void> {
  expect(
    `${label} ${variant}`,
    (await chain.stored(id, variant)).toXdr("base64"),
    argument.toXdr("base64"),
  );
}

const signerBytes = (key: xdr.SignerKey): Buffer => {
  if (key.type !== "signerKeyTypeEd25519")
    throw new Error("unexpected kind of signer");
  return Buffer.from(key.ed25519.toXdr());
};

async function expectNoSupply(
  horizonUrl: string | undefined,
  asset: Asset,
): Promise<void> {
  if (!horizonUrl) return;
  const url = `${horizonUrl}/assets?asset_code=${asset.getCode()}&asset_issuer=${asset.getIssuer()}`;
  const response = await fetch(url, { signal: AbortSignal.timeout(30_000) });
  if (!response.ok) throw new Error(`Horizon answered ${response.status}`);
  const body = (await response.json()) as {
    _embedded: {
      records: { balances: Record<string, string>; contracts_amount: string }[];
    };
  };
  for (const found of body._embedded.records) {
    const amounts = [
      ...Object.values(found.balances),
      found.contracts_amount ?? "0",
    ];
    expect(
      "the supply before the lock",
      amounts.filter((a) => Number(a) !== 0),
      [],
    );
  }
}
