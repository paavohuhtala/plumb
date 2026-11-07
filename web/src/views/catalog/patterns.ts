// Shared by the pattern list, its swatches and the inspector: how a floor or wall pattern reads, how a list filters
// and sorts, and how a swatch is laid out.
import type { PatternSummary } from "../../api/PatternSummary";
import { hex, num } from "../../lib/format";

/** How many tiles across a floor swatch shows: a small patch of floor, as a lot shows it. */
export const PATCH_TILES = 2;

/** The pack, or Downloads for user content. */
export const packOf = (p: PatternSummary) => (p.layer === "user" ? "Downloads" : p.pack);

/** A subsort as a heading: `lino` stays what the game calls it, with a capital. */
export const subsortName = (subsort: string) => (subsort ? subsort[0].toUpperCase() + subsort.slice(1) : "Other");

/** The scale as a pair of tile counts: `2 × 2`, or `1.5` where both are the same. */
export const scaleText = (p: PatternSummary) =>
  p.scale_u === p.scale_v ? num(p.scale_u) : `${num(p.scale_u)} × ${num(p.scale_v)}`;

/** The GUID as 0x hex, if the pattern has one. */
export const guidText = (p: PatternSummary) => (p.guid === null ? null : hex(p.guid, 8));

export type PatternSort = "name" | "subsort" | "pack";
export const SORTS = [
  ["name", "Name"],
  ["subsort", "Subsort"],
  ["pack", "Pack"],
] as const;

/** The subsorts of `list` with how many patterns each has, by name. */
export function subsortsOf(list: PatternSummary[]): [string, number][] {
  const counts = new Map<string, number>();
  for (const p of list) counts.set(p.subsort, (counts.get(p.subsort) ?? 0) + 1);
  return [...counts].toSorted((a, b) => subsortName(a[0]).localeCompare(subsortName(b[0])));
}

export type PatternFilter = { text: string; subsort: string; pack: string; hidden: boolean };

/** The patterns the filter lets through: hidden and deprecated ones only on request, and `text` (lowercased) in the
 *  name, the pattern's script name, the material or the GUID. */
export function filterPatterns(list: PatternSummary[], f: PatternFilter) {
  const needle = f.text.trim().toLowerCase();
  return list.filter(
    (p) =>
      (f.hidden || p.listed) &&
      (!f.subsort || p.subsort === f.subsort) &&
      (!f.pack || packOf(p) === f.pack) &&
      (!needle ||
        [p.name, p.pattern ?? "", p.material, guidText(p) ?? ""].some((s) => s.toLowerCase().includes(needle))),
  );
}

/** The list in the order asked for, ties by name; numeric collation puts EP2 before EP10. */
export function sortPatterns(list: PatternSummary[], sort: PatternSort) {
  const value = (p: PatternSummary) => (sort === "subsort" ? subsortName(p.subsort) : sort === "pack" ? packOf(p) : "");
  return list.toSorted(
    (a, b) =>
      value(a).localeCompare(value(b), undefined, { numeric: true }) ||
      a.name.localeCompare(b.name, undefined, { numeric: true }),
  );
}

/** The CSS of a swatch `size` pixels tall, drawing the texture as the game does outside a lot: flat. A floor is a
 *  patch of PATCH_TILES tiles across with the texture repeating every `scale` tiles; a wall is one segment, a
 *  texture's width by its height. */
export function swatchStyle(p: PatternSummary, size: number) {
  if (p.kind === "wall") {
    return { width: size / 2, height: size, backgroundSize: "100% 100%" };
  }
  return { width: size, height: size, backgroundSize: `${span(p.scale_u)} ${span(p.scale_v)}` };
}

/** How much of a patch's width one repeat of the texture covers, at `scale` tiles. */
const span = (scale: number) => `${(Math.max(scale, 0.01) * 100) / PATCH_TILES}%`;
