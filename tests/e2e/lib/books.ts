/** Stellar's books against the coins on Bitcoin. Run after every test. */
import { scValToNative, xdr } from "@stellar/stellar-sdk";

import type { bitcoind } from "../../../tools/deploy/src/bitcoin.ts";
import type { Chain } from "../../../tools/deploy/src/stellar.ts";
import type { Deployment } from "./stack.ts";

const SATS_PER_UNIT = 10n;

export interface Books {
  reserve: bigint;
  issued: bigint;
  owed: bigint;
  stolen: boolean;
}

/** What is wrong with the books, one line per problem. Holds only at rest. */
export function problems(
  books: Books,
  supplySats: bigint,
  coinsSats: bigint,
): string[] {
  const found: string[] = [];
  if (books.stolen) found.push("the bridge says a coin was stolen");
  if (supplySats !== books.issued) {
    found.push(
      `${supplySats} sats of tokens exist and the bridge issued ${books.issued}`,
    );
  }
  if (books.reserve < books.issued + books.owed) {
    found.push(
      `reserve ${books.reserve} is below ${books.issued} issued and ${books.owed} owed`,
    );
  }
  if (coinsSats < books.reserve) {
    found.push(
      `Bitcoin holds ${coinsSats} and the books list ${books.reserve}`,
    );
  }
  return found;
}

export async function readBooks(chain: Chain, deployment: Deployment) {
  const books = scValToNative(
    await chain.read(deployment.contracts.bridge, "books"),
  ) as Books;
  const state = scValToNative(
    await chain.read(deployment.contracts.issuer, "state"),
  ) as {
    issued: bigint;
  };
  return { books, supplySats: state.issued * SATS_PER_UNIT };
}

/** Unspent confirmed coins of the vault and of the deposit addresses a test used. */
export async function coins(
  chain: Chain,
  node: ReturnType<typeof bitcoind>,
  deployment: Deployment,
  depositAddresses: string[],
): Promise<bigint> {
  const version = scValToNative(
    await chain.read(deployment.contracts.bridge, "version"),
  ) as number;
  const vault = scValToNative(
    await chain.read(
      deployment.contracts.bridge,
      "vault",
      xdr.ScVal.scvU32(version),
    ),
  ) as { script_pubkey: Uint8Array };
  const scan = [
    `raw(${Buffer.from(vault.script_pubkey).toString("hex")})`,
    ...depositAddresses.map((a) => `addr(${a})`),
  ];
  const result = await node.call<{ unspents: { amount: number }[] }>(
    "scantxoutset",
    ["start", scan],
  );
  return result.unspents.reduce(
    (sum, u) => sum + BigInt(Math.round(u.amount * 1e8)),
    0n,
  );
}
