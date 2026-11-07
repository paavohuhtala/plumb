import { expect, test } from "vitest";
import type { ConflictGroup, GroupedConflict } from "../../lib/conflictGroups";
import { categoryCounts, groupLabel, patchText } from "./conflicts";

const nameOf = (p: string) => p.split("/").pop()!.replace(".package", "");

const group = (packages: string[], folder: string | null = null): ConflictGroup => ({
  packages,
  folder,
  patch: null,
  categories: [],
  items: [],
});

const item = (category: GroupedConflict["category"]) => ({ category }) as GroupedConflict;

test("a group is named by its folder, or by its first mod and the others", () => {
  expect(groupLabel(group(["D/a.package", "D/b.package"], "Hair"), nameOf)).toBe("Hair, 2 mods");
  expect(groupLabel(group(["D/a.package", "D/b.package"]), nameOf)).toBe("a and b");
  expect(groupLabel(group(["D/a.package", "D/b.package", "D/c.package", "D/d.package"]), nameOf)).toBe(
    "a and 3 others",
  );
});

test("categories count most severe first, leaving out those with none", () => {
  expect(categoryCounts([item("Text"), item("Behaviour"), item("Text")])).toEqual([
    ["Behaviour", 1],
    ["Text", 2],
  ]);
});

test("a patch reads as intended, and says why when it has no effect", () => {
  const patch = { patch: "D/fix.package", base: "D/base.package", applies: true, signals: [] };
  expect(patchText(patch, nameOf)).toBe("fix patches base");
  expect(patchText({ ...patch, applies: false }, nameOf)).toBe(
    "fix patches base, but base loads after it, so it has no effect",
  );
});
