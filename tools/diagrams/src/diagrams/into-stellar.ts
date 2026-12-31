import type { Diagram } from "../draw.ts";

export const intoStellar: Diagram = {
  name: "into-stellar",
  title: "Into Stellar from Ethereum, Solana and Starknet",
  desc: "You ask for a deposit address and your browser computes it again. You pay it from any wallet. Anybody, usually our server, calls sweep, and the vault records a deposit. When that record is final, 5 of 7 operators and 2 of 3 co-signers sign. The gateway on Stellar checks both groups, and the issuer creates the tokens once for this deposit. You hold them.",
  draw(c) {
    const end = c.sequence(
      [
        { id: "you", title: "You", sub: "your browser" },
        {
          id: "vault",
          title: "Vault",
          sub: "ETH, SOL, STRK",
          marks: ["ethereum", "solana", "starknet"],
        },
        { id: "server", title: "Server", sub: "or anybody" },
        { id: "guardians", title: "Guardians", sub: "two groups" },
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
      ],
      [
        { from: "you", to: "server", label: "ASK FOR ADDRESS" },
        { from: "server", to: "you", label: "DEPOSIT ADDRESS", dashed: true },
        { self: "you", lines: ["COMPUTE IT", "AGAIN"] },
        { from: "you", to: "vault", label: "PAY, ANY WALLET" },
        { from: "server", to: "vault", label: "SWEEP" },
        { self: "vault", lines: ["RECORD THE", "DEPOSIT"] },
        { from: "guardians", to: "vault", label: "READ WHEN FINAL" },
        { self: "guardians", lines: ["5 OF 7 AND", "2 OF 3 SIGN"] },
        { from: "guardians", to: "server", label: "SIGNATURES" },
        { from: "server", to: "gateway", label: "CREDIT" },
        { self: "gateway", lines: ["CHECKS BOTH", "GROUPS"] },
        { from: "gateway", to: "issuer", label: "CREATE" },
        { self: "issuer", lines: ["DEPOSIT NOT", "USED YET"] },
        { from: "issuer", to: "you", label: "TOKENS", accent: true },
      ],
    );
    c.sentence(end + 36, [
      "What you pay to your address can only go into the vault, for your account.",
    ]);
    c.legend(end + 66, [
      { stroke: "solid", text: "Call or payment" },
      { stroke: "dashed", text: "Answer" },
      { stroke: "accent", text: "tkETH, tkSOL or tkSTRK to you" },
    ]);
    return end + 130;
  },
};
