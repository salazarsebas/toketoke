// The Stellar side. Loaded only when it is needed, as it brings the Stellar SDK.
import {
  Address,
  Contract,
  nativeToScVal,
  rpc,
  StrKey,
  xdr,
} from "@stellar/stellar-sdk";

import { readAccount } from "../account.ts";
import { settings } from "../config.ts";

const hex = (bytes: Uint8Array) =>
  Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");

/** The arguments of `escrow.lock`, and the id it will return: the hash of the owner and the salt. */
export async function lockCall(options: {
  owner: string;
  units: bigint;
  /** 32 bytes: the account on Thruput. */
  recipient: Uint8Array;
  maxFee: bigint;
  salt?: Uint8Array;
}): Promise<{ id: string; args: string[] }> {
  const salt = options.salt ?? crypto.getRandomValues(new Uint8Array(32));
  const owner = new Address(options.owner).toScVal();
  const hashed = new Uint8Array([...owner.toXDR(), ...salt]);
  const id = hex(new Uint8Array(await crypto.subtle.digest("SHA-256", hashed)));
  const bytes = (b: Uint8Array) => xdr.ScVal.scvBytes(b);
  const i128 = (v: bigint) => nativeToScVal(v, { type: "i128" });
  return {
    id,
    args: [
      owner,
      bytes(salt),
      i128(options.units),
      bytes(options.recipient),
      i128(options.maxFee),
    ].map((v) => v.toXDR("base64")),
  };
}

/** The recipient of a burn, as the bridge takes it. */
export function burnRecipient(address: string): {
  kind: bigint;
  key: Uint8Array;
} {
  return address.startsWith("C")
    ? { kind: 1n, key: new Uint8Array(StrKey.decodeContract(address)) }
    : { kind: 0n, key: new Uint8Array(StrKey.decodeEd25519PublicKey(address)) };
}

/** The escrow pays only what exists, and the bridge on Thruput cannot look. */
export async function exists(address: string): Promise<boolean> {
  if (address.startsWith("G"))
    return (await readAccount(address, "")).state !== "missing";
  const server = new rpc.Server(settings().rpc, {
    allowHttp: location.protocol === "http:",
  });
  const { entries } = await server.getLedgerEntries(
    new Contract(address).getFootprint(),
  );
  return entries.length > 0;
}
