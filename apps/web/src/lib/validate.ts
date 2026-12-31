import {
  type Amount,
  type BitcoinNetwork,
  outputScript,
  parseAmount,
} from "toketoke";

import { fixed } from "./format.ts";
import { NETWORK } from "./network.ts";

export interface Limits {
  status: "open" | "paused";
  minimum: Amount;
  maximum: Amount;
  available: Amount;
}

/** What a person typed, as an amount, or the sentence that says what is wrong with it. */
export function readAmount(
  text: string,
  decimals: number,
  unit: string,
  limits?: Limits,
): Amount | string {
  let amount: Amount;
  try {
    amount = parseAmount(text.trim().replace(",", "."), decimals);
  } catch {
    return `Enter an amount in ${unit} with up to ${decimals} decimals, for example 0.001.`;
  }
  if (amount.units <= 0n) return "Enter an amount above zero.";
  if (!limits) return amount;
  if (amount.units < limits.minimum.units)
    return `The smallest transfer is ${fixed(limits.minimum)} ${unit}.`;
  if (amount.units > limits.maximum.units)
    return `The largest transfer is ${fixed(limits.maximum)} ${unit}.`;
  if (limits.status === "open" && amount.units > limits.available.units)
    return `The limits leave ${fixed(limits.available)} ${unit} right now. Send less, or wait.`;
  return amount;
}

/** A Stellar secret, a Bitcoin private key or a recovery phrase. Never to be kept or sent. */
export const looksSecret = (v: string): boolean =>
  /^S[A-Z2-7]{55}$/.test(v) ||
  /^([59][1-9A-HJ-NP-Za-km-z]{50}|[KLc][1-9A-HJ-NP-Za-km-z]{51})$/.test(v) ||
  v.split(/\s+/).length > 11;

const BASE32 = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/** Version byte and CRC16 of a `G` or `C` address. */
function strkey(address: string): boolean {
  const bytes: number[] = [];
  let bits = 0;
  let value = 0;
  for (const letter of address) {
    value = ((value << 5) | BASE32.indexOf(letter)) & 0xfffff;
    bits += 5;
    if (bits >= 8) bytes.push((value >> (bits -= 8)) & 0xff);
  }
  let crc = 0;
  for (const byte of bytes.slice(0, -2)) {
    crc ^= byte << 8;
    for (let i = 0; i < 8; i++)
      crc = (crc & 0x8000 ? (crc << 1) ^ 0x1021 : crc << 1) & 0xffff;
  }
  return (
    bytes.length === 35 && bytes[33] === (crc & 0xff) && bytes[34] === crc >> 8
  );
}

export function stellarProblem(v: string): string {
  if (/^(tb1|bcrt1|bc1|[13mn2][a-km-zA-HJ-NP-Z1-9]{25,})/.test(v))
    return "This is a Bitcoin address. The recipient has to be on Stellar.";
  if (!/^[GC][A-Z2-7]*$/.test(v))
    return "A Stellar address starts with G for an account or C for a contract.";
  if (v.length !== 56)
    return `This address has ${v.length} characters. A Stellar address has 56.`;
  return strkey(v)
    ? ""
    : "This address has a typing mistake: its check does not add up.";
}

/** `refund` asks for the one kind of address that can be a way back: an ordinary `tb1q` one. */
export function bitcoinProblem(
  v: string,
  refund = false,
  network: BitcoinNetwork = NETWORK,
): string {
  const prefix = network === "regtest" ? "bcrt1" : "tb1";
  if (/^[GC][A-Z2-7]{50,}$/.test(v))
    return `This is a Stellar address. Enter a Bitcoin ${network} address.`;
  if (/^(bc1|[13])/i.test(v))
    return `This address is on Bitcoin mainnet. Use a ${network} address, which starts with ${prefix}.`;
  if (!v.toLowerCase().startsWith(prefix))
    return `Use a ${network} address that starts with ${prefix}.`;
  let script: Uint8Array;
  try {
    script = outputScript(v, network);
  } catch {
    return "This address has a typing mistake, or it is of a kind the bridge cannot pay.";
  }
  if (
    refund &&
    !(script[0] === 0 && script.length === 22 && v === v.toLowerCase())
  )
    return `The way back needs an ordinary address of one key: lower case, starts with ${prefix}q, ${prefix.length + 39} characters.`;
  return "";
}
