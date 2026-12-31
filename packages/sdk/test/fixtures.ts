// Shared by the mock and the tests. The keys come from public strings, so they protect nothing.
import type { BridgeVault } from "../src/index.ts";
import keys from "./keys.json" with { type: "json" };

export const BRIDGE = keys.bridge;
export const USER = keys.user;
export const ATTACKER = {
  account: keys.attacker,
  contract: keys.attackerContract,
  key: keys.operators[0]!,
};
export const REFUND = "tb1qw508d6qejxtdg4y5r3zarvary0c5xw7kxpjzsx";

export const VAULT: BridgeVault = {
  version: 1,
  operators: { threshold: 5, keys: keys.operators },
  cosigners: { threshold: 2, keys: keys.cosigners },
  refundAfter: 4320,
  minimum: 5000n,
};
