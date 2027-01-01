// The few XDR types needed to read our contract's state and to build its arguments.
// The RPC can also answer in JSON, but that schema changes between protocol versions
// and XDR does not, so a check that guards money reads XDR.
import { concat, fromBase64, toBase64, utf8 } from "./bytes.ts";
import { decodeAddress, encodeAddress } from "./strkey.ts";

/** Decoded contract value. Maps with symbol keys become plain `Map`s. */
export type Value =
  | null
  | boolean
  | number
  | bigint
  | string
  | Uint8Array
  | Value[]
  | Map<string, Value>;

function u32(n: number): Uint8Array {
  return new Uint8Array([n >>> 24, n >>> 16, n >>> 8, n]);
}

function opaque(bytes: Uint8Array): Uint8Array {
  return concat(
    u32(bytes.length),
    bytes,
    new Uint8Array((4 - (bytes.length % 4)) % 4),
  );
}

export const scval = {
  symbol: (text: string): Uint8Array => concat(u32(15), opaque(utf8(text))),
  string: (text: string): Uint8Array => concat(u32(14), opaque(utf8(text))),
  bytes: (bytes: Uint8Array): Uint8Array => concat(u32(13), opaque(bytes)),
  vec: (items: Uint8Array[]): Uint8Array =>
    concat(u32(16), u32(1), u32(items.length), ...items),
  u32: (value: number): Uint8Array => concat(u32(3), u32(value)),
  i64: (value: bigint): Uint8Array => {
    const out = new Uint8Array(12);
    const view = new DataView(out.buffer);
    view.setUint32(0, 6);
    view.setBigInt64(4, value);
    return out;
  },
  i128: (value: bigint): Uint8Array => {
    const out = new Uint8Array(20);
    const view = new DataView(out.buffer);
    view.setUint32(0, 10);
    view.setBigInt64(4, value >> 64n);
    view.setBigUint64(12, value & 0xffffffffffffffffn);
    return out;
  },
  address: (address: string): Uint8Array => concat(u32(18), scAddress(address)),
} as const;

function scAddress(address: string): Uint8Array {
  const decoded = decodeAddress(address);
  if (!decoded) throw new TypeError(`not a Stellar address: ${address}`);
  return decoded.kind === "G"
    ? concat(u32(0), u32(0), decoded.key)
    : concat(u32(1), decoded.key);
}

/** The number in an `ScVal` of type i128, base64, or null if it is none. */
export function readI128(value: string): bigint | null {
  const bytes = fromBase64(value);
  if (bytes?.length !== 20) return null;
  const view = new DataView(bytes.buffer);
  if (view.getUint32(0) !== 10) return null;
  return (view.getBigInt64(4) << 64n) | view.getBigUint64(12);
}

/** Ledger key of a contract's instance, or of one of its persistent entries. */
export function contractDataKey(contract: string, key?: Uint8Array): string {
  return toBase64(concat(u32(6), scAddress(contract), key ?? u32(20), u32(1)));
}

class Reader {
  private readonly view: DataView;
  private readonly bytes: Uint8Array;
  private at = 0;

  constructor(bytes: Uint8Array) {
    this.bytes = bytes;
    this.view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  }

  u32(): number {
    const value = this.view.getUint32(this.at);
    this.at += 4;
    return value;
  }

  big(words: 1 | 2, signed: boolean): bigint {
    let value = signed
      ? this.view.getBigInt64(this.at)
      : this.view.getBigUint64(this.at);
    this.at += 8;
    if (words === 2) {
      value = (value << 64n) | this.view.getBigUint64(this.at);
      this.at += 8;
    }
    return value;
  }

  take(length: number): Uint8Array {
    if (this.at + length > this.bytes.length)
      throw new RangeError("XDR ended early");
    const out = this.bytes.slice(this.at, this.at + length);
    this.at += length;
    return out;
  }

  opaque(): Uint8Array {
    const length = this.u32();
    const out = this.take(length);
    this.at += (4 - (length % 4)) % 4;
    return out;
  }

  address(): string {
    const type = this.u32();
    if (type === 0 && this.u32() === 0)
      return encodeAddress("G", this.take(32));
    if (type === 1) return encodeAddress("C", this.take(32));
    throw new RangeError(`address type ${type} is not supported`);
  }

  map(): Map<string, Value> {
    const out = new Map<string, Value>();
    for (let n = this.u32(); n > 0; n--) {
      const key = this.value();
      // Enum keys arrive as a vector such as ["Current"].
      out.set(
        typeof key === "string" ? key : JSON.stringify(key),
        this.value(),
      );
    }
    return out;
  }

  value(): Value {
    const type = this.u32();
    switch (type) {
      case 0:
        return this.u32() === 1;
      case 1:
        return null;
      case 3:
        return this.u32();
      case 4:
        return this.u32() | 0;
      case 5:
      case 7:
      case 8:
        return this.big(1, false);
      case 6:
        return this.big(1, true);
      case 9:
        return this.big(2, false);
      case 10:
        return this.big(2, true);
      case 13:
        return this.opaque();
      case 14:
      case 15:
        return new TextDecoder().decode(this.opaque());
      case 16: {
        if (this.u32() === 0) return null;
        return Array.from({ length: this.u32() }, () => this.value());
      }
      case 17:
        return this.u32() === 0 ? null : this.map();
      case 18:
        return this.address();
      case 19: {
        // Contract instance: skip the executable and return its storage.
        if (this.u32() === 0) this.take(32);
        return this.u32() === 0 ? new Map() : this.map();
      }
      case 20:
        return null;
      default:
        throw new RangeError(`contract value type ${type} is not supported`);
    }
  }
}

/** Value of a `CONTRACT_DATA` ledger entry, after checking it is the entry that was asked for. */
export function decodeContractData(xdr: string, askedKey: string): Value {
  const bytes = fromBase64(xdr);
  const asked = fromBase64(askedKey);
  if (!bytes || !asked) throw new RangeError("not base64");
  // Entry: type, ext, contract, key, durability, value. Key: type, contract, key, durability.
  const body = asked.subarray(4);
  const found = bytes.subarray(8, 8 + body.length);
  if (bytes[3] !== 6 || body.some((byte, i) => byte !== found[i])) {
    throw new RangeError("the RPC answered with a different entry");
  }
  return new Reader(bytes.subarray(8 + body.length)).value();
}
