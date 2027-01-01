import { keccak_256 } from "@noble/hashes/sha3.js";
import { bytesToHex, randomBytes } from "@noble/hashes/utils.js";

import { must, type Net, type Reader, version } from "../read.ts";

/** `starknet_keccak` of a name, which is how an entry point is called. */
export function selector(name: string): string {
  const hash = BigInt(`0x${bytesToHex(keccak_256(Buffer.from(name)))}`);
  return `0x${(hash & ((1n << 250n) - 1n)).toString(16)}`;
}

export interface Deployed {
  vault: string;
  coin: string;
  depositClass: string;
  start: number;
}

interface Events {
  events?: { transaction_hash: string }[];
}

export async function starknet(
  read: Reader,
  net: Net,
  url: string,
  { vault, coin, depositClass, start }: Deployed,
): Promise<void> {
  await read.facts("spec", async () => ({
    spec: await net.rpc<string>(url, "starknet_specVersion", []),
    "chain id": await net.rpc<string>(url, "starknet_chainId", []),
  }));
  await read.facts("blocks", async () => {
    const block = await net.rpc<{ starknet_version?: string }>(
      url,
      "starknet_getBlockWithTxHashes",
      ["latest"],
    );
    return { "block version": version(block.starknet_version) };
  });
  // The vault runs the class it was made with, and every sweep deploys the class of the deposit addresses.
  await read.rehearse("class of the vault", async () => ({
    "class of the vault": await net.rpc<string>(
      url,
      "starknet_getClassHashAt",
      ["latest", vault],
    ),
  }));
  await read.rehearse("class of deposit addresses", async () => {
    await net.rpc(url, "starknet_getClass", ["latest", depositClass]);
    return { "class of deposit addresses": "declared" };
  });
  // A payment of one unit of the coin to an address that nobody used, from the account that pays for our releases.
  await read.rehearse("payment to an unused address, l2 gas", async () => {
    const { events } = await net.rpc<Events>(url, "starknet_getEvents", [
      {
        from_block: { block_number: start },
        address: vault,
        chunk_size: 100,
      },
    ]);
    const sent = must(events?.at(-1), "event of the vault").transaction_hash;
    const { sender_address: sender } = await net.rpc<{
      sender_address?: string;
    }>(url, "starknet_getTransactionByHash", [sent]);
    const nonce = await net.rpc<string>(url, "starknet_getNonce", [
      "latest",
      must(sender, "sender"),
    ]);
    // Below the field's prime, so that it is an address.
    const to = `0x0${bytesToHex(randomBytes(31))}`;
    const none = { max_amount: "0x0", max_price_per_unit: "0x0" };
    const [estimate] = await net.rpc<{ l2_gas_consumed?: string }[]>(
      url,
      "starknet_estimateFee",
      [
        [
          {
            type: "INVOKE",
            version: "0x100000000000000000000000000000003",
            sender_address: sender,
            calldata: [
              "0x1",
              coin,
              selector("transfer"),
              "0x3",
              to,
              "0x1",
              "0x0",
            ],
            signature: [],
            nonce,
            resource_bounds: { l1_gas: none, l2_gas: none, l1_data_gas: none },
            tip: "0x0",
            paymaster_data: [],
            account_deployment_data: [],
            nonce_data_availability_mode: "L1",
            fee_data_availability_mode: "L1",
          },
        ],
        ["SKIP_VALIDATE"],
        "latest",
      ],
    );
    return {
      "payment to an unused address, l2 gas": Number(
        must(estimate?.l2_gas_consumed, "estimate"),
      ),
    };
  });
}
