// Stellar addresses (SEP-23): base32 of version byte, 32-byte key and CRC16-XMODEM.
const ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const VERSION = { G: 48, C: 16 } as const;
const MUXED = 96;

export type AddressKind = keyof typeof VERSION;

function crc16(bytes: Uint8Array): number {
  let crc = 0;
  for (const byte of bytes) {
    crc ^= byte << 8;
    for (let i = 0; i < 8; i++)
      crc = crc & 0x8000 ? ((crc << 1) ^ 0x1021) & 0xffff : (crc << 1) & 0xffff;
  }
  return crc;
}

/** The first `length` bytes of a version byte, a payload and their checksum, or null. */
function decode(address: string, length: number): Uint8Array | null {
  const out = new Uint8Array(length);
  let bits = 0;
  let value = 0;
  let at = 0;
  for (const char of address) {
    const index = ALPHABET.indexOf(char);
    if (index < 0) return null;
    value = ((value << 5) | index) & 0xffff;
    bits += 5;
    if (bits >= 8) {
      bits -= 8;
      out[at++] = value >> bits;
    }
  }
  const crc = crc16(out.subarray(0, length - 2));
  return out[length - 2] === (crc & 0xff) && out[length - 1] === crc >> 8
    ? out
    : null;
}

/** An `M...` address: the account it stands for and the memo inside it. Null if it is none. */
export function decodeMuxed(
  address: string,
): { account: string; memo: bigint } | null {
  if (address.length !== 69 || address[0] !== "M") return null;
  // 69 letters hold one bit more than 43 bytes, and it has to be zero.
  if (ALPHABET.indexOf(address[68]!) & 1) return null;
  const out = decode(address, 43);
  if (!out || out[0] !== MUXED) return null;
  const view = new DataView(out.buffer);
  return {
    account: encodeAddress("G", out.subarray(1, 33)),
    memo: view.getBigUint64(33),
  };
}

/** Returns the raw 32 bytes, or null if this is not a valid `G...` or `C...` address. */
export function decodeAddress(
  address: string,
): { kind: AddressKind; key: Uint8Array<ArrayBuffer> } | null {
  const kind = address[0];
  if (address.length !== 56 || (kind !== "G" && kind !== "C")) return null;
  const out = decode(address, 35);
  if (!out || out[0] !== VERSION[kind]) return null;
  return { kind, key: out.slice(1, 33) };
}

export function encodeAddress(kind: AddressKind, key: Uint8Array): string {
  const raw = new Uint8Array(35);
  raw[0] = VERSION[kind];
  raw.set(key, 1);
  const crc = crc16(raw.subarray(0, 33));
  raw[33] = crc & 0xff;
  raw[34] = crc >> 8;
  let out = "";
  let bits = 0;
  let value = 0;
  for (const byte of raw) {
    value = ((value << 8) | byte) & 0xffff;
    bits += 8;
    while (bits >= 5) {
      bits -= 5;
      out += ALPHABET[(value >> bits) & 31];
    }
  }
  return out;
}
