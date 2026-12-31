/** CAIP-2 ids of the test networks, so nobody has to copy a genesis hash by hand. */
export const chains = {
  stellarTestnet: "stellar:testnet",
  bitcoinSignet: "bip122:00000008819873e925422c1ff0f99f7c",
  /** A chain on your own machine. */
  bitcoinRegtest: "bip122:0f9188f13cb7b2c71f2a335e3a4fc328",
  ethereumSepolia: "eip155:11155111",
  solanaDevnet: "solana:EtWTRABZaYq6iMfeYKouRu166VU2xqa1",
  starknetSepolia: "starknet:SN_SEPOLIA",
} as const;

/**
 * Which Bitcoin test chain addresses belong to. Everything defaults to `signet`, and an
 * address of the other one is refused.
 */
export type BitcoinNetwork = "signet" | "regtest";

export const NETWORK_PASSPHRASE = "Test SDF Network ; September 2015";
