// The way back of a deposit: what has to be kept to take it back without toketoke.
import { sha256 } from "@noble/hashes/sha2";
import { outputScript, segwitAddress } from "toketoke";

import { BITCOIN_NAME, NETWORK } from "./network.ts";

export const TOOL =
  "https://github.com/salazarsebas/toketoke/blob/main/examples/take-back.ts";

interface Group {
  threshold: number;
  total: number;
}

export interface Recovery {
  address: string;
  witnessScript: string;
  refundAddress: string;
  /** Not known when the data came from the server: then only the script has them. */
  refundAfter?: number;
  operators?: Group;
  cosigners?: Group;
}

const hex = (bytes: Uint8Array) =>
  Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");

/**
 * The server's witness script, for a browser that keeps no copy of its own. It has to end in
 * the refund branch of the return address's key. The deposit address is computed from it, and
 * the person compares it with the one they paid.
 */
export function serverRecovery(
  witnessScript: string,
  refundAddress: string,
): Recovery | null {
  let back: string;
  try {
    const script = outputScript(refundAddress, NETWORK);
    if (script.length !== 22) return null;
    back = hex(script.subarray(2));
  } catch {
    return null;
  }
  // OP_CSV OP_DROP OP_DUP OP_HASH160 <key hash> OP_EQUALVERIFY OP_CHECKSIG OP_ENDIF
  if (
    !/^63(?:[0-9a-f]{2})+$/.test(witnessScript) ||
    !witnessScript.endsWith(`b27576a914${back}88ac68`)
  )
    return null;
  const bytes = Uint8Array.from(witnessScript.match(/../g)!, (b) =>
    parseInt(b, 16),
  );
  return {
    address: segwitAddress(0, sha256(bytes), NETWORK),
    witnessScript,
    refundAddress,
  };
}

const of = (group: Group) => `${group.threshold} of ${group.total}`;

export function recoveryFile(
  id: string,
  r: Recovery,
  link = `id ${id}`,
): string {
  return [
    `toketoke recovery details, ${BITCOIN_NAME}`,
    "",
    `Transfer:        ${link}`,
    `Deposit address: ${r.address}`,
    `Return address:  ${r.refundAddress}`,
    `Witness script:  ${r.witnessScript}`,
    "",
    r.refundAfter === undefined
      ? "These details came from the server. They are right only if the deposit address above is\nthe one you paid. The key of the return address can then take the deposit back."
      : `If the deposit is never credited, the key of the return address can take it back after ${r.refundAfter.toLocaleString("en-US")} Bitcoin\nblocks, without toketoke.`,
    r.operators && r.cosigners
      ? `Moving it to the bridge needs ${of(r.operators)} operators and ${of(r.cosigners)} co-signers.`
      : "",
    "Ordinary wallets do not know this script. Use the take-back tool with this file and your key:",
    TOOL,
    "",
  ].join("\n");
}
