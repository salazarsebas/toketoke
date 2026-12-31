// Stellar transactions the user signs. Loaded only when one is about to be made.
import {
  Asset,
  BASE_FEE,
  Operation,
  rpc,
  type Transaction,
  TransactionBuilder,
  xdr,
} from "@stellar/stellar-sdk";
import { NETWORK_PASSPHRASE } from "toketoke";

import { settings } from "./config.ts";
import type { Pending } from "./landing.ts";
import { checkSigned } from "./signed.ts";
import { signWithWallet } from "./wallet.ts";

/** Seconds a signed transaction stays valid. */
const VALID_FOR = 180;

/**
 * "landed" only when Stellar has the transaction. "waiting" when that is not known: it may
 * still be included until its time bound. An error means that nothing moved.
 * `remember` keeps the hash from before it is sent, and drops it when nothing moved.
 */
type Result = "landed" | "waiting";
type Remember = (pending: Pending | null) => void;

async function send(
  source: string,
  operation: ReturnType<typeof Operation.changeTrust>,
  contract: boolean,
  remember: Remember,
): Promise<Result> {
  const server = new rpc.Server(settings().rpc, {
    allowHttp: location.protocol === "http:",
  });
  const account = await server.getAccount(source);
  const built = new TransactionBuilder(account, {
    fee: BASE_FEE,
    networkPassphrase: NETWORK_PASSPHRASE,
  })
    .addOperation(operation)
    .setTimeout(VALID_FOR)
    .build();
  // A contract call is simulated first, which also tells its cost.
  const ready: Transaction = contract
    ? await server.prepareTransaction(built)
    : built;
  const signed = checkSigned(
    ready,
    await signWithWallet(ready.toXDR(), source),
    source,
  );
  const pending: Pending = {
    hash: Array.from(signed.hash(), (byte) =>
      byte.toString(16).padStart(2, "0"),
    ).join(""),
    until: Number(signed.timeBounds?.maxTime),
  };
  remember(pending);
  let result;
  try {
    const sent = await server.sendTransaction(signed);
    if (sent.status === "ERROR" || sent.status === "TRY_AGAIN_LATER") {
      remember(null);
      result = sent.status;
    } else {
      result = (await server.pollTransaction(pending.hash, { attempts: 30 }))
        .status;
    }
  } catch {
    // The answer was lost, not necessarily the transaction.
    return "waiting";
  }
  if (result === "ERROR")
    throw new Error("Stellar refused the transaction. Nothing moved.");
  if (result === "TRY_AGAIN_LATER")
    throw new Error(
      "Stellar is busy and did not take the transaction. Nothing was sent. Try again.",
    );
  if (result === rpc.Api.GetTransactionStatus.FAILED) {
    remember(null);
    throw new Error("The transaction failed on Stellar. Nothing moved.");
  }
  if (result !== rpc.Api.GetTransactionStatus.SUCCESS) return "waiting";
  remember({ ...pending, landed: true });
  return "landed";
}

export const addTrustline = (
  account: string,
  asset: string,
  remember: Remember,
): Promise<Result> => {
  const [code = "", issuer = ""] = asset.split(":");
  return send(
    account,
    Operation.changeTrust({ asset: new Asset(code, issuer) }),
    false,
    remember,
  );
};

export const invoke = (
  source: string,
  contract: string,
  name: string,
  args: string[],
  remember: Remember,
): Promise<Result> =>
  send(
    source,
    Operation.invokeContractFunction({
      contract,
      function: name,
      args: args.map((a) => xdr.ScVal.fromXDR(a, "base64")),
    }),
    true,
    remember,
  );
