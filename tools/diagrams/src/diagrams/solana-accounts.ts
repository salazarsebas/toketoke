// The table of accounts in `vaults/solana/README.md`.
import type { Diagram } from "../draw.ts";

export const solanaAccounts: Diagram = {
  name: "solana-accounts",
  title: "The accounts of the vault on Solana",
  desc: 'Anybody pays a deposit address, a program address made of the word "deposit", the vault and the commit. Sweep moves the coins into the vault account, whose address comes from its settings, and writes a record whose address is the id of the deposit. Release pays the recipient from the vault and makes a paid mark for the id of the withdrawal, so that no id is paid twice. Until the sweep, refund sends what a deposit address holds to the refund address it stands for.',
  draw(c) {
    c.box({
      x: 24,
      y: 36,
      w: 252,
      h: 124,
      mark: "solana",
      tag: "NO DATA",
      title: "Deposit address",
      mono: ['"deposit", vault,', "commit"],
    });
    c.box({
      x: 374,
      y: 36,
      w: 252,
      h: 124,
      tone: "accent",
      tag: "HOLDS THE COINS",
      title: "Vault",
      mono: ['"vault",', "hash of first settings"],
    });
    c.box({
      x: 724,
      y: 36,
      w: 252,
      h: 124,
      tone: "quiet",
      tag: "ANY ACCOUNT",
      title: "Recipient",
      mono: ["named on Stellar"],
    });
    c.arrow(
      [
        [276, 98],
        [374, 98],
      ],
      { label: "SWEEP", at: [325, 86] },
    );
    c.arrow(
      [
        [626, 98],
        [724, 98],
      ],
      { accent: true, label: "RELEASE", at: [675, 86] },
    );
    c.box({
      x: 24,
      y: 252,
      w: 252,
      h: 124,
      tag: "72 BYTES AND A TAG",
      title: "Record",
      mono: ['"record", vault,', "commit, number"],
    });
    c.box({
      x: 724,
      y: 252,
      w: 252,
      h: 124,
      tag: "NO DATA",
      title: "Paid mark",
      mono: ['"paid", vault,', "id of the withdrawal"],
    });
    c.arrow(
      [
        [450, 160],
        [450, 314],
        [276, 314],
      ],
      { label: "SWEEP WRITES", at: [363, 302] },
    );
    c.arrow(
      [
        [550, 160],
        [550, 314],
        [724, 314],
      ],
      { label: "RELEASE WRITES", at: [637, 302] },
    );
    c.sentence(420, [
      "The address of a record is the id of its deposit. An id with a paid mark is never paid again.",
      "No private key exists for these addresses. Until the sweep, a refund pays the refund address.",
    ]);
    c.legend(474, [
      { swatch: "accent", text: "The vault" },
      { swatch: "plain", text: "Address made by the program" },
      { swatch: "quiet", text: "Somebody's account" },
    ]);
    return 530;
  },
};
