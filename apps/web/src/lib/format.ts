import type { Amount } from "toketoke";

/** All decimals, so that amounts line up and nothing looks rounded. */
export function fixed({ units, decimals }: Amount): string {
  // An answer in another shape is not shown, whatever it says.
  if (typeof units !== "bigint" || !Number.isInteger(decimals))
    return "unreadable";
  const sign = units < 0n ? "-" : "";
  const digits = (units < 0n ? -units : units)
    .toString()
    .padStart(decimals + 1, "0");
  const cut = digits.length - decimals;
  return decimals
    ? `${sign}${digits.slice(0, cut)}.${digits.slice(cut)}`
    : sign + digits;
}

/** The same amount counted with other decimals. Only for amounts that lose nothing by it. */
export const rescale = ({ units, decimals }: Amount, to: number): Amount => ({
  units:
    to >= decimals
      ? units * 10n ** BigInt(to - decimals)
      : units / 10n ** BigInt(decimals - to),
  decimals: to,
});

/** Bitcoin counts 8 decimals, tkBTC 7. Sums are made in satoshis. */
export const sats = ({ units, decimals }: Amount): bigint =>
  units * 10n ** BigInt(8 - decimals);
export const btc = (units: bigint): Amount => ({ units, decimals: 8 });

export const count = (n: number): string => Number(n).toLocaleString("en-US");

const MONTHS = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "May",
  "Jun",
  "Jul",
  "Aug",
  "Sep",
  "Oct",
  "Nov",
  "Dec",
];
const two = (n: number) => String(n).padStart(2, "0");

/** UTC everywhere, so two people reading one link see one time. */
export function when(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "unknown time";
  return `${d.getUTCDate()} ${MONTHS[d.getUTCMonth()]} ${d.getUTCFullYear()}, ${two(d.getUTCHours())}:${two(d.getUTCMinutes())} UTC`;
}

export const clock = (at: number | Date): string => {
  const d = new Date(at);
  return `${two(d.getUTCHours())}:${two(d.getUTCMinutes())} UTC`;
};

const plural = (n: number, unit: string) => `${n} ${unit}${n === 1 ? "" : "s"}`;

export function span(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  if (s < 90) return plural(s, "second");
  if (s < 5400) return plural(Math.round(s / 60), "minute");
  if (s < 172800) return plural(Math.round(s / 3600), "hour");
  return plural(Math.round(s / 86400), "day");
}

export const ago = (iso: string, now = Date.now()): string =>
  `${span((now - Date.parse(iso)) / 1000)} ago`;

export const short = (text: string, keep = 6): string =>
  text.length <= keep * 2 + 1
    ? text
    : `${text.slice(0, keep)}…${text.slice(-keep)}`;

export const percent = (basisPoints: number): string =>
  `${(basisPoints / 100).toFixed(2)}%`;
