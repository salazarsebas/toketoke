/** The nodes of the three networks, our accounts there and the users of one test run. */
import { randomBytes } from "node:crypto";

import type { DeployedRoute } from "../../../examples/count-reserve.ts";
import type { VaultTool } from "../../../tools/deploy/src/vaults/types.ts";
import { anvil, type Node, solana, starknet } from "./nodes.ts";

/** An entry of `routes` in the deployment file, as far as the tests read it. */
export type Route = DeployedRoute & {
  kind: keyof typeof NODES;
  start: number;
  token_asset: string;
  rules: { minimum: string };
};

const NODES = { ethereum: anvil, solana, starknet };
const VARIABLES = { ethereum: "ETH", solana: "SOL", starknet: "STRK" };

export type Kind = keyof typeof NODES;

/**
 * Seconds of `quiet` and `delay` of the two vaults on whose keys the tests wait. Sepolia
 * has months.
 */
const TIMES = { SOL_VAULT_TIMES: "120,30", STRK_VAULT_TIMES: "90,60" };

/**
 * The guardians are not given the groups of this vault, so they give it no sign of life,
 * as if they were gone, and its recovery holders can act.
 */
export const UNWATCHED = "strk";

/** Below the order of every curve, which a key of 32 random bytes may not be. */
export const randomKey = () => `00${randomBytes(31).toString("hex")}`;

export async function vaultTool(kind: Kind): Promise<VaultTool> {
  const module = (await import(
    `../../../tools/deploy/src/vaults/${kind}.ts`
  )) as Record<Kind, VaultTool>;
  return module[kind];
}

/**
 * Starts the nodes. `env` names them to the deployment and to the server. The deployment
 * makes our account on each and gives it coins.
 */
export async function networks() {
  const nodes = {} as Record<Kind, Node>;
  const env: Record<string, string> = { ...TIMES };
  const stop = async () => {
    await Promise.all(Object.values(nodes).map((node) => node.stop()));
  };
  try {
    for (const kind of Object.keys(NODES) as Kind[]) {
      const node = await NODES[kind]();
      nodes[kind] = node;
      env[`${VARIABLES[kind]}_RPC_URL`] = node.url;
    }
  } catch (error) {
    await stop();
    throw error;
  }
  return { nodes, env, stop };
}
export type Networks = Awaited<ReturnType<typeof networks>>;
