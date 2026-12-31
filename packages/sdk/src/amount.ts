import type { Amount } from "./types.ts";

/** `parseAmount("0.0015", 8)` is `{ units: 150000n, decimals: 8 }`. Refuses to round. */
export function parseAmount(text: string, decimals: number): Amount {
  const match = /^(\d+)(?:\.(\d+))?$/.exec(text);
  if (!match) throw new RangeError(`not a decimal amount: ${text}`);
  const [, whole = "", fraction = ""] = match;
  if (fraction.length > decimals)
    throw new RangeError(`${text} has more than ${decimals} decimals`);
  return { units: BigInt(whole + fraction.padEnd(decimals, "0")), decimals };
}

/** Decimals of every token on Stellar. */
const STELLAR_DECIMALS = 7;

/**
 * The same amount in units of the token on Stellar, which is what gateway and vault count in.
 * Refuses a part of a unit.
 */
export function stellarUnits({ units, decimals }: Amount): bigint {
  const size = 10n ** BigInt(decimals - STELLAR_DECIMALS);
  if (units % size)
    throw new RangeError(`no whole number of units of ${size} each`);
  return units / size;
}

/** `formatAmount({ units: 150000n, decimals: 8 })` is `"0.0015"`. */
export function formatAmount({ units, decimals }: Amount): string {
  const digits = units.toString().padStart(decimals + 1, "0");
  const cut = digits.length - decimals;
  const fraction = digits.slice(cut).replace(/0+$/, "");
  return fraction
    ? `${digits.slice(0, cut)}.${fraction}`
    : digits.slice(0, cut);
}
