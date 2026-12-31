// Is every token covered? Counts the bitcoin reserve coin by coin and asks what each vault
// holds, and compares it with the tokens that exist.
//
//   BRIDGE_ID=C... bun count-reserve.ts
//   DEPLOYMENT=testnet.json bun count-reserve.ts
//
// DEPLOYMENT is the deployment file from the documentation, and counts every route in it. For
// bitcoin the server (API_URL) only says at which addresses to look: a coin counts when the
// bridge contract has it on record and a Bitcoin explorer sees it, so a server that lies can
// hide coins, it cannot add any. A vault is one account, and the server is not asked at all.
// RPC_URL, HORIZON_URL, BITCOIN_API, ETH_RPC_URL, SOL_RPC_URL and STRK_RPC_URL can be the
// ones you trust, or yours.
import { readFileSync } from "node:fs";

import { keccak_256 } from "@noble/hashes/sha3.js";
import { Asset, contract, Networks } from "@stellar/stellar-sdk";
import { formatAmount, type PinnedRoute } from "toketoke";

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
  const { data } = await get<{
    data: { asset: string; locked: { addresses: string[] } }[];
  }>(`${s.api}/v1/reserves`);
  // The server lists the vaults of the other networks too.
  const bitcoin = data.filter((r) => r.asset === "btc");
  const tip = await get<number>(`${s.bitcoin}/blocks/tip/height`);
  const seen = new Map<string, bigint>();
  for (const address of bitcoin.flatMap((r) => r.locked.addresses)) {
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

/** A route as the deployment file has it. */
export type DeployedRoute = PinnedRoute & {
  symbol: string;
  vault_address: string;
  contracts: { issuer: string };
};

/** A call to a public server of the other network. */
async function ask<T>(
  url: string,
  method: string,
  params: unknown,
): Promise<T> {
  const response = await fetch(url, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
    signal: AbortSignal.timeout(20_000),
  });
  const { result, error } = (await response.json()) as {
    result?: T;
    error?: { message: string };
  };
  if (result === undefined)
    throw new Error(`${url} ${method}: ${error?.message ?? response.status}`);
  return result;
}

/** `starknet_keccak` of the name of a function. */
const selector = (name: string) =>
  `0x${(BigInt(`0x${Buffer.from(keccak_256(Buffer.from(name))).toString("hex")}`) % 2n ** 250n).toString(16)}`;

interface SolanaAccount {
  value: { lamports: number; data: [string, string] } | null;
}

const account = (url: string, address: string) =>
  ask<SolanaAccount>(url, "getAccountInfo", [
    address,
    { encoding: "base64", commitment: "confirmed" },
  ]);

/** The coin of a route that an address has, in its smallest unit. */
export async function balance(
  route: DeployedRoute,
  url: string,
  address: string,
): Promise<bigint> {
  if (route.chain.startsWith("eip155:"))
    return BigInt(await ask(url, "eth_getBalance", [address, "latest"]));
  if (route.chain.startsWith("solana:"))
    return BigInt((await account(url, address)).value?.lamports ?? 0);
  const [low = "0x0", high = "0x0"] = await ask<string[]>(
    url,
    "starknet_call",
    {
      request: {
        contract_address: `0x${route.coin}`,
        entry_point_selector: selector("balance_of"),
        calldata: [address],
      },
      block_id: "latest",
    },
  );
  return BigInt(low) + (BigInt(high) << 128n);
}

export interface VaultCount {
  /** Both in units of the token on Stellar. */
  locked: bigint;
  tokens: bigint;
  covered: boolean;
}

/** What the issuer on Stellar says exists, and then what the vault holds. */
export async function countVault(
  route: DeployedRoute,
  s: { rpc: string; node: string; passphrase: string },
): Promise<VaultCount> {
  const issuer = (await contract.Client.from({
    contractId: route.contracts.issuer,
    rpcUrl: s.rpc,
    networkPassphrase: s.passphrase,
    allowHttp: s.rpc.startsWith("http://"),
  })) as unknown as { state(): Promise<{ result: { issued: bigint } }> };
  const tokens = (await issuer.state()).result.issued;
  let held = await balance(route, s.node, route.vault_address);
  if (route.chain.startsWith("solana:")) {
    // What keeps the account alive is nobody's coin.
    const { value } = await account(s.node, route.vault_address);
    const bytes = Buffer.from(value?.data[0] ?? "", "base64").length;
    held -= BigInt(
      await ask<number>(s.node, "getMinimumBalanceForRentExemption", [bytes]),
    );
  }
  const locked = held / 10n ** BigInt(route.decimals - 7);
  return { locked, tokens, covered: locked >= tokens };
}

const PUBLIC_NODES: Record<string, string> = {
  eth: "https://ethereum-sepolia-rpc.publicnode.com",
  sol: "https://api.devnet.solana.com",
  strk: "https://starknet-sepolia-rpc.publicnode.com",
};

if (import.meta.main) {
  const file = process.env["DEPLOYMENT"];
  const deployment = file
    ? (JSON.parse(readFileSync(file, "utf8")) as {
        stellar?: { passphrase: string };
        contracts?: { bridge?: string };
        routes?: DeployedRoute[];
      })
    : {};
  const bridge = process.env["BRIDGE_ID"] ?? deployment.contracts?.bridge;
  const routes = deployment.routes ?? [];
  if (!bridge && !routes.length)
    throw new Error("usage: BRIDGE_ID=C... or DEPLOYMENT=file.json");
  const rpc = process.env["RPC_URL"] ?? "https://soroban-testnet.stellar.org";
  const passphrase = deployment.stellar?.passphrase ?? Networks.TESTNET;
  let covered = true;

  if (bridge) {
    const count = await countReserve({
      bridge,
      api: process.env["API_URL"] ?? "http://localhost:8080",
      rpc,
      horizon:
        process.env["HORIZON_URL"] ?? "https://horizon-testnet.stellar.org",
      bitcoin: process.env["BITCOIN_API"] ?? "https://mempool.space/signet/api",
      passphrase,
    });
    const btc = (units: bigint) =>
      `${formatAmount({ units, decimals: 8 })} BTC`;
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
    covered = count.covered;
  }

  for (const route of routes) {
    const node =
      process.env[`${route.asset.toUpperCase()}_RPC_URL`] ??
      PUBLIC_NODES[route.asset];
    if (!node) throw new Error(`set ${route.asset.toUpperCase()}_RPC_URL`);
    const count = await countVault(route, { rpc, node, passphrase });
    const shown = (units: bigint) =>
      `${formatAmount({ units, decimals: 7 })} ${route.symbol}`;
    console.log(`\nin the ${route.symbol} vault     ${shown(count.locked)}`);
    console.log(`tk${route.symbol} in existence   ${shown(count.tokens)}`);
    console.log(count.covered ? "COVERED" : "SHORT");
    covered &&= count.covered;
  }
  process.exitCode = covered ? 0 : 1;
}
