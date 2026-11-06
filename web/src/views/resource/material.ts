// How a material reads: its colours as swatches, its texture slots by name, and the mip level a thumbnail uses.
import type { Size } from "../../api/Size";

/** A colour property's CSS colour: three or four comma-separated floats from 0 to 1, or null for anything else. */
export function swatch(value: string): string | null {
  const parts = value.split(",").map((p) => Number(p.trim()));
  if ((parts.length !== 3 && parts.length !== 4) || parts.some((p) => !Number.isFinite(p))) return null;
  const [r, g, b, a = 1] = parts.map((p) => Math.min(1, Math.max(0, p)));
  return `rgba(${Math.round(r * 255)}, ${Math.round(g * 255)}, ${Math.round(b * 255)}, ${a})`;
}

/** A texture slot's name from its property: `stdMatBaseTextureName` reads "Base", `stdMatNormalMapTextureName`
 *  "Normal map". */
export function slotName(property: string): string {
  const core = property.replace(/^(stdMat|simStdMat|sim)/, "").replace(/TextureName$/, "") || property;
  const words = core.replace(/([a-z0-9])([A-Z])/g, "$1 $2").toLowerCase();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** The level a thumbnail of `size` pixels uses: the smallest at least that wide, or the full size. */
export function thumbMip(mips: Size[], size: number): number {
  let pick = 0;
  mips.forEach((m, i) => {
    if (Math.max(m.width, m.height) >= size) pick = i;
  });
  return pick;
}
