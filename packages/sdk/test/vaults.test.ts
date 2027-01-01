import { describe, expect, test } from "bun:test";

import { base58 } from "@scure/base";
import {
  Account,
  Address,
  MuxedAccount,
  nativeToScVal,
  StrKey,
  xdr,
} from "@stellar/stellar-sdk";
import { getChecksumAddress } from "starknet";

import {
  chains,
  gatewayWithdrawal,
  type Instructions,
  parseAddress,
  parseAmount,
  type PinnedRoute,
  stellarUnits,
  Toketoke,
  type TransferRequest,
  transferSalt,
  vaultAddress,
  vaultCommit,
  VerificationError,
} from "../src/index.ts";
import { BRIDGE as GATEWAY, USER } from "./fixtures.ts";

const word = (hex: string) => hex.padStart(64, "0");
const COMMITS = [
  "11".repeat(16) + "22".repeat(16),
  "ab".repeat(32),
  "00".repeat(32),
];
const thrown = (run: Promise<unknown>) =>
  run.then(
    () => null,
    (error: unknown) => error,
  );
const TOKEN = StrKey.encodeContract(Buffer.alloc(32, 7));

const ethereum: PinnedRoute = {
  asset: "eth",
  chain: chains.ethereumSepolia,
  decimals: 18,
  network: word("aa36a7"),
  vault: word("5fbdb2315678afecb367f032d93f642f64180aa3"),
  coin: "",
  contracts: { gateway: GATEWAY, token: TOKEN },
  derivation: {},
  rules: { minimum: "10000" },
};
const solana: PinnedRoute = {
  ...ethereum,
  asset: "sol",
  chain: chains.solanaDevnet,
  decimals: 9,
  network: "d70138c8aa9e55ae17ef91550eb216cd911c5257203ffc83a6ade35b776ec90d",
  vault: "3d5721ab4bfdd30a2032e66df75e9bc3d807733d1da0db063e43715ce0e0c099",
  derivation: { program: "BPFLoaderUpgradeab1e11111111111111111111111" },
};
const starknet: PinnedRoute = {
  ...ethereum,
  asset: "strk",
  chain: chains.starknetSepolia,
  network: word("534e5f5345504f4c4941"),
  vault: word("1234abcd"),
  coin: "04718f5a0fc34cc1af16a1cdee98ffb20c31f5cd61d6ab07201858f4287c938d",
  derivation: { class_hash: "0x123456789abcdef" },
};

/** Computed with other software, for the three commits above. */
const KNOWN = [
  // cast 1.5.1: cast create2 --deployer <vault> --salt <commit> --init-code 0x73<vault>ff
  [
    ethereum,
    [
      "0x591F39a9Dc43aa7f6101103eF4DC4035C50039fa",
      "0x6AAcD758ABf6Cc29159C3a46C64cF28A2e6e95b3",
      "0x3b57D1Ae7547aeA1f37579b8c71Ea65fbAE12ee4",
    ],
  ],
  // solana 3.1.15: solana find-program-derived-address <program> string:deposit
  // pubkey:<vault> hex:<commit>. The bumps are 252, 255 and 253.
  [
    solana,
    [
      "3z5WnoQy8Dru5LQ669eRMx7SiiXCXvBtBcozKKfSXRA2",
      "AABW47mwHjanrmY81HzY5DPWHWq3EYy9Mdgezsy8HxEY",
      "GucEmV1SUEMGbWmW7scxCVuZqviwy7T3yYFKL4hK5jCB",
    ],
  ],
  // starknet.js 11.14.6: hash.calculateContractAddressFromHash(0, classHash,
  // [coin, high, low], vault)
  [
    starknet,
    [
      `0x${word("85fac2f6adf1ec587833649a4bbf761c23290c6c1752786fab71be8e785c62")}`,
      `0x${word("47c232908d6adea89c6723cafbba69e7fd00622b56e4c636d356eed808cdc3a")}`,
      `0x${word("72d7d29bca07bbd1d2348b93773a64bd962e9e4d1f786a7be0f55a3c70570fe")}`,
    ],
  ],
] as const;

describe("deposit addresses", () => {
  for (const [route, addresses] of KNOWN) {
    test(route.asset, async () => {
      const own = await Promise.all(COMMITS.map((c) => vaultAddress(route, c)));
      expect(own).toEqual([...addresses]);
    });
  }
});

test("addresses of each network are checked", async () => {
  const bytes = async (chain: string, text: string) =>
    Buffer.from(await parseAddress(chain, text)).toString("hex");
  const eth = "0x5FbDB2315678afecb367f032d93F642f64180aa3";
  expect(await bytes(chains.ethereumSepolia, eth)).toBe(ethereum.vault);
  expect(await bytes(chains.ethereumSepolia, eth.toLowerCase())).toBe(
    ethereum.vault,
  );
  expect(
    await bytes(
      chains.solanaDevnet,
      base58.encode(Buffer.from(solana.vault, "hex")),
    ),
  ).toBe(solana.vault);
  expect(await bytes(chains.starknetSepolia, "0x1234abcd")).toBe(
    starknet.vault,
  );
  for (const [chain, bad] of [
    // One letter in the wrong case.
    [chains.ethereumSepolia, eth.replace("F", "f")],
    [chains.ethereumSepolia, eth.slice(2)],
    [chains.ethereumSepolia, `0x${"0".repeat(40)}`],
    [chains.solanaDevnet, "1".repeat(32)],
    [chains.solanaDevnet, "3z5WnoQy8Dru5LQ669eRMx7SiiXCXvBtBcozKK"],
    [chains.solanaDevnet, eth],
    // No coin can be sent to what is not a contract address.
    [chains.starknetSepolia, `0x${(2n ** 251n).toString(16)}`],
    [chains.starknetSepolia, "1234"],
  ] as const) {
    expect(await thrown(parseAddress(chain, bad))).toBeInstanceOf(TypeError);
  }
  expect(await thrown(parseAddress("eip15:1", eth))).toBeInstanceOf(RangeError);
});

test("a Starknet address in mixed case has to have the right one", async () => {
  const address = `0x${starknet.coin}`;
  const mixed = getChecksumAddress(address);
  expect(await parseAddress(starknet.chain, mixed)).toEqual(
    await parseAddress(starknet.chain, address),
  );
  const wrong = mixed.replace(/[a-f]/, (c) => c.toUpperCase());
  expect(await thrown(parseAddress(starknet.chain, wrong))).toBeInstanceOf(
    TypeError,
  );
});

test("amounts are whole units", () => {
  expect(stellarUnits(parseAmount("1.5", 18))).toBe(15_000_000n);
  expect(stellarUnits(parseAmount("0.0000001", 9))).toBe(1n);
  expect(() => stellarUnits(parseAmount("0.00000001", 9))).toThrow(RangeError);
});

const i128 = (n: bigint) => nativeToScVal(n, { type: "i128" });
const u64 = (n: bigint) => nativeToScVal(n, { type: "u64" });
const map = (fields: Record<string, xdr.ScVal>) =>
  xdr.ScVal.scvMap(
    Object.keys(fields)
      .sort()
      .map(
        (name) =>
          new xdr.ScMapEntry({
            key: xdr.ScVal.scvSymbol(name),
            val: fields[name]!,
          }),
      ),
  );
const smallest = (minIn: bigint, minOut: bigint) =>
  map({ min_in: i128(minIn), min_out: i128(minOut) });
/** 1,000 for a withdrawal now, and nothing announced. */
const FEES = {
  current: smallest(1_000n, 1_000n),
  next: smallest(1_000n, 1_000n),
  from: u64(0n),
};

/** The gateway's instance storage, encoded by the Stellar SDK. */
function gatewayEntry(
  fields: Record<string, xdr.ScVal>,
  fees: Record<string, xdr.ScVal> = FEES,
) {
  const contract = new Address(GATEWAY).toScAddress();
  const key = xdr.ScVal.scvLedgerKeyContractInstance();
  const durability = xdr.ContractDataDurability.persistent;
  const val = xdr.ScVal.scvContractInstance(
    new xdr.ScContractInstance({
      executable: xdr.ContractExecutable.contractExecutableStellarAsset(),
      storage: [
        new xdr.ScMapEntry({
          key: xdr.ScVal.scvVec([xdr.ScVal.scvSymbol("Config")]),
          val: map(fields),
        }),
        new xdr.ScMapEntry({
          key: xdr.ScVal.scvVec([xdr.ScVal.scvSymbol("Fees")]),
          val: map(fees),
        }),
      ],
    }),
  );
  return xdr.LedgerEntryData.contractData(
    new xdr.ContractDataEntry({
      ext: xdr.ExtensionPoint.v0(),
      contract,
      key,
      durability,
      val,
    }),
  ).toXDR("base64");
}

// `asset_id` of the Sepolia Ether route, as `cast` computes it:
// keccak256(keccak256("Asset(bytes32 network,bytes token)") ++ network ++ keccak256(""))
const ETH_ASSET =
  "415fa6557c041ad7178af6ff5bc259e1991c140b2c95b8ebf66357e6929baecc";
const bytes = (hex: string) => xdr.ScVal.scvBytes(Buffer.from(hex, "hex"));
const CONFIG = {
  network: bytes(ethereum.network),
  vault: bytes(ethereum.vault),
  asset: bytes(ETH_ASSET),
  token: new Address(TOKEN).toScVal(),
  minimum: i128(10_000n),
  maximum: i128(2_500_000n),
  fee_ppm: i128(1_000n),
  fee_ceiling: i128(5_000n),
  fee_delay: u64(86_400n),
};
const REFUND = "0x70997970C51812dc3A010C7d01b50e0d17dc79C8";
const DEPOSIT: TransferRequest = {
  asset: "eth",
  source_chain: ethereum.chain,
  destination_chain: chains.stellarTestnet,
  amount: parseAmount("0.01", 18),
  recipient: USER,
  refund_address: REFUND,
};
const WITHDRAWAL: TransferRequest = {
  asset: "eth",
  source_chain: chains.stellarTestnet,
  destination_chain: ethereum.chain,
  amount: parseAmount("0.01", 7),
  sender: USER,
  recipient: "0x70997970C51812dc3A010C7d01b50e0d17dc79C8",
};

/** A server and an RPC in one, which answer what the case says. */
function client(
  next: unknown,
  config: Record<string, xdr.ScVal> = CONFIG,
  route: PinnedRoute = ethereum,
  fees = FEES,
  extra?: unknown,
) {
  let sent = 0;
  const answer = (body: unknown) => Promise.resolve(Response.json(body));
  const toketoke = new Toketoke({
    baseUrl: "http://api.test",
    rpc: "http://rpc.test",
    routes: [route],
    fetch: (url) => {
      if (String(url).startsWith("http://rpc.test"))
        return answer({
          result: { entries: [{ xdr: gatewayEntry(config, fees) }] },
        });
      sent++;
      return answer({
        id: "tr_1",
        next_action: next,
        ...(extra ? { refund: extra } : {}),
      });
    },
  });
  return { toketoke, sent: () => sent };
}

/** What an honest server answers for `request`. */
async function toDeposit(
  change: Record<string, unknown> = {},
  request: TransferRequest = DEPOSIT,
) {
  const own = await vaultCommit({
    gateway: GATEWAY,
    recipient: request.recipient,
    ...(request.memo !== undefined && { memo: request.memo }),
    salt: 7,
    chain: ethereum.chain,
    refundAddress: request.refund_address!,
  });
  return {
    type: "send_to_address",
    amount: { units: "10000000000000000", decimals: 18 },
    deposit_address: {
      address: await vaultAddress(ethereum, own.commit),
      refund_address: request.refund_address,
      derivation: { type: "vault", salt: 7, ...own },
    },
    ...change,
  };
}

const refused = async (run: Promise<unknown>, reason: string) =>
  expect(
    await run.then(
      () => "accepted",
      (error: unknown) => (error as VerificationError).reason,
    ),
  ).toBe(reason);

test("a memo and an M address name the same deposit", async () => {
  const muxed = new MuxedAccount(new Account(USER, "0"), "9876543210123456789");
  const create = async (request: TransferRequest) =>
    (
      await client(await toDeposit({}, request)).toketoke.createTransfer(
        request,
      )
    ).instructions;
  const plain = await create(DEPOSIT);
  const byMemo = await create({ ...DEPOSIT, memo: "9876543210123456789" });
  const byAddress = await create({ ...DEPOSIT, recipient: muxed.accountId() });
  expect(byAddress).toEqual(byMemo);
  expect(byMemo).toMatchObject({ memo: "9876543210123456789" });
  expect(byMemo).not.toMatchObject({
    address: (plain as { address: string }).address,
  });
  // A server that drops the memo would credit the exchange and not the customer.
  await refused(
    client(await toDeposit()).toketoke.createTransfer({
      ...DEPOSIT,
      memo: "1",
    }),
    "wrong_memo",
  );
});

test("a refund call of the server has to be ours", async () => {
  const next = await toDeposit();
  const { instructions } = await client(next).toketoke.createTransfer(DEPOSIT);
  const { refund } = instructions as Extract<
    Instructions,
    { type: "send_to_vault" }
  >;
  const call = refund.call as { to: string; data: string };
  const answer = (theirs: unknown) =>
    client(next, CONFIG, ethereum, FEES, theirs).toketoke.createTransfer(
      DEPOSIT,
    );
  const same = await answer({ ...call, to: call.to.toLowerCase() });
  // Theirs is not handed on, only that there is something to take back.
  expect(same).not.toHaveProperty("refund");
  expect(same.refundable).toBe(true);
  for (const theirs of [
    { ...call, to: WITHDRAWAL.recipient },
    { ...call, data: `${call.data.slice(0, -2)}00` },
    { ...call, value: "0x1" },
  ])
    await refused(answer(theirs), "wrong_call");
});

test("a deposit gets the address computed here", async () => {
  const next = await toDeposit();
  const { instructions } = await client(next).toketoke.createTransfer(DEPOSIT);
  expect(instructions).toMatchObject({
    type: "send_to_vault",
    address: next.deposit_address.address,
    minimum: { units: 10n ** 15n, decimals: 18 },
  });
});

test("a deposit that does not add up gets no address", async () => {
  const create = (next: unknown, config = CONFIG) =>
    client(next, config).toketoke.createTransfer(DEPOSIT);
  const right = await toDeposit();
  const elsewhere = {
    ...right.deposit_address,
    address: `0x${ethereum.vault.slice(24)}`,
  };
  await refused(
    create({ ...right, deposit_address: elsewhere }),
    "wrong_address",
  );
  await refused(
    create({ ...right, amount: { units: "1", decimals: 18 } }),
    "wrong_amount",
  );
  for (const name of ["network", "vault", "asset"] as const)
    await refused(
      create(right, { ...CONFIG, [name]: bytes("01".repeat(32)) }),
      "wrong_route",
    );
  await refused(
    create(right, { ...CONFIG, token: new Address(GATEWAY).toScVal() }),
    "wrong_route",
  );
  // The server's own refund address, memo, or commit of them.
  const theirs = await toDeposit(
    {},
    { ...DEPOSIT, refund_address: WITHDRAWAL.recipient.replace("7", "8") },
  ).catch(() => null);
  expect(theirs).toBeNull();
  const attacker = "0x3C44CdDdB6a900fa2b585dd299e03d12FA4293BC";
  const redirected = await toDeposit(
    {},
    { ...DEPOSIT, refund_address: attacker },
  );
  await refused(create(redirected), "wrong_refund");
  const { derivation } = right.deposit_address;
  const tampered = (change: Record<string, unknown>) =>
    create({
      ...right,
      deposit_address: {
        ...right.deposit_address,
        derivation: { ...derivation, ...change },
      },
    });
  await refused(
    tampered({ refund: redirected.deposit_address.derivation.refund }),
    "wrong_refund",
  );
  await refused(tampered({ memo: "5" }), "wrong_memo");
  for (const name of ["inner", "commit"])
    await refused(tampered({ [name]: "01".repeat(32) }), "wrong_address");
  const strict = { ...ethereum, rules: { minimum: "1000000" } };
  await refused(
    client(right, CONFIG, strict).toketoke.createTransfer(DEPOSIT),
    "below_minimum",
  );
});

test("a withdrawal is the call to gateway.withdraw and nothing else", async () => {
  const call = await gatewayWithdrawal({
    gateway: GATEWAY,
    owner: USER,
    units: 100_000n,
    chain: ethereum.chain,
    recipient: WITHDRAWAL.recipient,
    salt: await transferSalt("tr_1"),
    maxFee: 1_000n,
  });
  const next = { type: "invoke_stellar_contract", ...call };
  expect(call.arguments.map((a) => a.value)).toEqual(
    [
      new Address(USER).toScVal(),
      bytes(await transferSalt("tr_1")),
      nativeToScVal(100_000n, { type: "i128" }),
      bytes(word("70997970c51812dc3a010c7d01b50e0d17dc79c8")),
      i128(1_000n),
    ].map((v) => v.toXDR("base64")),
  );
  const create = (answer: unknown) =>
    client(answer).toketoke.createTransfer(WITHDRAWAL);
  expect((await create(next)).instructions).toMatchObject({
    function: "withdraw",
    withdrawalId: call.withdrawalId,
  });
  const other = [...call.arguments];
  other[3] = call.arguments[1]!;
  for (const change of [
    { contract: TOKEN },
    { function: "request" },
    { arguments: other },
  ])
    await refused(create({ ...next, ...change }), "wrong_call");

  // No more than the gateway charges or has announced, or than the integrator allows.
  const asking = async (maxFee: bigint) => ({
    type: "invoke_stellar_contract",
    ...(await gatewayWithdrawal({
      gateway: GATEWAY,
      owner: USER,
      units: 100_000n,
      chain: ethereum.chain,
      recipient: WITHDRAWAL.recipient,
      salt: await transferSalt("tr_1"),
      maxFee,
    })),
  });
  await refused(create(await asking(1_001n)), "fee_too_high");
  const rising = {
    ...FEES,
    next: smallest(1_000n, 3_000n),
    from: u64(2n ** 40n),
  };
  const announced = await client(
    await asking(3_000n),
    CONFIG,
    ethereum,
    rising,
  ).toketoke.createTransfer(WITHDRAWAL);
  expect(announced.instructions).toMatchObject({ function: "withdraw" });
  await refused(
    client(
      await asking(3_000n),
      CONFIG,
      ethereum,
      rising,
    ).toketoke.createTransfer(WITHDRAWAL, { maxFee: 2_999n }),
    "fee_too_high",
  );
});

test("what cannot be right is never sent", async () => {
  const { toketoke, sent } = client(null);
  for (const request of [
    { ...DEPOSIT, asset: "strk" },
    { ...DEPOSIT, source_chain: chains.solanaDevnet },
    { ...DEPOSIT, amount: parseAmount("1", 7) },
    { ...DEPOSIT, amount: { units: 1n, decimals: 18 } },
    { ...DEPOSIT, refund_address: USER },
    { ...DEPOSIT, memo: "007" },
    { ...DEPOSIT, memo: String(2n ** 64n) },
    { ...DEPOSIT, memo: "1", recipient: GATEWAY },
    { ...WITHDRAWAL, recipient: "0x70997970" },
  ])
    expect(await thrown(toketoke.createTransfer(request))).toBeInstanceOf(
      Error,
    );
  expect(sent()).toBe(0);
});
