import { expect, test } from "vitest";
import type { Entry } from "../../api/Entry";
import { filterEntries, typeCounts } from "./entries";

const entry = (idx: number, type_name: string, instance: number, name: string | null = null): Entry => ({
  idx,
  key: `plumb:${type_name}/7F2785FB/${instance.toString(16).toUpperCase()}`,
  type_name,
  type_id: 0,
  group: 0x7f2785fb,
  instance,
  resource: 0,
  stored: 10,
  size: 10,
  hash: null,
  name,
});

const all = [
  entry(0, "BHAV", 0x1000, "Interaction - Watch"),
  entry(1, "BCON", 0x1001, "Tuning - Television"),
  entry(2, "BHAV", 0x2000),
  entry(3, "STR#", 0x12d),
];

test("the filter matches name, type or key, ignoring case, within the picked type", () => {
  expect(filterEntries(all, "television", "").map((e) => e.idx)).toEqual([1]);
  expect(filterEntries(all, " bhav ", "").map((e) => e.idx)).toEqual([0, 2]);
  expect(filterEntries(all, "12d", "").map((e) => e.idx)).toEqual([3]);
  expect(filterEntries(all, "", "BHAV").map((e) => e.idx)).toEqual([0, 2]);
  expect(filterEntries(all, "watch", "BCON")).toEqual([]);
});

test("types count their resources, the commonest first, ties by name", () => {
  expect(typeCounts(all)).toEqual([
    ["BHAV", 2],
    ["BCON", 1],
    ["STR#", 1],
  ]);
});
