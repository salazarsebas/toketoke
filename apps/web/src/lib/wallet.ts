// The code of the wallet is loaded only when somebody connects.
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
  const { connect } = await import("./varial.ts");
  return remember(await connect());
}

export async function signWithWallet(
  xdr: string,
  address: string,
): Promise<string> {
  const { sign } = await import("./varial.ts");
  return sign(xdr, address);
}
