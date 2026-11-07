// How a group of conflicts reads: a name from the folder or the mods in it, how many conflicts of each category it
// holds, and what a patch says.
import { count } from "../../lib/format";
import { bareKey } from "../../lib/keys";
import type { Conflict } from "../../api/Conflict";
import type { ConflictCategory } from "../../api/ConflictCategory";
import type { ConflictCopy } from "../../api/ConflictCopy";
import type { ConflictGroup } from "../../api/ConflictGroup";
import type { ConflictPatch } from "../../api/ConflictPatch";

/** The categories, the most likely to break something first. */
export const CATEGORIES: readonly ConflictCategory[] = ["behaviour", "visual", "text", "other"];

/** A package's folder and file name, without `.package`: what tells apart two mods of one name. */
const tail = (path: string) =>
  path
    .split("/")
    .slice(-2)
    .join("/")
    .replace(/\.package$/i, "");

/** A group's mods by name: the first and the others. Two mods of the same name show with their folders. */
export function modsLabel(group: ConflictGroup, nameOf: (path: string) => string): string {
  const [first, ...rest] = group.packages;
  if (rest.length === 0) return nameOf(first);
  if (rest.length > 1) return `${nameOf(first)} and ${count(rest.length, "other")}`;
  const [a, b] = [nameOf(first), nameOf(rest[0])];
  return a === b ? `${tail(first)} and ${tail(rest[0])}` : `${a} and ${b}`;
}

/** A group's name: the folder its mods share with their count, else its mods. */
export function groupLabel(group: ConflictGroup, nameOf: (path: string) => string): string {
  return group.folder ? `${group.folder}, ${count(group.packages.length, "mod")}` : modsLabel(group, nameOf);
}

/** How many resources a group holds; a single one is named, which tells groups of the same mods apart. */
export function resourcesText(group: ConflictGroup): string {
  const [only] = group.items;
  return group.items.length === 1
    ? `1 resource, ${only.name ?? bareKey(only.key)}`
    : count(group.items.length, "resource");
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

/** Real conflicts are the groups no patch explains; a patch is an intended override, or a problem when its base
 *  loads after it and it has no effect. */
export type Tally = { conflicts: number; patches: number; inert: number };

export function tally(groups: readonly ConflictGroup[]): Tally {
  const patches = groups.filter((g) => g.patch);
  return {
    conflicts: groups.length - patches.length,
    patches: patches.length,
    inert: patches.filter((g) => !g.patch?.applies).length,
  };
}

/** "15 conflicts", or "No conflicts". */
export const conflictsText = (t: Tally) => (t.conflicts ? count(t.conflicts, "conflict") : "No conflicts");

/** "2 patches, 1 has no effect", "1 patch", or nothing without patches. */
export function patchesText(t: Tally): string {
  if (!t.patches) return "";
  const n = count(t.patches, "patch", "patches");
  if (!t.inert) return n;
  return `${n}, ${t.inert === 1 ? "1 has" : `${t.inert} have`} no effect`;
}

/** The key that names a group in a route: its first resource's, which no other group has. */
export const groupId = (group: ConflictGroup): string => group.items[0]?.key ?? group.packages.join("|");

/** One content of a resource that loses to the copy in use, and the mods that have it. */
export type Version = { hash: string; packages: string[] };

/** A resource's copies against the one in use: the mods whose copy is identical to it (so overriding it changes
 *  nothing), the mods whose copy really loses, and the distinct contents among those, nearest in load order first.
 *  A copy with no known hash can't be told apart, so it counts as losing and can't be compared. */
export function splitCopies(copies: readonly ConflictCopy[]) {
  const [used, ...rest] = copies;
  const same: string[] = [];
  const overridden: string[] = [];
  const versions = new Map<string, string[]>();
  for (const c of rest) {
    if (used?.hash && c.hash === used.hash) {
      same.push(c.package);
      continue;
    }
    overridden.push(c.package);
    if (c.hash && used?.hash) versions.set(c.hash, [...(versions.get(c.hash) ?? []), c.package]);
  }
  return {
    used,
    same,
    overridden,
    versions: [...versions].map(([hash, packages]): Version => ({ hash, packages })),
  };
}

/** A version by its mods: the first, and how many others have it. */
export function versionLabel(v: Version, nameOf: (path: string) => string): string {
  const [first, ...rest] = v.packages;
  return rest.length ? `${nameOf(first)} and ${count(rest.length, "other")}` : nameOf(first);
}
