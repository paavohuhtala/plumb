// Tree keys with an owner. A semi-global or global tree reads differently for each object that runs it, so a tab
// can carry the object's group: `plumb:tree/7F92832C/200A?owner=7F2785FB`. The same tree under two owners is two
// tabs; without one, it is read for all its users.

/** A tree's key, and the group it is read for, if any. */
export type TreeRef = { key: string; owner: string | null };

export function treeRef(uri: string): TreeRef {
  const at = uri.indexOf("?");
  if (at < 0) return { key: uri, owner: null };
  return { key: uri.slice(0, at), owner: new URLSearchParams(uri.slice(at + 1)).get("owner")?.toUpperCase() ?? null };
}

export const treeUri = ({ key, owner }: TreeRef) => (owner ? `${key}?owner=${owner}` : key);

/** The group of a key URI, `plumb:TYPE/GROUP/INSTANCE`, in upper case hex. */
export const groupOf = (key: string) => (key.replace(/^plumb:/, "").split("/")[1] ?? "").toUpperCase();

/** A tree opened from the object in `group`: a shared tree runs for that object, a private tree for its own. */
export function treeFor(key: string, group: string): string {
  const base = treeRef(key).key;
  const owner = group.toUpperCase();
  return groupOf(base) === owner ? base : treeUri({ key: base, owner });
}
