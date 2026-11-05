// The catalog's category tree: paths are slash-separated (`buy/electronics/tvs-and-computers`), and the empty path
// stands for every object.
import type { Category } from "../api/Category";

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
