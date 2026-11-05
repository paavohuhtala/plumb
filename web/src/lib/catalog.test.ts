import { expect, test } from "vitest";
import type { Category } from "../api/Category";
import { categoryName, trail } from "./catalog";

const tvs: Category = { path: "buy/electronics/tvs-and-computers", name: "TVs and computers", count: 13, children: [] };
const roots: Category[] = [
  {
    path: "buy",
    name: "Buy mode",
    count: 20,
    children: [{ path: "buy/electronics", name: "Electronics", count: 13, children: [tvs] }],
  },
  { path: "none", name: "Not in the catalog", count: 4, children: [] },
];

test("a trail runs from the root to the category", () => {
  expect(trail(roots, tvs.path).map((c) => c.name)).toEqual(["Buy mode", "Electronics", "TVs and computers"]);
  expect(trail(roots, "")).toEqual([]);
  expect(trail(roots, "buy/nothing")).toEqual([]);
});

test("names fall back to the path until the tree loads", () => {
  expect(categoryName(roots, tvs.path)).toBe("TVs and computers");
  expect(categoryName(undefined, tvs.path)).toBe("tvs-and-computers");
  expect(categoryName(roots, "")).toBe("All objects");
});
