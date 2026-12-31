/** The vault on Ethereum, made by the proxy that gives the same code the same address on every chain. */

import {
  type Abi,
  concat,
  createPublicClient,
  createTestClient,
  createWalletClient,
  encodeAbiParameters,
  encodeDeployData,
  getAddress,
  getContractAddress,
  type Hex,
  http,
  keccak256,
  pad,
  parseAbiParameters,
  stringToHex,
  toHex,
} from "viem";
import { privateKeyToAccount } from "viem/accounts";

import type { VaultRules, VaultTool } from "./types.ts";

/**
 * What we pay the block's builder for each unit of gas, in wei, the same as the server. What
 * a node suggests can be next to nothing, and then no builder takes the transaction.
 */
const TIP = 100_000_000n;
/** The most we pay for a unit of gas, also as the server does. */
const MAX_FEE = 20_000_000_000n;
/** https://github.com/Arachnid/deterministic-deployment-proxy */
const PROXY = "0x4e59b44847b379578588920cA78FbF26c0B4956C";
const SALT = pad(stringToHex("toketoke vault"), { dir: "right" });
const WEI_PER_UNIT = 100_000_000_000n;

/** Built from `vaults/ethereum` and checked by its `test.sh`. */
const artifact = (await Bun.file(
  new URL("../../../../vaults/ethereum/artifact.json", import.meta.url),
).json()) as { abi: Abi; bytecode: Hex };

const signer = (key: string) =>
  privateKeyToAccount(`0x${key.replace(/^0x/, "")}`);

function settings(rules: VaultRules) {
  const names = (list: Buffer[]) => list.map((name) => getAddress(toHex(name)));
  return {
    stellar: toHex(rules.stellar),
    gateway: toHex(rules.gateway),
    operators: names(rules.operators),
    operatorQuorum: BigInt(rules.operatorQuorum),
    cosigners: names(rules.cosigners),
    cosignerQuorum: BigInt(rules.cosignerQuorum),
    minimum: rules.minimum,
    maximum: rules.maximum,
    burst: rules.burst,
    perDay: rules.perDay,
  };
}

/** What the vault's views have to say after it was made with these settings. */
function expected(s: ReturnType<typeof settings>) {
  const lists = encodeAbiParameters(
    parseAbiParameters("address[], uint256, address[], uint256"),
    [s.operators, s.operatorQuorum, s.cosigners, s.cosignerQuorum],
  );
  return {
    stellar: s.stellar,
    gateway: s.gateway,
    guardiansHash: keccak256(lists),
    minimum: s.minimum,
    maximum: s.maximum,
    burst: s.burst,
    perDay: s.perDay,
  };
}

/**
 * Sends with a fee that the next blocks take. A node replaces a transaction that waits with the same nonce only for at
 * least a tenth more, so the offer goes up until the node takes it.
 */
async function offer(
  base: bigint,
  send: (fees: {
    maxPriorityFeePerGas: bigint;
    maxFeePerGas: bigint;
  }) => Promise<Hex>,
): Promise<Hex> {
  let tip = TIP;
  let fee = 2n * base + TIP;
  while (base + tip <= MAX_FEE) {
    if (fee > MAX_FEE) fee = MAX_FEE;
    try {
      return await send({ maxPriorityFeePerGas: tip, maxFeePerGas: fee });
    } catch (error) {
      if (fee === MAX_FEE || !/underpriced|already/i.test(String(error))) {
        throw error;
      }
      tip += tip / 4n;
      fee += fee / 4n;
    }
  }
  throw new Error("a unit of gas costs too much now, try again later");
}

export const ethereum: VaultTool = {
  account: (key) => signer(key).address,

  async fund(rpc, address, units) {
    const node = createTestClient({ mode: "anvil", transport: http(rpc) });
    const to = getAddress(address);
    const before = await createPublicClient({
      transport: http(rpc),
    }).getBalance({ address: to });
    await node.setBalance({
      address: to,
      value: before + units * WEI_PER_UNIT,
    });
  },

  async deploy({ rpc, key, rules }) {
    const chain = createPublicClient({
      transport: http(rpc),
      pollingInterval: 500,
    });
    const wanted = settings(rules);
    const code = encodeDeployData({ ...artifact, args: [wanted] });
    const address = getContractAddress({
      opcode: "CREATE2",
      from: PROXY,
      salt: SALT,
      bytecode: code,
    });
    if (!(await chain.getCode({ address }))) {
      if (!(await chain.getCode({ address: PROXY }))) {
        throw new Error("this chain has no deterministic deployment proxy");
      }
      const account = signer(key);
      const wallet = createWalletClient({ account, transport: http(rpc) });
      const { baseFeePerGas } = await chain.getBlock();
      // The next one of the last block, so that this replaces a transaction that nobody took.
      const nonce = await chain.getTransactionCount({
        address: account.address,
      });
      const hash = await offer(baseFeePerGas ?? 0n, (fees) =>
        wallet.sendTransaction({
          chain: null,
          to: PROXY,
          data: concat([SALT, code]),
          nonce,
          ...fees,
        }),
      );
      const { blockNumber } = await chain.waitForTransactionReceipt({ hash });
      // Another transaction may have taken its place, so the receipt alone does not say it.
      if (!(await chain.getCode({ address, blockNumber }))) {
        throw new Error(`the vault was not made, see ${hash}`);
      }
    }

    const view = (functionName: string) =>
      chain.readContract({ address, abi: artifact.abi, functionName });
    for (const [name, value] of Object.entries(expected(wanted))) {
      const found = await view(name);
      if (found !== value) {
        throw new Error(
          `the vault has ${name} ${String(found)} and not ${value}`,
        );
      }
    }

    const id = await chain.getChainId();
    const word = (hex: Hex) => Buffer.from(pad(hex).slice(2), "hex");
    return {
      chain: `eip155:${id}`,
      network: word(toHex(id)),
      vault: word(address),
      address,
      coin: Buffer.alloc(0),
      start: Number(await view("madeAt")),
      derivation: {},
    };
  },
};
