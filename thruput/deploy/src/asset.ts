import { keccak_256 } from "@noble/hashes/sha3.js";

const ASSET_TYPE = keccak_256(
  Buffer.from("Asset(bytes32 network,bytes token)"),
);

/** `asset_id` of the attestation for the token on Thruput. */
export const assetId = (network: Uint8Array, bridge: Uint8Array): Buffer =>
  Buffer.from(
    keccak_256(Buffer.concat([ASSET_TYPE, network, keccak_256(bridge)])),
  );
