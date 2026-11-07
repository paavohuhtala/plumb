// How a group of conflicts reads: a name from the folder or the mods in it, how many conflicts of each category it
// holds, and what a patch says.
import { count } from "../../lib/format";
import type { Conflict } from "../../api/Conflict";
import type { ConflictCategory } from "../../api/ConflictCategory";
import type { ConflictGroup } from "../../api/ConflictGroup";
import type { ConflictPatch } from "../../api/ConflictPatch";

/** The categories, the most likely to break something first. */
export const CATEGORIES: readonly ConflictCategory[] = ["behaviour", "visual", "text", "other"];

/** A group's name: the folder its mods share with their count, else the first mod and the others. */
export function groupLabel(group: ConflictGroup, nameOf: (path: string) => string): string {
  const mods = group.packages;
  if (group.folder) return `${group.folder}, ${count(mods.length, "mod")}`;
  const [first, ...rest] = mods;
  if (rest.length === 0) return nameOf(first);
  if (rest.length === 1) return `${nameOf(first)} and ${nameOf(rest[0])}`;
  return `${nameOf(first)} and ${count(rest.length, "other")}`;
}

/** A category as it reads on screen. */
export const categoryName = (c: ConflictCategory) => c.charAt(0).toUpperCase() + c.slice(1);

/** How many of `items` are in each category present, the most severe first. */
export function categoryCounts(items: readonly Conflict[]): [ConflictCategory, number][] {
  return CATEGORIES.map((c): [ConflictCategory, number] => [c, items.filter((i) => i.category === c).length]).filter(
    ([, n]) => n > 0,
  );
}

/** What a patch group says: who patches whom, and when the patch has no effect, why. */
export function patchText(patch: ConflictPatch, nameOf: (path: string) => string): string {
  const [by, base] = [nameOf(patch.patch), nameOf(patch.base)];
  return patch.applies
    ? `${by} patches ${base}`
    : `${by} patches ${base}, but ${base} loads after it, so it has no effect`;
}
