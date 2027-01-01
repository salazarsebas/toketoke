/** The vault on Solana. The program is in `vaults/solana` and is there before a vault is made. */
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { ed25519 } from "@noble/curves/ed25519.js";
import { sha256 } from "@noble/hashes/sha2.js";
import { base58 } from "@scure/base";

import {
  type DeployedVault,
  encodeGroups,
  type VaultRules,
  type VaultTool,
} from "./types.ts";

const PROGRAM_ID = join(
  import.meta.dir,
  "../../../../vaults/solana/program-id.txt",
);
const SYSTEM = Buffer.alloc(32);
const LAMPORTS_PER_UNIT = 100n;
/** The most that one airdrop asks for. */
const AIRDROP = 100_000_000_000n;
const LOADER = "BPFLoader2111111111111111111111111111111111";
const UPGRADEABLE = "BPFLoaderUpgradeab1e11111111111111111111111";

/** Bytes of the settings that stay. The groups come after them. */
const FIXED = 3 * 32 + 6 * 8;
/** Of the vault's account: where the settings are, and where the groups, which have room for 18 names. */
const SETTINGS_AT = 38;
const GROUPS_AT = SETTINGS_AT + FIXED;

/** The settings and the first groups as the program takes and hashes them. */
export function settings(network: Buffer, rules: VaultRules): Buffer {
  const numbers = Buffer.alloc(48);
  [
    rules.minimum,
    rules.maximum,
    rules.burst,
    rules.perDay,
    rules.quiet,
    rules.delay,
  ].forEach((n, i) => numbers.writeBigUInt64LE(n, i * 8));
  return Buffer.concat([
    network,
    rules.stellar,
    rules.gateway,
    numbers,
    encodeGroups(rules),
  ]);
}

/** The first address off the curve, counting the last seed down from 255. Nobody has a key for it. */
export function derive(seeds: Buffer[], program: Buffer): Buffer {
  for (let bump = 255; bump >= 0; bump--) {
    const address = sha256(
      Buffer.concat([
        ...seeds,
        Buffer.from([bump]),
        program,
        Buffer.from("ProgramDerivedAddress"),
      ]),
    );
    if (!isPoint(address)) return Buffer.from(address);
  }
  throw new Error("no address is off the curve");
}

function isPoint(bytes: Uint8Array): boolean {
  try {
    ed25519.Point.fromBytes(bytes, true);
    return true;
  } catch {
    return false;
  }
}

export function vaultAddress(stored: Buffer, program: Buffer): Buffer {
  return derive([Buffer.from("vault"), Buffer.from(sha256(stored))], program);
}

/** A length as Solana writes it: seven bits in each byte, the lowest first. */
function length(n: number): number[] {
  return n < 0x80 ? [n] : [(n & 0x7f) | 0x80, ...length(n >> 7)];
}

/** The signed transaction that creates the vault. */
function creation(
  seed: Buffer,
  program: Buffer,
  stored: Buffer,
  blockhash: Buffer,
): Buffer {
  const payer = Buffer.from(ed25519.getPublicKey(seed));
  const data = Buffer.concat([Buffer.from([0]), stored]);
  const message = Buffer.concat([
    // One signature. The last two accounts are read only.
    Buffer.from([1, 0, 2, 4]),
    payer,
    vaultAddress(stored, program),
    SYSTEM,
    program,
    blockhash,
    // One instruction of the fourth account, with the first three.
    Buffer.from([1, 3, 3, 0, 1, 2, ...length(data.length)]),
    data,
  ]);
  return Buffer.concat([
    Buffer.from([1]),
    ed25519.sign(message, seed),
    message,
  ]);
}

async function call<T>(
  rpc: string,
  method: string,
  params: unknown[],
): Promise<T> {
  const response = await fetch(rpc, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
    signal: AbortSignal.timeout(20_000),
  });
  const answer = (await response.json()) as {
    result?: T;
    error?: { message: string };
  };
  if (answer.error || answer.result === undefined) {
    throw new Error(`${method}: ${answer.error?.message ?? response.status}`);
  }
  return answer.result;
}

interface Account {
  owner: string;
  executable: boolean;
  data: [string, "base64"];
}

async function account(rpc: string, address: string): Promise<Account | null> {
  const { value } = await call<{ value: Account | null }>(
    rpc,
    "getAccountInfo",
    [address, { encoding: "base64", commitment: "finalized" }],
  );
  return value;
}

/** An upgradeable vault is no vault: whoever may change the program may take all of it. */
export async function checkProgram(rpc: string, id: string): Promise<void> {
  const program = await account(rpc, id);
  if (!program?.executable) {
    throw new Error(`the program ${id} is not on this network`);
  }
  // This loader cannot change what it loaded. A local validator uses it for `--bpf-program`.
  if (program.owner === LOADER) return;
  // Of the upgradeable one, the program names the account that holds its code.
  const named = Buffer.from(program.data[0], "base64").subarray(4, 36);
  const code =
    program.owner === UPGRADEABLE && (await account(rpc, base58.encode(named)));
  // There, after four bytes of tag and the slot, comes who may upgrade: a zero for nobody, or a one and a key. A local
  // validator writes the key of zeros, which nobody can sign for either.
  const header = code && Buffer.from(code.data[0], "base64");
  const final =
    header && (header[12] === 0 || header.subarray(13, 45).equals(SYSTEM));
  if (!final) {
    throw new Error(
      `the program ${id} can still be changed, make it final first`,
    );
  }
}

async function reached(
  rpc: string,
  signature: string,
  level: "confirmed" | "finalized",
): Promise<void> {
  const until = Date.now() + 60_000;
  while (Date.now() < until) {
    const { value } = await call<{
      value: ({ err: unknown; confirmationStatus: string } | null)[];
    }>(rpc, "getSignatureStatuses", [[signature]]);
    const status = value[0];
    if (status?.err) throw new Error(JSON.stringify(status.err));
    if (
      status?.confirmationStatus === level ||
      status?.confirmationStatus === "finalized"
    ) {
      return;
    }
    await Bun.sleep(400);
  }
  throw new Error(`transaction ${signature} did not get into a block`);
}

async function deploy(options: {
  rpc: string;
  key: string;
  rules: VaultRules;
}): Promise<DeployedVault> {
  const { rpc, rules } = options;
  const id = readFileSync(PROGRAM_ID, "utf8").trim();
  const program = Buffer.from(base58.decode(id));
  const genesis = await call<string>(rpc, "getGenesisHash", []);
  const network = Buffer.from(base58.decode(genesis));
  const stored = settings(network, rules);
  const vault = vaultAddress(stored, program);
  const address = base58.encode(vault);

  await checkProgram(rpc, id);
  if ((await account(rpc, address))?.owner !== id) {
    const { value } = await call<{ value: { blockhash: string } }>(
      rpc,
      "getLatestBlockhash",
      [{ commitment: "confirmed" }],
    );
    const transaction = creation(
      Buffer.from(options.key, "hex"),
      program,
      stored,
      Buffer.from(base58.decode(value.blockhash)),
    );
    const signature = await call<string>(rpc, "sendTransaction", [
      transaction.toString("base64"),
      { encoding: "base64", preflightCommitment: "confirmed" },
    ]);
    await reached(rpc, signature, "finalized");
  }
  const made = await account(rpc, address);
  const read = Buffer.from(made?.data[0] ?? "", "base64");
  // Number of the guardians' set, which grows when they are replaced.
  const first = read.length > GROUPS_AT && read.readUInt32LE(25) === 1;
  const groups = stored.subarray(FIXED);
  if (
    made?.owner !== id ||
    !read.subarray(SETTINGS_AT, GROUPS_AT).equals(stored.subarray(0, FIXED)) ||
    (first &&
      !read.subarray(GROUPS_AT, GROUPS_AT + groups.length).equals(groups))
  ) {
    throw new Error(`the vault ${address} does not have these rules`);
  }
  return {
    chain: `solana:${genesis.slice(0, 32)}`,
    network,
    vault,
    address,
    coin: Buffer.alloc(0),
    // Any block before the vault will do.
    start: 0,
    derivation: { program: id },
  };
}

export const solana: VaultTool = {
  account: (key) =>
    base58.encode(ed25519.getPublicKey(Buffer.from(key, "hex"))),

  async fund(rpc, address, units) {
    let left = units * LAMPORTS_PER_UNIT;
    while (left > 0n) {
      const step = left < AIRDROP ? left : AIRDROP;
      const signature = await call<string>(rpc, "requestAirdrop", [
        address,
        Number(step),
      ]);
      await reached(rpc, signature, "confirmed");
      left -= step;
    }
  },

  deploy,
};
