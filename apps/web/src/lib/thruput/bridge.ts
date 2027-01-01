/* eslint-disable */
// A copy of thruput/relay/src/bindings/bridge.ts, which the website image does not have. A test keeps them equal.
// Generated from toketoke_thruput_bridge.spec.xdr - Bridge interface v0.1.0
// Generated from toketoke_thruput_bridge.spec.xdr - ERC20 interface v0.1.79
// Generated from toketoke_thruput_bridge.spec.xdr - ERC20Metadata interface v0.1.79
// DO NOT EDIT. Re-run codegen to update.

import * as __gh_client_contract from "@thruputchain/client/contract";
import * as __gh_contract_spec from "@thruputchain/contract-spec";
import * as __gh_protocol from "@thruputchain/protocol";
import * as __gh_protocol_utils from "@thruputchain/protocol/utils";

const __gh_s = __gh_contract_spec.contractSpecString;

const __gh_entrypoints = {
  Bridge: {
    v0_1: {
      abandon: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("fea8fa1985a4d12a"),
      ),
      available: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("e44988c2dab20358"),
      ),
      begin: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("6e9d908c132b43b4"),
      ),
      burn: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("b893ada8325bd4a9"),
      ),
      burned: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("a4a437ddd944ec8a"),
      ),
      burns: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("4cb5a5f851ac971f"),
      ),
      mint: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("be176091c3c4b6d7"),
      ),
      mintResumed: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("16cf303b4b417da1"),
      ),
      paid: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("7d98d593c2da8c08"),
      ),
      progress: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("b18ed4a8d1a7461e"),
      ),
      resume: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("5edd745d5a16d5cf"),
      ),
      setUp: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("aba6f5c6ef8f5f6a"),
      ),
      settings: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("2d05f615453503cf"),
      ),
    },
  },
  ERC20: {
    v0_1: {
      adjustAllowance: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("d5acf88949a80342"),
      ),
      allowance: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("d296058ebcf260cb"),
      ),
      deleteAllowance: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("dafe89d86eaf8ddf"),
      ),
      deleteBalance: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("2924d916f07d51aa"),
      ),
      getBalance: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("b921b642d31d7dac"),
      ),
      getBalanceOf: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("41ac95d6e06e2620"),
      ),
      initialize: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("18944c3aa4944671"),
      ),
      mint: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("f3f3bd9dede066a3"),
      ),
      totalSupply: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("2cbfcd0cb5c3f962"),
      ),
      transfer: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("63285b3523f9dc3f"),
      ),
      transferFrom: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("695be60513fcc294"),
      ),
    },
  },
  ERC20Metadata: {
    v0_1: {
      decimals: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("d9462e42964991d0"),
      ),
      initialize: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("f65b96296d684b0b"),
      ),
      name: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("51ad51ee8a5d9dd8"),
      ),
      symbol: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("3ddac721aa5abdea"),
      ),
    },
  },
} as const;

export namespace thruput_erc20_if {
  export namespace v0_1 {
    export namespace error {
      export type ERC20Error = 1n | 2n | 3n | 4n | 5n | 100n;
    }

    export namespace events {
      export interface AllowanceChangeEvent extends __gh_client_contract.DecodedContractEvent<
        "AllowanceChangeEvent",
        {
          owner: __gh_protocol.ContractAddress;
          spender: __gh_protocol.ContractAddress;
        },
        { difference: bigint }
      > {}

      export interface AllowanceChangeEventFilter {
        owner?: __gh_client_contract.ContractEventFilterValue<__gh_protocol.ContractAddress>;
        spender?: __gh_client_contract.ContractEventFilterValue<__gh_protocol.ContractAddress>;
      }

      export interface AllowanceDeleteEvent extends __gh_client_contract.DecodedContractEvent<
        "AllowanceDeleteEvent",
        {
          owner: __gh_protocol.ContractAddress;
          spender: __gh_protocol.ContractAddress;
        },
        { removed: bigint }
      > {}

      export interface AllowanceDeleteEventFilter {
        owner?: __gh_client_contract.ContractEventFilterValue<__gh_protocol.ContractAddress>;
        spender?: __gh_client_contract.ContractEventFilterValue<__gh_protocol.ContractAddress>;
      }

      export interface MintEvent extends __gh_client_contract.DecodedContractEvent<
        "MintEvent",
        { to: __gh_protocol.ContractAddress },
        { amount: bigint }
      > {}

      export interface MintEventFilter {
        to?: __gh_client_contract.ContractEventFilterValue<__gh_protocol.ContractAddress>;
      }

      export interface TransferEvent extends __gh_client_contract.DecodedContractEvent<
        "TransferEvent",
        {
          from: __gh_protocol.ContractAddress;
          to: __gh_protocol.ContractAddress;
        },
        { amount: bigint }
      > {}

      export interface TransferEventFilter {
        from?: __gh_client_contract.ContractEventFilterValue<__gh_protocol.ContractAddress>;
        to?: __gh_client_contract.ContractEventFilterValue<__gh_protocol.ContractAddress>;
      }
    }
  }
}

export namespace toketoke_thruput_bridge {
  export namespace v0_1 {
    export interface Burn {
      owner: __gh_protocol.ContractAddress;
      units: bigint;
      recipient: __gh_codegen.toketoke_thruput_bridge$v0_1$StellarAddress;
      at: bigint;
    }

    export interface Deposits {
      paid: bigint;
      balance: bigint;
      burn: bigint;
      reading: bigint;
      allowance: bigint;
    }

    export type Error =
      | 1n
      | 2n
      | 3n
      | 4n
      | 5n
      | 6n
      | 7n
      | 8n
      | 9n
      | 10n
      | 11n
      | 12n
      | 13n
      | 14n
      | 15n
      | 16n;

    export interface Settings {
      client: __gh_protocol.ContractAddress;
      escrow: __gh_client_contract.FixedBytes<32>;
      unpayable: __gh_client_contract.FixedBytes<32>[];
      minimum: bigint;
      maximum: bigint;
      burst: bigint;
      per_day: bigint;
      ceiling: bigint;
      smallest: bigint;
      deposits: __gh_codegen.toketoke_thruput_bridge$v0_1$Deposits;
    }

    export interface StellarAddress {
      kind: bigint;
      key: __gh_client_contract.FixedBytes<32>;
    }

    export interface Burned extends __gh_client_contract.DecodedContractEvent<
      "Burned",
      { number: bigint; owner: __gh_protocol.ContractAddress },
      {
        units: bigint;
        recipient: __gh_codegen.toketoke_thruput_bridge$v0_1$StellarAddress;
      }
    > {}

    export interface BurnedFilter {
      number?: __gh_client_contract.ContractEventFilterValue<bigint>;
      owner?: __gh_client_contract.ContractEventFilterValue<__gh_protocol.ContractAddress>;
    }

    export interface Minted extends __gh_client_contract.DecodedContractEvent<
      "Minted",
      {
        id: __gh_client_contract.FixedBytes<32>;
        recipient: __gh_protocol.ContractAddress;
      },
      { units: bigint }
    > {}

    export interface MintedFilter {
      id?: __gh_client_contract.ContractEventFilterValue<
        __gh_client_contract.FixedBytes<32>
      >;
      recipient?: __gh_client_contract.ContractEventFilterValue<__gh_protocol.ContractAddress>;
    }
  }
}

export namespace Bridge {
  export namespace v0_1 {
    export interface AbandonArgs {
      who: __gh_protocol.ContractAddress;
    }
    export type AbandonResult = void;

    export type AvailableArgs = void;
    export type AvailableResult = bigint;

    export interface BeginArgs {
      sequence: bigint;
      transaction: __gh_client_contract.FixedBytes<32>;
      piece: globalThis.Uint8Array;
      last: boolean;
    }
    export type BeginResult = void;

    export interface BurnArgs {
      units: bigint;
      recipient: __gh_codegen.toketoke_thruput_bridge$v0_1$StellarAddress;
    }
    export type BurnResult = bigint;

    export interface BurnedArgs {
      number: bigint;
    }
    export type BurnedResult =
      __gh_codegen.toketoke_thruput_bridge$v0_1$Burn | null;

    export type BurnsArgs = void;
    export type BurnsResult = bigint;

    export interface MintArgs {
      sequence: bigint;
      transaction: __gh_client_contract.FixedBytes<32>;
      results: globalThis.Uint8Array;
      outcome: globalThis.Uint8Array;
      index: bigint;
    }
    export type MintResult = void;

    export interface MintResumedArgs {
      outcome: globalThis.Uint8Array;
      index: bigint;
    }
    export type MintResumedResult = void;

    export interface PaidArgs {
      id: __gh_client_contract.FixedBytes<32>;
    }
    export type PaidResult = boolean;

    export interface ProgressArgs {
      who: __gh_protocol.ContractAddress;
    }
    export type ProgressResult = readonly [bigint, bigint, boolean] | null;

    export interface ResumeArgs {
      sequence: bigint;
      at: bigint;
      piece: globalThis.Uint8Array;
      last: boolean;
    }
    export type ResumeResult = void;

    export interface SetUpArgs {
      settings: __gh_codegen.toketoke_thruput_bridge$v0_1$Settings;
    }
    export type SetUpResult = void;

    export type SettingsArgs = void;
    export type SettingsResult =
      __gh_codegen.toketoke_thruput_bridge$v0_1$Settings;

    export type DeclaredException = {
      kind: "declared";
      name: "Error";
      selector: 0x78bb2af352aad1b9n;
      value: __gh_codegen.toketoke_thruput_bridge$v0_1$Error;
    };
    export type Exception =
      __gh_client_contract.ContractException<DeclaredException>;
  }
}

export namespace ERC20 {
  export namespace v0_1 {
    export interface AdjustAllowanceArgs {
      spender: __gh_protocol.ContractAddress;
      difference: bigint;
    }
    export type AdjustAllowanceResult = void;

    export interface AllowanceArgs {
      owner: __gh_protocol.ContractAddress;
      spender: __gh_protocol.ContractAddress;
    }
    export type AllowanceResult = bigint;

    export interface DeleteAllowanceArgs {
      spender: __gh_protocol.ContractAddress;
    }
    export type DeleteAllowanceResult = void;

    export type DeleteBalanceArgs = void;
    export type DeleteBalanceResult = void;

    export type GetBalanceArgs = void;
    export type GetBalanceResult = bigint;

    export interface GetBalanceOfArgs {
      addr: __gh_protocol.ContractAddress;
    }
    export type GetBalanceOfResult = bigint;

    export interface InitializeArgs {
      administrator: __gh_protocol.ContractAddress;
    }
    export type InitializeResult = void;

    export interface MintArgs {
      receiver: __gh_protocol.ContractAddress;
      amount: bigint;
    }
    export type MintResult = void;

    export type TotalSupplyArgs = void;
    export type TotalSupplyResult = bigint;

    export interface TransferArgs {
      receiver: __gh_protocol.ContractAddress;
      amount: bigint;
    }
    export type TransferResult = void;

    export interface TransferFromArgs {
      owner: __gh_protocol.ContractAddress;
      receiver: __gh_protocol.ContractAddress;
      amount: bigint;
    }
    export type TransferFromResult = void;

    export type DeclaredException = {
      kind: "declared";
      name: "ERC20Error";
      selector: 0xf63c8b1f5e7e2fe0n;
      value: __gh_codegen.thruput_erc20_if$v0_1$error$ERC20Error;
    };
    export type Exception =
      __gh_client_contract.ContractException<DeclaredException>;
  }
}

export namespace ERC20Metadata {
  export namespace v0_1 {
    export type DecimalsArgs = void;
    export type DecimalsResult = bigint | null;

    export interface InitializeArgs {
      administrator: __gh_protocol.ContractAddress;
      name: string | null;
      symbol: string | null;
      decimals: bigint | null;
    }
    export type InitializeResult = void;

    export type NameArgs = void;
    export type NameResult = string | null;

    export type SymbolArgs = void;
    export type SymbolResult = string | null;

    export type DeclaredException = never;
    export type Exception =
      __gh_client_contract.ContractException<DeclaredException>;
  }
}

export const spec: __gh_client_contract.ContractSpec = {
  interfaces: [
    {
      name: __gh_s("Bridge"),
      vers: __gh_s("0.1.0"),
      throws: [
        {
          selector: 0x78bb2af352aad1b9n,
          ty: {
            v: __gh_contract_spec.ContractTypeKind.Named,
            named: {
              crate_name: __gh_s("toketoke-thruput-bridge"),
              major: __gh_s("0.1"),
              module_path: __gh_s("toketoke_thruput_bridge"),
              declared: __gh_s("Error"),
            },
          },
        },
      ],
      methods: [
        {
          name: __gh_s("abandon"),
          args: [
            {
              name: __gh_s("who"),
              ty: { v: __gh_contract_spec.ContractTypeKind.Address },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
        },
        {
          name: __gh_s("available"),
          args: [],
          return_type: { v: __gh_contract_spec.ContractTypeKind.I128 },
          effect: __gh_client_contract.ContractMethodEffect.EffectReadOnly,
        },
        {
          name: __gh_s("begin"),
          args: [
            {
              name: __gh_s("sequence"),
              ty: { v: __gh_contract_spec.ContractTypeKind.U32 },
            },
            {
              name: __gh_s("transaction"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Array,
                array: {
                  element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                  len: 32n,
                },
              },
            },
            {
              name: __gh_s("piece"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Vector,
                vector: {
                  element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                  max_len: 4294967295n,
                },
              },
            },
            {
              name: __gh_s("last"),
              ty: { v: __gh_contract_spec.ContractTypeKind.Bool },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
        },
        {
          name: __gh_s("burn"),
          args: [
            {
              name: __gh_s("units"),
              ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
            },
            {
              name: __gh_s("recipient"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Named,
                named: {
                  crate_name: __gh_s("toketoke-thruput-bridge"),
                  major: __gh_s("0.1"),
                  module_path: __gh_s("toketoke_thruput_bridge"),
                  declared: __gh_s("StellarAddress"),
                },
              },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.U64 },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
        },
        {
          name: __gh_s("burned"),
          args: [
            {
              name: __gh_s("number"),
              ty: { v: __gh_contract_spec.ContractTypeKind.U64 },
            },
          ],
          return_type: {
            v: __gh_contract_spec.ContractTypeKind.Option,
            option_inner: {
              v: __gh_contract_spec.ContractTypeKind.Named,
              named: {
                crate_name: __gh_s("toketoke-thruput-bridge"),
                major: __gh_s("0.1"),
                module_path: __gh_s("toketoke_thruput_bridge"),
                declared: __gh_s("Burn"),
              },
            },
          },
          effect: __gh_client_contract.ContractMethodEffect.EffectReadOnly,
        },
        {
          name: __gh_s("burns"),
          args: [],
          return_type: { v: __gh_contract_spec.ContractTypeKind.U64 },
          effect: __gh_client_contract.ContractMethodEffect.EffectReadOnly,
        },
        {
          name: __gh_s("mint"),
          args: [
            {
              name: __gh_s("sequence"),
              ty: { v: __gh_contract_spec.ContractTypeKind.U32 },
            },
            {
              name: __gh_s("transaction"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Array,
                array: {
                  element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                  len: 32n,
                },
              },
            },
            {
              name: __gh_s("results"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Vector,
                vector: {
                  element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                  max_len: 4294967295n,
                },
              },
            },
            {
              name: __gh_s("outcome"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Vector,
                vector: {
                  element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                  max_len: 4294967295n,
                },
              },
            },
            {
              name: __gh_s("index"),
              ty: { v: __gh_contract_spec.ContractTypeKind.U32 },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
        },
        {
          name: __gh_s("mint_resumed"),
          args: [
            {
              name: __gh_s("outcome"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Vector,
                vector: {
                  element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                  max_len: 4294967295n,
                },
              },
            },
            {
              name: __gh_s("index"),
              ty: { v: __gh_contract_spec.ContractTypeKind.U32 },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
        },
        {
          name: __gh_s("paid"),
          args: [
            {
              name: __gh_s("id"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Array,
                array: {
                  element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                  len: 32n,
                },
              },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Bool },
          effect: __gh_client_contract.ContractMethodEffect.EffectReadOnly,
        },
        {
          name: __gh_s("progress"),
          args: [
            {
              name: __gh_s("who"),
              ty: { v: __gh_contract_spec.ContractTypeKind.Address },
            },
          ],
          return_type: {
            v: __gh_contract_spec.ContractTypeKind.Option,
            option_inner: {
              v: __gh_contract_spec.ContractTypeKind.Tuple,
              tuple: [
                { v: __gh_contract_spec.ContractTypeKind.U32 },
                { v: __gh_contract_spec.ContractTypeKind.U64 },
                { v: __gh_contract_spec.ContractTypeKind.Bool },
              ],
            },
          },
          effect: __gh_client_contract.ContractMethodEffect.EffectReadOnly,
        },
        {
          name: __gh_s("resume"),
          args: [
            {
              name: __gh_s("sequence"),
              ty: { v: __gh_contract_spec.ContractTypeKind.U32 },
            },
            {
              name: __gh_s("at"),
              ty: { v: __gh_contract_spec.ContractTypeKind.U64 },
            },
            {
              name: __gh_s("piece"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Vector,
                vector: {
                  element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                  max_len: 4294967295n,
                },
              },
            },
            {
              name: __gh_s("last"),
              ty: { v: __gh_contract_spec.ContractTypeKind.Bool },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
        },
        {
          name: __gh_s("set_up"),
          args: [
            {
              name: __gh_s("settings"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Named,
                named: {
                  crate_name: __gh_s("toketoke-thruput-bridge"),
                  major: __gh_s("0.1"),
                  module_path: __gh_s("toketoke_thruput_bridge"),
                  declared: __gh_s("Settings"),
                },
              },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
        },
        {
          name: __gh_s("settings"),
          args: [],
          return_type: {
            v: __gh_contract_spec.ContractTypeKind.Named,
            named: {
              crate_name: __gh_s("toketoke-thruput-bridge"),
              major: __gh_s("0.1"),
              module_path: __gh_s("toketoke_thruput_bridge"),
              declared: __gh_s("Settings"),
            },
          },
          effect: __gh_client_contract.ContractMethodEffect.EffectReadOnly,
        },
      ],
    },
    {
      name: __gh_s("ERC20"),
      vers: __gh_s("0.1.79"),
      throws: [
        {
          selector: 0xf63c8b1f5e7e2fe0n,
          ty: {
            v: __gh_contract_spec.ContractTypeKind.Named,
            named: {
              crate_name: __gh_s("thruput-erc20-if"),
              major: __gh_s("0.1"),
              module_path: __gh_s("thruput_erc20_if::error"),
              declared: __gh_s("ERC20Error"),
            },
          },
        },
      ],
      methods: [
        {
          name: __gh_s("adjust_allowance"),
          args: [
            {
              name: __gh_s("spender"),
              ty: { v: __gh_contract_spec.ContractTypeKind.Address },
            },
            {
              name: __gh_s("difference"),
              ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
        },
        {
          name: __gh_s("allowance"),
          args: [
            {
              name: __gh_s("owner"),
              ty: { v: __gh_contract_spec.ContractTypeKind.Address },
            },
            {
              name: __gh_s("spender"),
              ty: { v: __gh_contract_spec.ContractTypeKind.Address },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.I128 },
          effect: __gh_client_contract.ContractMethodEffect.EffectReadOnly,
        },
        {
          name: __gh_s("delete_allowance"),
          args: [
            {
              name: __gh_s("spender"),
              ty: { v: __gh_contract_spec.ContractTypeKind.Address },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
        },
        {
          name: __gh_s("delete_balance"),
          args: [],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
        },
        {
          name: __gh_s("get_balance"),
          args: [],
          return_type: { v: __gh_contract_spec.ContractTypeKind.I128 },
          effect: __gh_client_contract.ContractMethodEffect.EffectReadOnly,
        },
        {
          name: __gh_s("get_balance_of"),
          args: [
            {
              name: __gh_s("addr"),
              ty: { v: __gh_contract_spec.ContractTypeKind.Address },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.I128 },
          effect: __gh_client_contract.ContractMethodEffect.EffectReadOnly,
        },
        {
          name: __gh_s("initialize"),
          args: [
            {
              name: __gh_s("administrator"),
              ty: { v: __gh_contract_spec.ContractTypeKind.Address },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
        },
        {
          name: __gh_s("mint"),
          args: [
            {
              name: __gh_s("receiver"),
              ty: { v: __gh_contract_spec.ContractTypeKind.Address },
            },
            {
              name: __gh_s("amount"),
              ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
        },
        {
          name: __gh_s("total_supply"),
          args: [],
          return_type: { v: __gh_contract_spec.ContractTypeKind.I128 },
          effect: __gh_client_contract.ContractMethodEffect.EffectReadOnly,
        },
        {
          name: __gh_s("transfer"),
          args: [
            {
              name: __gh_s("receiver"),
              ty: { v: __gh_contract_spec.ContractTypeKind.Address },
            },
            {
              name: __gh_s("amount"),
              ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
        },
        {
          name: __gh_s("transfer_from"),
          args: [
            {
              name: __gh_s("owner"),
              ty: { v: __gh_contract_spec.ContractTypeKind.Address },
            },
            {
              name: __gh_s("receiver"),
              ty: { v: __gh_contract_spec.ContractTypeKind.Address },
            },
            {
              name: __gh_s("amount"),
              ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
        },
      ],
    },
    {
      name: __gh_s("ERC20Metadata"),
      vers: __gh_s("0.1.79"),
      throws: [],
      methods: [
        {
          name: __gh_s("decimals"),
          args: [],
          return_type: {
            v: __gh_contract_spec.ContractTypeKind.Option,
            option_inner: { v: __gh_contract_spec.ContractTypeKind.U32 },
          },
          effect: null,
        },
        {
          name: __gh_s("initialize"),
          args: [
            {
              name: __gh_s("administrator"),
              ty: { v: __gh_contract_spec.ContractTypeKind.Address },
            },
            {
              name: __gh_s("name"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Option,
                option_inner: { v: __gh_contract_spec.ContractTypeKind.String },
              },
            },
            {
              name: __gh_s("symbol"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Option,
                option_inner: { v: __gh_contract_spec.ContractTypeKind.String },
              },
            },
            {
              name: __gh_s("decimals"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Option,
                option_inner: { v: __gh_contract_spec.ContractTypeKind.U32 },
              },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: null,
        },
        {
          name: __gh_s("name"),
          args: [],
          return_type: {
            v: __gh_contract_spec.ContractTypeKind.Option,
            option_inner: { v: __gh_contract_spec.ContractTypeKind.String },
          },
          effect: null,
        },
        {
          name: __gh_s("symbol"),
          args: [],
          return_type: {
            v: __gh_contract_spec.ContractTypeKind.Option,
            option_inner: { v: __gh_contract_spec.ContractTypeKind.String },
          },
          effect: null,
        },
      ],
    },
  ],
  type_defs: [
    {
      v: __gh_contract_spec.ContractTypeDefKind.TypeDefEnum,
      enum_def: {
        name: {
          crate_name: __gh_s("thruput-erc20-if"),
          major: __gh_s("0.1"),
          module_path: __gh_s("thruput_erc20_if::error"),
          declared: __gh_s("ERC20Error"),
        },
        variants: [
          { name: __gh_s("AlreadyInitialized"), value: 1n },
          { name: __gh_s("MustBeContractOwner"), value: 2n },
          { name: __gh_s("TooLarge"), value: 3n },
          { name: __gh_s("BalanceNotZero"), value: 4n },
          { name: __gh_s("NegativeAmount"), value: 5n },
          { name: __gh_s("Internal"), value: 100n },
        ],
      },
    },
    {
      v: __gh_contract_spec.ContractTypeDefKind.TypeDefStruct,
      struct_def: {
        name: {
          crate_name: __gh_s("toketoke-thruput-bridge"),
          major: __gh_s("0.1"),
          module_path: __gh_s("toketoke_thruput_bridge"),
          declared: __gh_s("Burn"),
        },
        fields: [
          {
            name: __gh_s("owner"),
            ty: { v: __gh_contract_spec.ContractTypeKind.Address },
          },
          {
            name: __gh_s("units"),
            ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
          },
          {
            name: __gh_s("recipient"),
            ty: {
              v: __gh_contract_spec.ContractTypeKind.Named,
              named: {
                crate_name: __gh_s("toketoke-thruput-bridge"),
                major: __gh_s("0.1"),
                module_path: __gh_s("toketoke_thruput_bridge"),
                declared: __gh_s("StellarAddress"),
              },
            },
          },
          {
            name: __gh_s("at"),
            ty: { v: __gh_contract_spec.ContractTypeKind.U64 },
          },
        ],
      },
    },
    {
      v: __gh_contract_spec.ContractTypeDefKind.TypeDefStruct,
      struct_def: {
        name: {
          crate_name: __gh_s("toketoke-thruput-bridge"),
          major: __gh_s("0.1"),
          module_path: __gh_s("toketoke_thruput_bridge"),
          declared: __gh_s("Deposits"),
        },
        fields: [
          {
            name: __gh_s("paid"),
            ty: { v: __gh_contract_spec.ContractTypeKind.I64 },
          },
          {
            name: __gh_s("balance"),
            ty: { v: __gh_contract_spec.ContractTypeKind.I64 },
          },
          {
            name: __gh_s("burn"),
            ty: { v: __gh_contract_spec.ContractTypeKind.I64 },
          },
          {
            name: __gh_s("reading"),
            ty: { v: __gh_contract_spec.ContractTypeKind.I64 },
          },
          {
            name: __gh_s("allowance"),
            ty: { v: __gh_contract_spec.ContractTypeKind.I64 },
          },
        ],
      },
    },
    {
      v: __gh_contract_spec.ContractTypeDefKind.TypeDefEnum,
      enum_def: {
        name: {
          crate_name: __gh_s("toketoke-thruput-bridge"),
          major: __gh_s("0.1"),
          module_path: __gh_s("toketoke_thruput_bridge"),
          declared: __gh_s("Error"),
        },
        variants: [
          { name: __gh_s("AlreadySetUp"), value: 1n },
          { name: __gh_s("BadSettings"), value: 2n },
          { name: __gh_s("Malformed"), value: 3n },
          { name: __gh_s("UnknownLedger"), value: 4n },
          { name: __gh_s("WrongResults"), value: 5n },
          { name: __gh_s("NotThere"), value: 6n },
          { name: __gh_s("Failed"), value: 7n },
          { name: __gh_s("WrongOutcome"), value: 8n },
          { name: __gh_s("AlreadyPaid"), value: 9n },
          { name: __gh_s("BadAmount"), value: 10n },
          { name: __gh_s("TooFast"), value: 11n },
          { name: __gh_s("TooMuch"), value: 12n },
          { name: __gh_s("BadRecipient"), value: 13n },
          { name: __gh_s("WrongPiece"), value: 14n },
          { name: __gh_s("TooEarly"), value: 15n },
          { name: __gh_s("TooSmall"), value: 16n },
        ],
      },
    },
    {
      v: __gh_contract_spec.ContractTypeDefKind.TypeDefStruct,
      struct_def: {
        name: {
          crate_name: __gh_s("toketoke-thruput-bridge"),
          major: __gh_s("0.1"),
          module_path: __gh_s("toketoke_thruput_bridge"),
          declared: __gh_s("Settings"),
        },
        fields: [
          {
            name: __gh_s("client"),
            ty: { v: __gh_contract_spec.ContractTypeKind.Address },
          },
          {
            name: __gh_s("escrow"),
            ty: {
              v: __gh_contract_spec.ContractTypeKind.Array,
              array: {
                element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                len: 32n,
              },
            },
          },
          {
            name: __gh_s("unpayable"),
            ty: {
              v: __gh_contract_spec.ContractTypeKind.Vector,
              vector: {
                element: {
                  v: __gh_contract_spec.ContractTypeKind.Array,
                  array: {
                    element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                    len: 32n,
                  },
                },
                max_len: 4294967295n,
              },
            },
          },
          {
            name: __gh_s("minimum"),
            ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
          },
          {
            name: __gh_s("maximum"),
            ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
          },
          {
            name: __gh_s("burst"),
            ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
          },
          {
            name: __gh_s("per_day"),
            ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
          },
          {
            name: __gh_s("ceiling"),
            ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
          },
          {
            name: __gh_s("smallest"),
            ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
          },
          {
            name: __gh_s("deposits"),
            ty: {
              v: __gh_contract_spec.ContractTypeKind.Named,
              named: {
                crate_name: __gh_s("toketoke-thruput-bridge"),
                major: __gh_s("0.1"),
                module_path: __gh_s("toketoke_thruput_bridge"),
                declared: __gh_s("Deposits"),
              },
            },
          },
        ],
      },
    },
    {
      v: __gh_contract_spec.ContractTypeDefKind.TypeDefStruct,
      struct_def: {
        name: {
          crate_name: __gh_s("toketoke-thruput-bridge"),
          major: __gh_s("0.1"),
          module_path: __gh_s("toketoke_thruput_bridge"),
          declared: __gh_s("StellarAddress"),
        },
        fields: [
          {
            name: __gh_s("kind"),
            ty: { v: __gh_contract_spec.ContractTypeKind.U32 },
          },
          {
            name: __gh_s("key"),
            ty: {
              v: __gh_contract_spec.ContractTypeKind.Array,
              array: {
                element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                len: 32n,
              },
            },
          },
        ],
      },
    },
  ],
  events: [
    {
      name: {
        crate_name: __gh_s("thruput-erc20-if"),
        major: __gh_s("0.1"),
        module_path: __gh_s("thruput_erc20_if::events"),
        declared: __gh_s("AllowanceChangeEvent"),
      },
      signature: __gh_protocol.topic(
        __gh_protocol_utils.fromHex(
          "b607e0e1095d9b516d05fdb9ed63e6717aec2740bda162dd0d6336d4a19335f7",
        ),
      ),
      topics: [
        {
          name: __gh_s("owner"),
          ty: { v: __gh_contract_spec.ContractTypeKind.Address },
        },
        {
          name: __gh_s("spender"),
          ty: { v: __gh_contract_spec.ContractTypeKind.Address },
        },
      ],
      fields: [
        {
          name: __gh_s("difference"),
          ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
        },
      ],
    },
    {
      name: {
        crate_name: __gh_s("thruput-erc20-if"),
        major: __gh_s("0.1"),
        module_path: __gh_s("thruput_erc20_if::events"),
        declared: __gh_s("AllowanceDeleteEvent"),
      },
      signature: __gh_protocol.topic(
        __gh_protocol_utils.fromHex(
          "9384f33409fa51703bb4dc8d7f5b87e469840866bde189d8a263c7b3be110872",
        ),
      ),
      topics: [
        {
          name: __gh_s("owner"),
          ty: { v: __gh_contract_spec.ContractTypeKind.Address },
        },
        {
          name: __gh_s("spender"),
          ty: { v: __gh_contract_spec.ContractTypeKind.Address },
        },
      ],
      fields: [
        {
          name: __gh_s("removed"),
          ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
        },
      ],
    },
    {
      name: {
        crate_name: __gh_s("thruput-erc20-if"),
        major: __gh_s("0.1"),
        module_path: __gh_s("thruput_erc20_if::events"),
        declared: __gh_s("MintEvent"),
      },
      signature: __gh_protocol.topic(
        __gh_protocol_utils.fromHex(
          "4e939db8b4598c749291f2b23802902094b3e6e5b0c4de6995429e25493287fc",
        ),
      ),
      topics: [
        {
          name: __gh_s("to"),
          ty: { v: __gh_contract_spec.ContractTypeKind.Address },
        },
      ],
      fields: [
        {
          name: __gh_s("amount"),
          ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
        },
      ],
    },
    {
      name: {
        crate_name: __gh_s("thruput-erc20-if"),
        major: __gh_s("0.1"),
        module_path: __gh_s("thruput_erc20_if::events"),
        declared: __gh_s("TransferEvent"),
      },
      signature: __gh_protocol.topic(
        __gh_protocol_utils.fromHex(
          "5229153abd7aabc422c9e2217845f087f3819787d3d72375155f4c65f2089cce",
        ),
      ),
      topics: [
        {
          name: __gh_s("from"),
          ty: { v: __gh_contract_spec.ContractTypeKind.Address },
        },
        {
          name: __gh_s("to"),
          ty: { v: __gh_contract_spec.ContractTypeKind.Address },
        },
      ],
      fields: [
        {
          name: __gh_s("amount"),
          ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
        },
      ],
    },
    {
      name: {
        crate_name: __gh_s("toketoke-thruput-bridge"),
        major: __gh_s("0.1"),
        module_path: __gh_s("toketoke_thruput_bridge"),
        declared: __gh_s("Burned"),
      },
      signature: __gh_protocol.topic(
        __gh_protocol_utils.fromHex(
          "2099deab5106c120b523ed832c7bf5e8eadd9533dec3bb809358ee48ad764575",
        ),
      ),
      topics: [
        {
          name: __gh_s("number"),
          ty: { v: __gh_contract_spec.ContractTypeKind.U64 },
        },
        {
          name: __gh_s("owner"),
          ty: { v: __gh_contract_spec.ContractTypeKind.Address },
        },
      ],
      fields: [
        {
          name: __gh_s("units"),
          ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
        },
        {
          name: __gh_s("recipient"),
          ty: {
            v: __gh_contract_spec.ContractTypeKind.Named,
            named: {
              crate_name: __gh_s("toketoke-thruput-bridge"),
              major: __gh_s("0.1"),
              module_path: __gh_s("toketoke_thruput_bridge"),
              declared: __gh_s("StellarAddress"),
            },
          },
        },
      ],
    },
    {
      name: {
        crate_name: __gh_s("toketoke-thruput-bridge"),
        major: __gh_s("0.1"),
        module_path: __gh_s("toketoke_thruput_bridge"),
        declared: __gh_s("Minted"),
      },
      signature: __gh_protocol.topic(
        __gh_protocol_utils.fromHex(
          "ebb95bc177299596d4bf7b2008b6ced2d1c6a7dafe8cafb409b3b3c370b841b5",
        ),
      ),
      topics: [
        {
          name: __gh_s("id"),
          ty: {
            v: __gh_contract_spec.ContractTypeKind.Array,
            array: {
              element: { v: __gh_contract_spec.ContractTypeKind.U8 },
              len: 32n,
            },
          },
        },
        {
          name: __gh_s("recipient"),
          ty: { v: __gh_contract_spec.ContractTypeKind.Address },
        },
      ],
      fields: [
        {
          name: __gh_s("units"),
          ty: { v: __gh_contract_spec.ContractTypeKind.I128 },
        },
      ],
    },
  ],
};

const __gh_codecs = __gh_client_contract.createContractCodecContext(
  spec.type_defs,
);

export const Bridge = {
  v0_1: {
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    abandon: __gh_client_contract.defineContractMethod<
      Bridge.v0_1.AbandonArgs,
      Bridge.v0_1.AbandonResult,
      Bridge.v0_1.DeclaredException
    >({
      interfaceName: "Bridge",
      interfaceVersion: "0.1.0",
      abiName: "abandon",
      publicName: "abandon",
      entrypoint: __gh_entrypoints.Bridge.v0_1.abandon,
      effect: spec.interfaces[0]!.methods[0]!.effect,
      args: [
        {
          abiName: "who",
          publicName: "who",
          type: spec.interfaces[0]!.methods[0]!.args[0]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[0]!.return_type,
      throws: [
        {
          selector: 0x78bb2af352aad1b9n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: readOnly. Author declaration; not compiler/runtime enforced. */
    available: __gh_client_contract.defineContractMethod<
      Bridge.v0_1.AvailableArgs,
      Bridge.v0_1.AvailableResult,
      Bridge.v0_1.DeclaredException
    >({
      interfaceName: "Bridge",
      interfaceVersion: "0.1.0",
      abiName: "available",
      publicName: "available",
      entrypoint: __gh_entrypoints.Bridge.v0_1.available,
      effect: spec.interfaces[0]!.methods[1]!.effect,
      args: [],
      returnType: spec.interfaces[0]!.methods[1]!.return_type,
      throws: [
        {
          selector: 0x78bb2af352aad1b9n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    begin: __gh_client_contract.defineContractMethod<
      Bridge.v0_1.BeginArgs,
      Bridge.v0_1.BeginResult,
      Bridge.v0_1.DeclaredException
    >({
      interfaceName: "Bridge",
      interfaceVersion: "0.1.0",
      abiName: "begin",
      publicName: "begin",
      entrypoint: __gh_entrypoints.Bridge.v0_1.begin,
      effect: spec.interfaces[0]!.methods[2]!.effect,
      args: [
        {
          abiName: "sequence",
          publicName: "sequence",
          type: spec.interfaces[0]!.methods[2]!.args[0]!.ty,
        },
        {
          abiName: "transaction",
          publicName: "transaction",
          type: spec.interfaces[0]!.methods[2]!.args[1]!.ty,
        },
        {
          abiName: "piece",
          publicName: "piece",
          type: spec.interfaces[0]!.methods[2]!.args[2]!.ty,
        },
        {
          abiName: "last",
          publicName: "last",
          type: spec.interfaces[0]!.methods[2]!.args[3]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[2]!.return_type,
      throws: [
        {
          selector: 0x78bb2af352aad1b9n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    burn: __gh_client_contract.defineContractMethod<
      Bridge.v0_1.BurnArgs,
      Bridge.v0_1.BurnResult,
      Bridge.v0_1.DeclaredException
    >({
      interfaceName: "Bridge",
      interfaceVersion: "0.1.0",
      abiName: "burn",
      publicName: "burn",
      entrypoint: __gh_entrypoints.Bridge.v0_1.burn,
      effect: spec.interfaces[0]!.methods[3]!.effect,
      args: [
        {
          abiName: "units",
          publicName: "units",
          type: spec.interfaces[0]!.methods[3]!.args[0]!.ty,
        },
        {
          abiName: "recipient",
          publicName: "recipient",
          type: spec.interfaces[0]!.methods[3]!.args[1]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[3]!.return_type,
      throws: [
        {
          selector: 0x78bb2af352aad1b9n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: readOnly. Author declaration; not compiler/runtime enforced. */
    burned: __gh_client_contract.defineContractMethod<
      Bridge.v0_1.BurnedArgs,
      Bridge.v0_1.BurnedResult,
      Bridge.v0_1.DeclaredException
    >({
      interfaceName: "Bridge",
      interfaceVersion: "0.1.0",
      abiName: "burned",
      publicName: "burned",
      entrypoint: __gh_entrypoints.Bridge.v0_1.burned,
      effect: spec.interfaces[0]!.methods[4]!.effect,
      args: [
        {
          abiName: "number",
          publicName: "number",
          type: spec.interfaces[0]!.methods[4]!.args[0]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[4]!.return_type,
      throws: [
        {
          selector: 0x78bb2af352aad1b9n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: readOnly. Author declaration; not compiler/runtime enforced. */
    burns: __gh_client_contract.defineContractMethod<
      Bridge.v0_1.BurnsArgs,
      Bridge.v0_1.BurnsResult,
      Bridge.v0_1.DeclaredException
    >({
      interfaceName: "Bridge",
      interfaceVersion: "0.1.0",
      abiName: "burns",
      publicName: "burns",
      entrypoint: __gh_entrypoints.Bridge.v0_1.burns,
      effect: spec.interfaces[0]!.methods[5]!.effect,
      args: [],
      returnType: spec.interfaces[0]!.methods[5]!.return_type,
      throws: [
        {
          selector: 0x78bb2af352aad1b9n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    mint: __gh_client_contract.defineContractMethod<
      Bridge.v0_1.MintArgs,
      Bridge.v0_1.MintResult,
      Bridge.v0_1.DeclaredException
    >({
      interfaceName: "Bridge",
      interfaceVersion: "0.1.0",
      abiName: "mint",
      publicName: "mint",
      entrypoint: __gh_entrypoints.Bridge.v0_1.mint,
      effect: spec.interfaces[0]!.methods[6]!.effect,
      args: [
        {
          abiName: "sequence",
          publicName: "sequence",
          type: spec.interfaces[0]!.methods[6]!.args[0]!.ty,
        },
        {
          abiName: "transaction",
          publicName: "transaction",
          type: spec.interfaces[0]!.methods[6]!.args[1]!.ty,
        },
        {
          abiName: "results",
          publicName: "results",
          type: spec.interfaces[0]!.methods[6]!.args[2]!.ty,
        },
        {
          abiName: "outcome",
          publicName: "outcome",
          type: spec.interfaces[0]!.methods[6]!.args[3]!.ty,
        },
        {
          abiName: "index",
          publicName: "index",
          type: spec.interfaces[0]!.methods[6]!.args[4]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[6]!.return_type,
      throws: [
        {
          selector: 0x78bb2af352aad1b9n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    mintResumed: __gh_client_contract.defineContractMethod<
      Bridge.v0_1.MintResumedArgs,
      Bridge.v0_1.MintResumedResult,
      Bridge.v0_1.DeclaredException
    >({
      interfaceName: "Bridge",
      interfaceVersion: "0.1.0",
      abiName: "mint_resumed",
      publicName: "mintResumed",
      entrypoint: __gh_entrypoints.Bridge.v0_1.mintResumed,
      effect: spec.interfaces[0]!.methods[7]!.effect,
      args: [
        {
          abiName: "outcome",
          publicName: "outcome",
          type: spec.interfaces[0]!.methods[7]!.args[0]!.ty,
        },
        {
          abiName: "index",
          publicName: "index",
          type: spec.interfaces[0]!.methods[7]!.args[1]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[7]!.return_type,
      throws: [
        {
          selector: 0x78bb2af352aad1b9n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: readOnly. Author declaration; not compiler/runtime enforced. */
    paid: __gh_client_contract.defineContractMethod<
      Bridge.v0_1.PaidArgs,
      Bridge.v0_1.PaidResult,
      Bridge.v0_1.DeclaredException
    >({
      interfaceName: "Bridge",
      interfaceVersion: "0.1.0",
      abiName: "paid",
      publicName: "paid",
      entrypoint: __gh_entrypoints.Bridge.v0_1.paid,
      effect: spec.interfaces[0]!.methods[8]!.effect,
      args: [
        {
          abiName: "id",
          publicName: "id",
          type: spec.interfaces[0]!.methods[8]!.args[0]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[8]!.return_type,
      throws: [
        {
          selector: 0x78bb2af352aad1b9n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: readOnly. Author declaration; not compiler/runtime enforced. */
    progress: __gh_client_contract.defineContractMethod<
      Bridge.v0_1.ProgressArgs,
      Bridge.v0_1.ProgressResult,
      Bridge.v0_1.DeclaredException
    >({
      interfaceName: "Bridge",
      interfaceVersion: "0.1.0",
      abiName: "progress",
      publicName: "progress",
      entrypoint: __gh_entrypoints.Bridge.v0_1.progress,
      effect: spec.interfaces[0]!.methods[9]!.effect,
      args: [
        {
          abiName: "who",
          publicName: "who",
          type: spec.interfaces[0]!.methods[9]!.args[0]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[9]!.return_type,
      throws: [
        {
          selector: 0x78bb2af352aad1b9n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    resume: __gh_client_contract.defineContractMethod<
      Bridge.v0_1.ResumeArgs,
      Bridge.v0_1.ResumeResult,
      Bridge.v0_1.DeclaredException
    >({
      interfaceName: "Bridge",
      interfaceVersion: "0.1.0",
      abiName: "resume",
      publicName: "resume",
      entrypoint: __gh_entrypoints.Bridge.v0_1.resume,
      effect: spec.interfaces[0]!.methods[10]!.effect,
      args: [
        {
          abiName: "sequence",
          publicName: "sequence",
          type: spec.interfaces[0]!.methods[10]!.args[0]!.ty,
        },
        {
          abiName: "at",
          publicName: "at",
          type: spec.interfaces[0]!.methods[10]!.args[1]!.ty,
        },
        {
          abiName: "piece",
          publicName: "piece",
          type: spec.interfaces[0]!.methods[10]!.args[2]!.ty,
        },
        {
          abiName: "last",
          publicName: "last",
          type: spec.interfaces[0]!.methods[10]!.args[3]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[10]!.return_type,
      throws: [
        {
          selector: 0x78bb2af352aad1b9n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    setUp: __gh_client_contract.defineContractMethod<
      Bridge.v0_1.SetUpArgs,
      Bridge.v0_1.SetUpResult,
      Bridge.v0_1.DeclaredException
    >({
      interfaceName: "Bridge",
      interfaceVersion: "0.1.0",
      abiName: "set_up",
      publicName: "setUp",
      entrypoint: __gh_entrypoints.Bridge.v0_1.setUp,
      effect: spec.interfaces[0]!.methods[11]!.effect,
      args: [
        {
          abiName: "settings",
          publicName: "settings",
          type: spec.interfaces[0]!.methods[11]!.args[0]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[11]!.return_type,
      throws: [
        {
          selector: 0x78bb2af352aad1b9n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: readOnly. Author declaration; not compiler/runtime enforced. */
    settings: __gh_client_contract.defineContractMethod<
      Bridge.v0_1.SettingsArgs,
      Bridge.v0_1.SettingsResult,
      Bridge.v0_1.DeclaredException
    >({
      interfaceName: "Bridge",
      interfaceVersion: "0.1.0",
      abiName: "settings",
      publicName: "settings",
      entrypoint: __gh_entrypoints.Bridge.v0_1.settings,
      effect: spec.interfaces[0]!.methods[12]!.effect,
      args: [],
      returnType: spec.interfaces[0]!.methods[12]!.return_type,
      throws: [
        {
          selector: 0x78bb2af352aad1b9n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
  },
} as const;

export const ERC20 = {
  v0_1: {
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    adjustAllowance: __gh_client_contract.defineContractMethod<
      ERC20.v0_1.AdjustAllowanceArgs,
      ERC20.v0_1.AdjustAllowanceResult,
      ERC20.v0_1.DeclaredException
    >({
      interfaceName: "ERC20",
      interfaceVersion: "0.1.79",
      abiName: "adjust_allowance",
      publicName: "adjustAllowance",
      entrypoint: __gh_entrypoints.ERC20.v0_1.adjustAllowance,
      effect: spec.interfaces[1]!.methods[0]!.effect,
      args: [
        {
          abiName: "spender",
          publicName: "spender",
          type: spec.interfaces[1]!.methods[0]!.args[0]!.ty,
        },
        {
          abiName: "difference",
          publicName: "difference",
          type: spec.interfaces[1]!.methods[0]!.args[1]!.ty,
        },
      ],
      returnType: spec.interfaces[1]!.methods[0]!.return_type,
      throws: [
        {
          selector: 0xf63c8b1f5e7e2fe0n,
          name: "ERC20Error",
          type: spec.interfaces[1]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: readOnly. Author declaration; not compiler/runtime enforced. */
    allowance: __gh_client_contract.defineContractMethod<
      ERC20.v0_1.AllowanceArgs,
      ERC20.v0_1.AllowanceResult,
      ERC20.v0_1.DeclaredException
    >({
      interfaceName: "ERC20",
      interfaceVersion: "0.1.79",
      abiName: "allowance",
      publicName: "allowance",
      entrypoint: __gh_entrypoints.ERC20.v0_1.allowance,
      effect: spec.interfaces[1]!.methods[1]!.effect,
      args: [
        {
          abiName: "owner",
          publicName: "owner",
          type: spec.interfaces[1]!.methods[1]!.args[0]!.ty,
        },
        {
          abiName: "spender",
          publicName: "spender",
          type: spec.interfaces[1]!.methods[1]!.args[1]!.ty,
        },
      ],
      returnType: spec.interfaces[1]!.methods[1]!.return_type,
      throws: [
        {
          selector: 0xf63c8b1f5e7e2fe0n,
          name: "ERC20Error",
          type: spec.interfaces[1]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    deleteAllowance: __gh_client_contract.defineContractMethod<
      ERC20.v0_1.DeleteAllowanceArgs,
      ERC20.v0_1.DeleteAllowanceResult,
      ERC20.v0_1.DeclaredException
    >({
      interfaceName: "ERC20",
      interfaceVersion: "0.1.79",
      abiName: "delete_allowance",
      publicName: "deleteAllowance",
      entrypoint: __gh_entrypoints.ERC20.v0_1.deleteAllowance,
      effect: spec.interfaces[1]!.methods[2]!.effect,
      args: [
        {
          abiName: "spender",
          publicName: "spender",
          type: spec.interfaces[1]!.methods[2]!.args[0]!.ty,
        },
      ],
      returnType: spec.interfaces[1]!.methods[2]!.return_type,
      throws: [
        {
          selector: 0xf63c8b1f5e7e2fe0n,
          name: "ERC20Error",
          type: spec.interfaces[1]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    deleteBalance: __gh_client_contract.defineContractMethod<
      ERC20.v0_1.DeleteBalanceArgs,
      ERC20.v0_1.DeleteBalanceResult,
      ERC20.v0_1.DeclaredException
    >({
      interfaceName: "ERC20",
      interfaceVersion: "0.1.79",
      abiName: "delete_balance",
      publicName: "deleteBalance",
      entrypoint: __gh_entrypoints.ERC20.v0_1.deleteBalance,
      effect: spec.interfaces[1]!.methods[3]!.effect,
      args: [],
      returnType: spec.interfaces[1]!.methods[3]!.return_type,
      throws: [
        {
          selector: 0xf63c8b1f5e7e2fe0n,
          name: "ERC20Error",
          type: spec.interfaces[1]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: readOnly. Author declaration; not compiler/runtime enforced. */
    getBalance: __gh_client_contract.defineContractMethod<
      ERC20.v0_1.GetBalanceArgs,
      ERC20.v0_1.GetBalanceResult,
      ERC20.v0_1.DeclaredException
    >({
      interfaceName: "ERC20",
      interfaceVersion: "0.1.79",
      abiName: "get_balance",
      publicName: "getBalance",
      entrypoint: __gh_entrypoints.ERC20.v0_1.getBalance,
      effect: spec.interfaces[1]!.methods[4]!.effect,
      args: [],
      returnType: spec.interfaces[1]!.methods[4]!.return_type,
      throws: [
        {
          selector: 0xf63c8b1f5e7e2fe0n,
          name: "ERC20Error",
          type: spec.interfaces[1]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: readOnly. Author declaration; not compiler/runtime enforced. */
    getBalanceOf: __gh_client_contract.defineContractMethod<
      ERC20.v0_1.GetBalanceOfArgs,
      ERC20.v0_1.GetBalanceOfResult,
      ERC20.v0_1.DeclaredException
    >({
      interfaceName: "ERC20",
      interfaceVersion: "0.1.79",
      abiName: "get_balance_of",
      publicName: "getBalanceOf",
      entrypoint: __gh_entrypoints.ERC20.v0_1.getBalanceOf,
      effect: spec.interfaces[1]!.methods[5]!.effect,
      args: [
        {
          abiName: "addr",
          publicName: "addr",
          type: spec.interfaces[1]!.methods[5]!.args[0]!.ty,
        },
      ],
      returnType: spec.interfaces[1]!.methods[5]!.return_type,
      throws: [
        {
          selector: 0xf63c8b1f5e7e2fe0n,
          name: "ERC20Error",
          type: spec.interfaces[1]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    initialize: __gh_client_contract.defineContractMethod<
      ERC20.v0_1.InitializeArgs,
      ERC20.v0_1.InitializeResult,
      ERC20.v0_1.DeclaredException
    >({
      interfaceName: "ERC20",
      interfaceVersion: "0.1.79",
      abiName: "initialize",
      publicName: "initialize",
      entrypoint: __gh_entrypoints.ERC20.v0_1.initialize,
      effect: spec.interfaces[1]!.methods[6]!.effect,
      args: [
        {
          abiName: "administrator",
          publicName: "administrator",
          type: spec.interfaces[1]!.methods[6]!.args[0]!.ty,
        },
      ],
      returnType: spec.interfaces[1]!.methods[6]!.return_type,
      throws: [
        {
          selector: 0xf63c8b1f5e7e2fe0n,
          name: "ERC20Error",
          type: spec.interfaces[1]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    mint: __gh_client_contract.defineContractMethod<
      ERC20.v0_1.MintArgs,
      ERC20.v0_1.MintResult,
      ERC20.v0_1.DeclaredException
    >({
      interfaceName: "ERC20",
      interfaceVersion: "0.1.79",
      abiName: "mint",
      publicName: "mint",
      entrypoint: __gh_entrypoints.ERC20.v0_1.mint,
      effect: spec.interfaces[1]!.methods[7]!.effect,
      args: [
        {
          abiName: "receiver",
          publicName: "receiver",
          type: spec.interfaces[1]!.methods[7]!.args[0]!.ty,
        },
        {
          abiName: "amount",
          publicName: "amount",
          type: spec.interfaces[1]!.methods[7]!.args[1]!.ty,
        },
      ],
      returnType: spec.interfaces[1]!.methods[7]!.return_type,
      throws: [
        {
          selector: 0xf63c8b1f5e7e2fe0n,
          name: "ERC20Error",
          type: spec.interfaces[1]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: readOnly. Author declaration; not compiler/runtime enforced. */
    totalSupply: __gh_client_contract.defineContractMethod<
      ERC20.v0_1.TotalSupplyArgs,
      ERC20.v0_1.TotalSupplyResult,
      ERC20.v0_1.DeclaredException
    >({
      interfaceName: "ERC20",
      interfaceVersion: "0.1.79",
      abiName: "total_supply",
      publicName: "totalSupply",
      entrypoint: __gh_entrypoints.ERC20.v0_1.totalSupply,
      effect: spec.interfaces[1]!.methods[8]!.effect,
      args: [],
      returnType: spec.interfaces[1]!.methods[8]!.return_type,
      throws: [
        {
          selector: 0xf63c8b1f5e7e2fe0n,
          name: "ERC20Error",
          type: spec.interfaces[1]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    transfer: __gh_client_contract.defineContractMethod<
      ERC20.v0_1.TransferArgs,
      ERC20.v0_1.TransferResult,
      ERC20.v0_1.DeclaredException
    >({
      interfaceName: "ERC20",
      interfaceVersion: "0.1.79",
      abiName: "transfer",
      publicName: "transfer",
      entrypoint: __gh_entrypoints.ERC20.v0_1.transfer,
      effect: spec.interfaces[1]!.methods[9]!.effect,
      args: [
        {
          abiName: "receiver",
          publicName: "receiver",
          type: spec.interfaces[1]!.methods[9]!.args[0]!.ty,
        },
        {
          abiName: "amount",
          publicName: "amount",
          type: spec.interfaces[1]!.methods[9]!.args[1]!.ty,
        },
      ],
      returnType: spec.interfaces[1]!.methods[9]!.return_type,
      throws: [
        {
          selector: 0xf63c8b1f5e7e2fe0n,
          name: "ERC20Error",
          type: spec.interfaces[1]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    transferFrom: __gh_client_contract.defineContractMethod<
      ERC20.v0_1.TransferFromArgs,
      ERC20.v0_1.TransferFromResult,
      ERC20.v0_1.DeclaredException
    >({
      interfaceName: "ERC20",
      interfaceVersion: "0.1.79",
      abiName: "transfer_from",
      publicName: "transferFrom",
      entrypoint: __gh_entrypoints.ERC20.v0_1.transferFrom,
      effect: spec.interfaces[1]!.methods[10]!.effect,
      args: [
        {
          abiName: "owner",
          publicName: "owner",
          type: spec.interfaces[1]!.methods[10]!.args[0]!.ty,
        },
        {
          abiName: "receiver",
          publicName: "receiver",
          type: spec.interfaces[1]!.methods[10]!.args[1]!.ty,
        },
        {
          abiName: "amount",
          publicName: "amount",
          type: spec.interfaces[1]!.methods[10]!.args[2]!.ty,
        },
      ],
      returnType: spec.interfaces[1]!.methods[10]!.return_type,
      throws: [
        {
          selector: 0xf63c8b1f5e7e2fe0n,
          name: "ERC20Error",
          type: spec.interfaces[1]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
  },
} as const;

export const ERC20Metadata = {
  v0_1: {
    decimals: __gh_client_contract.defineContractMethod<
      ERC20Metadata.v0_1.DecimalsArgs,
      ERC20Metadata.v0_1.DecimalsResult,
      ERC20Metadata.v0_1.DeclaredException
    >({
      interfaceName: "ERC20Metadata",
      interfaceVersion: "0.1.79",
      abiName: "decimals",
      publicName: "decimals",
      entrypoint: __gh_entrypoints.ERC20Metadata.v0_1.decimals,
      effect: spec.interfaces[2]!.methods[0]!.effect,
      args: [],
      returnType: spec.interfaces[2]!.methods[0]!.return_type,
      throws: [],
      codecs: __gh_codecs,
    }),
    initialize: __gh_client_contract.defineContractMethod<
      ERC20Metadata.v0_1.InitializeArgs,
      ERC20Metadata.v0_1.InitializeResult,
      ERC20Metadata.v0_1.DeclaredException
    >({
      interfaceName: "ERC20Metadata",
      interfaceVersion: "0.1.79",
      abiName: "initialize",
      publicName: "initialize",
      entrypoint: __gh_entrypoints.ERC20Metadata.v0_1.initialize,
      effect: spec.interfaces[2]!.methods[1]!.effect,
      args: [
        {
          abiName: "administrator",
          publicName: "administrator",
          type: spec.interfaces[2]!.methods[1]!.args[0]!.ty,
        },
        {
          abiName: "name",
          publicName: "name",
          type: spec.interfaces[2]!.methods[1]!.args[1]!.ty,
        },
        {
          abiName: "symbol",
          publicName: "symbol",
          type: spec.interfaces[2]!.methods[1]!.args[2]!.ty,
        },
        {
          abiName: "decimals",
          publicName: "decimals",
          type: spec.interfaces[2]!.methods[1]!.args[3]!.ty,
        },
      ],
      returnType: spec.interfaces[2]!.methods[1]!.return_type,
      throws: [],
      codecs: __gh_codecs,
    }),
    name: __gh_client_contract.defineContractMethod<
      ERC20Metadata.v0_1.NameArgs,
      ERC20Metadata.v0_1.NameResult,
      ERC20Metadata.v0_1.DeclaredException
    >({
      interfaceName: "ERC20Metadata",
      interfaceVersion: "0.1.79",
      abiName: "name",
      publicName: "name",
      entrypoint: __gh_entrypoints.ERC20Metadata.v0_1.name,
      effect: spec.interfaces[2]!.methods[2]!.effect,
      args: [],
      returnType: spec.interfaces[2]!.methods[2]!.return_type,
      throws: [],
      codecs: __gh_codecs,
    }),
    symbol: __gh_client_contract.defineContractMethod<
      ERC20Metadata.v0_1.SymbolArgs,
      ERC20Metadata.v0_1.SymbolResult,
      ERC20Metadata.v0_1.DeclaredException
    >({
      interfaceName: "ERC20Metadata",
      interfaceVersion: "0.1.79",
      abiName: "symbol",
      publicName: "symbol",
      entrypoint: __gh_entrypoints.ERC20Metadata.v0_1.symbol,
      effect: spec.interfaces[2]!.methods[3]!.effect,
      args: [],
      returnType: spec.interfaces[2]!.methods[3]!.return_type,
      throws: [],
      codecs: __gh_codecs,
    }),
  },
} as const;

export const thruput_erc20_if = {
  v0_1: {
    error: {
      ERC20Error: {
        AlreadyInitialized: 1n,
        MustBeContractOwner: 2n,
        TooLarge: 3n,
        BalanceNotZero: 4n,
        NegativeAmount: 5n,
        Internal: 100n,
      },
    },
    events: {
      AllowanceChangeEvent: __gh_client_contract.defineContractEvent<
        "AllowanceChangeEvent",
        thruput_erc20_if.v0_1.events.AllowanceChangeEvent["topics"],
        thruput_erc20_if.v0_1.events.AllowanceChangeEvent["fields"],
        thruput_erc20_if.v0_1.events.AllowanceChangeEventFilter
      >({
        name: "AllowanceChangeEvent",
        signature: spec.events[0]!.signature,
        topics: [
          {
            name: "owner",
            type: spec.events[0]!.topics[0]!.ty,
            representation: "address",
          },
          {
            name: "spender",
            type: spec.events[0]!.topics[1]!.ty,
            representation: "address",
          },
        ],
        fields: [{ name: "difference", type: spec.events[0]!.fields[0]!.ty }],
        codecs: __gh_codecs,
      }),
      AllowanceDeleteEvent: __gh_client_contract.defineContractEvent<
        "AllowanceDeleteEvent",
        thruput_erc20_if.v0_1.events.AllowanceDeleteEvent["topics"],
        thruput_erc20_if.v0_1.events.AllowanceDeleteEvent["fields"],
        thruput_erc20_if.v0_1.events.AllowanceDeleteEventFilter
      >({
        name: "AllowanceDeleteEvent",
        signature: spec.events[1]!.signature,
        topics: [
          {
            name: "owner",
            type: spec.events[1]!.topics[0]!.ty,
            representation: "address",
          },
          {
            name: "spender",
            type: spec.events[1]!.topics[1]!.ty,
            representation: "address",
          },
        ],
        fields: [{ name: "removed", type: spec.events[1]!.fields[0]!.ty }],
        codecs: __gh_codecs,
      }),
      MintEvent: __gh_client_contract.defineContractEvent<
        "MintEvent",
        thruput_erc20_if.v0_1.events.MintEvent["topics"],
        thruput_erc20_if.v0_1.events.MintEvent["fields"],
        thruput_erc20_if.v0_1.events.MintEventFilter
      >({
        name: "MintEvent",
        signature: spec.events[2]!.signature,
        topics: [
          {
            name: "to",
            type: spec.events[2]!.topics[0]!.ty,
            representation: "address",
          },
        ],
        fields: [{ name: "amount", type: spec.events[2]!.fields[0]!.ty }],
        codecs: __gh_codecs,
      }),
      TransferEvent: __gh_client_contract.defineContractEvent<
        "TransferEvent",
        thruput_erc20_if.v0_1.events.TransferEvent["topics"],
        thruput_erc20_if.v0_1.events.TransferEvent["fields"],
        thruput_erc20_if.v0_1.events.TransferEventFilter
      >({
        name: "TransferEvent",
        signature: spec.events[3]!.signature,
        topics: [
          {
            name: "from",
            type: spec.events[3]!.topics[0]!.ty,
            representation: "address",
          },
          {
            name: "to",
            type: spec.events[3]!.topics[1]!.ty,
            representation: "address",
          },
        ],
        fields: [{ name: "amount", type: spec.events[3]!.fields[0]!.ty }],
        codecs: __gh_codecs,
      }),
    },
  },
} as const;

export const toketoke_thruput_bridge = {
  v0_1: {
    Burned: __gh_client_contract.defineContractEvent<
      "Burned",
      toketoke_thruput_bridge.v0_1.Burned["topics"],
      toketoke_thruput_bridge.v0_1.Burned["fields"],
      toketoke_thruput_bridge.v0_1.BurnedFilter
    >({
      name: "Burned",
      signature: spec.events[4]!.signature,
      topics: [
        {
          name: "number",
          type: spec.events[4]!.topics[0]!.ty,
          representation: "u64",
        },
        {
          name: "owner",
          type: spec.events[4]!.topics[1]!.ty,
          representation: "address",
        },
      ],
      fields: [
        { name: "units", type: spec.events[4]!.fields[0]!.ty },
        { name: "recipient", type: spec.events[4]!.fields[1]!.ty },
      ],
      codecs: __gh_codecs,
    }),
    Error: {
      AlreadySetUp: 1n,
      BadSettings: 2n,
      Malformed: 3n,
      UnknownLedger: 4n,
      WrongResults: 5n,
      NotThere: 6n,
      Failed: 7n,
      WrongOutcome: 8n,
      AlreadyPaid: 9n,
      BadAmount: 10n,
      TooFast: 11n,
      TooMuch: 12n,
      BadRecipient: 13n,
      WrongPiece: 14n,
      TooEarly: 15n,
      TooSmall: 16n,
    },
    Minted: __gh_client_contract.defineContractEvent<
      "Minted",
      toketoke_thruput_bridge.v0_1.Minted["topics"],
      toketoke_thruput_bridge.v0_1.Minted["fields"],
      toketoke_thruput_bridge.v0_1.MintedFilter
    >({
      name: "Minted",
      signature: spec.events[5]!.signature,
      topics: [
        {
          name: "id",
          type: spec.events[5]!.topics[0]!.ty,
          representation: "fixedBytes32",
        },
        {
          name: "recipient",
          type: spec.events[5]!.topics[1]!.ty,
          representation: "address",
        },
      ],
      fields: [{ name: "units", type: spec.events[5]!.fields[0]!.ty }],
      codecs: __gh_codecs,
    }),
  },
} as const;

export type BridgeEvent =
  | thruput_erc20_if.v0_1.events.AllowanceChangeEvent
  | thruput_erc20_if.v0_1.events.AllowanceDeleteEvent
  | thruput_erc20_if.v0_1.events.MintEvent
  | thruput_erc20_if.v0_1.events.TransferEvent
  | toketoke_thruput_bridge.v0_1.Burned
  | toketoke_thruput_bridge.v0_1.Minted;

export function decodeEvent(__gh_event: {
  topics: globalThis.Uint8Array[];
  data: globalThis.Uint8Array;
}): BridgeEvent | null {
  return (
    thruput_erc20_if.v0_1.events.AllowanceChangeEvent.decode(__gh_event) ??
    thruput_erc20_if.v0_1.events.AllowanceDeleteEvent.decode(__gh_event) ??
    thruput_erc20_if.v0_1.events.MintEvent.decode(__gh_event) ??
    thruput_erc20_if.v0_1.events.TransferEvent.decode(__gh_event) ??
    toketoke_thruput_bridge.v0_1.Burned.decode(__gh_event) ??
    toketoke_thruput_bridge.v0_1.Minted.decode(__gh_event)
  );
}

// The types the namespaces above refer to, under names no declaration can capture.
export namespace __gh_codegen {
  export type thruput_erc20_if$v0_1$error$ERC20Error =
    thruput_erc20_if.v0_1.error.ERC20Error;
  export type toketoke_thruput_bridge$v0_1$Burn =
    toketoke_thruput_bridge.v0_1.Burn;
  export type toketoke_thruput_bridge$v0_1$Deposits =
    toketoke_thruput_bridge.v0_1.Deposits;
  export type toketoke_thruput_bridge$v0_1$Error =
    toketoke_thruput_bridge.v0_1.Error;
  export type toketoke_thruput_bridge$v0_1$Settings =
    toketoke_thruput_bridge.v0_1.Settings;
  export type toketoke_thruput_bridge$v0_1$StellarAddress =
    toketoke_thruput_bridge.v0_1.StellarAddress;
}
