/** Our contracts on Thruput, and an account there that pays for calls. */
import {
  addressFromHex,
  assertTransactionSuccess,
  calldata,
  type ContractAddress,
  contractEntrypointID,
  createDefaultWalletBatchInvocation,
  createInvocation,
  createPubkeyAccount,
  createThruputClient,
  createWalletClient,
  Ed25519Signer,
  fromHex0x,
  gasAmount,
  type Invocation,
  isThruputError,
  toHex0x,
  type TransactionReceipt,
} from "@thruputchain/client";

import type { Call } from "../../builder/src/calls.ts";
import { Bridge, ERC20 } from "./bindings/bridge.ts";
import { Stellar } from "./bindings/client.ts";
import { COIN_GAS, paying } from "./paying.ts";

export type Client = Awaited<ReturnType<typeof connect>>;
export type Wallet = ReturnType<typeof wallet>;

/**
 * For one of our calls, the largest of which uses 3.4 million. Thruput has no price for gas, but the account has to have
 * as many of the smallest units of its coin, free, as the transaction may use.
 */
export const GAS = gasAmount(10_000_000n);
/** With the wallet around the call, and the two calls that allow what it costs. */
export const WITH_WALLET = gasAmount(GAS + 2n * COIN_GAS + 2_000_000n);
const PATIENCE = 90_000;

export const connect = (rpc: string) =>
  createThruputClient({
    cluster: { name: "thruput", rpcUrl: rpc, capabilities: ["airdrop"] },
  });

/** `seed` is the hex ed25519 seed of the key file. */
export function wallet(client: Client, seed: string) {
  const signer = Ed25519Signer.fromSeed(Buffer.from(seed, "hex"));
  return createWalletClient({
    client,
    account: createPubkeyAccount({ signer }),
  });
}

/** 32 bytes without `0x`, as our records and Stellar's contracts have them. */
export const hex = (bytes: Uint8Array): string => toHex0x(bytes).slice(2);
export const address = (text: string): ContractAddress =>
  addressFromHex(`0x${text}`);

export type Settings = Awaited<ReturnType<typeof settings>>;

/** What one of the builder's calls takes from `who` now, in the smallest unit of Thruput's coin. */
export async function cost(
  client: Client,
  contracts: Record<Call["contract"], ContractAddress>,
  { rules, trust }: Settings,
  who: ContractAddress,
  call: Call,
): Promise<bigint> {
  const at = { client, address: contracts[call.contract], args: { who } };
  switch (call.stores) {
    case "ledger":
      return trust.ledger;
    case "reading": {
      const ofClient = call.contract === "client";
      const { value } = ofClient
        ? await Stellar.v0_1.progress.view(at)
        : await Bridge.v0_1.progress.view(at);
      if (value !== null) return 0n;
      return ofClient ? trust.reading : rules.deposits.reading;
    }
    case "lock": {
      const held = await ERC20.v0_1.getBalanceOf.view({
        client,
        address: contracts.bridge,
        args: { addr: address(call.recipient!) },
      });
      const { paid, balance } = rules.deposits;
      return held.value === 0n ? paid + balance : paid;
    }
  }
}

/** Sends a call that costs `units`, and waits until it is in a block. Fails if the contract refuses. */
export async function pay(
  from: Wallet,
  contract: ContractAddress,
  units: bigint,
  call: Invocation,
): Promise<TransactionReceipt> {
  const hash = await from.sendInvocation({
    invocation: createDefaultWalletBatchInvocation(from.account.address, {
      invocations: paying(contract, units, call),
      gasLimit: WITH_WALLET,
    }),
  });
  const receipt = await from.waitForTransactionReceipt(hash, {
    timeoutMs: PATIENCE,
  });
  assertTransactionSuccess(receipt);
  return receipt;
}

/** One of the builder's calls. */
export const invocation = (
  contracts: Record<Call["contract"], ContractAddress>,
  call: Call,
): Invocation =>
  createInvocation({
    invoked_address: contracts[call.contract],
    entrypoint: contractEntrypointID(fromHex0x(call.entrypoint)),
    gas_limit: GAS,
    calldata: calldata(fromHex0x(call.calldata)),
  });

/** What the bridge and its client say about themselves. Everything else follows from the address of the bridge. */
export async function settings(client: Client, bridge: ContractAddress) {
  const { value: rules } = await Bridge.v0_1.settings.view({
    client,
    address: bridge,
  });
  const { value: trust } = await Stellar.v0_1.settings.view({
    client,
    address: rules.client,
  });
  return { rules, trust };
}

export const paid = async (
  client: Client,
  bridge: ContractAddress,
  id: string,
): Promise<boolean> =>
  (
    await Bridge.v0_1.paid.view({
      client,
      address: bridge,
      args: { id: Buffer.from(id, "hex") as never },
    })
  ).value;

/** The most that one call could create now. */
export const available = async (
  client: Client,
  bridge: ContractAddress,
): Promise<bigint> =>
  (await Bridge.v0_1.available.view({ client, address: bridge })).value;

export const knows = async (
  client: Client,
  stellar: ContractAddress,
  sequence: number,
): Promise<boolean> =>
  (
    await Stellar.v0_1.ledger.view({
      client,
      address: stellar,
      args: { sequence: BigInt(sequence) },
    })
  ).value !== null;

/** What went wrong, without the calldata that some messages repeat. */
export function reason(error: unknown): string {
  if (!isThruputError(error))
    return (error instanceof Error ? error.message : String(error)).slice(
      0,
      300,
    );
  // Why a transaction was left out of a block is not in the message.
  const last = (error.context as { lastStatus?: object } | undefined)
    ?.lastStatus;
  const why = JSON.stringify(last, (_, value: unknown) =>
    typeof value === "bigint"
      ? String(value)
      : value instanceof Uint8Array
        ? undefined
        : value,
  );
  return `${error.code}: ${error.message} ${why ?? ""}`.slice(0, 600);
}
