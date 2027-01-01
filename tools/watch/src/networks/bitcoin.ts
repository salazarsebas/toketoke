import { must, type Net, type Reader, Unread, version } from "../read.ts";

/** What the server pays by default for each virtual byte of a payout, `BITCOIN_FEE_RATE`. */
const FEE_RATE = 2;

export async function bitcoin(
  read: Reader,
  net: Net,
  url: string,
  checkpoint: { height: number; hash: string },
): Promise<void> {
  await read.facts("genesis", async () => ({
    genesis: (await net.text(`${url}/block-height/0`)).trim(),
  }));
  // Gone means that the chain was started over, or rewritten below what the light client was set up with.
  await read.facts("checkpoint", async () => {
    const hash = (
      await net.text(`${url}/block-height/${checkpoint.height}`)
    ).trim();
    return {
      checkpoint: hash === checkpoint.hash ? "in the chain" : `now ${hash}`,
    };
  });
  // The bits of a soft fork that miners signal for. One block says little, so it is the most of ten.
  await read.facts("block version", async () => {
    const blocks = (await net.get(`${url}/blocks`)) as { version?: number }[];
    const counts = new Map<number, number>();
    for (const block of blocks) {
      const v = must(block.version, "block version");
      counts.set(v, (counts.get(v) ?? 0) + 1);
    }
    const [most] = [...counts].sort((a, b) => b[1] - a[1]);
    return { "block version": `0x${must(most, "blocks")[0].toString(16)}` };
  });
  // Only mempool.space tells. A plain Esplora server has no such page.
  await read.facts("node", async () => {
    const info = (await net.get(`${url}/v1/backend-info`)) as {
      coreVersion?: string;
    };
    return { "node of the explorer": version(info.coreVersion) };
  });
  await read.facts("relay fee", async () => {
    const fees = (await net.get(`${url}/v1/fees/recommended`)) as {
      minimumFee?: number;
    };
    const least = fees.minimumFee;
    if (typeof least !== "number") throw new Unread("no minimumFee");
    return {
      "our payout fee rate enters the mempool":
        least <= FEE_RATE ? "yes" : `no, the least is ${least} sat/vB`,
    };
  });
}
