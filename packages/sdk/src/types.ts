// The shapes of docs/api/openapi.yaml, with amounts as bigint.
import type { RefundCall } from "./vaults.ts";

export interface Amount {
  /** Whole number of the smallest unit. */
  units: bigint;
  decimals: number;
}

export type Direction = "deposit" | "withdrawal";

export type TransferStatus =
  | "awaiting_funds"
  | "confirming"
  | "authorizing"
  | "settling"
  | "action_required"
  | "on_hold"
  | "refunding"
  | "completed"
  | "refunded"
  | "expired";

export interface ChainTransaction {
  chain: string;
  hash: string;
  index?: number | null;
  confirmations: number;
  required_confirmations: number;
  url: string | null;
}

export interface TransferRequest {
  asset: string;
  source_chain: string;
  destination_chain: string;
  amount: Amount;
  recipient: string;
  /** Required for a withdrawal. */
  sender?: string;
  /**
   * Required for a deposit: your own address on the source network, one that you can sign
   * with, never one of an exchange. For bitcoin a `tb1q` address (`bcrt1q` on regtest).
   */
  refund_address?: string;
  /** Deposit of a route to a classic account that an exchange shares: a decimal number. */
  memo?: string;
  /** Public https address that gets a signed POST for each change of status. */
  webhook_url?: string;
}

export interface DepositAddress {
  address: string;
  recipient: string;
  refund_address: string | null;
  minimum: Amount;
  derivation:
    | { type: "bitcoin_p2wsh"; version: number; salt: number }
    | {
        type: "vault";
        salt: number;
        memo: string | null;
        /** Words are 32 bytes in hex. `commit` is `keccak256(inner || refund)`. */
        refund: string;
        inner: string;
        commit: string;
      };
}

export type NextAction =
  | { type: "send_to_address"; amount: Amount; deposit_address: DepositAddress }
  | {
      type: "invoke_stellar_contract";
      chain: string;
      contract: string;
      function: string;
      arguments: { name: string; value: string }[];
    }
  | { type: "add_trustline"; chain: string; account: string; asset: string }
  | { type: "claim_refund"; opens_at_height: number; witness_script: string };

export interface Transfer {
  id: string;
  version: number;
  direction: Direction;
  asset: string;
  source_chain: string;
  destination_chain: string;
  status: TransferStatus;
  step: string | null;
  final: boolean;
  reason: string | null;
  amounts: {
    sent: Amount | null;
    fee: Amount;
    expected: Amount;
    received: Amount | null;
  };
  sender: string | null;
  recipient: string;
  refund_address: string | null;
  next_action: NextAction | null;
  /**
   * Deposit of a route, while nothing was swept: the call with which the refund address
   * takes the coins back. Believe your own `refundCall`, not this.
   */
  refund?: RefundCall | null;
  source_transaction: ChainTransaction | null;
  destination_transaction: ChainTransaction | null;
  refund_transaction: ChainTransaction | null;
  message_id: string | null;
  estimated_completion_at: string | null;
  expires_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface TransferHistoryEntry {
  version: number;
  status: TransferStatus;
  step: string | null;
  reason: string | null;
  transaction: ChainTransaction | null;
  detail: string;
  at: string;
}

export interface TransferDetail extends Transfer {
  history: TransferHistoryEntry[];
}

export interface TransferPage {
  data: Transfer[];
  next_cursor: string | null;
}

export interface TransactionLookup {
  chain: string;
  hash: string;
  result: "tracked" | "unrelated" | "not_seen";
  transfers: Transfer[];
  chain_height: number;
  checked_at: string;
}

export interface Asset {
  id: string;
  symbol: string;
  name: string;
  deployments: {
    chain: string;
    chain_name: string;
    kind: string;
    reference: string | null;
    contract?: string | null;
    decimals: number;
  }[];
}

export interface Route {
  asset: string;
  direction: Direction;
  source_chain: string;
  destination_chain: string;
  status: "open" | "paused";
  reason: string | null;
  minimum: Amount;
  maximum: Amount;
  available: Amount;
  fee: {
    basis_points: number;
    minimum: Amount;
    /** An announced change of the smallest fee of a route. */
    next?: { minimum: Amount; from: string } | null;
  };
  source_confirmations: number;
  destination_confirmations: number;
  estimated_seconds: number;
}

export type QuoteRequest = Pick<
  TransferRequest,
  "asset" | "source_chain" | "destination_chain" | "amount"
>;

export interface Quote {
  asset: string;
  direction: Direction;
  send: Amount;
  fee: Amount;
  receive: Amount;
  /** Withdrawal of a route: what the contract call allows the gateway to keep. */
  max_fee?: Amount | null;
  estimated_seconds: number;
}

export interface Reserve {
  asset: string;
  external_chain: string;
  status: "covered" | "short" | "unknown";
  locked: {
    amount: Amount;
    height: number;
    observed_at: string;
    addresses: string[];
  };
  issued: {
    amount: Amount;
    height: number;
    observed_at: string;
    contract: string;
  };
  in_transit: { deposits: Amount; withdrawals: Amount };
}

export interface NetworkStatus {
  status: "operational" | "degraded" | "down";
  checked_at: string;
  contracts: {
    bridge: string;
    bitcoin_client: string;
    guardian_registry: string;
    issuer: string;
    token: string;
  };
  directions: {
    asset: string;
    direction: Direction;
    status: "open" | "stopped" | "unavailable";
    since: string | null;
    stopped_by: string | null;
    until: string | null;
    /** Why it is not open, such as `stopped` or `fee_wallet_empty`. An open list. */
    reason: string | null;
    available: Amount;
    maximum: Amount;
    total_remaining: Amount | null;
  }[];
  /** Per vault of a route: the number of its guardians, and a change that is pending. */
  vaults?: {
    asset: string;
    set: number;
    pending: {
      kind: "guardians" | "recovery";
      /** From when it can happen. Null while that is not known. */
      ready_at: string | null;
    } | null;
  }[];
  chains: {
    chain: string;
    name: string;
    status: "operational" | "degraded" | "down";
    height: number;
    block_time: string;
    observed_at: string;
    light_client_height?: number | null;
  }[];
  guardians: {
    set: number;
    vault_version: number;
    members: {
      /** What the deployment calls it. Null if its keys are not confirmed on chain. */
      name?: string | null;
      role: "operator" | "cosigner";
      account: string;
      key?: string | null;
      last_signed_at: string | null;
      last_signed_url: string | null;
    }[];
  };
}

export interface Problem {
  type: string;
  title: string;
  status: number;
  code: string;
  detail: string;
  request_id: string;
  errors?: { pointer: string; code: string; detail: string }[];
}
