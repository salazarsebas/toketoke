/** What the deployment needs from each network that has a vault. */

/** Settings of a vault. They can never be changed. */
export interface VaultRules {
  /** Id of the Stellar network and contract id of the gateway, 32 bytes each. */
  stellar: Buffer;
  gateway: Buffer;
  /** 20 bytes each, in ascending order. */
  operators: Buffer[];
  operatorQuorum: number;
  cosigners: Buffer[];
  cosignerQuorum: number;
  /** In units of the token on Stellar, 7 decimals. */
  minimum: bigint;
  maximum: bigint;
  burst: bigint;
  perDay: bigint;
}

export interface DeployedVault {
  /** CAIP-2. */
  chain: string;
  /** 32 bytes each. */
  network: Buffer;
  vault: Buffer;
  /** The vault as the network writes addresses. */
  address: string;
  /** Contract of the coin, empty for the native one. */
  coin: Buffer;
  /** Block in which the vault was made, or an earlier one. */
  start: number;
  /** What a browser needs, besides vault and commit, to compute a deposit address. */
  derivation: Record<string, string>;
}

export interface VaultTool {
  /** Address of the account that `key` (32 bytes, hex) controls. */
  account(key: string): string;
  /** Gives coins to an address. Works on a node of our own and nowhere else. */
  fund(rpc: string, address: string, units: bigint): Promise<void>;
  /**
   * Makes the vault, paid by `key`, and reads its settings back. The same rules
   * and key find the same vault again, so an interrupted run can be repeated.
   */
  deploy(options: {
    rpc: string;
    key: string;
    rules: VaultRules;
  }): Promise<DeployedVault>;
}
