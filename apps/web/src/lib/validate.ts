import {
  type Amount,
  type BitcoinNetwork,
  outputScript,
  parseAddress,
  parseAmount,
  stellarRecipient,
} from "toketoke";

import { rescale } from "./format.ts";
import { NETWORK } from "./network.ts";
import { coins } from "./networks.ts";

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
  // The limits are in the decimals of the chain, which can be more than a person types.
  const { units } = rescale(amount, limits.minimum.decimals);
  if (units < limits.minimum.units)
    return `The smallest transfer is ${coins(limits.minimum)} ${unit}.`;
  if (units > limits.maximum.units)
    return `The largest transfer is ${coins(limits.maximum)} ${unit}.`;
  if (limits.status === "open" && units > limits.available.units)
    return nothingMoves(limits)
      ? `No ${unit} can move right now. Try again later.`
      : `Only ${coins(limits.available)} ${unit} can move right now. Send less, or wait.`;
  return amount;
}

/** Less can move than the smallest transfer. */
export const nothingMoves = (l: Limits): boolean =>
  l.available.units < l.minimum.units;

/** A Stellar secret, a private key or a recovery phrase. Never to be kept or sent. */
export const looksSecret = (v: string): boolean =>
  /^S[A-Z2-7]{55}$/.test(v) ||
  // A Solana key pair. An Ethereum key looks like a Starknet address and cannot be told apart.
  /^[1-9A-HJ-NP-Za-km-z]{86,88}$/.test(v) ||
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

/** `muxed` takes an `M...` address too, which is an account with its memo. */
export function stellarProblem(v: string, muxed = false): string {
  if (v.startsWith("M") && muxed) {
    try {
      stellarRecipient(v);
      return "";
    } catch {
      return "This M address has a typing mistake: its check does not add up.";
    }
  }
  if (v.startsWith("M") && /^M[A-Z2-7]{68}$/.test(v))
    return "This direction does not take M addresses. Use the G address of the account.";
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

const SHAPES = {
  ethereum: {
    shape: /^0x[0-9a-fA-F]{40}$/,
    wrong: "An Ethereum address is 0x and 40 characters of 0 to 9 and a to f.",
    typo: "This address has a typing mistake: its capital letters do not add up.",
  },
  solana: {
    shape: /^[1-9A-HJ-NP-Za-km-z]{32,44}$/,
    wrong:
      "A Solana address is 32 to 44 letters and digits, without 0, O, I and l.",
    typo: "This is not a Solana address: it does not stand for 32 bytes.",
  },
  starknet: {
    shape: /^0x[0-9a-fA-F]{50,64}$/,
    wrong:
      "A Starknet address is 0x and up to 64 characters of 0 to 9 and a to f.",
    typo: "No Starknet address is this large.",
  },
} as const;

/** The recipient of a withdrawal to a network with a vault. */
export async function vaultProblem(
  route: { kind: keyof typeof SHAPES; chain: string; vault: string },
  v: string,
): Promise<string> {
  const { shape, wrong, typo } = SHAPES[route.kind];
  if (/^[GC][A-Z2-7]{55}$/.test(v))
    return "This is a Stellar address. Enter the address on the other network.";
  if (!shape.test(v)) return wrong;
  let word: Uint8Array;
  try {
    word = await parseAddress(route.chain, v);
  } catch {
    return /^0x0+$/.test(v) ? "Nothing can be paid to the zero address." : typo;
  }
  const hex = Array.from(word, (b) => b.toString(16).padStart(2, "0")).join("");
  return hex === route.vault
    ? "This is the vault itself. Enter your own address."
    : "";
}

/** A memo as exchanges give it: a whole number of at most 64 bits. */
export const memoProblem = (v: string): string =>
  /^(0|[1-9]\d{0,19})$/.test(v) && BigInt(v) < 2n ** 64n
    ? ""
    : "A memo is a number, digits only, as the exchange shows it.";
