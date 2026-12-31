// Is a deposit address really yours? Computes it from your own inputs and the keys in the
// bridge contract. Nothing here talks to our server.
//
//   BRIDGE_ID=C... bun check-address.ts <G or C recipient> <your tb1q> <salt> [address to check]
import { depositAddress, readVault } from "toketoke";

const [recipient, refundAddress, salt, given] = process.argv.slice(2);
const bridge = process.env["BRIDGE_ID"];
if (!bridge || !recipient || !refundAddress || !salt) {
  throw new Error(
    "usage: BRIDGE_ID=C... bun check-address.ts <recipient> <tb1q> <salt> [address]",
  );
}

// Name two providers in RPC_URL, separated by a comma, and both have to agree.
const rpc = (
  process.env["RPC_URL"] ?? "https://soroban-testnet.stellar.org"
).split(",");
const vault = await readVault(bridge, { rpc });
const { address, witnessScript } = await depositAddress(
  { bridge, recipient, refundAddress, salt: Number(salt) },
  vault,
);

console.log(
  `vault version ${vault.version}: ${vault.operators.threshold} of ${vault.operators.keys.length} operators`,
);
console.log(
  `and ${vault.cosigners.threshold} of ${vault.cosigners.keys.length} co-signers, or you after ${vault.refundAfter} blocks`,
);
console.log(`address        ${address}`);
console.log(`witness script ${witnessScript}`);
if (given) {
  console.log(
    given === address
      ? "MATCH"
      : "DIFFERENT: do not send to the address you were given",
  );
  process.exitCode = given === address ? 0 : 1;
}
