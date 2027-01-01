// What the API says about a transfer of a vault has to match what follows from the pinned
// route and from the gateway contract on Stellar.
import { keccak_256 } from "@noble/hashes/sha3.js";

import { stellarUnits } from "../amount.ts";
import {
  type Fetch,
  type Gateway,
  gatewayFee,
  readGateway,
} from "../bridge.ts";
import { concat, fromHex, toHex, utf8 } from "../bytes.ts";
import { chains } from "../chains.ts";
import type { Instructions } from "../client.ts";
import { VerificationError } from "../errors.ts";
import type { NextAction, Transfer, TransferRequest } from "../types.ts";
import {
  network,
  parseAddress,
  type PinnedRoute,
  refundCall,
  stellarRecipient,
  vaultCommit,
} from "../vaults.ts";
import { gatewayWithdrawal, transferSalt } from "../withdrawal.ts";
import { readI128 } from "../xdr.ts";

export interface Sources {
  routes: PinnedRoute[];
  rpc?: string | string[];
  passphrase?: string;
  fetch: Fetch;
  signal?: AbortSignal;
  maxFee?: bigint;
}

type Check = (transfer: Transfer) => Promise<Instructions | null>;

/** `asset_id` of `crates/attestation`: what the gateway was told it holds. */
function assetId(route: PinnedRoute): string {
  const type = keccak_256(utf8("Asset(bytes32 network,bytes token)"));
  const token = keccak_256(fromHex(route.coin));
  return toHex(keccak_256(concat(type, fromHex(route.network), token)));
}

function refuse(message: string): never {
  throw new VerificationError("wrong_call", message);
}

/** What the user has to do, if the API asks for anything that needs checking. */
function action(transfer: Transfer): NextAction | null {
  const next = transfer.next_action;
  return next?.type === "add_trustline" ? null : next;
}

async function compareGateway(
  route: PinnedRoute,
  sources: Sources,
): Promise<Gateway> {
  const { rpc, fetch, signal } = sources;
  if (!rpc) throw new RangeError("set `rpc` to read the gateway");
  const gateway = await readGateway(route.contracts.gateway, {
    rpc,
    fetch,
    ...(signal && { signal }),
  });
  if (
    gateway.network !== route.network ||
    gateway.vault !== route.vault ||
    gateway.asset !== assetId(route) ||
    gateway.token !== route.contracts.token
  )
    throw new VerificationError(
      "wrong_route",
      "The gateway on Stellar belongs to another vault or token than the pinned route says.",
    );
  return gateway;
}

/** The same address of the network, or 32 bytes of it in hex. */
async function sameAddress(
  chain: string,
  theirs: string | null | undefined,
  word: string,
): Promise<boolean> {
  if (typeof theirs !== "string") return false;
  if (theirs === word) return true;
  const { parse } = await network(chain);
  const parsed = parse(theirs);
  return !!parsed && toHex(parsed) === word;
}

/** Their refund call has to say what ours says. Starknet writes numbers in more than one way. */
function sameCall(ours: unknown, theirs: unknown): boolean {
  if (typeof ours === "string")
    return (
      typeof theirs === "string" &&
      (ours.startsWith("0x")
        ? /^0x[0-9a-fA-F]+$/.test(theirs) && BigInt(theirs) === BigInt(ours)
        : theirs === ours)
    );
  if (typeof ours !== "object" || ours === null) return theirs === ours;
  if (typeof theirs !== "object" || theirs === null) return false;
  const keys = Object.keys(ours);
  return (
    Array.isArray(ours) === Array.isArray(theirs) &&
    keys.length === Object.keys(theirs).length &&
    keys.every((key) =>
      sameCall(
        (ours as Record<string, unknown>)[key],
        (theirs as Record<string, unknown>)[key],
      ),
    )
  );
}

async function deposit(
  request: TransferRequest,
  route: PinnedRoute,
  sources: Sources,
): Promise<Check> {
  const { refund_address: refundAddress, recipient, memo } = request;
  if (!refundAddress) throw new RangeError("a deposit needs a refund_address");
  await parseAddress(route.chain, refundAddress);
  stellarRecipient(recipient, memo);
  return async (transfer) => {
    const next = action(transfer);
    if (!next) return null;
    if (next.type !== "send_to_address")
      refuse("The API asks for something other than a payment to an address.");
    const { deposit_address: answer, amount } = next;
    const { derivation } = answer;
    if (derivation.type !== "vault")
      throw new VerificationError(
        "unsupported",
        "This kind of address needs a newer version of the toketoke package.",
      );
    if (
      amount.units !== request.amount.units ||
      amount.decimals !== request.amount.decimals
    )
      throw new VerificationError(
        "wrong_amount",
        "The API asks for a different amount than you requested.",
      );
    await compareGateway(route, sources);
    const own = await vaultCommit({
      gateway: route.contracts.gateway,
      recipient,
      ...(memo !== undefined && { memo }),
      salt: derivation.salt,
      chain: route.chain,
      refundAddress,
      ...(sources.passphrase && { passphrase: sources.passphrase }),
    });
    if (
      !(await sameAddress(route.chain, answer.refund_address, own.refund)) ||
      !(await sameAddress(route.chain, derivation.refund, own.refund))
    )
      throw new VerificationError(
        "wrong_refund",
        "The API names another refund address than you did.",
      );
    if (derivation.memo !== own.memo)
      throw new VerificationError(
        "wrong_memo",
        "The API names another memo than you did.",
      );
    const { depositAddress, parse, show } = await network(route.chain);
    const address = show(depositAddress(route, fromHex(own.commit)));
    const theirs = parse(answer.address);
    if (
      !theirs ||
      show(theirs) !== address ||
      derivation.inner !== own.inner ||
      derivation.commit !== own.commit
    )
      throw new VerificationError(
        "wrong_address",
        `Deposits to ${answer.address} would not credit ${recipient}.`,
      );
    const call = await refundCall(route, own);
    if (transfer.refund && !sameCall(call, transfer.refund))
      refuse("The API gives another way back than the one of this address.");
    // A setting of the vault, which nobody can change.
    const minimum = {
      units: BigInt(route.rules.minimum) * 10n ** BigInt(route.decimals - 7),
      decimals: route.decimals,
    };
    if (amount.units < minimum.units)
      throw new VerificationError(
        "below_minimum",
        "The amount is below the smallest deposit the vault takes.",
      );
    return {
      type: "send_to_vault",
      chain: route.chain,
      address,
      commit: own.commit,
      memo: own.memo,
      amount,
      minimum,
      refund: { address: refundAddress, inner: own.inner, call },
    };
  };
}

/**
 * The most that the call may let the gateway keep: what the integrator said, or the fee
 * that the gateway charges now or has announced.
 */
async function allowedFee(
  units: bigint,
  route: PinnedRoute,
  sources: Sources,
): Promise<bigint> {
  if (sources.maxFee !== undefined) return sources.maxFee;
  const gateway = await compareGateway(route, sources);
  return gatewayFee(gateway, "withdrawal", units).highest;
}

async function withdrawal(
  request: TransferRequest,
  route: PinnedRoute,
  sources: Sources,
): Promise<Check> {
  const { sender: owner, recipient, amount } = request;
  if (!owner) throw new RangeError("a withdrawal needs a sender");
  if (request.memo !== undefined)
    throw new RangeError("only a deposit takes a memo");
  await parseAddress(route.chain, recipient);
  if (sources.maxFee === undefined && !sources.rpc)
    throw new RangeError("set `rpc` or pass `maxFee` to bound the fee");
  return async (transfer) => {
    const next = action(transfer);
    if (!next) return null;
    const wrong =
      "The API asks the user to sign something other than this withdrawal.";
    if (next.type !== "invoke_stellar_contract") refuse(wrong);
    const argument = next.arguments.find((a) => a.name === "max_fee");
    const maxFee = argument ? readI128(argument.value) : null;
    if (maxFee === null || maxFee < 0n || maxFee >= amount.units) refuse(wrong);
    if (maxFee > (await allowedFee(amount.units, route, sources)))
      throw new VerificationError(
        "fee_too_high",
        "The call would let the gateway keep more than its announced fee.",
      );
    const own = await gatewayWithdrawal({
      gateway: route.contracts.gateway,
      owner,
      units: amount.units,
      chain: route.chain,
      recipient,
      salt: await transferSalt(transfer.id),
      maxFee,
    });
    if (
      next.contract !== own.contract ||
      next.function !== own.function ||
      next.arguments.map((a) => a.value).join() !==
        own.arguments.map((a) => a.value).join()
    )
      refuse(wrong);
    return { type: "invoke_stellar_contract", ...own };
  };
}

/** Looks at the request before anything is sent. The result looks at the answer. */
export async function checkTransfer(
  request: TransferRequest,
  sources: Sources,
): Promise<Check> {
  const route = sources.routes.find((r) => r.asset === request.asset);
  if (!route)
    throw new RangeError(`pin the route of ${request.asset} in \`routes\``);
  const into = request.destination_chain === chains.stellarTestnet;
  const [from, to] = into
    ? [route.chain, chains.stellarTestnet]
    : [chains.stellarTestnet, route.chain];
  if (request.source_chain !== from || request.destination_chain !== to)
    throw new RangeError(`the route of ${route.asset} is ${from} to ${to}`);
  const decimals = into ? route.decimals : 7;
  if (request.amount.decimals !== decimals)
    throw new RangeError(`the amount needs ${decimals} decimals`);
  // Vaults count in units of the token on Stellar.
  stellarUnits(request.amount);
  return (into ? deposit : withdrawal)(request, route, sources);
}
