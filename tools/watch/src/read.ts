// How a network is read. Every fact is read on its own, so that one that cannot be read hides no other.

export type Value = string | number | string[];
export type Fetch = (url: string, init?: RequestInit) => Promise<Response>;

/** No answer. Never a change. */
export class Unread extends Error {}

/** The network answered and said no. In a rehearsal that is the news. */
export class Refused extends Error {
  readonly code: number;

  constructor(code: number, message: string) {
    super(message);
    this.code = code;
  }
}

/** Codes with which public servers say "later", and the one for a fault of their own. */
const LATER = new Set([-32603, -32005, -32029, -32016, 429]);
const TIMEOUT = 30_000;
const ATTEMPTS = 3;

export interface Net {
  get(url: string): Promise<unknown>;
  text(url: string): Promise<string>;
  bytes(url: string): Promise<Buffer>;
  rpc<T>(url: string, method: string, params?: unknown): Promise<T>;
}

export function net(
  fetcher: Fetch = fetch,
  pause = 2000,
  timeout = TIMEOUT,
): Net {
  async function request(url: string, init: RequestInit): Promise<Buffer> {
    let why = "";
    for (let attempt = 1; attempt <= ATTEMPTS; attempt++) {
      try {
        const response = await fetcher(url, {
          ...init,
          signal: AbortSignal.timeout(timeout),
        });
        const body = Buffer.from(await response.arrayBuffer());
        // Some servers answer a JSON-RPC error with a status of its own.
        if (response.ok || body.includes('"jsonrpc"')) return body;
        why = `HTTP ${response.status}`;
      } catch (error) {
        why = error instanceof Error ? error.message : String(error);
      }
      if (attempt < ATTEMPTS) await Bun.sleep(pause * attempt);
    }
    throw new Unread(why);
  }

  function json(body: Buffer): unknown {
    try {
      return JSON.parse(body.toString()) as unknown;
    } catch {
      throw new Unread("the answer is no JSON");
    }
  }

  return {
    text: async (url) => (await request(url, {})).toString(),
    bytes: (url) => request(url, {}),
    get: async (url) => json(await request(url, {})),
    async rpc<T>(url: string, method: string, params?: unknown) {
      const answer = json(
        await request(url, {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
        }),
      ) as {
        result?: T;
        error?: { code: number; message: string };
      } | null;
      if (answer?.error) {
        const { code, message } = answer.error;
        if (LATER.has(code)) throw new Unread(`${method}: ${message}`);
        throw new Refused(Number(code), `${method}: ${message}`);
      }
      if (answer?.result === undefined)
        throw new Unread(`${method}: no result`);
      return answer.result;
    },
  };
}

export interface Reading {
  facts: Record<string, Value>;
  errors: string[];
  /** What is announced and not yet in force. */
  coming: string[];
}

export class Reader {
  readonly reading: Reading = { facts: {}, errors: [], coming: [] };

  /** Reads some facts. What fails is reported and leaves those facts unread. */
  async facts(
    what: string,
    read: () => Promise<Record<string, Value>>,
  ): Promise<void> {
    try {
      Object.assign(this.reading.facts, await read());
    } catch (error) {
      const why = error instanceof Error ? error.message : String(error);
      this.reading.errors.push(`${what}: ${why}`);
    }
  }

  /** Something we do, played through without sending. A refusal is what we want to hear of. */
  rehearse(
    name: string,
    play: () => Promise<Record<string, Value>>,
  ): Promise<void> {
    return this.facts(name, async () => {
      try {
        return await play();
      } catch (error) {
        if (!(error instanceof Refused)) throw error;
        return { [name]: `refused: ${error.message}` };
      }
    });
  }

  coming(what: string): void {
    this.reading.coming.push(what);
  }
}

/** `1.2.3` of anything that has it, without the commit and the platform, which differ between equal servers. */
export function version(text: unknown): string {
  const found = /\d+\.\d+(\.\d+)?/.exec(String(text));
  if (!found) throw new Unread(`no version in ${String(text).slice(0, 80)}`);
  return found[0];
}

/** A field that has to be there, or else the fact is not read. */
export function must<T>(value: T, what: string): NonNullable<T> {
  if (value === undefined || value === null) throw new Unread(`no ${what}`);
  return value;
}
