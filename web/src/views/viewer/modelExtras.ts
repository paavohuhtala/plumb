// What the daemon's glb says about each material, in the glTF material's `extras`: the TXMT (type and properties),
// the GMDC group's name, draw order and flags, and where its textures are. Read tolerantly: a missing field is the
// shader text's default, and an unknown material type draws as StandardMaterial.

/** A texture the daemon serves: one URL, or six for a cube map in +X, -X, +Y, -Y, +Z, -Z order. */
export type TextureRef = { url: string } | { faces: string[] };

export type ModelMaterial = {
  subset: string;
  /** The TXMT's material type, such as `StandardMaterial`. */
  type: string;
  /** The TXMT's key, when the daemon names it. */
  key?: string;
  properties: Record<string, string>;
  /** The group's own draw order, within the material's. */
  order: number;
  /** A drop-shadow group: drawn only when the viewer's shadows are on. */
  shadow: boolean;
  /** Not drawn at all. */
  hidden: boolean;
  /** By the TXMT property that names it, such as `stdMatBaseTextureName`. */
  textures: Record<string, TextureRef>;
};

const arr = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);

const isObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** A string, or what a number or boolean reads as; nothing else is text. */
const text = (v: unknown) =>
  typeof v === "string" || typeof v === "number" || typeof v === "boolean" ? String(v) : "";

function properties(v: unknown): Record<string, string> {
  const out: Record<string, string> = {};
  if (Array.isArray(v)) {
    for (const p of v) if (isObject(p) && typeof p.name === "string") out[p.name] = text(p.value);
  } else if (isObject(v)) {
    for (const [k, value] of Object.entries(v)) out[k] = text(value);
  }
  return out;
}

function textureRef(v: unknown): TextureRef | undefined {
  if (typeof v === "string") return { url: v };
  if (!isObject(v)) return undefined;
  if (typeof v.url === "string") return { url: v.url };
  if (Array.isArray(v.faces) && v.faces.length === 6 && v.faces.every((f) => typeof f === "string"))
    return { faces: v.faces };
  return undefined;
}

/** A material's extras as the viewer reads them. */
export function readModelMaterial(extras: unknown): ModelMaterial {
  const root = isObject(extras) ? extras : {};
  const plumb = isObject(root.plumb) ? root.plumb : root;
  const txmt = isObject(root["plumb.txmt"]) ? root["plumb.txmt"] : isObject(plumb.txmt) ? plumb.txmt : {};
  const textures: Record<string, TextureRef> = {};
  if (isObject(plumb.textures))
    for (const [name, ref] of Object.entries(plumb.textures)) {
      const r = textureRef(ref);
      if (r) textures[name] = r;
    }
  return {
    subset: text(root.subset ?? plumb.subset),
    type: typeof txmt.type === "string" ? txmt.type : "StandardMaterial",
    key: typeof txmt.key === "string" ? txmt.key : undefined,
    properties: properties(txmt.properties),
    order: Number(root.order ?? plumb.order ?? 0) || 0,
    shadow: (root.shadow ?? plumb.shadow) === true,
    hidden: (root.hidden ?? plumb.hidden) === true,
    textures,
  };
}

/** The texture slots a material has and the property that names each. */
export const TEXTURE_PROPERTIES = {
  base: "stdMatBaseTextureName",
  normalMap: "stdMatNormalMapTextureName",
  specMask: "stdMatSpecMaskTextureName",
  cutout: "stdMatCutoutTextureName",
  env: "stdMatEnvCubeTextureName",
} as const;

export type TextureSlot = keyof typeof TEXTURE_PROPERTIES;

/** The ref for a slot, by property name in any case. */
export function textureFor(m: ModelMaterial, slot: TextureSlot): TextureRef | undefined {
  const want = TEXTURE_PROPERTIES[slot].toLowerCase();
  const found = Object.entries(m.textures).find(([k]) => k.toLowerCase() === want);
  return found?.[1];
}

/** The URLs a glTF material names in its standard slots, for a daemon that doesn't repeat them in `extras`: the base
 *  colour texture as the base and the normal texture as the normal map. */
export function standardTextures(json: Record<string, unknown>, materialIndex: number): Record<string, TextureRef> {
  const material = arr(json.materials)[materialIndex];
  if (!isObject(material)) return {};
  const uriOf = (slot: unknown): string | undefined => {
    if (!isObject(slot) || typeof slot.index !== "number") return undefined;
    const texture = arr(json.textures)[slot.index];
    const image =
      isObject(texture) && typeof texture.source === "number" ? arr(json.images)[texture.source] : undefined;
    return isObject(image) && typeof image.uri === "string" ? image.uri : undefined;
  };
  const pbr = isObject(material.pbrMetallicRoughness) ? material.pbrMetallicRoughness : {};
  const out: Record<string, TextureRef> = {};
  const base = uriOf(pbr.baseColorTexture);
  const normal = uriOf(material.normalTexture);
  if (base) out[TEXTURE_PROPERTIES.base] = { url: base };
  if (normal) out[TEXTURE_PROPERTIES.normalMap] = { url: normal };
  return out;
}
