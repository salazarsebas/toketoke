/** The part of a Bitcoin explorer that examples/count-reserve.ts asks for, from a regtest node. */
import type { bitcoind } from "../../../tools/deploy/src/bitcoin.ts";

/** Blocks that are looked through for the transactions of an address. */
const BLOCKS = 12;

interface Tx {
  txid: string;
  vin: { txid?: string; vout: number }[];
  vout: { value: number; scriptPubKey: { address?: string } }[];
}

const sats = (btc: number) => Math.round(btc * 1e8);

export function esplora(node: ReturnType<typeof bitcoind>) {
  async function utxo(address: string) {
    const { unspents } = await node.call<{
      unspents: { txid: string; vout: number; amount: number }[];
    }>("scantxoutset", ["start", [`addr(${address})`]]);
    const found = [];
    for (const u of unspents) {
      // An explorer leaves out what the mempool spends.
      if (await node.call("gettxout", [u.txid, u.vout, true])) {
        found.push({ txid: u.txid, vout: u.vout, value: sats(u.amount) });
      }
    }
    return found;
  }

  async function txs(address: string) {
    const recent: { tx: Tx; block_height?: number }[] = [];
    for (const txid of await node.call<string[]>("getrawmempool")) {
      recent.push({ tx: await node.call("getrawtransaction", [txid, true]) });
    }
    const tip = await node.tipHeight();
    for (let height = tip; height > tip - BLOCKS; height--) {
      const hash = await node.call("getblockhash", [height]);
      const block = await node.call<{ tx: Tx[] }>("getblock", [hash, 2]);
      recent.push(...block.tx.map((tx) => ({ tx, block_height: height })));
    }
    const found = [];
    for (const { tx, block_height } of recent) {
      const vin = [];
      const touched = tx.vout.map((o) => o.scriptPubKey.address);
      for (const i of tx.vin) {
        if (!i.txid) continue;
        const from = await node.call<Tx>("getrawtransaction", [i.txid, true]);
        const spent = from.vout[i.vout]!;
        touched.push(spent.scriptPubKey.address);
        const prevout = { value: sats(spent.value) };
        vin.push({ txid: i.txid, vout: i.vout, prevout });
      }
      if (touched.includes(address)) {
        found.push({ txid: tx.txid, status: { block_height }, vin });
      }
    }
    return found;
  }

  const server = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    async fetch(request) {
      const { pathname } = new URL(request.url);
      if (pathname === "/blocks/tip/height")
        return Response.json(await node.tipHeight());
      const [, , address = "", what] = pathname.split("/");
      return Response.json(await (what === "utxo" ? utxo : txs)(address));
    },
  });
  return {
    url: `http://127.0.0.1:${server.port}`,
    stop: () => server.stop(true),
  };
}
