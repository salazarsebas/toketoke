/** Encodes arguments the way contracts on Thruput read them: XDR without padding, and with short numbers. */

/** Unsigned, in the shortest of the five forms. Any longer one is invalid. */
export function number(value: number | bigint): Buffer {
  const n = BigInt(value);
  if (n < 0n || n >= 1n << 64n) throw new Error(`${n} is not a u64`);
  if (n < 63n) return Buffer.from([Number(n)]);
  const size = [1, 2, 4, 8].find((s) => n < 1n << BigInt(8 * s))!;
  const bytes = Buffer.alloc(1 + size);
  bytes[0] = (Math.log2(size) << 6) | 63;
  for (let i = 0; i < size; i++)
    bytes[1 + i] = Number((n >> BigInt(8 * i)) & 0xffn);
  return bytes;
}

export const flag = (value: boolean): Buffer => Buffer.from([value ? 1 : 0]);

export const bytes = (value: Uint8Array): Buffer =>
  Buffer.concat([number(value.length), value]);

export const list = (values: Uint8Array[]): Buffer =>
  Buffer.concat([number(values.length), ...values.map(bytes)]);
