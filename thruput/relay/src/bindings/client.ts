// Generated from toketoke_thruput_client.spec.xdr - Stellar interface v0.1.0
// DO NOT EDIT. Re-run codegen to update.

import * as __gh_client_contract from "@thruputchain/client/contract";
import * as __gh_contract_spec from "@thruputchain/contract-spec";
import * as __gh_protocol from "@thruputchain/protocol";
import * as __gh_protocol_utils from "@thruputchain/protocol/utils";

const __gh_s = __gh_contract_spec.contractSpecString;

const __gh_entrypoints = {
  Stellar: {
    v0_1: {
      abandon: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("a108c62bb399a75b"),
      ),
      forget: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("157a19fd4aafd695"),
      ),
      ledger: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("e767629fb7314881"),
      ),
      link: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("7e9721a0a520972f"),
      ),
      progress: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("9ba393cce212b5a2"),
      ),
      resume: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("e95a73b94a176aaa"),
      ),
      setUp: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("2e21871b24ba0b36"),
      ),
      settings: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("408a8d830a52f3be"),
      ),
      submit: __gh_protocol.contractEntrypointID(
        __gh_protocol_utils.fromHex("d6a7fa70f193d2a8"),
      ),
    },
  },
} as const;

export namespace toketoke_thruput_client {
  export namespace v0_1 {
    export type Error =
      1n | 2n | 3n | 4n | 5n | 6n | 7n | 8n | 9n | 10n | 11n | 12n | 13n | 14n;

    export interface Ledger {
      hash: __gh_client_contract.FixedBytes<32>;
      previous: __gh_client_contract.FixedBytes<32>;
      results: __gh_client_contract.FixedBytes<32>;
      at: bigint;
    }

    export interface Settings {
      network: __gh_client_contract.FixedBytes<32>;
      quorum: bigint;
      validators: __gh_client_contract.FixedBytes<32>[];
      since: bigint;
      ledger: bigint;
      reading: bigint;
    }
  }
}

export namespace Stellar {
  export namespace v0_1 {
    export interface AbandonArgs {
      who: __gh_protocol.ContractAddress;
    }
    export type AbandonResult = void;

    export interface ForgetArgs {
      sequence: bigint;
    }
    export type ForgetResult = void;

    export interface LedgerArgs {
      sequence: bigint;
    }
    export type LedgerResult =
      __gh_codegen.toketoke_thruput_client$v0_1$Ledger | null;

    export interface LinkArgs {
      header: globalThis.Uint8Array;
    }
    export type LinkResult = void;

    export interface ProgressArgs {
      who: __gh_protocol.ContractAddress;
    }
    export type ProgressResult = readonly [bigint, bigint] | null;

    export interface ResumeArgs {
      sequence: bigint;
      at: bigint;
      piece: globalThis.Uint8Array;
      last: boolean;
    }
    export type ResumeResult = void;

    export interface SetUpArgs {
      settings: __gh_codegen.toketoke_thruput_client$v0_1$Settings;
    }
    export type SetUpResult = void;

    export type SettingsArgs = void;
    export type SettingsResult =
      __gh_codegen.toketoke_thruput_client$v0_1$Settings;

    export interface SubmitArgs {
      header: globalThis.Uint8Array;
      statements: globalThis.Uint8Array[];
      set: globalThis.Uint8Array;
      last: boolean;
    }
    export type SubmitResult = void;

    export type DeclaredException = {
      kind: "declared";
      name: "Error";
      selector: 0xed626ba7f28d8306n;
      value: __gh_codegen.toketoke_thruput_client$v0_1$Error;
    };
    export type Exception =
      __gh_client_contract.ContractException<DeclaredException>;
  }
}

export const spec: __gh_client_contract.ContractSpec = {
  interfaces: [
    {
      name: __gh_s("Stellar"),
      vers: __gh_s("0.1.0"),
      throws: [
        {
          selector: 0xed626ba7f28d8306n,
          ty: {
            v: __gh_contract_spec.ContractTypeKind.Named,
            named: {
              crate_name: __gh_s("toketoke-thruput-client"),
              major: __gh_s("0.1"),
              module_path: __gh_s("toketoke_thruput_client"),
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
          name: __gh_s("forget"),
          args: [
            {
              name: __gh_s("sequence"),
              ty: { v: __gh_contract_spec.ContractTypeKind.U32 },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
        },
        {
          name: __gh_s("ledger"),
          args: [
            {
              name: __gh_s("sequence"),
              ty: { v: __gh_contract_spec.ContractTypeKind.U32 },
            },
          ],
          return_type: {
            v: __gh_contract_spec.ContractTypeKind.Option,
            option_inner: {
              v: __gh_contract_spec.ContractTypeKind.Named,
              named: {
                crate_name: __gh_s("toketoke-thruput-client"),
                major: __gh_s("0.1"),
                module_path: __gh_s("toketoke_thruput_client"),
                declared: __gh_s("Ledger"),
              },
            },
          },
          effect: __gh_client_contract.ContractMethodEffect.EffectReadOnly,
        },
        {
          name: __gh_s("link"),
          args: [
            {
              name: __gh_s("header"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Vector,
                vector: {
                  element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                  max_len: 4294967295n,
                },
              },
            },
          ],
          return_type: { v: __gh_contract_spec.ContractTypeKind.Void },
          effect: __gh_client_contract.ContractMethodEffect.EffectStateChanging,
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
                  crate_name: __gh_s("toketoke-thruput-client"),
                  major: __gh_s("0.1"),
                  module_path: __gh_s("toketoke_thruput_client"),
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
              crate_name: __gh_s("toketoke-thruput-client"),
              major: __gh_s("0.1"),
              module_path: __gh_s("toketoke_thruput_client"),
              declared: __gh_s("Settings"),
            },
          },
          effect: __gh_client_contract.ContractMethodEffect.EffectReadOnly,
        },
        {
          name: __gh_s("submit"),
          args: [
            {
              name: __gh_s("header"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Vector,
                vector: {
                  element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                  max_len: 4294967295n,
                },
              },
            },
            {
              name: __gh_s("statements"),
              ty: {
                v: __gh_contract_spec.ContractTypeKind.Vector,
                vector: {
                  element: {
                    v: __gh_contract_spec.ContractTypeKind.Vector,
                    vector: {
                      element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                      max_len: 4294967295n,
                    },
                  },
                  max_len: 4294967295n,
                },
              },
            },
            {
              name: __gh_s("set"),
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
      ],
    },
  ],
  type_defs: [
    {
      v: __gh_contract_spec.ContractTypeDefKind.TypeDefEnum,
      enum_def: {
        name: {
          crate_name: __gh_s("toketoke-thruput-client"),
          major: __gh_s("0.1"),
          module_path: __gh_s("toketoke_thruput_client"),
          declared: __gh_s("Error"),
        },
        variants: [
          { name: __gh_s("AlreadySetUp"), value: 1n },
          { name: __gh_s("BadSettings"), value: 2n },
          { name: __gh_s("Malformed"), value: 3n },
          { name: __gh_s("NotAValidator"), value: 4n },
          { name: __gh_s("BadSignature"), value: 5n },
          { name: __gh_s("Disagreement"), value: 6n },
          { name: __gh_s("TooFewSignatures"), value: 7n },
          { name: __gh_s("WrongSet"), value: 8n },
          { name: __gh_s("WrongHeader"), value: 9n },
          { name: __gh_s("Conflict"), value: 10n },
          { name: __gh_s("WrongPiece"), value: 11n },
          { name: __gh_s("UnknownLedger"), value: 12n },
          { name: __gh_s("TooEarly"), value: 13n },
          { name: __gh_s("TooOld"), value: 14n },
        ],
      },
    },
    {
      v: __gh_contract_spec.ContractTypeDefKind.TypeDefStruct,
      struct_def: {
        name: {
          crate_name: __gh_s("toketoke-thruput-client"),
          major: __gh_s("0.1"),
          module_path: __gh_s("toketoke_thruput_client"),
          declared: __gh_s("Ledger"),
        },
        fields: [
          {
            name: __gh_s("hash"),
            ty: {
              v: __gh_contract_spec.ContractTypeKind.Array,
              array: {
                element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                len: 32n,
              },
            },
          },
          {
            name: __gh_s("previous"),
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
              v: __gh_contract_spec.ContractTypeKind.Array,
              array: {
                element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                len: 32n,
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
          crate_name: __gh_s("toketoke-thruput-client"),
          major: __gh_s("0.1"),
          module_path: __gh_s("toketoke_thruput_client"),
          declared: __gh_s("Settings"),
        },
        fields: [
          {
            name: __gh_s("network"),
            ty: {
              v: __gh_contract_spec.ContractTypeKind.Array,
              array: {
                element: { v: __gh_contract_spec.ContractTypeKind.U8 },
                len: 32n,
              },
            },
          },
          {
            name: __gh_s("quorum"),
            ty: { v: __gh_contract_spec.ContractTypeKind.U32 },
          },
          {
            name: __gh_s("validators"),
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
            name: __gh_s("since"),
            ty: { v: __gh_contract_spec.ContractTypeKind.U64 },
          },
          {
            name: __gh_s("ledger"),
            ty: { v: __gh_contract_spec.ContractTypeKind.I64 },
          },
          {
            name: __gh_s("reading"),
            ty: { v: __gh_contract_spec.ContractTypeKind.I64 },
          },
        ],
      },
    },
  ],
  events: [],
};

const __gh_codecs = __gh_client_contract.createContractCodecContext(
  spec.type_defs,
);

export const Stellar = {
  v0_1: {
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    abandon: __gh_client_contract.defineContractMethod<
      Stellar.v0_1.AbandonArgs,
      Stellar.v0_1.AbandonResult,
      Stellar.v0_1.DeclaredException
    >({
      interfaceName: "Stellar",
      interfaceVersion: "0.1.0",
      abiName: "abandon",
      publicName: "abandon",
      entrypoint: __gh_entrypoints.Stellar.v0_1.abandon,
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
          selector: 0xed626ba7f28d8306n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    forget: __gh_client_contract.defineContractMethod<
      Stellar.v0_1.ForgetArgs,
      Stellar.v0_1.ForgetResult,
      Stellar.v0_1.DeclaredException
    >({
      interfaceName: "Stellar",
      interfaceVersion: "0.1.0",
      abiName: "forget",
      publicName: "forget",
      entrypoint: __gh_entrypoints.Stellar.v0_1.forget,
      effect: spec.interfaces[0]!.methods[1]!.effect,
      args: [
        {
          abiName: "sequence",
          publicName: "sequence",
          type: spec.interfaces[0]!.methods[1]!.args[0]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[1]!.return_type,
      throws: [
        {
          selector: 0xed626ba7f28d8306n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: readOnly. Author declaration; not compiler/runtime enforced. */
    ledger: __gh_client_contract.defineContractMethod<
      Stellar.v0_1.LedgerArgs,
      Stellar.v0_1.LedgerResult,
      Stellar.v0_1.DeclaredException
    >({
      interfaceName: "Stellar",
      interfaceVersion: "0.1.0",
      abiName: "ledger",
      publicName: "ledger",
      entrypoint: __gh_entrypoints.Stellar.v0_1.ledger,
      effect: spec.interfaces[0]!.methods[2]!.effect,
      args: [
        {
          abiName: "sequence",
          publicName: "sequence",
          type: spec.interfaces[0]!.methods[2]!.args[0]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[2]!.return_type,
      throws: [
        {
          selector: 0xed626ba7f28d8306n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    link: __gh_client_contract.defineContractMethod<
      Stellar.v0_1.LinkArgs,
      Stellar.v0_1.LinkResult,
      Stellar.v0_1.DeclaredException
    >({
      interfaceName: "Stellar",
      interfaceVersion: "0.1.0",
      abiName: "link",
      publicName: "link",
      entrypoint: __gh_entrypoints.Stellar.v0_1.link,
      effect: spec.interfaces[0]!.methods[3]!.effect,
      args: [
        {
          abiName: "header",
          publicName: "header",
          type: spec.interfaces[0]!.methods[3]!.args[0]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[3]!.return_type,
      throws: [
        {
          selector: 0xed626ba7f28d8306n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: readOnly. Author declaration; not compiler/runtime enforced. */
    progress: __gh_client_contract.defineContractMethod<
      Stellar.v0_1.ProgressArgs,
      Stellar.v0_1.ProgressResult,
      Stellar.v0_1.DeclaredException
    >({
      interfaceName: "Stellar",
      interfaceVersion: "0.1.0",
      abiName: "progress",
      publicName: "progress",
      entrypoint: __gh_entrypoints.Stellar.v0_1.progress,
      effect: spec.interfaces[0]!.methods[4]!.effect,
      args: [
        {
          abiName: "who",
          publicName: "who",
          type: spec.interfaces[0]!.methods[4]!.args[0]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[4]!.return_type,
      throws: [
        {
          selector: 0xed626ba7f28d8306n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    resume: __gh_client_contract.defineContractMethod<
      Stellar.v0_1.ResumeArgs,
      Stellar.v0_1.ResumeResult,
      Stellar.v0_1.DeclaredException
    >({
      interfaceName: "Stellar",
      interfaceVersion: "0.1.0",
      abiName: "resume",
      publicName: "resume",
      entrypoint: __gh_entrypoints.Stellar.v0_1.resume,
      effect: spec.interfaces[0]!.methods[5]!.effect,
      args: [
        {
          abiName: "sequence",
          publicName: "sequence",
          type: spec.interfaces[0]!.methods[5]!.args[0]!.ty,
        },
        {
          abiName: "at",
          publicName: "at",
          type: spec.interfaces[0]!.methods[5]!.args[1]!.ty,
        },
        {
          abiName: "piece",
          publicName: "piece",
          type: spec.interfaces[0]!.methods[5]!.args[2]!.ty,
        },
        {
          abiName: "last",
          publicName: "last",
          type: spec.interfaces[0]!.methods[5]!.args[3]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[5]!.return_type,
      throws: [
        {
          selector: 0xed626ba7f28d8306n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    setUp: __gh_client_contract.defineContractMethod<
      Stellar.v0_1.SetUpArgs,
      Stellar.v0_1.SetUpResult,
      Stellar.v0_1.DeclaredException
    >({
      interfaceName: "Stellar",
      interfaceVersion: "0.1.0",
      abiName: "set_up",
      publicName: "setUp",
      entrypoint: __gh_entrypoints.Stellar.v0_1.setUp,
      effect: spec.interfaces[0]!.methods[6]!.effect,
      args: [
        {
          abiName: "settings",
          publicName: "settings",
          type: spec.interfaces[0]!.methods[6]!.args[0]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[6]!.return_type,
      throws: [
        {
          selector: 0xed626ba7f28d8306n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: readOnly. Author declaration; not compiler/runtime enforced. */
    settings: __gh_client_contract.defineContractMethod<
      Stellar.v0_1.SettingsArgs,
      Stellar.v0_1.SettingsResult,
      Stellar.v0_1.DeclaredException
    >({
      interfaceName: "Stellar",
      interfaceVersion: "0.1.0",
      abiName: "settings",
      publicName: "settings",
      entrypoint: __gh_entrypoints.Stellar.v0_1.settings,
      effect: spec.interfaces[0]!.methods[7]!.effect,
      args: [],
      returnType: spec.interfaces[0]!.methods[7]!.return_type,
      throws: [
        {
          selector: 0xed626ba7f28d8306n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
    /** Declared effect: stateChanging. Author declaration; not compiler/runtime enforced. */
    submit: __gh_client_contract.defineContractMethod<
      Stellar.v0_1.SubmitArgs,
      Stellar.v0_1.SubmitResult,
      Stellar.v0_1.DeclaredException
    >({
      interfaceName: "Stellar",
      interfaceVersion: "0.1.0",
      abiName: "submit",
      publicName: "submit",
      entrypoint: __gh_entrypoints.Stellar.v0_1.submit,
      effect: spec.interfaces[0]!.methods[8]!.effect,
      args: [
        {
          abiName: "header",
          publicName: "header",
          type: spec.interfaces[0]!.methods[8]!.args[0]!.ty,
        },
        {
          abiName: "statements",
          publicName: "statements",
          type: spec.interfaces[0]!.methods[8]!.args[1]!.ty,
        },
        {
          abiName: "set",
          publicName: "set",
          type: spec.interfaces[0]!.methods[8]!.args[2]!.ty,
        },
        {
          abiName: "last",
          publicName: "last",
          type: spec.interfaces[0]!.methods[8]!.args[3]!.ty,
        },
      ],
      returnType: spec.interfaces[0]!.methods[8]!.return_type,
      throws: [
        {
          selector: 0xed626ba7f28d8306n,
          name: "Error",
          type: spec.interfaces[0]!.throws[0]!.ty,
        },
      ],
      codecs: __gh_codecs,
    }),
  },
} as const;

export const toketoke_thruput_client = {
  v0_1: {
    Error: {
      AlreadySetUp: 1n,
      BadSettings: 2n,
      Malformed: 3n,
      NotAValidator: 4n,
      BadSignature: 5n,
      Disagreement: 6n,
      TooFewSignatures: 7n,
      WrongSet: 8n,
      WrongHeader: 9n,
      Conflict: 10n,
      WrongPiece: 11n,
      UnknownLedger: 12n,
      TooEarly: 13n,
      TooOld: 14n,
    },
  },
} as const;

// The types the namespaces above refer to, under names no declaration can capture.
export namespace __gh_codegen {
  export type toketoke_thruput_client$v0_1$Error =
    toketoke_thruput_client.v0_1.Error;
  export type toketoke_thruput_client$v0_1$Ledger =
    toketoke_thruput_client.v0_1.Ledger;
  export type toketoke_thruput_client$v0_1$Settings =
    toketoke_thruput_client.v0_1.Settings;
}
