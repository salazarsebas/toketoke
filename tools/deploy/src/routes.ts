import { keccak_256 } from "@noble/hashes/sha3.js";
/**
 * One gateway on Stellar and one vault per network named in the settings, with
 * the registry of the co-signers that all of them share. As everywhere, every
 * step looks at the chain first.
 */
import {
  Asset,
  hash,
  type Keypair,
  Operation,
  StrKey,
} from "@stellar/stellar-sdk";

import {
  BRIDGE_RULES,
  checkRules,
  type Environment,
  FEE_DELAY,
  GROUPS,
  type Kind,
  NETWORKS,
  REGISTRY_RULES,
  type RouteSettings,
  VAULT_TIMES,
} from "./config.ts";
import {
  create,
  extend,
  handOver,
  type Options,
  sha256,
  type Step,
  stored,
} from "./deploy.ts";
import {
  ed25519PublicKey,
  guardianName,
  type Identity,
  type Keys,
  writePrivate,
} from "./keys.ts";
import { ethereum } from "./vaults/ethereum.ts";
import { solana } from "./vaults/solana.ts";
import { starknet } from "./vaults/starknet.ts";
import type { DeployedVault, VaultRules, VaultTool } from "./vaults/types.ts";

const TOOLS: Record<Kind, VaultTool> = { ethereum, solana, starknet };

/** A hundred coins pay for the vault on a node of our own many times. */
const LAB_FUNDS = 1_000_000_000n;

/**
 * Of the contracts of a route. A change of what a gateway or a vault is needs new ones, at
 * new addresses, and with them a new token; the Bitcoin contracts stay where they are.
 */
const GENERATION = 2;

/** The type of `asset_id` in the attestation. */
const ASSET_TYPE = keccak_256(
  Buffer.from("Asset(bytes32 network,bytes token)"),
);

/** One entry of `routes` in the deployment file. */
export interface RouteRecord {
  asset: string;
  kind: Kind;
  chain: string;
  chain_name: string;
  name: string;
  symbol: string;
  decimals: number;
  network: string;
  vault: string;
  vault_address: string;
  coin: string;
  start: number;
  explorer: string | null;
  contracts: Record<
    "gateway" | "issuer" | "token" | "operators" | "cosigners",
    string
  >;
  token_asset: string;
  guardians: {
    operators: string[];
    operator_quorum: number;
    cosigners: string[];
    cosigner_quorum: number;
    recovery: string[];
    recovery_quorum: number;
  };
  rules: Record<string, string>;
  derivation: Record<string, string>;
}

type Member = Identity & { account: Keypair };

interface Deployment extends Pick<Options, "chain" | "horizonUrl" | "wasm"> {
  environment: Environment;
  keys: Keys;
  nonce: string;
  step: Step;
  save: () => void;
  transactions: Record<string, string>;
  /** By asset, of this and of earlier runs. */
  records: Record<string, RouteRecord>;
  deployer: Keypair;
  treasury: Keypair;
  council: string;
  cosignerCouncil: string;
  operators: Member[];
  cosigners: Member[];
  operatorsRegistry: string;
}

export async function deployRoutes(d: Deployment): Promise<RouteRecord[]> {
  if (d.environment.routes.length) {
    const cosignersRegistry = await deployCosigners(d);
    for (const route of d.environment.routes) {
      d.records[route.asset] = await deployRoute(d, route, cosignersRegistry);
      d.save();
    }
  }
  // In one order, whichever network came first: the website shows them like this.
  return NETWORKS.flatMap(({ asset }) => d.records[asset] ?? []);
}

const salt = (d: Deployment, name: string) =>
  sha256(`toketoke/${d.nonce}/${name}`);

const contractId = (d: Deployment, name: string) =>
  d.chain.contractId(d.deployer.publicKey(), salt(d, name));

/**
 * The second quorum of every gateway. The co-signers' own council answers for it: with the
 * recovery holders, who answer for the operators' registry, one group could take over both.
 */
async function deployCosigners(d: Deployment): Promise<string> {
  const { chain, step, deployer } = d;
  const wasm = d.wasm.guardian_registry;
  const label = "co-signers registry";
  const id = contractId(d, "cosigner-registry");
  const args = wasm.constructorArgs({
    config: { council: d.cosignerCouncil, ...REGISTRY_RULES },
    keys: d.cosigners
      .map((c) => ed25519PublicKey(c.attestation_key!))
      .sort((a, b) => Buffer.compare(a, b)),
    threshold: GROUPS.cosigners.threshold,
  });
  await create(chain, step, deployer, label, wasm, id, {
    salt: salt(d, "cosigner-registry"),
    args,
  });
  await extend(chain, step, deployer, label, id, wasm.hash, d.transactions);
  await stored(chain, id, label, "Config", args[0]!);
  return id;
}

async function deployRoute(
  d: Deployment,
  route: RouteSettings,
  cosignersRegistry: string,
): Promise<RouteRecord> {
  const { chain, step, deployer } = d;
  const { asset: name, rules } = route;
  checkRules(rules, route.lastAddress);

  // A locked account can issue nothing and hand over nothing: one per deployment.
  const issuing = d.keys.stellar(`issuing-${name}-v${GENERATION}-${d.nonce}`);
  await chain.fund(issuing.publicKey());
  const asset = new Asset(`tk${route.symbol}`, issuing.publicKey());
  const token = asset.contractId(chain.network.passphrase);
  await step(
    `${name}: create the asset contract`,
    async () => (await chain.contractCode(token)) !== undefined,
    () => Operation.createStellarAssetContract({ asset }),
    [deployer],
  );
  await step(
    `${name}: treasury trusts the asset`,
    async () => await chain.trusts(d.treasury.publicKey(), asset),
    () => Operation.changeTrust({ asset }),
    [d.treasury],
  );

  // The vault is made for this gateway, and the gateway for this vault: its
  // address is known first.
  const gateway = contractId(d, `gateway-${name}-v${GENERATION}`);
  const issuer = contractId(d, `issuer-${name}-v${GENERATION}`);
  const guardians = vaultGuardians(d, name);
  const vault = await deployVault(d, route, {
    ...guardians,
    stellar: Buffer.from(hash(Buffer.from(chain.network.passphrase))),
    gateway: Buffer.from(StrKey.decodeContract(gateway)),
    minimum: rules.minimum,
    maximum: rules.maximum,
    burst: rules.burst,
    perDay: rules.per_day,
    ...VAULT_TIMES,
  });

  const issuerArgs = d.wasm.issuer.constructorArgs({
    rules: {
      bridge: gateway,
      token,
      burst: rules.burst,
      per_day: rules.per_day,
      ceiling: 100n * rules.burst,
    },
  });
  await create(chain, step, deployer, `${name} issuer`, d.wasm.issuer, issuer, {
    salt: salt(d, `issuer-${name}-v${GENERATION}`),
    args: issuerArgs,
  });
  const gatewayArgs = d.wasm.gateway.constructorArgs({
    config: {
      network: vault.network,
      vault: vault.vault,
      asset: assetId(vault),
      last_address: Buffer.from(
        route.lastAddress.toString(16).padStart(64, "0"),
        "hex",
      ),
      token,
      issuer,
      operators: d.operatorsRegistry,
      cosigners: cosignersRegistry,
      treasury: d.treasury.publicKey(),
      council: d.council,
      watchers: [...d.operators, ...d.cosigners].map((m) =>
        m.account.publicKey(),
      ),
      minimum: rules.minimum,
      maximum: rules.maximum,
      fee_ppm: rules.fee_ppm,
      fee_ceiling: rules.fee_ceiling,
      fee_delay: FEE_DELAY,
      stop_length: BRIDGE_RULES.stop_length,
      stop_pause: BRIDGE_RULES.stop_pause,
    },
    fees: { min_in: rules.fee_min_in, min_out: rules.fee_min_out },
  });
  await create(
    chain,
    step,
    deployer,
    `${name} gateway`,
    d.wasm.gateway,
    gateway,
    { salt: salt(d, `gateway-${name}-v${GENERATION}`), args: gatewayArgs },
  );
  await handOver(d, step, { asset, issuing, issuer, label: `${name}: ` });

  for (const [label, id, wasm] of [
    [`${name} issuer`, issuer, d.wasm.issuer],
    [`${name} gateway`, gateway, d.wasm.gateway],
  ] as const) {
    await extend(chain, step, deployer, label, id, wasm.hash, d.transactions);
  }
  await stored(chain, issuer, `${name} issuer`, "Rules", issuerArgs[0]!);
  await stored(chain, gateway, `${name} gateway`, "Config", gatewayArgs[0]!);

  const hex = (bytes: Buffer) => bytes.toString("hex");
  return {
    asset: name,
    kind: route.kind,
    chain: vault.chain,
    chain_name: route.chainName,
    name: route.name,
    symbol: route.symbol,
    decimals: route.decimals,
    network: hex(vault.network),
    vault: hex(vault.vault),
    vault_address: vault.address,
    coin: hex(vault.coin),
    start: vault.start,
    explorer: route.explorer,
    contracts: {
      gateway,
      issuer,
      token,
      operators: d.operatorsRegistry,
      cosigners: cosignersRegistry,
    },
    token_asset: `${asset.getCode()}:${asset.getIssuer()}`,
    guardians: {
      operators: guardians.operators.map(hex),
      operator_quorum: guardians.operatorQuorum,
      cosigners: guardians.cosigners.map(hex),
      cosigner_quorum: guardians.cosignerQuorum,
      recovery: guardians.recovery.map(hex),
      recovery_quorum: guardians.recoveryQuorum,
    },
    rules: Object.fromEntries(
      Object.entries({
        ...rules,
        fee_delay: FEE_DELAY,
        ...VAULT_TIMES,
        withdrawal_minimum: rules.minimum,
      }).map(([rule, value]) => [rule, String(value)]),
    ),
    derivation: vault.derivation,
  };
}

/**
 * The first guardians of one vault. The recovery holders are its own: three test keys for
 * each network, beside the others in the key directory. The guardians' programs get the
 * same groups from a file there, so that they know what they may give a sign of life for.
 */
function vaultGuardians(d: Deployment, asset: string) {
  const sorted = (names: Buffer[]) =>
    names.sort((a, b) => Buffer.compare(a, b));
  const names = (members: Member[]) =>
    sorted(members.map((m) => guardianName(m.message_key!)));
  const guardians = {
    operators: names(d.operators),
    operatorQuorum: GROUPS.operators.threshold,
    cosigners: names(d.cosigners),
    cosignerQuorum: GROUPS.cosigners.threshold,
    recovery: sorted(
      Array.from({ length: GROUPS.recovery.size }, (_, i) =>
        guardianName(d.keys.recoveryHolder(`${asset}-vault-recovery-${i + 1}`)),
      ),
    ),
    recoveryQuorum: GROUPS.recovery.threshold,
  };
  const group = (list: Buffer[], quorum: number) => ({
    quorum,
    names: list.map((name) => name.toString("hex")),
  });
  writePrivate(d.keys.path(`${asset}-groups`), {
    operators: group(guardians.operators, guardians.operatorQuorum),
    cosigners: group(guardians.cosigners, guardians.cosignerQuorum),
    recovery: group(guardians.recovery, guardians.recoveryQuorum),
  });
  return guardians;
}

/** Our account on that network pays, the same one the server sweeps and releases with. */
async function deployVault(
  d: Deployment,
  route: RouteSettings,
  rules: VaultRules,
): Promise<DeployedVault> {
  const tool = TOOLS[route.kind];
  const key = d.keys.account(`${route.asset}-relayer`);
  const account = tool.account(key);
  if (d.environment.name === "lab") {
    await tool.fund(route.rpc, account, LAB_FUNDS);
  }
  try {
    return await tool.deploy({ rpc: route.rpc, key, rules });
  } catch (error) {
    throw new Error(
      `the ${route.chainName} vault was not made. ${account} pays for it and needs coins`,
      { cause: error },
    );
  }
}

/** `asset_id` of the attestation: the network and the coin on it. */
function assetId({ network, coin }: DeployedVault): Buffer {
  return Buffer.from(
    keccak_256(Buffer.concat([ASSET_TYPE, network, keccak_256(coin)])),
  );
}
