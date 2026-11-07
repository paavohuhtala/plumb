import { expect, test } from "vitest";
import { rowsOf } from "./CardGrid";

test("cards fill rows of as many as fit", () => {
  expect(rowsOf(5, 2)).toEqual([
    { start: 0, end: 2 },
    { start: 2, end: 4 },
    { start: 4, end: 5 },
  ]);
  expect(rowsOf(0, 3)).toEqual([]);
});

test("each run of equal headings starts a row of its own, and its cards a new row", () => {
  const groups = ["carpet", "carpet", "carpet", "tile"];
  expect(rowsOf(4, 2, (i) => groups[i])).toEqual([
    { heading: "carpet", size: 3 },
    { start: 0, end: 2 },
    { start: 2, end: 3 },
    { heading: "tile", size: 1 },
    { start: 3, end: 4 },
  ]);
});
