import {
  Account,
  Contract,
  Keypair,
  Networks,
  TransactionBuilder,
  xdr,
} from "@stellar/stellar-sdk";

import {
  archived,
  archiveUrl,
  findQuorum,
  unpack,
} from "../../../../thruput/builder/src/stellar.ts";
import { must, type Net, type Reader, Unread, version } from "../read.ts";

/** The network settings that bound what one of our calls may use. A vote can change them without a new protocol. */
const SETTINGS = {
  configSettingContractComputeV0: ["txMaxInstructions", "txMemoryLimit"],
  configSettingContractLedgerCostV0: [
    "txMaxDiskReadEntries",
    "txMaxDiskReadBytes",
    "txMaxWriteLedgerEntries",
    "txMaxWriteBytes",
  ],
  configSettingContractLedgerCostExtV0: ["txMaxFootprintEntries"],
  configSettingContractBandwidthV0: ["txMaxSizeBytes"],
  configSettingContractEventsV0: ["txMaxContractEventsSizeBytes"],
  configSettingContractMaxSizeBytes: [],
  configSettingContractDataEntrySizeBytes: [],
  configSettingStateArchival: ["minPersistentTtl", "maxEntryTtl"],
} as const;

interface NetworkInfo {
  passphrase?: string;
  protocolVersion?: number;
}

interface VersionInfo {
  protocolVersion?: number;
  version?: string;
  captiveCoreVersion?: string;
}

/** What the client on Thruput was made with. It can never learn of others. */
export interface Believed {
  protocol: number;
  quorum: number;
  validators: string[];
}

export async function stellar(
  read: Reader,
  net: Net,
  urls: { rpc: string; horizon: string; archive: string },
  bridge: string,
  believed?: Believed,
): Promise<void> {
  await read.facts("network", async () => {
    const network = await net.rpc<NetworkInfo>(urls.rpc, "getNetwork");
    return {
      passphrase: must(network.passphrase, "passphrase"),
      protocol: must(network.protocolVersion, "protocolVersion"),
    };
  });
  await validators(read, net, urls, believed);
  await read.facts("rpc", async () => {
    const info = await net.rpc<VersionInfo>(urls.rpc, "getVersionInfo");
    return {
      "rpc protocol": must(info.protocolVersion, "protocolVersion"),
      rpc: version(info.version),
      "rpc's core": version(info.captiveCoreVersion),
    };
  });
  await read.facts("horizon", async () => {
    const root = (await net.get(urls.horizon)) as {
      current_protocol_version?: number;
      core_supported_protocol_version?: number;
      horizon_version?: string;
    };
    const now = must(root.current_protocol_version, "protocol");
    const next = must(
      root.core_supported_protocol_version,
      "supported protocol",
    );
    if (next > now) read.coming(`protocol ${next}, the network's core has it`);
    return {
      "protocol core supports": next,
      horizon: version(root.horizon_version),
    };
  });
  await read.facts("limits", async () => {
    const names = Object.keys(SETTINGS) as (keyof typeof SETTINGS)[];
    const keys = names.map((name) =>
      xdr.LedgerKey.configSetting(
        new xdr.LedgerKeyConfigSetting({
          configSettingId: xdr.ConfigSettingId[name],
        }),
      ).toXDR("base64"),
    );
    const { entries } = await net.rpc<{ entries?: { xdr: string }[] }>(
      urls.rpc,
      "getLedgerEntries",
      { keys },
    );
    if (entries?.length !== names.length) throw new Unread("settings missing");
    const facts: Record<string, number> = {};
    for (const entry of entries) {
      const data = xdr.LedgerEntryData.fromXDR(
        entry.xdr,
        "base64",
      ) as unknown as {
        configSetting: { type: keyof typeof SETTINGS; value: unknown };
      };
      const { type: name, value } = data.configSetting;
      const fields = value as Record<string, number | bigint | undefined>;
      // Some settings are one number, the others have many fields, of which a few bound us.
      if (SETTINGS[name].length === 0)
        facts[name.replace("configSettingC", "c")] = Number(value);
      for (const field of SETTINGS[name])
        facts[field] = Number(must(fields[field], field));
    }
    return facts;
  });
  // Reads our bridge the way its users do. It fails if the network was reset or the contract's state is gone.
  await read.rehearse("call of the bridge", async () => {
    const source = new Account(Keypair.random().publicKey(), "0");
    const transaction = new TransactionBuilder(source, {
      fee: "100",
      networkPassphrase: Networks.TESTNET,
    })
      .addOperation(new Contract(bridge).call("config"))
      .setTimeout(0)
      .build();
    const result = await net.rpc<{ error?: string }>(
      urls.rpc,
      "simulateTransaction",
      { transaction: transaction.toXDR() },
    );
    return {
      "call of the bridge": result.error
        ? `refused: ${result.error.split("\n")[0]}`
        : "works",
    };
  });
}

/** Whom the validators trust, as they say it themselves, and whether the client on Thruput can still follow them. */
export async function validators(
  read: Reader,
  net: Net,
  urls: { rpc: string; archive: string },
  believed?: Believed,
): Promise<void> {
  await read.facts("validators", async () => {
    const { sequence, protocolVersion } = await net.rpc<{
      sequence?: number;
      protocolVersion?: number;
    }>(urls.rpc, "getLatestLedger");
    const ledger = archived(must(sequence, "sequence"));
    const url = archiveUrl(urls.archive, "scp", ledger);
    const set = findQuorum(unpack(await net.bytes(url)), ledger);
    const facts: Record<string, string | number | string[]> = {
      validators: set.validators,
      "validators needed": set.threshold,
    };
    if (!believed) return facts;
    const protocol = Number(must(protocolVersion, "protocolVersion"));
    const other = [
      protocol !== believed.protocol && "protocol",
      set.threshold !== believed.quorum && "quorum",
      set.validators.join() !== believed.validators.toSorted().join() &&
        "validators",
    ].filter(Boolean);
    facts["client on Thruput"] = other.length
      ? `made for other values: ${other.join(", ")}`
      : "made for these";
    return facts;
  });
}
