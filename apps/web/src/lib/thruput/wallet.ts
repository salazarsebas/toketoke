// A Thruput wallet, by the provider standard of @thruputchain/client. Loaded only on the way
// back.
import {
  addressFromBase58,
  createProviderWalletClient,
  createThruputClient,
  decodeExecution,
  gasAmount,
  hashFromBase58,
  type Invocation,
  parseAddress,
  toBase58,
  toHex0x,
} from "@thruputchain/client";
import {
  discoverWalletProviders,
  parseWalletSession,
  type WalletAccount,
  type WalletProvider,
} from "@thruputchain/client/provider";

import { Bridge } from "./bridge.ts";
import { COIN_GAS, paying } from "./paying.ts";
import type { ThruputSettings } from "./pin.ts";

export type { WalletAccount, WalletProvider };
export const discover = discoverWalletProviders;

const GAS = gasAmount(10_000_000n);
/** For the wallet around the calls. */
const WRAPPER = 2_000_000n;
const PATIENCE = 90_000;

/** What a burn signs: the allowance of the coin for its storage, `burn`, and the end of the allowance. */
function calls(
  pinned: ThruputSettings,
  units: bigint,
  recipient: { kind: bigint; key: Uint8Array },
): Invocation[] {
  const bridge = addressFromBase58(pinned.bridgeAddress);
  return paying(
    bridge,
    BigInt(pinned.storage),
    Bridge.v0_1.burn.invocation(bridge, GAS, {
      units,
      recipient: recipient as never,
    }),
  );
}

/** The second of those calls as a wallet shows it that cannot name it, in hex. */
export function burnCall(
  pinned: ThruputSettings,
  units: bigint,
  recipient: { kind: bigint; key: Uint8Array },
): { selector: string; calldata: string } {
  const [, burn] = calls(pinned, units, recipient) as [
    Invocation,
    Invocation,
    Invocation,
  ];
  return {
    selector: toHex0x(burn.entrypoint),
    calldata: toHex0x(burn.calldata),
  };
}

/** The account has to hold as many of the smallest units of Thruput's coin, free, as the transaction may use. */
export const HELD_FOR_GAS = GAS + 2n * COIN_GAS + WRAPPER;

/** 32 bytes of a Thruput address, written as `Z…` or in base58. */
export function accountBytes(address: string): Uint8Array | null {
  try {
    return new Uint8Array(parseAddress(address));
  } catch {
    return null;
  }
}

export const hexOf = (bytes: Uint8Array): string => toHex0x(bytes).slice(2);

const networkOf = (pinned: ThruputSettings) =>
  toBase58(
    Uint8Array.from(pinned.network.match(/../g)!, (b) => parseInt(b, 16)),
  );

const connectRpc = async (pinned: ThruputSettings) => {
  const client = await createThruputClient({
    cluster: {
      name: "thruput",
      rpcUrl: new URL(pinned.rpc, location.origin).href,
      capabilities: [],
    },
  });
  if (toBase58(client.network.networkHash) !== networkOf(pinned))
    throw new Error(
      "The Thruput node is on another network than this page. Nothing was sent.",
    );
  return client;
};

export async function connect(
  provider: WalletProvider,
  pinned: ThruputSettings,
): Promise<readonly WalletAccount[]> {
  const session = parseWalletSession(
    await provider.request({ method: "connect" }),
  );
  if (session.networkHash !== networkOf(pinned))
    throw new Error(
      "The wallet is on another network. Switch it to the network of this page (Futurenet) and connect again.",
    );
  if (!session.accounts.length) throw new Error("The wallet gave no account.");
  return session.accounts;
}

/** What became of a burn that did not come back with its number. */
export class BurnFailed extends Error {
  constructor(
    message: string,
    /** True when it may still happen, so that it must not be sent again. */
    readonly open: boolean,
  ) {
    super(message);
  }
}

const outcomeOf = (error: unknown): string | undefined =>
  (error as { transaction?: { outcome?: string } })?.transaction?.outcome;

export async function burn(options: {
  pinned: ThruputSettings;
  provider: WalletProvider;
  account: WalletAccount;
  units: bigint;
  recipient: { kind: bigint; key: Uint8Array };
  /** Called with the transaction's hash before anything is sent. */
  onSigned: (hash: string) => void;
}): Promise<{ hash: string; number: string }> {
  const { pinned, provider, account } = options;
  const client = await connectRpc(pinned);
  const wallet = createProviderWalletClient({
    client,
    provider,
    account,
    networkHash: networkOf(pinned),
  });
  let sent: string | null = null;
  try {
    // The page was built with a price, and the bridge says what it takes. The allowance must be exactly that.
    const { value } = await Bridge.v0_1.settings.view({
      client,
      address: addressFromBase58(pinned.bridgeAddress),
    });
    if (value.deposits.burn !== BigInt(pinned.storage))
      throw new Error(
        "The bridge asks another price for storage than this page was built with.",
      );
    const list = calls(pinned, options.units, options.recipient);
    const transaction = await wallet.prepareBatchExecution({
      invocations: list,
      gasLimit: gasAmount(HELD_FOR_GAS),
    });
    const signed = await wallet.signTransaction(transaction);
    options.onSigned(signed.hash);
    sent = signed.hash;
    await wallet.submitTransaction(signed);
    return { hash: signed.hash, number: await numberOf(client, signed.hash) };
  } catch (error) {
    const outcome = outcomeOf(error);
    const why = error instanceof Error ? error.message : "It did not work.";
    if (!sent || outcome === "notSubmitted")
      throw new BurnFailed(`${why} Nothing was burned.`, false);
    if (outcome === "failed")
      throw new BurnFailed(
        "The burn failed on Thruput. Nothing was burned. Check that the account holds enough tkXLM.",
        false,
      );
    throw new BurnFailed(
      "It is not known yet whether the burn happened. Do not burn again.",
      true,
    );
  } finally {
    wallet.dispose();
  }
}

type Client = Awaited<ReturnType<typeof connectRpc>>;

async function numberOf(client: Client, hash: string): Promise<string> {
  const receipt = await client.waitForTransactionReceipt(hashFromBase58(hash), {
    timeoutMs: PATIENCE,
  });
  // Only what `burn`, the middle call, returns is read: the allowance calls around it return nothing needed.
  const skip = { method: { decodeReturn: () => null } };
  const [, number] = decodeExecution(receipt, [
    skip,
    { method: Bridge.v0_1.burn },
    skip,
  ] as never) as unknown as bigint[];
  return String(number);
}

/** The number of a burn that was sent earlier, by its transaction. */
export async function burnNumber(
  pinned: ThruputSettings,
  hash: string,
): Promise<string> {
  try {
    return await numberOf(await connectRpc(pinned), hash);
  } catch (error) {
    if (outcomeOf(error) === "failed")
      throw new BurnFailed("The burn failed. Nothing was burned.", false);
    throw error;
  }
}
