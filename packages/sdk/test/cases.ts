// The same cases run in bun, Node and a browser.
import {
  ApiError,
  chains,
  ConnectionError,
  depositAddress,
  depositId,
  formatAmount,
  outputScript,
  parseAmount,
  readVault,
  Toketoke,
  type TransferRequest,
  transferSalt,
  VerificationError,
  withdrawalId,
  withdrawalRequest,
} from "../src/index.ts";
import { ATTACKER, BRIDGE, REFUND, USER, VAULT } from "./fixtures.ts";

function equal(actual: unknown, expected: unknown): void {
  const text = (v: unknown) =>
    JSON.stringify(v, (_, x: unknown) => (typeof x === "bigint" ? `${x}n` : x));
  if (text(actual) !== text(expected))
    throw new Error(`expected ${text(expected)}, got ${text(actual)}`);
}

async function fails<E extends Error>(
  type: new (...args: never[]) => E,
  run: () => unknown,
  detail: Partial<E> = {},
): Promise<E> {
  try {
    await run();
  } catch (error) {
    if (!(error instanceof type)) throw error;
    for (const [key, value] of Object.entries(detail))
      equal(error[key as keyof E], value);
    return error;
  }
  throw new Error(`expected ${type.name}, but nothing was thrown`);
}

const deposit: TransferRequest = {
  asset: "btc",
  source_chain: chains.bitcoinSignet,
  destination_chain: chains.stellarTestnet,
  amount: parseAmount("0.0015", 8),
  recipient: USER,
  refund_address: REFUND,
};
const withdrawal: TransferRequest = {
  asset: "btc",
  source_chain: chains.stellarTestnet,
  destination_chain: chains.bitcoinSignet,
  amount: parseAmount("0.0015", 7),
  sender: USER,
  recipient: REFUND,
};
const terms = {
  bridge: BRIDGE,
  recipient: USER,
  refundAddress: REFUND,
  salt: 1,
};

export function cases(api: string): [string, () => Promise<void>][] {
  const toketoke = new Toketoke({
    baseUrl: api,
    bridge: BRIDGE,
    rpc: `${api}/rpc`,
  });
  const run = crypto.randomUUID();
  const create = (scenario: string, request = deposit) =>
    toketoke.createTransfer(request, { idempotencyKey: `${scenario}:${run}` });

  return [
    [
      "amounts are bigint and refuse to round",
      async () => {
        equal(parseAmount("0.0015", 8), { units: 150000n, decimals: 8 });
        equal(
          formatAmount({ units: 1n, decimals: 18 }),
          "0.000000000000000001",
        );
        equal(
          formatAmount({
            units: 170141183460469231731687303715884105727n,
            decimals: 7,
          }),
          "17014118346046923173168730371588.4105727",
        );
        await fails(RangeError, () => parseAmount("0.123456789", 8));
        await fails(RangeError, () => parseAmount("1e3", 8));
      },
    ],
    [
      "tb1 addresses become output scripts",
      async () => {
        const hex = (a: string) =>
          Array.from(outputScript(a), (b) =>
            b.toString(16).padStart(2, "0"),
          ).join("");
        // BIP 173 and BIP 350.
        equal(hex(REFUND), "0014751e76e8199196d454941c45d1b3a323f1433bd6");
        equal(
          hex("tb1qrp33g0q5c5txsp9arysrx4k6zdkfs4nce4xj0gdcccefvpysxf3q0sl5k7"),
          "00201863143c14c5166804bd19203356da136c985678cd4d27a1b8c6329604903262",
        );
        equal(
          hex("tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c"),
          "5120000000c4a5cad46221b2a187905e5266362b99d5e91c6ce24d165dab93e86433",
        );
        for (const bad of [
          "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4",
          `${REFUND.slice(0, -1)}q`,
          "mipcBbFg9gMiCh81Kj8tqqdgoZub1ZJRfn",
        ]) {
          await fails(TypeError, () => outputScript(bad));
        }
      },
    ],
    [
      "every input changes the deposit address",
      async () => {
        const right = (await depositAddress(terms, VAULT)).address;
        equal(right.startsWith("tb1q") && right.length, 62);
        const others = [
          depositAddress({ ...terms, recipient: ATTACKER.account }, VAULT),
          depositAddress({ ...terms, bridge: ATTACKER.contract }, VAULT),
          depositAddress({ ...terms, salt: 2 }, VAULT),
          depositAddress(
            {
              ...terms,
              refundAddress: "tb1qxv3vuh4krrvvpk8xpw6a50q5xutxwl5jrm2xez",
            },
            VAULT,
          ).catch(() => ({ address: "" })),
          depositAddress(terms, { ...VAULT, refundAfter: 1 }),
          depositAddress(terms, {
            ...VAULT,
            cosigners: { ...VAULT.cosigners, threshold: 1 },
          }),
          depositAddress(terms, {
            ...VAULT,
            operators: {
              ...VAULT.operators,
              keys: VAULT.operators.keys.toReversed(),
            },
          }),
        ];
        for (const other of await Promise.all(others))
          equal(other.address === right, false);
        await fails(TypeError, () =>
          depositAddress({ ...terms, recipient: REFUND }, VAULT),
        );
        await fails(TypeError, () =>
          depositAddress({ ...terms, refundAddress: USER }, VAULT),
        );
      },
    ],
    [
      "the vault is read from the chain, and two RPC endpoints have to agree",
      async () => {
        equal(await readVault(BRIDGE, { rpc: `${api}/rpc` }), VAULT);
        await fails(
          VerificationError,
          () => readVault(BRIDGE, { rpc: `${api}/other-rpc` }),
          { reason: "bridge_not_found" },
        );
      },
    ],
    [
      "a deposit returns an address computed here, and is followed to the end",
      async () => {
        const { instructions, next_action, id, amounts } = await create("ok");
        if (instructions?.type !== "send_to_address")
          throw new Error("wrong instructions");
        equal(amounts.fee, { units: 50n, decimals: 7 });
        equal(
          [
            instructions.address.slice(0, 4),
            instructions.witnessScript.slice(0, 4),
          ],
          ["tb1q", "6355"],
        );
        equal(next_action, { type: "send_to_address" });
        const seen: number[] = [];
        const done = await toketoke.waitForTransfer(id, {
          onUpdate: (t) => seen.push(t.version),
        });
        equal(
          [done.status, done.amounts.received?.units, seen.at(-1)],
          ["completed", 14950n, done.version],
        );
        equal(
          (
            await toketoke.lookupTransaction(
              chains.bitcoinSignet,
              done.source_transaction!.hash,
            )
          ).result,
          "tracked",
        );
        equal(
          (await toketoke.listTransfers({ address: USER, limit: 1 })).data
            .length,
          1,
        );
      },
    ],
    [
      "the checked instructions carry what the contract says, not the API",
      async () => {
        const { instructions } = await create("terms");
        if (instructions?.type !== "send_to_address")
          throw new Error("wrong instructions");
        equal(
          [
            instructions.minimum,
            instructions.refundAfter,
            instructions.operators,
            instructions.cosigners,
          ],
          [
            { units: 5000n, decimals: 8 },
            4320,
            { threshold: 5, total: 7 },
            { threshold: 2, total: 3 },
          ],
        );
        const strict = new Toketoke({
          baseUrl: api,
          bridge: BRIDGE,
          rpc: `${api}/high-minimum-rpc`,
        });
        await fails(
          VerificationError,
          () =>
            strict.createTransfer(deposit, {
              idempotencyKey: `high:${run}`,
            }),
          { reason: "below_minimum" },
        );
      },
    ],
    [
      "amounts with the decimals of the other direction are never sent",
      async () => {
        const offline = new Toketoke({
          baseUrl: api,
          bridge: BRIDGE,
          rpc: `${api}/rpc`,
          fetch: () => Promise.reject(new Error("sent")),
        });
        for (const request of [
          { ...withdrawal, amount: parseAmount("0.001", 8) },
          { ...deposit, amount: parseAmount("0.001", 7) },
        ])
          await fails(RangeError, () => offline.createTransfer(request));
      },
    ],
    [
      "another transfer than the expected one is refused",
      async () => {
        const first = await create("expected-out", withdrawal);
        const again = (expectedId: string) =>
          toketoke.createTransfer(withdrawal, {
            idempotencyKey: `expected-out:${run}`,
            expectedId,
          });
        equal((await again(first.id)).id, first.id);
        await fails(VerificationError, () => again("tr_0000000000000000"), {
          reason: "wrong_transfer",
        });
        const call = await withdrawalRequest({
          bridge: BRIDGE,
          owner: USER,
          recipient: REFUND,
          units: 1n,
          salt: await transferSalt(first.id),
        });
        equal(
          await withdrawalId(USER, await transferSalt(first.id)),
          call.withdrawalId,
        );
      },
    ],
    [
      "waiting stops when the user has to act",
      async () => {
        const { id } = await create("trustline");
        const waited = await toketoke.waitForTransfer(id);
        equal(
          [waited.status, waited.next_action?.type],
          ["action_required", "add_trustline"],
        );
        await fails(Error, () =>
          toketoke.waitForTransfer(id, {
            after: waited.version,
            signal: AbortSignal.timeout(50),
          }),
        );
      },
    ],
    [
      "an address that would pay somebody else is not shown",
      async () => {
        for (const fault of [
          "swap-recipient",
          "swap-keys",
          "swap-bridge",
          "old-version",
        ]) {
          await fails(VerificationError, () => create(fault), {
            reason: "wrong_address",
          });
        }
        await fails(VerificationError, () => create("evil-deposit-amount"), {
          reason: "wrong_amount",
        });
      },
    ],
    [
      "a withdrawal returns the call to bridge.request",
      async () => {
        const { instructions, id } = await create("ok-out", withdrawal);
        if (instructions?.type !== "invoke_stellar_contract")
          throw new Error("wrong instructions");
        equal(
          [instructions.contract, instructions.function],
          [BRIDGE, "request"],
        );
        equal(
          instructions.arguments.map((a) => a.name),
          ["owner", "salt", "units", "script"],
        );
        equal(instructions.withdrawalId.length, 64);
        equal((await toketoke.getTransfer(id)).direction, "withdrawal");
      },
    ],
    [
      "a contract call that is not this withdrawal is refused",
      async () => {
        for (const fault of ["evil-contract", "evil-function", "evil-amount"]) {
          await fails(VerificationError, () => create(fault, withdrawal), {
            reason: "wrong_call",
          });
        }
        const call = {
          bridge: BRIDGE,
          owner: USER,
          recipient: REFUND,
          units: 1n,
          salt: "00".repeat(32),
        };
        await fails(RangeError, () =>
          withdrawalRequest({ ...call, units: 0n }),
        );
        await fails(RangeError, () =>
          withdrawalRequest({ ...call, salt: "00" }),
        );
        equal((await depositId("00".repeat(31) + "01", 1)).length, 64);
      },
    ],
    [
      "every read answers",
      async () => {
        equal(
          (await toketoke.getStatus()).directions[1]?.available.units,
          300000000n,
        );
        equal((await toketoke.listAssets())[0]?.id, "btc");
        equal(
          (await toketoke.listRoutes({ direction: "withdrawal" })).length,
          1,
        );
        equal((await toketoke.listReserves())[0]?.status, "covered");
        const quote = await toketoke.quote({
          ...deposit,
          amount: parseAmount("1", 8),
        });
        equal(quote.receive, { units: 9990000n, decimals: 7 });
      },
    ],
    [
      "unavailable and lost answers are retried with the same key",
      async () => {
        for (const scenario of ["flaky", "lost"])
          equal((await create(scenario)).id, (await create(scenario)).id);
      },
    ],
    [
      "errors are typed",
      async () => {
        await fails(
          ApiError,
          () =>
            create("small", { ...deposit, amount: parseAmount("0.00001", 8) }),
          {
            status: 422,
            code: "amount_below_minimum",
          },
        );
        await fails(ApiError, () => create("limited"), {
          status: 429,
          retryAfter: 3600,
        });
        await fails(
          ApiError,
          () => toketoke.getTransfer("tr_0000000000000000"),
          { status: 404, code: "transfer_not_found" },
        );
        const offline = new Toketoke({
          baseUrl: api,
          fetch: () => Promise.reject(new TypeError("offline")),
        });
        const error = await fails(ConnectionError, () => offline.listAssets());
        equal((error.cause as Error).message, "offline");
      },
    ],
  ];
}

export async function runCases(
  api: string,
): Promise<{ failed: number; lines: string[] }> {
  const lines: string[] = [];
  let failed = 0;
  for (const [name, run] of cases(api)) {
    try {
      await run();
      lines.push(`ok    ${name}`);
    } catch (error) {
      failed++;
      lines.push(
        `FAIL  ${name}: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
  }
  return { failed, lines };
}
