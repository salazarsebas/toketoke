// Is every tkBTC covered? Counts the reserve coin by coin on Bitcoin, and compares it with the
// tokens that exist and the withdrawals that wait to be paid.
//
//   BRIDGE_ID=C... bun count-reserve.ts
//
// The server (API_URL) only says at which addresses to look. A coin counts when the bridge
// contract has it on record and a Bitcoin explorer sees it. A server that lies can hide coins,
// it cannot add any. RPC_URL, HORIZON_URL and BITCOIN_API can be the ones you trust, or yours.
import { Asset, contract, Networks } from "@stellar/stellar-sdk";
import { formatAmount } from "toketoke";

export interface Sources {
  bridge: string;
  api: string;
  rpc: string;
  horizon: string;
  /** An Esplora: mempool.space, blockstream.info or your own. */
  bitcoin: string;
  passphrase: string;
}

export interface Count {
  /** Each coin of the reserve: `txid:vout` and its satoshis. */
  coins: [string, bigint][];
  /** All in satoshis. */
  locked: bigint;
  tokens: bigint;
  owed: bigint;
  covered: boolean;
}

/** What the bridge contract answers. Amounts are satoshis. */
interface Bridge {
  books(): Promise<{ result: { issued: bigint; owed: bigint } }>;
  config(): Promise<{ result: { token: string } }>;
  coin(of: {
    outpoint: Buffer;
  }): Promise<{ result?: { state: number; sats: bigint } }>;
  order(of: { txid: Buffer }): Promise<{ result?: unknown }>;
}

/** The states of a coin that the books count: free, or an input of a payout on record. */
const HELD = [0, 1];
/** A payout is off the books three blocks after it was mined. */
const RECENT = 12;

const inner = (txid: string) => Buffer.from(txid, "hex").reverse();
const encode = (outpoint: string) => {
  const [txid = "", vout] = outpoint.split(":");
  const index = Buffer.alloc(4);
  index.writeUInt32LE(Number(vout));
  return Buffer.concat([inner(txid), index]);
};

async function get<T>(url: string): Promise<T> {
  const response = await fetch(url, { signal: AbortSignal.timeout(20_000) });
  if (!response.ok) throw new Error(`${url} answers ${response.status}`);
  return (await response.json()) as T;
}

/** Everything of the asset that exists, wherever it is, in satoshis. */
async function supply(s: Sources, token: string): Promise<bigint> {
  const { data } = await get<{
    data: { deployments: { reference: string | null }[] }[];
  }>(`${s.api}/v1/assets`);
  const asset = data
    .flatMap((a) => a.deployments)
    .flatMap(({ reference }) => {
      const [code, issuer] = reference?.split(":") ?? [];
      return code && issuer ? [new Asset(code, issuer)] : [];
    })
    .find((a) => a.contractId(s.passphrase) === token);
  if (!asset) throw new Error("the server does not name the bridge's token");
  const { _embedded } = await get<{
    _embedded: { records: Record<string, unknown>[] };
  }>(
    `${s.horizon}/assets?asset_code=${asset.getCode()}&asset_issuer=${asset.getIssuer()}`,
  );
  const [found] = _embedded.records;
  if (!found) return 0n;
  return [
    ...Object.values(found["balances"] as Record<string, string>),
    found["claimable_balances_amount"] as string,
    found["liquidity_pools_amount"] as string,
    found["contracts_amount"] as string,
  ].reduce((sum, text) => sum + BigInt(`${text.replace(".", "")}0`), 0n);
}

/** Coins that Bitcoin and the bridge agree on. */
async function held(s: Sources, bridge: Bridge): Promise<[string, bigint][]> {
  const { data } = await get<{ data: { locked: { addresses: string[] } }[] }>(
    `${s.api}/v1/reserves`,
  );
  const tip = await get<number>(`${s.bitcoin}/blocks/tip/height`);
  const seen = new Map<string, bigint>();
  for (const address of data.flatMap((r) => r.locked.addresses)) {
    const at = `${s.bitcoin}/address/${address}`;
    for (const u of await get<{ txid: string; vout: number; value: number }[]>(
      `${at}/utxo`,
    )) {
      seen.set(`${u.txid}:${u.vout}`, BigInt(u.value));
    }
    // A payout spends its coins a little before the bridge takes them off the books.
    for (const tx of await get<
      {
        txid: string;
        status: { block_height?: number };
        vin: {
          txid: string;
          vout: number;
          prevout: { value: number } | null;
        }[];
      }[]
    >(`${at}/txs`)) {
      if (tip - (tx.status.block_height ?? tip) > RECENT) continue;
      if (!(await bridge.order({ txid: inner(tx.txid) })).result) continue;
      for (const i of tx.vin) {
        if (i.prevout) seen.set(`${i.txid}:${i.vout}`, BigInt(i.prevout.value));
      }
    }
  }
  const coins: [string, bigint][] = [];
  for (const [outpoint, sats] of seen) {
    const { result } = await bridge.coin({ outpoint: encode(outpoint) });
    if (result && HELD.includes(result.state) && result.sats === sats)
      coins.push([outpoint, sats]);
  }
  return coins;
}

export async function countReserve(s: Sources): Promise<Count> {
  const bridge = (await contract.Client.from({
    contractId: s.bridge,
    rpcUrl: s.rpc,
    networkPassphrase: s.passphrase,
    allowHttp: s.rpc.startsWith("http://"),
  })) as unknown as Bridge;
  const { token } = (await bridge.config()).result;
  const due = async () => {
    const { issued, owed } = (await bridge.books()).result;
    return { issued, owed, tokens: await supply(s, token) };
  };
  let before = await due();
  for (let tries = 0; ; tries++) {
    const coins = await held(s, bridge);
    const after = await due();
    // Whatever moved in between would count twice or not at all, and one of the two Stellar
    // servers can be a few seconds behind the other.
    const still =
      before.issued === after.issued &&
      before.owed === after.owed &&
      after.tokens <= after.issued;
    if (still || tries === 5) {
      const { issued, owed } = after;
      const tokens = after.tokens > issued ? after.tokens : issued;
      const locked = coins.reduce((sum, [, sats]) => sum + sats, 0n);
      return { coins, locked, tokens, owed, covered: locked >= tokens + owed };
    }
    before = after;
    await new Promise((done) => setTimeout(done, 3000));
  }
}

if (import.meta.main) {
  const bridge = process.env["BRIDGE_ID"];
  if (!bridge) throw new Error("usage: BRIDGE_ID=C... bun count-reserve.ts");
  const count = await countReserve({
    bridge,
    api: process.env["API_URL"] ?? "http://localhost:8080",
    rpc: process.env["RPC_URL"] ?? "https://soroban-testnet.stellar.org",
    horizon:
      process.env["HORIZON_URL"] ?? "https://horizon-testnet.stellar.org",
    bitcoin: process.env["BITCOIN_API"] ?? "https://mempool.space/signet/api",
    passphrase: Networks.TESTNET,
  });
  const btc = (units: bigint) => `${formatAmount({ units, decimals: 8 })} BTC`;
  for (const [outpoint, sats] of count.coins)
    console.log(`${outpoint}  ${btc(sats)}`);
  console.log(`on Bitcoin           ${btc(count.locked)}`);
  console.log(`tkBTC in existence   ${btc(count.tokens)}`);
  console.log(`withdrawals to pay   ${btc(count.owed)}`);
  console.log(
    count.covered
      ? "COVERED"
      : count.owed > 0n
        ? "SHORT, or a payout was mined and is not off the books yet. Count again in half an hour."
        : "SHORT",
  );
  process.exitCode = count.covered ? 0 : 1;
}
