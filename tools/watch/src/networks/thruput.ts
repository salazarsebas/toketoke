import { must, type Net, type Reader } from "../read.ts";

interface Version {
  releaseVersion?: string;
  implementation?: string;
  wireFormat?: string;
  bundleManifestDigest?: string;
  supportedMethods?: string[];
}

interface Config {
  execution?: {
    configHash?: string;
    effectiveLimits?: Record<string, string | number>;
    storageCosts?: Record<string, string>;
  };
}

/** Our contracts there, as Thruput writes addresses. */
export interface Ours {
  client_address: string;
  bridge_address: string;
}

/**
 * A quarter of what the deployment gives each contract, in the smallest unit of Thruput's coin. Locks and burns pay for what
 * they store, but transfers to new addresses use this up, and then there are no refunds either until somebody sends more.
 */
const LOW = 5_000_000n;

export async function thruput(
  read: Reader,
  net: Net,
  url: string,
  ours?: Ours,
): Promise<void> {
  for (const name of ["client", "bridge"] as const) {
    const address = ours?.[`${name}_address`];
    if (!address) continue;
    // Not the amount itself, which changes with every call.
    await read.facts(`coins of the ${name}`, async () => {
      const found = await net.rpc<{ rawBalance?: string }>(url, "getBalance", {
        address,
      });
      const low = BigInt(must(found.rawBalance, "rawBalance")) < LOW;
      return {
        [`coins of the ${name}`]: low
          ? `low, send some to ${address}`
          : "enough",
      };
    });
  }
  // A new hash means that Futurenet was reset, and everything on it is gone.
  await read.facts("network", async () => ({
    "network hash": must(
      (await net.rpc<{ networkHash?: string }>(url, "getNetworkInfo"))
        .networkHash,
      "networkHash",
    ),
  }));
  await read.facts("version", async () => {
    const info = await net.rpc<Version>(url, "getVersionInfo");
    return {
      release: must(info.releaseVersion, "releaseVersion"),
      implementation: must(info.implementation, "implementation"),
      "wire format": must(info.wireFormat, "wireFormat"),
      bundle: must(info.bundleManifestDigest, "bundleManifestDigest"),
      methods: [...must(info.supportedMethods, "methods")].sort(),
    };
  });
  await read.facts("chain config", async () => {
    const config = await net.rpc<Config>(url, "getChainConfig");
    const run = must(config.execution, "execution");
    const facts: Record<string, string | number> = {
      "config hash": must(run.configHash, "configHash"),
    };
    // Which artifacts are accepted, and what a transaction may use and pays for storage.
    const limits = must(run.effectiveLimits, "effectiveLimits");
    for (const [name, value] of Object.entries(limits)) facts[name] = value;
    for (const [name, value] of Object.entries(run.storageCosts ?? {}))
      facts[name] = value;
    return facts;
  });
}
