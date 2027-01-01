// Addresses of the networks that have a vault. Each network is loaded when it is first
// needed, so a page that only moves bitcoin does not carry its hashes and curves.

import { concat, fromHex, toHex } from "./bytes.ts";
import { commit } from "./deposit.ts";
import { decodeMuxed } from "./strkey.ts";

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
  /** The call with which `refund` takes back what waits at the address of `commit`. */
  refund: (
    route: PinnedRoute,
    inner: Uint8Array,
    refund: Uint8Array,
    commit: Uint8Array,
  ) => RefundCall;
}

/**
 * What the wallet of the refund address has to send, in the form that wallets of the
 * network take: Ethereum `eth_sendTransaction`, Starknet `wallet_addInvokeTransaction`,
 * Solana one instruction of a transaction that this address pays and signs.
 */
export type RefundCall =
  | { to: string; data: string }
  | { contractAddress: string; entrypoint: "refund"; calldata: string[] }
  | {
      programId: string;
      keys: { pubkey: string; isSigner: boolean; isWritable: boolean }[];
      /** Base64. */
      data: string;
    };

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

const U64 = 2n ** 64n;

/**
 * Whom a recipient and memo name: an `M...` address is its account with its memo. A memo
 * tells the customers of one account apart, so only a classic account takes one.
 */
export function stellarRecipient(
  recipient: string,
  memo?: string,
): { to: string; memo: bigint | null } {
  const muxed = decodeMuxed(recipient);
  if (muxed) {
    if (memo !== undefined)
      throw new RangeError("an M address has its memo in itself, send no memo");
    return { to: muxed.account, memo: muxed.memo };
  }
  if (recipient.startsWith("M"))
    throw new TypeError(`not a Stellar address: ${recipient}`);
  if (memo === undefined) return { to: recipient, memo: null };
  if (!/^(0|[1-9]\d{0,19})$/.test(memo) || BigInt(memo) >= U64)
    throw new RangeError("a memo is a whole number of 64 bits, in decimals");
  if (!recipient.startsWith("G"))
    throw new RangeError("only a classic account takes a memo");
  return { to: recipient, memo: BigInt(memo) };
}

export interface VaultCommitTerms {
  /** The gateway of the vault. Take it from the documentation, never from the API. */
  gateway: string;
  /** Stellar account, contract or `M...` address that receives the tokens. */
  recipient: string;
  /** For a classic account that an exchange shares: a decimal number of 64 bits. */
  memo?: string;
  salt: number;
  /** The vault's network, as CAIP-2. */
  chain: string;
  /** Address on that network that can take the coins back. You have to be able to sign with it. */
  refundAddress: string;
  /** Of the Stellar network. Default: testnet. */
  passphrase?: string;
}

/** What a deposit address of a vault stands for. Words are hex. */
export interface VaultCommit {
  /** Recipient, salt and memo. */
  inner: string;
  /** The refund address as 32 bytes. */
  refund: string;
  /** `keccak256(inner || refund)`, which the address is made from. */
  commit: string;
  /** In decimals, null without one. */
  memo: string | null;
}

/** Keccak comes with the first network, so that a page that only moves bitcoin does not carry it. */
const keccak = async (data: Uint8Array) =>
  (await import("@noble/hashes/sha3.js")).keccak_256(data);

export async function vaultCommit(
  terms: VaultCommitTerms,
): Promise<VaultCommit> {
  const { to, memo } = stellarRecipient(terms.recipient, terms.memo);
  let inner = fromHex(
    await commit({
      gateway: terms.gateway,
      recipient: to,
      salt: terms.salt,
      ...(terms.passphrase && { passphrase: terms.passphrase }),
    }),
  );
  if (memo !== null) {
    const bytes = new Uint8Array(8);
    new DataView(bytes.buffer).setBigUint64(0, memo);
    inner = new Uint8Array(
      await crypto.subtle.digest("SHA-256", concat(inner, bytes)),
    );
  }
  const refund = await parseAddress(terms.chain, terms.refundAddress);
  return {
    inner: toHex(inner),
    refund: toHex(refund),
    commit: toHex(await keccak(concat(inner, refund))),
    memo: memo === null ? null : String(memo),
  };
}

/**
 * The call that takes back what waits at a deposit address, built from the pinned route and
 * your own values. `inner` and `refund` (hex) are those of `vaultCommit`. It needs no
 * server and no permission, and works for as long as nothing was swept.
 */
export async function refundCall(
  route: PinnedRoute,
  { inner, refund }: Pick<VaultCommit, "inner" | "refund">,
): Promise<RefundCall> {
  const words = [fromHex(inner), fromHex(refund)] as const;
  if (words.some((w) => w.length !== 32))
    throw new RangeError("inner and refund are 32 bytes each");
  const commitment = await keccak(concat(...words));
  return (await network(route.chain)).refund(route, ...words, commitment);
}
