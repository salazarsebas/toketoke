/**
 * One file per identity in ~/.config/toketoke/<environment>/, mode 600. A file
 * is created when it is missing and never rewritten, so an interrupted
 * deployment finds the same keys again.
 */
import { randomBytes } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
  writeFileSync,
} from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

import { secp256k1 } from "@noble/curves/secp256k1.js";
import { ripemd160 } from "@noble/hashes/legacy.js";
import { sha256 } from "@noble/hashes/sha2.js";
import { keccak_256 } from "@noble/hashes/sha3.js";
import { bech32 } from "@scure/base";
import { Keypair } from "@stellar/stellar-sdk";

export type Role = "operator" | "cosigner" | "recovery";

/** The place of one identity in the vault, in the form the guardian program reads. */
export interface Identity {
  role: Role;
  /** Hex secp256k1 key. */
  bitcoin_key: string;
  /** Hex ed25519 seed that signs attestations. Operators and co-signers. */
  attestation_key?: string;
  /** Hex secp256k1 key that signs what vaults on other networks pay. */
  message_key?: string;
}

/** A Stellar account. An identity's account is kept in `<name>.stellar.json`. */
interface Account {
  stellar_secret: string;
}

export const configDir = (environment: string): string =>
  join(
    process.env.TOKETOKE_HOME ?? join(homedir(), ".config/toketoke"),
    environment,
  );

/** Writes through a temporary file, so that an interruption leaves no half file. */
export function writePrivate(path: string, value: unknown): void {
  writeFileSync(`${path}.tmp`, `${JSON.stringify(value, null, 2)}\n`, {
    mode: 0o600,
  });
  renameSync(`${path}.tmp`, path);
}

const bitcoinSecret = (): string =>
  Buffer.from(secp256k1.utils.randomSecretKey()).toString("hex");

export const bitcoinPublicKey = (secret: string): Buffer =>
  Buffer.from(secp256k1.getPublicKey(Buffer.from(secret, "hex"), true));

/** The segwit address of a version 0 program: `tb` on signet, `bcrt` on regtest. */
export const scriptAddress = (prefix: string, program: Uint8Array): string =>
  bech32.encode(prefix, [0, ...bech32.toWords(program)]);

/** The P2WPKH address of a key. */
export const walletAddress = (secret: string, prefix: string): string =>
  scriptAddress(prefix, ripemd160(sha256(bitcoinPublicKey(secret))));

/** A guardian as the vaults know it: the last 20 bytes of the Keccak-256 of its key. */
export const guardianName = (secret: string): Buffer =>
  Buffer.from(
    keccak_256(
      secp256k1.getPublicKey(Buffer.from(secret, "hex"), false).subarray(1),
    ).subarray(12),
  );

export const ed25519PublicKey = (seed: string): Buffer =>
  Buffer.from(
    Keypair.fromRawEd25519Seed(Buffer.from(seed, "hex")).rawPublicKey(),
  );

function generate(role: Role): Identity {
  const identity = { role, bitcoin_key: bitcoinSecret() };
  return role === "recovery"
    ? identity
    : {
        ...identity,
        attestation_key: randomBytes(32).toString("hex"),
        message_key: bitcoinSecret(),
      };
}

export class Keys {
  readonly dir: string;

  constructor(environment: string) {
    this.dir = configDir(environment);
    mkdirSync(this.dir, { recursive: true, mode: 0o700 });
  }

  path(name: string): string {
    return join(this.dir, `${name}.json`);
  }

  private kept<T>(name: string, make: () => T): T {
    const path = this.path(name);
    if (!existsSync(path)) writePrivate(path, make());
    return JSON.parse(readFileSync(path, "utf8")) as T;
  }

  stellar(name: string): Keypair {
    const account = this.kept<Account>(name, () => ({
      stellar_secret: Keypair.random().secret(),
    }));
    return Keypair.fromSecret(account.stellar_secret);
  }

  /** A file from before keeps all it has and gets what is missing. */
  identity(name: string, role: Role): Identity {
    const kept = this.kept(name, () => generate(role));
    const complete = { ...generate(role), ...kept };
    if (Object.keys(complete).length > Object.keys(kept).length) {
      writePrivate(this.path(name), complete);
    }
    return complete;
  }

  /** The hex key of an account on another network: an ed25519 seed or a private key of either curve. */
  account(name: string): string {
    return this.kept(name, () => {
      const key = randomBytes(32);
      // Below the order of Starknet's curve, which is the smallest.
      key[0]! &= 7;
      return { key: key.toString("hex") };
    }).key;
  }

  /** The hex secp256k1 key with which a recovery holder of a vault on another network signs. */
  recoveryHolder(name: string): string {
    return this.kept(name, () => ({ message_key: bitcoinSecret() }))
      .message_key;
  }

  /** The hex secp256k1 key of a Bitcoin wallet that is not part of the vault. */
  wallet(name: string): string {
    return this.kept(name, () => ({ bitcoin_key: bitcoinSecret() }))
      .bitcoin_key;
  }

  /** The identities of a group and their Stellar accounts. */
  group(
    prefix: string,
    role: Role,
    size: number,
  ): (Identity & { account: Keypair })[] {
    return Array.from({ length: size }, (_, i) => {
      const name = `${prefix}-${i + 1}`;
      return {
        ...this.identity(name, role),
        account: this.stellar(`${name}.stellar`),
      };
    });
  }
}
