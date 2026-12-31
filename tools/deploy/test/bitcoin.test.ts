import { expect, test } from "bun:test";

import {
  type BitcoinSource,
  checkpointHeight,
  PERIOD,
  readCheckpoint,
} from "../src/bitcoin.ts";

test("the checkpoint and its ten predecessors share a difficulty period", () => {
  for (const tip of [
    100 * PERIOD,
    100 * PERIOD + 8,
    100 * PERIOD + 16,
    100 * PERIOD + 500,
  ]) {
    const height = checkpointHeight(tip, 6);
    expect(Math.floor((height - 10) / PERIOD)).toBe(
      Math.floor(height / PERIOD),
    );
    expect(height).toBeLessThanOrEqual(tip - 6);
  }
});

test("sources that disagree are refused", async () => {
  const source = (byte: number): BitcoinSource => ({
    name: String(byte),
    tipHeight: () => Promise.resolve(0),
    blockHash: () => Promise.resolve("00"),
    header: () => Promise.resolve(Buffer.alloc(80, byte)),
  });
  const answer = await readCheckpoint([source(1), source(2)], 100).then(
    () => "accepted",
    String,
  );
  expect(answer).toContain("disagree");
});
