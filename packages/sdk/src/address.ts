// Native segwit addresses of the Bitcoin test networks (BIP 173 and BIP 350).
import { concat } from "./bytes.ts";
import type { BitcoinNetwork } from "./chains.ts";

const CHARSET = "qpzry9x8gf2tvdw0s3jn54khce6mua7l";
const PREFIXES = { signet: "tb", regtest: "bcrt" } as const;
const BECH32 = 1;
const BECH32M = 0x2bc830a3;

function polymod(values: number[]): number {
  let sum = 1;
  for (const value of values) {
    const top = sum >> 25;
    sum = ((sum & 0x1ffffff) << 5) ^ value;
    [0x3b6a57b2, 0x26508e6d, 0x1ea119fa, 0x3d4233dd, 0x2a1462b3].forEach(
      (generator, i) => {
        if ((top >> i) & 1) sum ^= generator;
      },
    );
  }
  return sum;
}

function prefixOf(network: BitcoinNetwork): {
  prefix: string;
  expanded: number[];
} {
  if (!Object.hasOwn(PREFIXES, network))
    throw new RangeError(
      `not a Bitcoin network this package knows: ${network}`,
    );
  const prefix = PREFIXES[network];
  const codes = [...prefix].map((c) => c.charCodeAt(0));
  return {
    prefix,
    expanded: [...codes.map((c) => c >> 5), 0, ...codes.map((c) => c & 31)],
  };
}

function regroup(
  data: Iterable<number>,
  from: number,
  to: number,
  pad: boolean,
): number[] | null {
  const out: number[] = [];
  let bits = 0;
  let value = 0;
  for (const item of data) {
    value = ((value << from) | item) & 0xfffff;
    bits += from;
    while (bits >= to) {
      bits -= to;
      out.push((value >> bits) & ((1 << to) - 1));
    }
  }
  const rest = (value << (to - bits)) & ((1 << to) - 1);
  if (pad && bits) out.push(rest);
  else if (!pad && (bits >= from || rest)) return null;
  return out;
}

export function segwitAddress(
  version: number,
  program: Uint8Array,
  network: BitcoinNetwork = "signet",
): string {
  const { prefix, expanded } = prefixOf(network);
  const words = [version, ...regroup(program, 8, 5, true)!];
  const checksum =
    polymod([...expanded, ...words, 0, 0, 0, 0, 0, 0]) ^
    (version ? BECH32M : BECH32);
  for (let i = 5; i >= 0; i--) words.push((checksum >> (5 * i)) & 31);
  return `${prefix}1${words.map((word) => CHARSET[word]).join("")}`;
}

function decode(
  address: string,
  network: BitcoinNetwork,
): { version: number; program: Uint8Array } | null {
  const { prefix, expanded } = prefixOf(network);
  const lower = address.toLowerCase();
  if (
    (address !== lower && address !== address.toUpperCase()) ||
    !lower.startsWith(`${prefix}1`)
  )
    return null;
  const words = [...lower.slice(prefix.length + 1)].map((c) =>
    CHARSET.indexOf(c),
  );
  if (words.length < 7 || words.includes(-1)) return null;
  const version = words[0]!;
  if (
    version > 16 ||
    polymod([...expanded, ...words]) !== (version ? BECH32M : BECH32)
  )
    return null;
  const bytes = regroup(words.slice(1, -6), 5, 8, false);
  if (!bytes || bytes.length < 2 || bytes.length > 40) return null;
  if (version === 0 && bytes.length !== 20 && bytes.length !== 32) return null;
  return { version, program: Uint8Array.from(bytes) };
}

/**
 * The output script a payout to this `tb1` address has (`bcrt1` on regtest). Takes P2WPKH, P2WSH and taproot,
 * which is what the bridge can pay among the bech32 forms.
 */
export function outputScript(
  address: string,
  network: BitcoinNetwork = "signet",
): Uint8Array<ArrayBuffer> {
  const found = decode(address, network);
  const payable =
    found &&
    (found.version === 0 ||
      (found.version === 1 && found.program.length === 32));
  if (!payable)
    throw new TypeError(
      `not a ${network} address the bridge can pay: ${address}`,
    );
  const { version, program } = found;
  return concat(
    Uint8Array.of(version && 0x50 + version, program.length),
    program,
  );
}

/** The key hash of an ordinary `tb1q` address. It becomes the way back of a deposit. */
export function keyHash(
  address: string,
  network: BitcoinNetwork = "signet",
): Uint8Array<ArrayBuffer> {
  const found = decode(address, network);
  if (found?.version !== 0 || found.program.length !== 20) {
    throw new TypeError(
      `refund_address has to be an ordinary ${prefixOf(network).prefix}1q address of one key: ${address}`,
    );
  }
  return new Uint8Array(found.program);
}
