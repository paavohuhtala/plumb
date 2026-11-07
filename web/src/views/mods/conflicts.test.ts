import { expect, test } from "vitest";
import type { Conflict } from "../../api/Conflict";
import type { ConflictGroup } from "../../api/ConflictGroup";
import { categoryCounts, categoryName, groupLabel, patchText } from "./conflicts";

const nameOf = (p: string) => p.split("/").pop()!.replace(".package", "");

const group = (packages: string[], folder: string | null = null): ConflictGroup => ({
  packages,
  folder,
  patch: null,
  categories: [],
  items: [],
});

const item = (category: Conflict["category"]) => ({ category }) as Conflict;

test("a group is named by its folder, or by its first mod and the others", () => {
  expect(groupLabel(group(["D/a.package", "D/b.package"], "Hair"), nameOf)).toBe("Hair, 2 mods");
  expect(groupLabel(group(["D/a.package", "D/b.package"]), nameOf)).toBe("a and b");
  // Two mods of one name are told apart by their folders.
  expect(groupLabel(group(["D/x/a.package", "D/y/a.package"]), nameOf)).toBe("x/a and y/a");
  expect(groupLabel(group(["D/a.package", "D/b.package", "D/c.package", "D/d.package"]), nameOf)).toBe(
    "a and 3 others",
  );
});

test("categories count most severe first, leaving out those with none", () => {
  expect(categoryCounts([item("text"), item("behaviour"), item("text")])).toEqual([
    ["behaviour", 1],
    ["text", 2],
  ]);
});

test("a category reads capitalised", () => {
  expect(categoryName("behaviour")).toBe("Behaviour");
});

test("a patch reads as intended, and says why when it has no effect", () => {
  const patch = { patch: "D/fix.package", base: "D/base.package", applies: true, signals: [] };
  expect(patchText(patch, nameOf)).toBe("fix patches base");
  expect(patchText({ ...patch, applies: false }, nameOf)).toBe(
    "fix patches base, but base loads after it, so it has no effect",
  );
});
