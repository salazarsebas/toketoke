// Which Bitcoin chain this build is for. It comes from the deployment file, and
// only a local lab is anything but signet.
import { type BitcoinNetwork, chains } from "toketoke";

declare const __SETTINGS__: { bitcoinNetwork: BitcoinNetwork };

export const NETWORK: BitcoinNetwork =
  typeof __SETTINGS__ === "undefined" ? "signet" : __SETTINGS__.bitcoinNetwork;
export const LAB = NETWORK === "regtest";
export const BITCOIN = LAB ? chains.bitcoinRegtest : chains.bitcoinSignet;
/** For a sentence. */
export const BITCOIN_NAME = `Bitcoin ${NETWORK}`;
/** For the place where the network is introduced. */
export const NETWORK_LABEL = LAB ? "regtest, a chain on this machine" : NETWORK;
export const ADDRESS_PREFIX = LAB ? "bcrt1" : "tb1";
