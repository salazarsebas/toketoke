// A copy of thruput/relay/src/paying.ts, which the website image does not have. A test keeps them equal.
/**
 * Who creates an entry in one of our contracts pays for it, with Thruput's coin. The contract takes the amount itself, so
 * it needs an allowance, and that has to be in the same transaction.
 *
 * This file needs nothing else of the relay, so that a website can use it too.
 */
import {
  type ContractAddress,
  gasAmount,
  type Invocation,
} from "@thruputchain/client";
import { ERC20 } from "@thruputchain/client/contracts";
import { NATIVE_TOKEN_ADDRESS } from "@thruputchain/protocol";

/** For each of the two calls to the coin. */
export const COIN_GAS = gasAmount(1_000_000n);

/**
 * The calls of one transaction, in this order: allow `contract` to take exactly `units`, our call, and delete the allowance.
 *
 * The third one is needed. An allowance is an entry of the coin's own contract, which pays the deposit for it and may have
 * nothing left. An entry that is made and deleted in one transaction needs none. It also takes back whatever was not used,
 * and what an earlier transaction may have left.
 */
export const paying = (
  contract: ContractAddress,
  units: bigint,
  call: Invocation,
): [Invocation, Invocation, Invocation] => [
  ERC20.v0_1.adjustAllowance.invocation(NATIVE_TOKEN_ADDRESS, COIN_GAS, {
    spender: contract,
    difference: units,
  }),
  call,
  ERC20.v0_1.deleteAllowance.invocation(NATIVE_TOKEN_ADDRESS, COIN_GAS, {
    spender: contract,
  }),
];
