// A Thruput wallet for tests: it announces itself by the provider standard of
// @thruputchain/client and signs with a key that protects nothing.
import { createHash } from "node:crypto";

import type { Page } from "@playwright/test";
import {
  createPubkeyAccount,
  deserializeTransaction,
  Ed25519Signer,
  serializeSignedTransaction,
  signTransaction,
  toBase58,
  toHex0x,
} from "@thruputchain/client";

import { THRUPUT } from "../mock/thruput.ts";

const signer = Ed25519Signer.fromSeed(
  createHash("sha256").update("toketoke mock thruput wallet").digest(),
);
export const ACCOUNT = createPubkeyAccount({ signer });
export const ADDRESS = toBase58(ACCOUNT.address);

const networkBytes = Uint8Array.from(Buffer.from(THRUPUT.network, "hex"));

export interface ThruputWallet {
  /** What the page asked of it, by method. */
  asked: string[];
  /** The transaction it was last given to sign, and what it was sent, in hex. */
  signed: string;
  submitted: string;
  /** How it misbehaves. Tests can change it while the page is open. */
  refuse?: boolean;
  otherNetwork?: boolean;
  /** It cannot sign several calls as one. */
  single?: boolean;
  /** Submitting fails after the transaction left. */
  lose?: boolean;
}

export async function thruputWallet(page: Page): Promise<ThruputWallet> {
  const state: ThruputWallet = { asked: [], signed: "", submitted: "" };
  await page.exposeFunction(
    "fakeThruput",
    async (method: string, params?: Record<string, string>) => {
      state.asked.push(method);
      const network = state.otherNetwork
        ? toBase58(ACCOUNT.address)
        : toBase58(networkBytes);
      const session = {
        networkHash: network,
        accounts: [
          {
            address: ADDRESS,
            publicKey: toBase58(signer.publicKey.ed25519),
            nonce: "0",
          },
        ],
      };
      if (method === "connect" || method === "getSession")
        return { result: session };
      if (method === "getCapabilities")
        return {
          result: {
            account: ADDRESS,
            networkHash: network,
            atomicBatch: state.single ? null : { maxCalls: 16 },
          },
        };
      if (method === "signTransaction") {
        if (state.refuse)
          return { error: { code: 4001, message: "Rejected in the wallet" } };
        state.signed = params!.transaction!;
        const unsigned = Buffer.from(state.signed.slice(2), "hex");
        const signed = await signTransaction(
          deserializeTransaction(unsigned),
          [{ signer, publicKeyId: 0n }],
          networkBytes as never,
        );
        return {
          result: {
            signedTransaction: toHex0x(serializeSignedTransaction(signed)),
            hash: toBase58(createHash("sha256").update(unsigned).digest()),
          },
        };
      }
      if (method === "submitTransaction") {
        state.submitted = params!.signedTransaction!;
        if (state.lose)
          return { error: { code: 4900, message: "The wallet lost its node" } };
        return {
          result: {
            hash: toBase58(
              createHash("sha256")
                .update(Buffer.from(state.signed.slice(2), "hex"))
                .digest(),
            ),
          },
        };
      }
      return { error: { code: 4200, message: "Unsupported" } };
    },
  );
  await page.addInitScript(() => {
    const w = window as unknown as {
      fakeThruput: (
        method: string,
        params?: unknown,
      ) => Promise<{ result?: unknown; error?: object }>;
    };
    const provider = Object.freeze({
      info: { id: "test.wallet", name: "Test Wallet", version: "2.0.0" },
      supportedMethods: ["getCapabilities"],
      async request({ method, params }: { method: string; params?: unknown }) {
        const answer = await w.fakeThruput(method, params);
        if (answer.error)
          throw Object.assign(new Error("wallet"), answer.error);
        return answer.result;
      },
      on: () => () => {},
    });
    const announce = () =>
      window.dispatchEvent(
        new CustomEvent("thruput:announceProvider", { detail: provider }),
      );
    window.addEventListener("thruput:requestProvider", announce);
  });
  return state;
}
