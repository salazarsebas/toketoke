import {
  afterAll,
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  test,
} from "bun:test";

import {
  createPublicClient,
  createTestClient,
  createWalletClient,
  http,
} from "viem";
import { privateKeyToAccount } from "viem/accounts";

import { ethereum } from "../src/vaults/ethereum.ts";
import type { VaultRules } from "../src/vaults/types.ts";

/** The first key of anvil, which everybody knows. */
const KEY = "ac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80"; // gitleaks:allow

const name = (byte: number) => Buffer.alloc(20, byte);
const rules: VaultRules = {
  stellar: Buffer.alloc(32, 1),
  gateway: Buffer.alloc(32, 2),
  operators: [name(1), name(2), name(3)],
  operatorQuorum: 2,
  cosigners: [name(4)],
  cosignerQuorum: 1,
  recovery: [name(5), name(6), name(7)],
  recoveryQuorum: 2,
  quiet: 15_724_800n,
  delay: 1_209_600n,
  minimum: 10_000n,
  maximum: 10_000_000n,
  burst: 10_000_000n,
  perDay: 100_000_000n,
};

test("knows the address of a key", () => {
  expect(ethereum.account(KEY)).toBe(
    "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266",
  );
});

describe.skipIf(!Bun.which("anvil"))("on a node of our own", () => {
  const port = 20_000 + Math.floor(Math.random() * 20_000);
  const rpc = `http://127.0.0.1:${port}`;
  const chain = createPublicClient({ transport: http(rpc) });
  let node: Bun.Subprocess;

  beforeAll(async () => {
    node = Bun.spawn(["anvil", "--port", `${port}`, "--silent"]);
    for (let tries = 0; tries < 100; tries++) {
      if (await chain.getChainId().catch(() => undefined)) return;
      await Bun.sleep(100);
    }
  });
  afterAll(() => node.kill());

  test("makes the vault once and finds it again", async () => {
    const first = await ethereum.deploy({ rpc, key: KEY, rules });
    expect(first.chain).toBe("eip155:31337");
    expect(first.vault.subarray(12).toString("hex")).toBe(
      first.address.slice(2).toLowerCase(),
    );
    expect(first.start).toBe(Number(await chain.getBlockNumber()));
    expect(await ethereum.deploy({ rpc, key: KEY, rules })).toEqual(first);
    const other = { ...rules, minimum: 20_000n };
    const second = await ethereum.deploy({ rpc, key: KEY, rules: other });
    expect(second.address).not.toBe(first.address);
  });

  describe("while a transaction waits that no block takes", () => {
    const node = createTestClient({ mode: "anvil", transport: http(rpc) });
    beforeEach(() => node.setAutomine(false));
    afterEach(() => node.setAutomine(true));

    /** Until this is the only one that waits, by what it offers the builder. */
    const waits = async (tip: bigint) => {
      for (;;) {
        const { pending } = await node.getTxpoolContent();
        const tips = Object.values(pending)
          .flatMap((of) => Object.values(of))
          .map((t) => BigInt(t.maxPriorityFeePerGas ?? 0));
        if (tips.length === 1 && tips[0] === tip) return;
        await Bun.sleep(50);
      }
    };
    const deploy = (minimum: bigint) =>
      ethereum.deploy({ rpc, key: KEY, rules: { ...rules, minimum } });
    const outcome = (made: Promise<unknown>) =>
      made.then(
        () => "made",
        (error: Error) => error.message,
      );
    const last = async () =>
      Number(await chain.getBlockNumber({ cacheTime: 0 }));

    test("takes its place", async () => {
      const account = privateKeyToAccount(`0x${KEY}`);
      const wallet = createWalletClient({ account, transport: http(rpc) });
      const { baseFeePerGas } = await chain.getBlock();
      // Sepolia's nodes suggested 2 wei for the builder, and no builder came.
      await wallet.sendTransaction({
        chain: null,
        to: account.address,
        maxPriorityFeePerGas: 2n,
        // Named here, or the node chooses one, sometimes too high for our first offer.
        maxFeePerGas: ((baseFeePerGas ?? 0n) * 6n) / 5n,
      });
      const made = deploy(30_000n);
      await waits(100_000_000n);
      await node.mine({ blocks: 1 });
      expect((await made).start).toBe(await last());
    });

    test("pays at most 20 gwei for a unit of gas", async () => {
      const cost = async (gwei: bigint) => {
        const baseFeePerGas = gwei * 1_000_000_000n;
        await node.setNextBlockBaseFeePerGas({ baseFeePerGas });
        await node.mine({ blocks: 1 });
      };
      await cost(15n);
      const made = deploy(60_000n);
      await waits(100_000_000n);
      const { pending } = await node.getTxpoolContent();
      const [offer] = Object.values(pending).flatMap((of) => Object.values(of));
      expect(BigInt(offer?.maxFeePerGas ?? 0)).toBe(20_000_000_000n);
      await node.mine({ blocks: 1 });
      await made;

      await cost(25n);
      expect(await outcome(deploy(70_000n))).toContain("costs too much");
      await cost(1n);
    });

    test("outbids one of its own", async () => {
      const earlier = outcome(deploy(40_000n));
      await waits(100_000_000n);
      const made = deploy(50_000n);
      await waits(125_000_000n);
      await node.mine({ blocks: 1 });
      expect((await made).start).toBe(await last());
      expect(await earlier).toContain("the vault was not made");
    });
  });

  test("adds to what an account has", async () => {
    const address = "0x00000000000000000000000000000000000000aa";
    await ethereum.fund(rpc, address, 3n);
    await ethereum.fund(rpc, address, 4n);
    expect(await chain.getBalance({ address })).toBe(700_000_000_000n);
  });
});
