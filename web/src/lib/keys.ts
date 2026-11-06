// Key URIs. A resource is `plumb:TYPE/GROUP/INSTANCE` in hex, the group being `local:<file stem>` for a package's
// local resources; an entity such as a tree or an object is `plumb:tree/GROUP/INSTANCE`, `plumb:object/GUID`. A tree's key can carry the object it runs for (`?owner=`), and a
// token's target a place inside the resource (`#n13`, `#local[0]@n17`).

/** A key without its `plumb:` scheme, as the UI shows a resource that has no name. */
export const bareKey = (key: string) => key.replace(/^plumb:/, "");

/** A key without its owner or fragment. A fragment follows the last slash, since `STR#` is a type. */
function plainKey(key: string): string {
  const path = key.split("?")[0];
  const hash = path.lastIndexOf("#");
  return hash > path.lastIndexOf("/") ? path.slice(0, hash) : path;
}

/** A key's type (or entity kind), group and instance as written, without owner or fragment. */
export function parseKey(key: string): { type: string; group: string; instance: string } {
  const [type = "", group = "", instance = ""] = bareKey(plainKey(key)).split("/");
  return { type, group, instance };
}

export const typeOf = (key: string) => parseKey(key).type;

/** A group as keys compare it: hex in upper case, `local:<stem>` as written. */
export const normalGroup = (group: string) =>
  /^local:/i.test(group) ? `local:${group.slice(6)}` : group.toUpperCase();

/** A key's group: hex in upper case, or `local:<stem>`. */
export const groupOf = (key: string) => normalGroup(parseKey(key).group);

/** A key's instance as 0x hex of at least four digits. */
export const instanceHex = (key: string) => `0x${parseKey(key).instance.toUpperCase().padStart(4, "0")}`;

/** A short name for a key: its type and instance, or for an entity with a path of another shape, the path. */
export function keyTitle(key: string): string {
  const parts = bareKey(key).split("/");
  return parts.length === 3 ? `${parts[0]} ${parts[2]}` : parts.join("/");
}

/** What a key opens as: an object page, a tree page, or the resource view for any other key. */
export function entityKind(key: string): "object" | "tree" | "resource" {
  const { type } = parseKey(key);
  if (type === "object" || type === "OBJD") return "object";
  if (type === "tree" || type === "BHAV") return "tree";
  return "resource";
}

/** A tree's key in its entity form, `plumb:tree/<group>/<instance>`, hex in upper case, without an owner. */
export function treeAddress(key: string): string {
  const { group, instance } = parseKey(key);
  return `plumb:tree/${normalGroup(group)}/${instance.toUpperCase()}`;
}

/** A tree's key in its resource form, `plumb:BHAV/<group>/<instance>`, hex in upper case, without an owner. */
export const bhavKey = (key: string) => treeAddress(key).replace("plumb:tree/", "plumb:BHAV/");

/** The resource key a token's target refers to, for its references; places in a tree, fields, primitives, Lua
 *  functions and objects have none. */
export function referenceKey(target: string): string | null {
  const hash = target.lastIndexOf("#");
  const fragment = hash > target.lastIndexOf("/");
  if (target.startsWith("plumb:tree/"))
    return fragment ? null : target.replace("plumb:tree/", "plumb:BHAV/").split("?")[0];
  if (/^plumb:(field|primitive|lua|object)\//.test(target)) return null;
  return fragment ? target.slice(0, hash) : target;
}
