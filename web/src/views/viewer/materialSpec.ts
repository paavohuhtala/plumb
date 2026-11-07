// A model material's state as the game reads it from a TXMT's properties: what the shader needs, with the
// shader text's defaults (`standard.matShad`). Property names match case-insensitively; values are strings.
import type { Vec3 } from "./lighting";

export type AlphaMode = "none" | "blend" | "additive" | "addNoSrcAlphaScale";
export type Cull = "front" | "back" | "none";
export type Addressing = "tile" | "mirror" | "clamp";

/** How the viewer draws a material type. Unknown types draw as StandardMaterial. A `mirror` is the game's live
 *  reflection of the room, which a preview has none of: it draws as dark polished glass. */
export type Family = "standard" | "raw" | "null" | "mirror";

/** The look of a mirror without a reflection: a dark blue-grey surface with a sharp highlight. */
const MIRROR = { diffCoef: [0.16, 0.2, 0.26] as Vec3, specCoef: [0.9, 0.9, 0.9] as Vec3, specPower: 60 };

export type MaterialSpec = {
  family: Family;
  lit: boolean;
  diffCoef: Vec3;
  emissive: Vec3;
  specCoef: Vec3;
  specPower: number;
  envCoef: Vec3;
  envReflection: boolean;
  alphaMode: AlphaMode;
  alphaTest: boolean;
  /** 0 to 1. */
  alphaRef: number;
  alphaMultiplier: number;
  untexturedAlpha: number;
  alphaReplicate: boolean;
  cull: Cull;
  addressingU: Addressing;
  addressingV: Addressing;
  /** Divides the UVs, for floors. */
  uvScale: readonly [number, number];
  /** The position among a model's draw calls: layer * 18 + addLayer, 17 more when blended. */
  order: number;
};

/** The material types that are one texture, drawn raw outside a lot. */
const RAW = new Set(["floor", "wallpaper", "wallpaperbump", "wallmask"]);

export function familyOf(type: string): Family {
  const t = type.toLowerCase();
  if (t === "null") return "null";
  if (t === "simplemirrorreflection") return "mirror";
  return RAW.has(t) ? "raw" : "standard";
}

/** Case-insensitive property lookup. */
export function lookup(properties: Record<string, string>): (name: string) => string | undefined {
  const lower = new Map(Object.entries(properties).map(([k, v]) => [k.toLowerCase(), v]));
  return (name) => lower.get(name.toLowerCase());
}

const bool = (v: string | undefined, fallback: boolean) => {
  if (v === undefined) return fallback;
  const s = v.trim().toLowerCase();
  if (["true", "1", "yes", "on"].includes(s)) return true;
  if (["false", "0", "no", "off"].includes(s)) return false;
  return fallback;
};

const num = (v: string | undefined, fallback: number) => {
  const n = Number(v?.trim());
  return v === undefined || v.trim() === "" || Number.isNaN(n) ? fallback : n;
};

/** A float or a comma-separated list of floats, with a lone value for all three channels. */
export function vec3(v: string | undefined, fallback: Vec3): Vec3 {
  if (v === undefined) return fallback;
  const parts = v
    .replace(/[()]/g, "")
    .split(",")
    .map((p) => Number(p.trim()));
  if (parts.length === 0 || parts.some((p) => Number.isNaN(p))) return fallback;
  if (parts.length === 1) return [parts[0], parts[0], parts[0]];
  return [parts[0], parts[1], parts[2]];
}

const choice = <T extends string>(v: string | undefined, allowed: readonly T[], fallback: T): T => {
  const s = v?.trim().toLowerCase();
  return allowed.find((a) => a.toLowerCase() === s) ?? fallback;
};

export function blended(mode: AlphaMode) {
  return mode !== "none";
}

/** `stdMatLayer * 18 + stdMatAddLayer + (blended ? 17 : 0)`. */
export const drawOrder = (layer: number, addLayer: number, mode: AlphaMode) =>
  layer * 18 + addLayer + (blended(mode) ? 17 : 0);

export function parseMaterial(type: string, properties: Record<string, string>): MaterialSpec {
  const get = lookup(properties);
  const family = familyOf(type);
  const alphaMode = choice(get("stdMatAlphaBlendMode"), ["none", "blend", "additive", "addNoSrcAlphaScale"], "none");
  const cull = choice(get("stdMatCullMode"), ["cullClockwise", "none", "cullCounterClockwise"], "cullClockwise");
  const scaleU = num(get("floorMaterialScaleU"), 1);
  const scaleV = num(get("floorMaterialScaleV"), 1);
  const raw = family === "raw";
  const mirror = family === "mirror";
  return {
    family,
    // Additive blending doesn't mix with lighting (the game forces it off); raw materials ignore it.
    lit: !raw && bool(get("stdMatLightingEnabled"), true) && alphaMode !== "additive",
    diffCoef: raw ? [1, 1, 1] : mirror ? MIRROR.diffCoef : vec3(get("stdMatDiffCoef"), [1, 1, 1]),
    emissive: raw ? [0, 0, 0] : vec3(get("stdMatEmissiveCoef"), [0, 0, 0]),
    specCoef: mirror ? MIRROR.specCoef : vec3(get("stdMatSpecCoef"), [0, 0, 0]),
    specPower: mirror ? MIRROR.specPower : num(get("stdMatSpecPower"), 0),
    envCoef: vec3(get("stdMatEnvCubeCoef"), [0, 0, 0]),
    envReflection: choice(get("stdMatEnvCubeMode"), ["none", "reflection"], "none") === "reflection",
    alphaMode: raw ? "none" : alphaMode,
    alphaTest: bool(get("stdMatAlphaTestEnabled"), false),
    alphaRef: num(get("stdMatAlphaRefValue"), 127) / 255,
    alphaMultiplier: num(get("stdMatAlphaMultiplier"), 1),
    untexturedAlpha: num(get("stdMatUntexturedDiffAlpha"), 1),
    alphaReplicate: bool(get("stdMatBaseTextureAlphaReplicate"), false),
    cull: cull === "none" ? "none" : cull === "cullCounterClockwise" ? "back" : "front",
    addressingU: choice(get("stdMatBaseTextureAddressingU"), ["tile", "mirror", "clamp"], "tile"),
    addressingV: choice(get("stdMatBaseTextureAddressingV"), ["tile", "mirror", "clamp"], "tile"),
    uvScale: family === "raw" && type.toLowerCase() === "floor" ? [1 / (scaleU || 1), 1 / (scaleV || 1)] : [1, 1],
    order: drawOrder(num(get("stdMatLayer"), 0), num(get("stdMatAddLayer"), 0), raw ? "none" : alphaMode),
  };
}

/** How a helper group draws when its toggle shows it: a flat translucent orange, unlit and two-sided, over the
 *  rest of the object. */
export const helperSpec = (): MaterialSpec =>
  parseMaterial("StandardMaterial", {
    stdMatLightingEnabled: "false",
    stdMatAlphaBlendMode: "blend",
    stdMatUntexturedDiffAlpha: "0.3",
    stdMatDiffCoef: "1,0.5,0.15",
    stdMatCullMode: "none",
    stdMatLayer: "10",
  });
