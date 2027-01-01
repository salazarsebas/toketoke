import { expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { kept } from "../src/deploy.ts";

test("a deployment keeps what another program wrote", () => {
  const folder = mkdtempSync(join(tmpdir(), "kept-"));
  const path = join(folder, "testnet.json");
  try {
    expect(kept(path, "thruput")).toEqual({});
    writeFileSync(path, JSON.stringify({ routes: [1], thruput: { a: 1 } }));
    expect(kept(path, "thruput")).toEqual({ thruput: { a: 1 } });
    expect(kept(path, "other")).toEqual({});
  } finally {
    rmSync(folder, { recursive: true });
  }
});
