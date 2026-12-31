// What comes back from a wallet is sent only if it is what was shown, and signed.
import {
  Keypair,
  type Transaction,
  TransactionBuilder,
} from "@stellar/stellar-sdk";
import { NETWORK_PASSPHRASE } from "toketoke";

export function checkSigned(
  asked: Transaction,
  returned: string,
  source: string,
): Transaction {
  const refuse = (why: string) => new Error(`${why} Nothing was sent.`);
  let signed: Transaction;
  try {
    signed = TransactionBuilder.fromXDR(
      returned,
      NETWORK_PASSPHRASE,
    ) as Transaction;
  } catch {
    throw refuse("The wallet returned something that is not a transaction.");
  }
  const hash = signed.hash();
  if (hash.join() !== asked.hash().join())
    throw refuse("The wallet returned another transaction than the one shown.");
  const key = Keypair.fromPublicKey(source);
  if (!signed.signatures.some((s) => key.verify(hash, s.signature.value)))
    throw refuse("The transaction came back without your signature.");
  return signed;
}
