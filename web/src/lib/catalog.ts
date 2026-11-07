// The catalog's category tree: paths are slash-separated (`buy/electronics/tvs-and-computers`), and the empty path
// stands for every object.
import type { Category } from "../api/Category";
import type { PatternKind } from "../api/PatternKind";
import type { PatternSummary } from "../api/PatternSummary";
import { navigate } from "../route";
import type { Crumb } from "../ui/LocationBar";

export const ALL_OBJECTS = "All objects";

/** The categories from a root down to `path`; empty when the path isn't in the tree. */
export function trail(roots: Category[], path: string): Category[] {
  const out: Category[] = [];
  let level = roots;
  for (const part of path ? path.split("/") : []) {
    const prefix = out.length ? `${out[out.length - 1].path}/${part}` : part;
    const next = level.find((c) => c.path === prefix);
    if (!next) return [];
    out.push(next);
    level = next.children;
  }
  return out;
}

/** The category's name, or the last part of its path before the tree has loaded. */
export function categoryName(roots: Category[] | undefined, path: string): string {
  if (!path) return ALL_OBJECTS;
  return trail(roots ?? [], path).at(-1)?.name ?? path.split("/").pop()!;
}

/** Every category by path. */
export function byPath(roots: Category[]): Map<string, Category> {
  const out = new Map<string, Category>();
  const walk = (cs: Category[]) => {
    for (const c of cs) {
      out.set(c.path, c);
      walk(c.children);
    }
  };
  walk(roots);
  return out;
}

/** Breadcrumbs from every object down to the category at `path`, each opening its list. */
export function catalogCrumbs(roots: Category[] | undefined, path: string): Crumb[] {
  return [{ path: "", name: ALL_OBJECTS }, ...trail(roots ?? [], path)].map((c) => ({
    name: c.name,
    onClick: () => navigate({ view: "catalog", path: c.path }),
  }));
}

/** The catalog paths of the floor and wall patterns, which Build mode lists beside its objects. */
export const PATTERN_PATHS: Record<PatternKind, string> = { floor: "build/floors", wall: "build/walls" };

/** The subsort of a pattern: the game's own word for it (`carpet`, `wallpaper`), `other` where it has none. */
export const subsortOf = (p: PatternSummary) => p.subsort || "other";

/** A subsort as a heading: the game has no name table for them, so the word with a capital. */
export const subsortName = (subsort: string) => subsort[0].toUpperCase() + subsort.slice(1);

/** The floors or the walls, or one subsort of them (`build/floors/carpet`), that a catalog path lists. */
export function patternPathOf(path: string): { kind: PatternKind; subsort: string | undefined } | undefined {
  for (const kind of Object.keys(PATTERN_PATHS) as PatternKind[]) {
    const base = PATTERN_PATHS[kind];
    if (path === base) return { kind, subsort: undefined };
    if (path.startsWith(`${base}/`)) return { kind, subsort: path.slice(base.length + 1) };
  }
  return undefined;
}

/** The tree with Floors and Walls, each with its subsorts, counting the patterns the catalog offers, under Build
 *  mode. */
export function withPatterns(roots: Category[], patterns: Record<PatternKind, PatternSummary[]>): Category[] {
  const node = (kind: PatternKind, name: string): Category => {
    const offered = patterns[kind].filter((p) => p.listed);
    const counts = new Map<string, number>();
    for (const p of offered) counts.set(subsortOf(p), (counts.get(subsortOf(p)) ?? 0) + 1);
    return {
      path: PATTERN_PATHS[kind],
      name,
      count: offered.length,
      children: [...counts]
        .toSorted((a, b) => a[0].localeCompare(b[0]))
        .map(([subsort, count]) => ({
          path: `${PATTERN_PATHS[kind]}/${subsort}`,
          name: subsortName(subsort),
          count,
          children: [],
        })),
    };
  };
  return roots.map((root) =>
    root.path === "build"
      ? { ...root, children: [...root.children, node("floor", "Floors"), node("wall", "Walls")] }
      : root,
  );
}
