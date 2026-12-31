import type { APIRequestContext, Page } from "@playwright/test";
import { Networks, TransactionBuilder } from "@stellar/stellar-sdk";

import { type Faults, type Json, WALLET } from "../mock/data.ts";

export const control = async (
  request: APIRequestContext,
  path: "reset" | "faults" | "advance",
  data: Partial<Faults> | Json = {},
) =>
  (await request.post(`/__mock/${path}`, { data })).json() as Promise<{
    sent: string;
  }>;

/** How the fake extension misbehaves. Tests can change it while the page is open. */
export interface Extension {
  refuse?: boolean;
  locked?: boolean;
  network?: string;
  address?: string;
  /** What it sends back instead of the signed transaction. */
  tamper?: "unsigned" | "other";
}

/**
 * Answers the page the way the Varial extension does, and signs with the test key.
 * Its messages still carry the old name of the wallet, Freighter.
 */
export async function varial(
  page: Page,
  extension: Extension = {},
  key = WALLET,
): Promise<Extension> {
  const state: Extension = {
    network: Networks.TESTNET,
    address: key.publicKey(),
    ...extension,
  };
  await page.exposeFunction("fakeWallet", (type: string, xdr?: string) => {
    const address = state.locked ? "" : state.address!;
    if (type === "REQUEST_ACCESS" || type === "REQUEST_PUBLIC_KEY")
      return { publicKey: address };
    if (type === "REQUEST_NETWORK_DETAILS")
      return {
        networkDetails: { network: "X", networkPassphrase: state.network },
      };
    if (type !== "SUBMIT_TRANSACTION")
      return { isConnected: true, isAllowed: true };
    if (state.refuse)
      return {
        apiError: { code: -4, message: "The user rejected this request." },
      };
    const tx = TransactionBuilder.fromXDR(xdr!, Networks.TESTNET);
    if (state.tamper === "other") {
      const other = TransactionBuilder.cloneFrom(tx as never, {
        fee: "999999",
      }).build();
      other.sign(key);
      return { signedTransaction: other.toXDR(), signerAddress: address };
    }
    if (state.tamper !== "unsigned") tx.sign(key);
    return { signedTransaction: tx.toXDR(), signerAddress: address };
  });
  await page.addInitScript(() => {
    const w = window as unknown as {
      freighter: boolean;
      fakeWallet: (type: string, xdr?: string) => Promise<object>;
    };
    w.freighter = true;
    window.addEventListener("message", (event) => {
      const data = event.data as {
        source?: string;
        type: string;
        messageId?: number;
        transactionXdr?: string;
      };
      if (data?.source !== "FREIGHTER_EXTERNAL_MSG_REQUEST") return;
      void w.fakeWallet(data.type, data.transactionXdr).then((answer) =>
        window.postMessage(
          {
            source: "FREIGHTER_EXTERNAL_MSG_RESPONSE",
            messagedId: data.messageId,
            ...answer,
          },
          location.origin,
        ),
      );
    });
  });
  return state;
}

/** Errors a page must not have, the content security policy included. */
export function watch(page: Page): string[] {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  page.on("console", (message) => {
    if (
      message.type() === "error" &&
      !/Failed to load resource/.test(message.text())
    )
      errors.push(message.text());
  });
  return errors;
}
