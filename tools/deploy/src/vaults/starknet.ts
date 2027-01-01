/** The vault on Starknet. The contracts and their compiled classes are in `vaults/starknet`. */

import {
  Account,
  CallData,
  type CompiledSierra,
  type CompiledSierraCasm,
  ec,
  hash,
  RpcProvider,
} from "starknet";

import type { DeployedVault, VaultRules, VaultTool } from "./types.ts";

const STRK =
  "0x04718f5a0fc34cc1af16a1cdee98ffb20c31f5cd61d6ab07201858f4287c938d";
/** OpenZeppelin's account 1.0.0, which devnet and Sepolia both have declared. */
const ACCOUNT_CLASS =
  "0x05b4b537eaa2399e3aa99c4e2e0208ebd6c71bc1467938cd52c798c601e43564";
/** The same for every vault, so that the settings alone decide its address. */
const SALT = "0x746f6b65746f6b65";
/** One unit of the token on Stellar, in fri. */
const UNIT = 100_000_000_000n;

const hex = (value: string | bigint): string =>
  `0x${BigInt(value).toString(16).padStart(64, "0")}`;
const word = (value: string | bigint): Buffer =>
  Buffer.from(hex(value).slice(2), "hex");

async function artifact(name: string) {
  const read = (kind: string) =>
    Bun.file(
      new URL(
        `../../../../vaults/starknet/artifacts/${name}.${kind}.json`,
        import.meta.url,
      ),
    ).json();
  return {
    contract: (await read("sierra")) as CompiledSierra,
    casm: (await read("casm")) as CompiledSierraCasm,
  };
}

function publicKey(key: string): string {
  return ec.starkCurve.getStarkKey(`0x${key}`);
}

function accountAddress(key: string): string {
  const pub = publicKey(key);
  return hex(
    hash.calculateContractAddressFromHash(pub, ACCOUNT_CLASS, [pub], 0),
  );
}

/** The arguments of the vault's constructor, in the order of its Cairo types. */
export function constructorCalldata(
  rules: VaultRules,
  depositClass: string,
): string[] {
  const u256 = (bytes: Buffer) => [
    BigInt(`0x${bytes.subarray(16).toString("hex")}`),
    BigInt(`0x${bytes.subarray(0, 16).toString("hex")}`),
  ];
  const group = (names: Buffer[], quorum: number) => [
    BigInt(names.length),
    ...names.map((name) => BigInt(`0x${name.toString("hex")}`)),
    BigInt(quorum),
  ];
  return [
    BigInt(STRK),
    BigInt(depositClass),
    ...u256(rules.stellar),
    ...u256(rules.gateway),
    rules.minimum,
    rules.maximum,
    rules.burst,
    rules.perDay,
    rules.quiet,
    rules.delay,
    ...group(rules.operators, rules.operatorQuorum),
    ...group(rules.cosigners, rules.cosignerQuorum),
    ...group(rules.recovery, rules.recoveryQuorum),
  ].map((value) => `0x${value.toString(16)}`);
}

async function exists(
  provider: RpcProvider,
  address: string,
): Promise<boolean> {
  try {
    await provider.getClassHashAt(address);
    return true;
  } catch (error) {
    if (String(error).includes("Contract not found")) return false;
    throw error;
  }
}

async function done(provider: RpcProvider, transaction: string): Promise<void> {
  const receipt = await provider.waitForTransaction(transaction, {
    retryInterval: 1000,
  });
  if (!receipt.isSuccess())
    throw new Error(`transaction ${transaction} failed`);
}

/** Our account, made first if this is its first time. It has to have STRK for that. */
async function open(provider: RpcProvider, key: string): Promise<Account> {
  const address = accountAddress(key);
  const account = new Account({
    provider,
    address,
    signer: `0x${key}`,
    cairoVersion: "1",
  });
  if (!(await exists(provider, address))) {
    const pub = publicKey(key);
    const sent = await account.deployAccount({
      classHash: ACCOUNT_CLASS,
      constructorCalldata: [pub],
      addressSalt: pub,
      contractAddress: address,
    });
    await done(provider, sent.transaction_hash);
  }
  return account;
}

async function declare(
  provider: RpcProvider,
  account: Account,
  name: string,
): Promise<string> {
  const sent = await account.declareIfNot(await artifact(name));
  if (sent.transaction_hash) await done(provider, sent.transaction_hash);
  return sent.class_hash;
}

async function deploy(options: {
  rpc: string;
  key: string;
  rules: VaultRules;
}): Promise<DeployedVault> {
  const provider = new RpcProvider({ nodeUrl: options.rpc });
  const account = await open(provider, options.key);
  const depositClass = await declare(provider, account, "DepositAddress");
  const vaultClass = await declare(provider, account, "Vault");

  const calldata = constructorCalldata(options.rules, depositClass);
  const address = hex(
    hash.calculateContractAddressFromHash(SALT, vaultClass, calldata, 0),
  );
  if (!(await exists(provider, address))) {
    const sent = await account.deployContract({
      classHash: vaultClass,
      constructorCalldata: calldata,
      salt: SALT,
      unique: false,
    });
    await done(provider, sent.transaction_hash);
  }

  const view = (entrypoint: string) =>
    provider.callContract({
      contractAddress: address,
      entrypoint,
      calldata: CallData.compile([]),
    });
  // The guardians can have been replaced since, by the vault's own calls.
  const settings = await view("settings");
  const first = BigInt((await view("guardian_set"))[0]!) === 1n;
  const made = [...settings, ...(first ? await view("guardians") : [])];
  if (
    made.map(BigInt).join() !==
    calldata.slice(0, made.length).map(BigInt).join()
  ) {
    throw new Error(`the vault at ${address} has other settings`);
  }

  const chain = await provider.getChainId();
  return {
    chain: `starknet:${Buffer.from(word(chain)).toString().replaceAll("\0", "")}`,
    network: word(chain),
    vault: word(address),
    address,
    coin: word(STRK),
    start: Number((await view("made_at"))[0]),
    derivation: { class_hash: hex(depositClass), coin: STRK },
  };
}

/** Only devnet has this method, which adds to what the address has. */
async function fund(
  rpc: string,
  address: string,
  units: bigint,
): Promise<void> {
  // Written by hand, because the amount is more than a JavaScript number holds exactly.
  const body = `{"jsonrpc":"2.0","id":1,"method":"devnet_mint","params":{"address":"${hex(address)}","amount":${units * UNIT},"unit":"FRI"}}`;
  const response = await fetch(rpc, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body,
    signal: AbortSignal.timeout(20_000),
  });
  const answer = (await response.json()) as { error?: { message: string } };
  if (answer.error) throw new Error(`cannot mint: ${answer.error.message}`);
}

export const starknet: VaultTool = { account: accountAddress, fund, deploy };
