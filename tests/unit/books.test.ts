import { expect, test } from "bun:test";

import { problems } from "../e2e/lib/books.ts";

const books = { reserve: 1000n, issued: 900n, owed: 100n, stolen: false };

test("sound books have no problem", () => {
  expect(problems(books, 900n, 1000n)).toEqual([]);
});

// A check counts only after it has failed.
test("each planted defect is noticed", () => {
  expect(problems(books, 910n, 1000n)).toHaveLength(1);
  expect(problems({ ...books, owed: 110n }, 900n, 1000n)).toHaveLength(1);
  expect(problems(books, 900n, 999n)).toHaveLength(1);
  expect(problems({ ...books, stolen: true }, 900n, 1000n)).toHaveLength(1);
});
