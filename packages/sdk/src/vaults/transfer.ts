// What the API says about a transfer of a vault has to match what follows from the pinned
// route and from the gateway contract on Stellar.
import { keccak_256 } from "@noble/hashes/sha3.js";

import { stellarUnits } from "../amount.ts";
import { type Fetch, readGateway } from "../bridge.ts";
import { concat, fromHex, toHex, utf8 } from "../bytes.ts";
import { chains } from "../chains.ts";
import type { Instructions } from "../client.ts";
import { commit } from "../deposit.ts";
import { VerificationError } from "../errors.ts";
import type { NextAction, Transfer, TransferRequest } from "../types.ts";
import { network, parseAddress, type PinnedRoute } from "../vaults.ts";
import { gatewayWithdrawal, transferSalt } from "../withdrawal.ts";

export interface Sources {
  routes: PinnedRoute[];
  rpc?: string | string[];
  passphrase?: string;
  fetch: Fetch;
  signal?: AbortSignal;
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
): Promise<void> {
  const { rpc, fetch, signal } = sources;
  if (!rpc) throw new RangeError("set `rpc` to check deposit addresses");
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
}

function deposit(
  request: TransferRequest,
  route: PinnedRoute,
  sources: Sources,
): Check {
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
    const own = await commit({
      gateway: route.contracts.gateway,
      recipient: request.recipient,
      salt: derivation.salt,
      ...(sources.passphrase && { passphrase: sources.passphrase }),
    });
    const { depositAddress, parse, show } = await network(route.chain);
    const address = show(depositAddress(route, fromHex(own)));
    const theirs = parse(answer.address);
    if (!theirs || show(theirs) !== address)
      throw new VerificationError(
        "wrong_address",
        `Deposits to ${answer.address} would not credit ${request.recipient}.`,
      );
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
      commit: own,
      amount,
      minimum,
    };
  };
}

async function withdrawal(
  request: TransferRequest,
  route: PinnedRoute,
): Promise<Check> {
  const { sender: owner, recipient, amount } = request;
  if (!owner) throw new RangeError("a withdrawal needs a sender");
  await parseAddress(route.chain, recipient);
  return async (transfer) => {
    const next = action(transfer);
    if (!next) return null;
    const own = await gatewayWithdrawal({
      gateway: route.contracts.gateway,
      owner,
      units: amount.units,
      chain: route.chain,
      recipient,
      salt: await transferSalt(transfer.id),
    });
    if (
      next.type !== "invoke_stellar_contract" ||
      next.contract !== own.contract ||
      next.function !== own.function ||
      next.arguments.map((a) => a.value).join() !==
        own.arguments.map((a) => a.value).join()
    )
      refuse(
        "The API asks the user to sign something other than this withdrawal.",
      );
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
  return into ? deposit(request, route, sources) : withdrawal(request, route);
}
