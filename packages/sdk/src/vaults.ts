// Addresses of the networks that have a vault. Each network is loaded when it is first
// needed, so a page that only moves bitcoin does not carry its hashes and curves.

import { fromHex } from "./bytes.ts";

/** One entry of `routes` in the deployment file. Take it from there, never from the API. */
export interface PinnedRoute {
  asset: string;
  /** CAIP-2. */
  chain: string;
  /** Of the coin on its network. */
  decimals: number;
  /** 32 bytes each as hex: the id of the network and the vault. */
  network: string;
  vault: string;
  /** Contract of the coin, hex. Empty for the native one. */
  coin: string;
  contracts: { gateway: string; token: string };
  /** In units of the token on Stellar, as text. `minimum` is the vault's smallest deposit. */
  rules: { minimum: string };
  /** Solana: `program`. Starknet: `class_hash`. */
  derivation: Record<string, string>;
}

/** How one kind of network writes addresses. An address is 32 bytes, zeros in front. */
export interface Network {
  /** Null when the text is no address of this network, also if only its checksum is wrong. */
  parse: (text: string) => Uint8Array | null;
  show: (address: Uint8Array) => string;
  depositAddress: (route: PinnedRoute, commit: Uint8Array) => Uint8Array;
}

const NETWORKS: Record<string, () => Promise<Network>> = {
  eip155: () => import("./vaults/ethereum.ts"),
  solana: () => import("./vaults/solana.ts"),
  starknet: () => import("./vaults/starknet.ts"),
};

export function network(chain: string): Promise<Network> {
  const load = NETWORKS[chain.slice(0, chain.indexOf(":"))];
  if (!load) throw new RangeError(`not a network this package knows: ${chain}`);
  return load();
}

/** An address of `chain` as the 32 bytes that contracts take. */
export async function parseAddress(
  chain: string,
  text: string,
): Promise<Uint8Array> {
  const address = (await network(chain)).parse(text);
  if (!address?.some((byte) => byte))
    throw new TypeError(`not an address on ${chain}: ${text}`);
  return address;
}

/** Where to send coins for `commit` (hex), as the network writes it. */
export async function vaultAddress(
  route: PinnedRoute,
  commit: string,
): Promise<string> {
  const { depositAddress, show } = await network(route.chain);
  return show(depositAddress(route, fromHex(commit)));
}
