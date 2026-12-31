import type { Diagram } from "../draw.ts";

export const outOfStellar: Diagram = {
  name: "out-of-stellar",
  title: "Out of Stellar to Ethereum, Solana and Starknet",
  desc: "You call withdraw on the gateway. Through the issuer it burns the tokens at once, keeps the fee and records the withdrawal. Operators and co-signers read the record and sign: 5 of 7 and 2 of 3. Anybody, usually our server, hands the signatures to the vault. The vault checks them, that this withdrawal was never paid and that it is within its limit, and pays your address.",
  draw(c) {
    const end = c.sequence(
      [
        { id: "you", title: "You", sub: "your wallet" },
        {
          id: "gateway",
          title: "gateway",
          sub: "on Stellar",
          marks: ["stellar"],
        },
        {
          id: "issuer",
          title: "issuer",
          sub: "on Stellar",
          marks: ["stellar"],
        },
        { id: "guardians", title: "Guardians", sub: "two groups" },
        { id: "server", title: "Server", sub: "or anybody" },
        {
          id: "vault",
          title: "Vault",
          sub: "ETH, SOL, STRK",
          marks: ["ethereum", "solana", "starknet"],
        },
      ],
      [
        { from: "you", to: "gateway", label: "WITHDRAW" },
        { from: "gateway", to: "issuer", label: "BURN AT ONCE" },
        { self: "gateway", lines: ["RECORDS THE", "WITHDRAWAL"] },
        { from: "guardians", to: "gateway", label: "READ THE RECORD" },
        { self: "guardians", lines: ["5 OF 7 AND", "2 OF 3 SIGN"] },
        { from: "guardians", to: "server", label: "SIGNATURES" },
        { from: "server", to: "vault", label: "RELEASE" },
        {
          self: "vault",
          lines: ["SIGNED BY BOTH", "NOT PAID YET", "WITHIN LIMIT"],
        },
        { from: "vault", to: "you", label: "YOUR COINS", accent: true },
      ],
    );
    c.sentence(end + 36, [
      "The tokens are gone at once. The coins move only when both groups have signed.",
    ]);
    c.legend(end + 66, [
      { stroke: "solid", text: "Call or read" },
      { stroke: "accent", text: "ETH, SOL or STRK to your address" },
    ]);
    return end + 130;
  },
};
