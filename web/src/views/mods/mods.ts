// How mods read: a package by its file name and folder, the filter over them, and what a shared key means.
import type { ModKey } from "../../api/ModKey";
import type { ModPackage } from "../../api/ModPackage";
import { num } from "../../lib/format";

/** A package's file name without `.package`, from its path under the user folder or on disk. */
export const modName = (rel: string) => (rel.split("/").pop() ?? rel).replace(/\.package$/i, "");

/** The folder a package is in under the user folder, or nothing at its top. */
export const modFolder = (rel: string) => rel.split("/").slice(0, -1).join("/");

/** A package's shared keys whose copies differ between mods: the ones that can conflict. */
export const differing = (p: ModPackage) => p.conflicts - p.identical;

/** "N shared, M differ", or just "N shared" when every copy is identical. */
export function sharedText(p: ModPackage): string {
  const d = differing(p);
  return d ? `${num(p.conflicts)} shared, ${num(d)} differ` : `${num(p.conflicts)} shared`;
}

/** The folder of packages that sit outside any folder. */
export const LOOSE = ".";

/** Whether a package is in a folder, at any depth; `LOOSE` is the packages outside every folder. */
export const inFolder = (p: ModPackage, folder: string) =>
  folder === LOOSE ? !p.rel.includes("/") : p.rel.startsWith(`${folder}/`);

export type FolderNode = { path: string; name: string; count: number; children: FolderNode[] };

/** The folders the packages are in, as the user sorted them: each with the packages under it and its subfolders,
 *  biggest first. Packages outside any folder are not in the tree. */
export function folderTree(packages: ModPackage[]): FolderNode[] {
  const top: FolderNode[] = [];
  for (const p of packages) {
    const dirs = p.rel.split("/").slice(0, -1);
    let level = top;
    dirs.forEach((name, i) => {
      const path = dirs.slice(0, i + 1).join("/");
      let node = level.find((n) => n.path === path);
      if (!node) level.push((node = { path, name, count: 0, children: [] }));
      node.count += 1;
      level = node.children;
    });
  }
  const order = (nodes: FolderNode[]) => {
    nodes.sort((a, b) => b.count - a.count || a.name.localeCompare(b.name));
    nodes.forEach((n) => order(n.children));
  };
  order(top);
  return top;
}

export type ModFilter = "all" | "conflicts" | "overrides";

/** The packages whose name or folder contains `text`, ignoring case, and that do what `filter` asks. */
export function filterMods(packages: ModPackage[], text: string, filter: ModFilter): ModPackage[] {
  const q = text.trim().toLowerCase();
  return packages.filter(
    (p) =>
      (!q || p.rel.toLowerCase().includes(q)) &&
      (filter === "all" || (filter === "conflicts" ? differing(p) > 0 : p.overrides_game > 0)),
  );
}

/** What a shared or overriding key amounts to: harmless when identical, else which copy the game uses. */
export function keyStatus(k: ModKey, nameOf: (path: string) => string): string {
  if (k.same_as_beneath) return "identical to the copy beneath";
  if (k.wins) return "in use";
  return k.winner ? `loses to ${nameOf(k.winner)}` : "not in use";
}
