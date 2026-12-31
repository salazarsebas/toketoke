// Freighter is loaded only when somebody connects.
const NAME = "toketoke.wallet";

export function walletAddress(): string | null {
  try {
    return sessionStorage.getItem(NAME);
  } catch {
    return null;
  }
}

function remember(address: string): string {
  try {
    sessionStorage.setItem(NAME, address);
  } catch {
    // Storage is blocked: the choice is just not kept.
  }
  window.dispatchEvent(new CustomEvent("wallet"));
  return address;
}

export async function connectWallet(): Promise<string> {
  const { connect } = await import("./freighter.ts");
  return remember(await connect());
}

export async function signWithWallet(
  xdr: string,
  address: string,
): Promise<string> {
  const { sign } = await import("./freighter.ts");
  return sign(xdr, address);
}
