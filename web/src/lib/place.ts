import type { Layer } from "../api/Layer";

/** Where a copy of a resource lives: its pack and folder, or its folder under Downloads. */
export function place(c: { layer: Layer; pack: string; rel: string }): string {
  const folder = c.rel.split("/").slice(0, -1).join("/");
  if (c.layer === "game") return folder ? `${c.pack}, ${folder}` : c.pack;
  return folder || "Downloads";
}
