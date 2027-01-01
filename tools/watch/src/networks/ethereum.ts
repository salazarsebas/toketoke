import { keccak_256 } from "@noble/hashes/sha3.js";
import { bytesToHex, hexToBytes, randomBytes } from "@noble/hashes/utils.js";

import { must, type Net, type Reader, version } from "../read.ts";

/**
 * The most that a payment to an unused address may take. A release to one took 394,520 gas when this payment took
 * about 207,000, and the server pays for at most 600,000 with a margin of a quarter (`RELEASE_GAS`), which leaves
 * 85,000 for the payment to grow.
 */
export const PAYMENT_GAS = 290_000;
/** Where the code of the rehearsal pretends to live. Nothing is there. */
const SCRATCH = "00000000000000000000000000000000070cbeac";
const ONE_ETHER = "0xde0b6b3a7640000";

const unused = () => `0x${bytesToHex(randomBytes(20))}`;

/**
 * A deposit address of the vault: CREATE2 of `PUSH20 <vault> SELFDESTRUCT`, which has to move what waits there in the
 * same transaction. Returns the code that does it and hands back what arrived, and the address it does it at.
 */
export function depositRehearsal(): { code: string; address: string } {
  const init = `73${SCRATCH}ff`;
  // MSTORE the 22 bytes, CREATE2 them with salt 0, then return the own balance.
  const code = `0x75${init}5f525f6016600a5ff55047` + `5f5260205ff3`;
  const preimage = hexToBytes(
    `ff${SCRATCH}${"00".repeat(32)}${bytesToHex(keccak_256(hexToBytes(init)))}`,
  );
  const address = `0x${bytesToHex(keccak_256(preimage).slice(12))}`;
  return { code, address };
}

interface Fork {
  forkId?: string;
  activationTime?: number;
  precompiles?: Record<string, string>;
}

export async function ethereum(
  read: Reader,
  net: Net,
  url: string,
  vault: string,
): Promise<void> {
  await read.facts("chain", async () => ({
    "chain id": await net.rpc<string>(url, "eth_chainId", []),
  }));
  await read.facts("forks", async () => {
    // EIP-7910: the fork in force and the next one, with the precompiles each has.
    const config = await net.rpc<{ current?: Fork; next?: Fork | null }>(
      url,
      "eth_config",
      [],
    );
    const fork = (of: Fork) =>
      `${must(of.forkId, "forkId")} since ${new Date(must(of.activationTime, "activationTime") * 1000).toISOString()}`;
    const current = must(config.current, "current");
    const next = config.next ? fork(config.next) : "none announced";
    if (config.next) read.coming(`fork ${next}`);
    return {
      fork: fork(current),
      "next fork": next,
      precompiles: Object.keys(must(current.precompiles, "precompiles")).sort(),
    };
  });
  await read.facts("client", async () => {
    const client = await net.rpc<string>(url, "web3_clientVersion", []);
    return { client: `${client.split("/")[0]} ${version(client)}` };
  });
  await read.rehearse("payment to an unused address, gas", async () => {
    const funded = { [vault]: { balance: ONE_ETHER } };
    const call = { from: vault, to: unused(), value: "0x1" };
    const gas = Number(
      await net.rpc(url, "eth_estimateGas", [call, "latest", funded]),
    );
    // It also has to go through with what the server allows.
    await net.rpc(url, "eth_call", [
      { ...call, to: unused(), gas: `0x${PAYMENT_GAS.toString(16)}` },
      "latest",
      funded,
    ]);
    return { "payment to an unused address, gas": gas };
  });
  await read.rehearse("deposit address can be emptied", async () => {
    const { code, address } = depositRehearsal();
    const overrides = {
      [`0x${SCRATCH}`]: { code, balance: "0x0" },
      [address]: { balance: ONE_ETHER },
    };
    const result = await net.rpc<string>(url, "eth_call", [
      { to: `0x${SCRATCH}` },
      "latest",
      overrides,
    ]);
    const arrived = BigInt(result === "0x" ? 0 : result);
    return {
      "deposit address can be emptied":
        arrived === BigInt(ONE_ETHER) ? "yes" : `no, ${arrived} wei arrived`,
    };
  });
}
