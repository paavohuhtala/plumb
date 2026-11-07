// The catalog's category tree: paths are slash-separated (`buy/electronics/tvs-and-computers`), and the empty path
// stands for every object.
import type { Category } from "../api/Category";
import type { PatternKind } from "../api/PatternKind";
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

/** The kind of pattern a catalog path lists, if it is the floors or the walls. */
export function patternKindOf(path: string): PatternKind | undefined {
  return (Object.keys(PATTERN_PATHS) as PatternKind[]).find((k) => PATTERN_PATHS[k] === path);
}

/** The tree with Floors and Walls, counting the patterns the catalog offers, under Build mode. */
export function withPatterns(roots: Category[], counts: Record<PatternKind, number>): Category[] {
  return roots.map((root) =>
    root.path === "build"
      ? {
          ...root,
          children: [
            ...root.children,
            { path: PATTERN_PATHS.floor, name: "Floors", count: counts.floor, children: [] },
            { path: PATTERN_PATHS.wall, name: "Walls", count: counts.wall, children: [] },
          ],
        }
      : root,
  );
}
