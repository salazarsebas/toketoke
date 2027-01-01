import { base58, base64 } from "@scure/base";

import { must, type Net, type Reader, Unread } from "../read.ts";

const FEATURES = "Feature111111111111111111111111111111111111";
const SYSTEM = "11111111111111111111111111111111";
/** The smallest payout of the route in lamports: its `withdrawal_minimum`, less the smallest fee. */
export interface Payout {
  program: string;
  lamports: bigint;
}

/** A transaction that is only ever simulated: one instruction, one signature of zeros and no recent block. */
export function unsigned(
  payer: string,
  writable: string[],
  program: string,
  data: Uint8Array,
): string {
  const keys = [payer, ...writable, program].map((key) => base58.decode(key));
  const accounts = writable.length
    ? [0, ...writable.map((_, i) => i + 1)]
    : [0];
  const bytes = [
    1, // signatures
    ...new Uint8Array(64),
    1, // signers
    0, // read-only signers
    1, // read-only others: the program
    keys.length,
    ...keys.flatMap((key) => [...key]),
    ...new Uint8Array(32),
    1, // instructions
    keys.length - 1,
    accounts.length,
    ...accounts,
    data.length,
    ...data,
  ];
  return base64.encode(new Uint8Array(bytes));
}

interface Transaction {
  transaction?: { message?: { accountKeys?: string[] } };
}

export async function solana(
  read: Reader,
  net: Net,
  url: string,
  { program, lamports }: Payout,
): Promise<void> {
  await read.facts("genesis", async () => ({
    genesis: await net.rpc<string>(url, "getGenesisHash"),
  }));
  await read.facts("version", async () => {
    const got = await net.rpc<{
      "solana-core"?: string;
      "feature-set"?: number;
    }>(url, "getVersion");
    return {
      "solana-core": must(got["solana-core"], "solana-core"),
      "feature set of the software": must(got["feature-set"], "feature-set"),
    };
  });
  // A feature account holds no slot while it waits, and the slot it came into force at afterwards.
  await read.facts("features", async () => {
    const accounts = await net.rpc<
      { pubkey: string; account: { data: [string, string] } }[]
    >(url, "getProgramAccounts", [FEATURES, { encoding: "base64" }]);
    const active: string[] = [];
    const waiting: string[] = [];
    for (const { pubkey, account } of accounts) {
      const on = base64.decode(account.data[0])[0] === 1;
      (on ? active : waiting).push(pubkey);
    }
    if (active.length === 0) throw new Unread("no active feature");
    if (waiting.length)
      read.coming(`${waiting.length} features wait to be activated`);
    return {
      "active features": active.sort(),
      "waiting features": waiting.sort(),
    };
  });
  await read.facts("rent", async () => ({
    "rent of an empty account, lamports": await net.rpc<number>(
      url,
      "getMinimumBalanceForRentExemption",
      [0],
    ),
  }));

  // Any funded account can pay for a simulation. The one that paid for the program's last transaction is one.
  let payer: Promise<string> | undefined;
  const funded = () =>
    (payer ??= (async () => {
      const [last] = await net.rpc<{ signature: string }[]>(
        url,
        "getSignaturesForAddress",
        [program, { limit: 1 }],
      );
      const transaction = await net.rpc<Transaction | null>(
        url,
        "getTransaction",
        [
          must(last, "transaction of the program").signature,
          { encoding: "json", maxSupportedTransactionVersion: 0 },
        ],
      );
      return must(
        transaction?.transaction?.message?.accountKeys?.[0],
        "fee payer",
      );
    })());
  const simulate = async (transaction: string) => {
    const answer = await net.rpc<{ value?: { err: unknown } }>(
      url,
      "simulateTransaction",
      [
        transaction,
        { encoding: "base64", sigVerify: false, replaceRecentBlockhash: true },
      ],
    );
    return must(answer.value, "value").err;
  };

  // The program has to still run. It refuses an instruction without data itself, which only a program that loaded can.
  await read.rehearse("call of the vault program", async () => {
    const err = await simulate(
      unsigned(await funded(), [], program, new Uint8Array()),
    );
    return { "call of the vault program": JSON.stringify(err) };
  });
  await read.rehearse("smallest payout to an unused address", async () => {
    const data = new Uint8Array(12);
    const view = new DataView(data.buffer);
    view.setUint32(0, 2, true); // transfer of the System program
    view.setBigUint64(4, lamports, true);
    const to = base58.encode(crypto.getRandomValues(new Uint8Array(32)));
    const err = await simulate(unsigned(await funded(), [to], SYSTEM, data));
    return {
      "smallest payout to an unused address":
        err === null ? "works" : `refused: ${JSON.stringify(err)}`,
    };
  });
}
