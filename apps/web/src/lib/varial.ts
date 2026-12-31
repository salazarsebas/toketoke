// The one wallet this site works with. It was called Freighter until October 2026.
// Loaded only when somebody connects.
import {
  getNetwork,
  isConnected,
  requestAccess,
  signTransaction,
} from "@stellar/varial-sdk";
import { NETWORK_PASSPHRASE } from "toketoke";

import { short } from "./format.ts";

const said = (error: unknown): string =>
  (error as { message?: string } | undefined)?.message ?? "";

/** The account Varial is on, once it is installed, open to this site and on testnet. */
export async function connect(): Promise<string> {
  if (!(await isConnected()).isConnected)
    throw new Error(
      "The Varial wallet, formerly Freighter, was not found in this browser. Install it, then reload this page.",
    );
  const access = await requestAccess();
  if (access.error)
    throw new Error(
      `Varial did not give access: ${said(access.error)} Unlock it and allow this site.`,
    );
  if (!access.address)
    throw new Error(
      "Varial is locked or has no account. Unlock it and try again.",
    );
  const network = await getNetwork();
  if (network.error || network.networkPassphrase !== NETWORK_PASSPHRASE)
    throw new Error(
      "Varial is on another network. Open it, click your account at the top, then Settings and Network, pick Test Net and try again.",
    );
  return access.address;
}

export async function sign(xdr: string, address: string): Promise<string> {
  // The account can have changed since it was connected.
  const current = await connect();
  const moved = (now: string) =>
    new Error(
      `Varial is now on ${short(now)}. Switch it back to ${short(address)}, or start again.`,
    );
  if (current !== address) throw moved(current);
  const result = await signTransaction(xdr, {
    address,
    networkPassphrase: NETWORK_PASSPHRASE,
  });
  if (result.error || !result.signedTxXdr)
    throw new Error(
      `Nothing was signed. ${said(result.error) || "Varial returned no transaction."}`,
    );
  if (result.signerAddress && result.signerAddress !== address)
    throw moved(result.signerAddress);
  return result.signedTxXdr;
}
