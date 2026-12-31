/** Where the deployment reads Bitcoin from, and the few Bitcoin formats it needs. */

export interface BitcoinSource {
  name: string;
  tipHeight(): Promise<number>;
  blockHash(height: number): Promise<string>;
  /** 80 bytes. */
  header(height: number): Promise<Buffer>;
}

async function get(url: string): Promise<string> {
  const response = await fetch(url, { signal: AbortSignal.timeout(30_000) });
  if (!response.ok) throw new Error(`${url} answered ${response.status}`);
  return (await response.text()).trim();
}

export function esplora(base: string): BitcoinSource {
  const hash = (height: number) => get(`${base}/block-height/${height}`);
  return {
    name: base,
    tipHeight: async () => Number(await get(`${base}/blocks/tip/height`)),
    blockHash: hash,
    header: async (height) =>
      Buffer.from(
        await get(`${base}/block/${await hash(height)}/header`),
        "hex",
      ),
  };
}

/** A node over JSON-RPC, with the credentials in the URL. */
export function bitcoind(url: string): BitcoinSource & {
  call<T = unknown>(
    method: string,
    params?: unknown[],
    wallet?: string,
  ): Promise<T>;
} {
  const target = new URL(url);
  const authorization = `Basic ${btoa(`${target.username}:${target.password}`)}`;
  target.username = "";
  target.password = "";
  async function call<T = unknown>(
    method: string,
    params: unknown[] = [],
    wallet?: string,
  ) {
    const at = wallet ? new URL(`/wallet/${wallet}`, target) : target;
    const response = await fetch(at, {
      method: "POST",
      headers: { authorization, "content-type": "application/json" },
      body: JSON.stringify({ jsonrpc: "1.0", id: 1, method, params }),
      signal: AbortSignal.timeout(60_000),
    });
    const body = (await response.json()) as {
      result: T;
      error: { message: string } | null;
    };
    if (body.error) throw new Error(`${method}: ${body.error.message}`);
    return body.result;
  }
  const blockHash = (height: number) => call<string>("getblockhash", [height]);
  return {
    name: target.host,
    call,
    tipHeight: () => call<number>("getblockcount"),
    blockHash,
    header: async (height) =>
      Buffer.from(
        await call<string>("getblockheader", [await blockHash(height), false]),
        "hex",
      ),
  };
}

/** Blocks in a difficulty period. */
export const PERIOD = 2016;
/** A light client starts from the checkpoint block and the ten before it. */
export const CHECKPOINT_HEADERS = 11;

export interface Checkpoint {
  height: number;
  hash: string;
  startHeight: number;
  /** Hex of the eleven headers, oldest first. */
  headers: string;
  period: { bits: number; first_time: number };
}

const headerTime = (header: Buffer) => header.readUInt32LE(68);
const headerBits = (header: Buffer) => header.readUInt32LE(72);

/** Reads the checkpoint at `height` from every source; all have to say the same. */
export async function readCheckpoint(
  sources: BitcoinSource[],
  height: number,
): Promise<Checkpoint> {
  const read = async (source: BitcoinSource): Promise<Checkpoint> => {
    const startHeight = height - CHECKPOINT_HEADERS + 1;
    const headers: Buffer[] = [];
    for (let at = startHeight; at <= height; at++)
      headers.push(await source.header(at));
    const first = await source.header(height - (height % PERIOD));
    return {
      height,
      hash: await source.blockHash(height),
      startHeight,
      headers: Buffer.concat(headers).toString("hex"),
      period: { bits: headerBits(first), first_time: headerTime(first) },
    };
  };
  const answers = await Promise.all(sources.map(read));
  const [first, ...others] = answers;
  for (const other of others) {
    if (JSON.stringify(other) !== JSON.stringify(first)) {
      throw new Error(`the Bitcoin sources disagree about block ${height}`);
    }
  }
  return first!;
}

/** A height a few blocks deep whose ten predecessors share its difficulty period. */
export function checkpointHeight(tip: number, depth: number): number {
  const height = tip - depth;
  const intoPeriod = height % PERIOD;
  return intoPeriod >= CHECKPOINT_HEADERS - 1
    ? height
    : height - intoPeriod - 1;
}
