// Deposit addresses. Before it credits a deposit, the bridge contract rebuilds the same
// script from the same inputs, so an address computed here pays your recipient.
import { keyHash, segwitAddress } from "./address.ts";
import { concat, fromHex, sha256, toHex, utf8 } from "./bytes.ts";
import { type BitcoinNetwork, NETWORK_PASSPHRASE } from "./chains.ts";
import { decodeAddress } from "./strkey.ts";

const COMMITMENT_TAG = "toketoke deposit v1";

/** A group of compressed secp256k1 keys, hex, of which `threshold` have to sign. */
export interface KeyGroup {
  threshold: number;
  keys: string[];
}

/** What the bridge contract has for one version of the vault. */
export interface Vault {
  operators: KeyGroup;
  cosigners: KeyGroup;
  /** Blocks until the refund key can take back a deposit nobody has moved. */
  refundAfter: number;
}

export interface DepositTerms {
  /** The bridge contract. Take it from the documentation, never from the API. */
  bridge: string;
  /** Stellar account or contract that receives tkBTC. */
  recipient: string;
  /** Your own `tb1q` address. */
  refundAddress: string;
  salt: number;
  /** Default `signet`. */
  bitcoinNetwork?: BitcoinNetwork;
}

export interface DepositAddressResult {
  address: string;
  /** Hex. Keep it: the refund key needs it to take the deposit back without anybody else. */
  witnessScript: string;
}

export interface CommitTerms {
  /** The contract that credits the deposit: the gateway of a vault, or the Bitcoin bridge. */
  gateway: string;
  /** Stellar account or contract that receives the tokens. */
  recipient: string;
  salt: number;
  /** Of the Stellar network. Default: testnet. */
  passphrase?: string;
}

/** The 32 bytes a deposit address stands for, hex. */
export async function commit({
  gateway,
  recipient,
  salt,
  passphrase = NETWORK_PASSPHRASE,
}: CommitTerms): Promise<string> {
  if (!Number.isInteger(salt) || salt < 0 || salt > 0xffffffff)
    throw new RangeError("salt is not a 32 bit number");
  return toHex(
    await sha256(
      concat(
        utf8(COMMITMENT_TAG),
        await sha256(utf8(passphrase)),
        bigEndian(salt),
        identity(gateway),
        identity(recipient),
      ),
    ),
  );
}

export async function depositAddress(
  terms: DepositTerms,
  vault: Vault,
): Promise<DepositAddressResult> {
  const commitment = fromHex(
    await commit({
      gateway: terms.bridge,
      recipient: terms.recipient,
      salt: terms.salt,
    }),
  );
  const script = concat(
    op(0x63), // OP_IF
    ...multisig(vault.operators),
    op(0xaf), // OP_CHECKMULTISIGVERIFY
    ...multisig(vault.cosigners),
    op(0xae, 0x67, 32), // OP_CHECKMULTISIG OP_ELSE
    commitment,
    op(0x75), // OP_DROP
    number(vault.refundAfter),
    op(0xb2, 0x75, 0x76, 0xa9, 20), // OP_CSV OP_DROP OP_DUP OP_HASH160
    keyHash(terms.refundAddress, terms.bitcoinNetwork),
    op(0x88, 0xac, 0x68), // OP_EQUALVERIFY OP_CHECKSIG OP_ENDIF
  );
  return {
    address: segwitAddress(0, await sha256(script), terms.bitcoinNetwork),
    witnessScript: toHex(script),
  };
}

const op = (...bytes: number[]): Uint8Array => Uint8Array.from(bytes);

function multisig({ threshold, keys }: KeyGroup): Uint8Array[] {
  if (!(threshold >= 1 && threshold <= keys.length))
    throw new RangeError("threshold does not fit the keys");
  return [
    number(threshold),
    ...keys.flatMap((key) => [op(33), fromHex(key)]),
    number(keys.length),
  ];
}

/** Pushes a number in its shortest form, the only one Bitcoin accepts here. */
function number(value: number): Uint8Array {
  if (value <= 16) return op(value && 0x50 + value);
  const bytes: number[] = [];
  for (let rest = value; rest > 0; rest >>>= 8) bytes.push(rest & 0xff);
  if (bytes.at(-1)! & 0x80) bytes.push(0); // The top bit is the sign.
  return op(bytes.length, ...bytes);
}

function bigEndian(value: number): Uint8Array {
  return op(value >>> 24, value >>> 16, value >>> 8, value);
}

/** The kind of a Stellar address, then its 32 bytes, which look the same for both kinds. */
function identity(address: string): Uint8Array {
  const decoded = decodeAddress(address);
  if (!decoded)
    throw new TypeError(`not a Stellar account or contract: ${address}`);
  return concat(op(decoded.kind === "G" ? 0 : 1), decoded.key);
}
