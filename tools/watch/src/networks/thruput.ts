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

export async function thruput(
  read: Reader,
  net: Net,
  url: string,
): Promise<void> {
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
