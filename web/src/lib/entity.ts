/** What a key or entity URI opens as: an object page, a tree page, or the resource view for any other key. */
export function entityKind(key: string): "object" | "tree" | "resource" {
  const rest = key.replace(/^plumb:/, "");
  if (rest.startsWith("object/") || rest.startsWith("OBJD/")) return "object";
  if (rest.startsWith("tree/") || rest.startsWith("BHAV/")) return "tree";
  return "resource";
}
