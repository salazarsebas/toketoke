// What the recipient's account on Stellar can do, read from Horizon.
import { settings } from "./config.ts";

export type Account =
  | { state: "missing" }
  | { state: "no_trustline" }
  | { state: "ready"; balance: string };

export async function readAccount(
  address: string,
  asset: string,
  signal?: AbortSignal,
): Promise<Account> {
  const response = await fetch(
    `${settings().horizon}/accounts/${encodeURIComponent(address)}`,
    signal ? { signal } : {},
  );
  if (response.status === 404) return { state: "missing" };
  if (!response.ok) throw new Error(`Horizon answered ${response.status}`);
  const { balances } = (await response.json()) as {
    balances: { asset_code?: string; asset_issuer?: string; balance: string }[];
  };
  const [code, issuer] = asset.split(":");
  const line = balances.find(
    (b) => b.asset_code === code && b.asset_issuer === issuer,
  );
  return line
    ? { state: "ready", balance: line.balance }
    : { state: "no_trustline" };
}
