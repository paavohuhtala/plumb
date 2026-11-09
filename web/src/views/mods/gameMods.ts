// How a mod in the game folder reads: what it is to the game, "probably" unless the index is sure, the signals
// behind that in words, and the premade neighbourhoods as a count per pack. Also what the game's own data in the user
// folder (collections, pet breeds and coats) is.
import type { Package } from "../../api/Package";

const ORIGIN = {
  maxis_replaced: "replaces a Maxis file",
  added: "added",
  unknown: "not Maxis's",
} as const;

/** What a game package is, lower case: "probably" unless the index is sure; nothing for Maxis's own. */
export function originText(p: Package): string | null {
  if (!p.provenance || p.provenance === "maxis") return null;
  const sure = p.confidence === "high" && p.provenance !== "unknown";
  return `${sure ? "" : "probably "}${ORIGIN[p.provenance]}`;
}

const SIGNALS: Record<string, string> = {
  sibling_mismatch: "differs from the copies in other packs",
  date_outlier: "dated unlike the rest of its pack",
  maxis_path: "newer than its pack, at a path other packs ship",
  name_pattern: "named unlike Maxis files",
  writer_created_date: "saved by a modding tool",
};

/** The signals behind a package's origin, in words, lower case; a known mod's match only when `known` is asked. */
export function evidenceText(p: Package, known = true): string {
  return p.evidence
    .flatMap((e) => {
      if (e.startsWith("known_mod:")) return known ? ["matches a known mod's files"] : [];
      return [SIGNALS[e] ?? e];
    })
    .join(", ");
}

/** The user folder's folders the game fills from its templates, in the order the game reads them, with their names. */
export const GAME_DATA = [
  ["Collections", "Collections"],
  ["PetBreeds", "Pet breeds"],
  ["PetCoats", "Pet coats"],
] as const;

/** Whether a package is the game's own data in the user folder, which the index judges like game packages. */
export const isGameData = (p: Package) => p.layer === "user" && p.provenance !== null;

const KEPT = {
  maxis: "as the game ships it",
  maxis_replaced: "changed by the game",
  added: "yours",
  unknown: "yours",
} as const;

/** What a package of the game's own data in the user folder is, lower case. */
export const gameDataText = (p: Package): string => KEPT[p.provenance ?? "added"];

export const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** How many packages each pack has, in the order the packs first appear. */
export function packCounts(packages: Package[]): [string, number][] {
  const counts = new Map<string, number>();
  for (const p of packages) counts.set(p.pack, (counts.get(p.pack) ?? 0) + 1);
  return [...counts];
}
