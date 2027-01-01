/** What a user does: ask the API, pay with a Bitcoin wallet, sign with a Stellar key. */
import { Asset, Keypair, Operation, xdr } from "@stellar/stellar-sdk";

import type { Chain } from "../../../tools/deploy/src/stellar.ts";
import { type Deployment, SERVER } from "./stack.ts";

export const BITCOIN = "bip122:0f9188f13cb7b2c71f2a335e3a4fc328";
export const STELLAR = "stellar:testnet";

export interface Transfer {
  id: string;
  status: string;
  step: string | null;
  reason: string | null;
  final: boolean;
  destination_transaction: { hash: string } | null;
  next_action:
    | { type: "send_to_address"; deposit_address: { address: string } }
    | {
        type: "invoke_stellar_contract";
        contract: string;
        function: string;
        arguments: { name: string; value: string }[];
      }
    | { type: string }
    | null;
}

async function api<T>(path: string, body?: unknown): Promise<T> {
  const response = await fetch(`${SERVER}${path}`, {
    method: body ? "POST" : "GET",
    headers: body ? { "content-type": "application/json" } : {},
    body: body ? JSON.stringify(body) : undefined,
  });
  if (!response.ok)
    throw new Error(`${path}: ${response.status} ${await response.text()}`);
  return (await response.json()) as T;
}

/** A funded account that accepts the asset, unless it should not. */
export async function account(
  chain: Chain,
  deployment: Deployment,
  trusts = true,
) {
  const key = Keypair.random();
  await chain.fund(key.publicKey());
  const asset = new Asset(deployment.asset.code, deployment.asset.issuer);
  const trust = () =>
    chain.send("trustline", Operation.changeTrust({ asset }), [key]);
  if (trusts) await trust();
  return { key, address: key.publicKey(), trust };
}

export const deposit = (
  recipient: string,
  sats: bigint,
  refundAddress: string,
) =>
  api<Transfer>("/v1/transfers", {
    asset: "btc",
    source_chain: BITCOIN,
    destination_chain: STELLAR,
    amount: { units: String(sats), decimals: 8 },
    recipient,
    refund_address: refundAddress,
  });

export const withdrawal = (sender: string, sats: bigint, recipient: string) =>
  api<Transfer>("/v1/transfers", {
    asset: "btc",
    source_chain: STELLAR,
    destination_chain: BITCOIN,
    // Stellar units have seven decimals.
    amount: { units: String(sats / 10n), decimals: 7 },
    sender,
    recipient,
  });

export const transfer = (id: string) => api<Transfer>(`/v1/transfers/${id}`);

/** Signs the contract call the server asks for. */
export async function sign(
  chain: Chain,
  key: Keypair,
  next: Transfer["next_action"],
) {
  if (next?.type !== "invoke_stellar_contract" || !("arguments" in next)) {
    throw new Error(`nothing to sign: ${JSON.stringify(next)}`);
  }
  const call = Operation.invokeContractFunction({
    contract: next.contract,
    function: next.function,
    args: next.arguments.map((a) => xdr.ScVal.fromXdr(a.value, "base64")),
  });
  return chain.send(next.function, call, [key]);
}

/** Waits for a status, with `tick` moving the world meanwhile. */
export async function until(
  id: string,
  status: string,
  tick: () => Promise<unknown> = async () => {},
  seconds = 300,
): Promise<Transfer> {
  const started = Date.now();
  const deadline = started + seconds * 1000;
  let seen = "";
  for (;;) {
    const found = await transfer(id);
    const now = [found.status, found.step, found.reason]
      .filter(Boolean)
      .join(" ");
    if (now !== seen) console.log(`${id}: ${(seen = now)}`);
    if (found.status === status) {
      const waited = Math.round((Date.now() - started) / 1000);
      console.log(`${id}: ${status} after ${waited} s`);
      return found;
    }
    if (found.final || Date.now() > deadline)
      throw new Error(`${id} is ${now}, not ${status}`);
    await tick();
    await Bun.sleep(3000);
  }
}
