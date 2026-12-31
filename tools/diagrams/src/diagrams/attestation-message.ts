// `Transfer::digest`, `SourceEvent::key` and `ed25519_message` of
// `crates/attestation/src/lib.rs`.
import type { Diagram } from "../draw.ts";

const FIELDS: [string, string][] = [
  ["action", "mint or release"],
  ["source", "network, contract, id, index"],
  ["destination", "network and contract"],
  ["asset and amount", "which coin, how many units"],
  ["recipient", "bytes of the address"],
  ["guardian set", "whose keys count"],
  ["expiry", "in unix seconds"],
];

export const attestationMessage: Diagram = {
  name: "attestation-message",
  title: "How the message that a guardian signs is made",
  desc: "A transfer says the action, the source event, the destination, asset and amount, the recipient, the guardian set and the expiry. Keccak-256 over the type and these fields gives the struct hash. Together with the hash of the domain, which is the name toketoke and version 1, it gives the digest of 32 bytes, as EIP-712 prescribes. A secp256k1 key signs the digest as it is, for the vaults on Ethereum, Solana and Starknet. An ed25519 key signs the SHA-256 form of SEP-53, for the contracts on Stellar. The source event alone gives a key that is always the same.",
  draw(c) {
    c.frame(24, 36, 290, 440, "WHAT IT SAYS");
    FIELDS.forEach(([title, sub], i) =>
      c.cell(40, 62 + i * 58, 258, 52, { kind: "row", title, sub }),
    );
    c.box({
      x: 640,
      y: 94,
      w: 336,
      h: 104,
      tag: "KECCAK-256",
      title: "Event key",
      mono: ["the same for this event,", "whoever signs and whenever"],
    });
    c.arrow(
      [
        [298, 146],
        [640, 146],
      ],
      { label: "THE SOURCE ALONE", at: [477, 134] },
    );
    c.box({
      x: 378,
      y: 228,
      w: 200,
      h: 88,
      tag: "KECCAK-256",
      title: "Struct hash",
      mono: ["type and fields"],
    });
    c.arrow([
      [314, 272],
      [378, 272],
    ]);
    c.box({
      x: 378,
      y: 370,
      w: 200,
      h: 88,
      tag: "KECCAK-256",
      title: "Domain",
      mono: ["toketoke, 1"],
    });
    c.box({
      x: 640,
      y: 228,
      w: 336,
      h: 88,
      tone: "accent",
      tag: "EIP-712",
      title: "Digest",
      mono: ["32 bytes, the same on every chain"],
    });
    c.arrow(
      [
        [578, 260],
        [640, 260],
      ],
      { accent: true },
    );
    c.arrow([
      [578, 414],
      [609, 414],
      [609, 288],
      [640, 288],
    ]);
    for (const [x, tag, title, mono] of [
      [640, "3 VAULTS", "secp256k1", ["signs the", "digest itself"]],
      [816, "STELLAR", "ed25519", ["signs its", "SEP-53 form"]],
    ] as const) {
      c.arrow([
        [x + 80, 316],
        [x + 80, 362],
      ]);
      c.box({ x, y: 362, w: 160, h: 114, tag, title, mono: [...mono] });
    }
    c.sentence(516, [
      "A contract on any chain with Keccak-256 can compute the same 32 bytes.",
      "This crate makes messages. It holds no key, signs nothing and checks no signature.",
    ]);
    c.legend(570, [
      { swatch: "accent", text: "What is signed" },
      { swatch: "plain", text: "Computed, or a key outside this crate" },
      { swatch: "quiet", text: "What the message says" },
    ]);
    return 626;
  },
};
