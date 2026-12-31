// What became of a transaction that was sent. Asks the RPC itself, without loading the
// Stellar SDK for one question.
export interface Pending {
  hash: string;
  /** Unix seconds after which the transaction can no longer be included. */
  until: number;
  landed?: boolean;
}

export type Landing = "landed" | "failed" | "expired" | "waiting";

export async function look(
  { hash, until }: Pending,
  rpc: string,
): Promise<Landing> {
  try {
    const response = await fetch(rpc, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        jsonrpc: "2.0",
        id: 1,
        method: "getTransaction",
        params: { hash },
      }),
    });
    const { result } = (await response.json()) as {
      result?: { status: string; latestLedgerCloseTime?: string };
    };
    if (result?.status === "SUCCESS") return "landed";
    if (result?.status === "FAILED") return "failed";
    // The ledger's clock, not this machine's.
    return Number(result?.latestLedgerCloseTime) > until
      ? "expired"
      : "waiting";
  } catch {
    return "waiting";
  }
}
