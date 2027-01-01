import { outputScript } from "./address.ts";
import { concat, fromHex, sha256, toBase64, toHex, utf8 } from "./bytes.ts";
import type { BitcoinNetwork } from "./chains.ts";
import { parseAddress } from "./vaults.ts";
import { scval } from "./xdr.ts";

export interface WithdrawalTerms {
  /** The bridge contract. Take it from the documentation, never from the API. */
  bridge: string;
  /** Stellar address that pays the tkBTC and authorizes the call. */
  owner: string;
  /** tkBTC in its smallest unit (7 decimals), fee included. */
  units: bigint;
  /** `tb1` address that is paid. */
  recipient: string;
  /** 32 bytes as hex. The contract takes each salt of an owner once. */
  salt: string;
  /** Default `signet`. */
  bitcoinNetwork?: BitcoinNetwork;
}

export interface GatewayWithdrawalTerms {
  /** The gateway of the vault. Take it from the documentation, never from the API. */
  gateway: string;
  /** Stellar address that pays the tokens and authorizes the call. */
  owner: string;
  /** Token units (7 decimals), fee included. */
  units: bigint;
  /** The vault's network, as CAIP-2. */
  chain: string;
  /** Address on that network that is paid. */
  recipient: string;
  /** 32 bytes as hex. The contract takes each salt of an owner once. */
  salt: string;
  /** The most the gateway may keep, in token units. A higher fee makes the call fail. */
  maxFee: bigint;
}

/**
 * A contract call for a wallet to sign: `bridge.request(owner, salt, units, script)`, or
 * `gateway.withdraw(owner, salt, units, recipient, max_fee)` for a vault.
 */
export interface ContractCall {
  contract: string;
  function: "request" | "withdraw";
  /** In order. Each value is an `ScVal` in base64 XDR. */
  arguments: {
    name: "owner" | "salt" | "units" | "script" | "recipient" | "max_fee";
    value: string;
  }[];
  /** Id of the withdrawal in that contract, hex. `bridge.cancel` takes it. */
  withdrawalId: string;
}

/** Longest amount an i64 holds. */
const MAX_UNITS = 2n ** 63n - 1n;

function saltBytes(salt: string, units: bigint): Uint8Array {
  const bytes = fromHex(salt);
  if (bytes.length !== 32) throw new RangeError("salt has to be 32 bytes");
  if (units <= 0n || units > MAX_UNITS)
    throw new RangeError("units out of range");
  return bytes;
}

export async function withdrawalRequest(
  terms: WithdrawalTerms,
): Promise<ContractCall> {
  const salt = saltBytes(terms.salt, terms.units);
  const owner = scval.address(terms.owner);
  return {
    contract: terms.bridge,
    function: "request",
    arguments: [
      { name: "owner", value: toBase64(owner) },
      { name: "salt", value: toBase64(scval.bytes(salt)) },
      { name: "units", value: toBase64(scval.i64(terms.units)) },
      {
        name: "script",
        value: toBase64(
          scval.bytes(outputScript(terms.recipient, terms.bitcoinNetwork)),
        ),
      },
    ],
    withdrawalId: await withdrawalId(terms.owner, terms.salt),
  };
}

export async function gatewayWithdrawal(
  terms: GatewayWithdrawalTerms,
): Promise<ContractCall> {
  const salt = saltBytes(terms.salt, terms.units);
  const recipient = await parseAddress(terms.chain, terms.recipient);
  const owner = scval.address(terms.owner);
  if (terms.maxFee < 0n || terms.maxFee >= terms.units)
    throw new RangeError("maxFee has to be below units");
  return {
    contract: terms.gateway,
    function: "withdraw",
    arguments: [
      { name: "owner", value: toBase64(owner) },
      { name: "salt", value: toBase64(scval.bytes(salt)) },
      { name: "units", value: toBase64(scval.i128(terms.units)) },
      { name: "recipient", value: toBase64(scval.bytes(recipient)) },
      { name: "max_fee", value: toBase64(scval.i128(terms.maxFee)) },
    ],
    withdrawalId: await withdrawalId(terms.owner, terms.salt),
  };
}

/** The bridge's id of a withdrawal, from its owner and salt. `bridge.cancel` takes it. */
export async function withdrawalId(
  owner: string,
  salt: string,
): Promise<string> {
  return toHex(await sha256(concat(scval.address(owner), fromHex(salt))));
}

/** The salt of the withdrawal that belongs to a transfer of the API. */
export async function transferSalt(transferId: string): Promise<string> {
  return toHex(await sha256(utf8(transferId)));
}

/** The bridge's id of a deposit, from its Bitcoin transaction as explorers write it. */
export async function depositId(txid: string, vout: number): Promise<string> {
  const outpoint = new Uint8Array(36);
  outpoint.set(fromHex(txid).toReversed());
  new DataView(outpoint.buffer).setUint32(32, vout, true);
  return toHex(await sha256(outpoint));
}
