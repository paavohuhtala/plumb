// A synthetic model in the shape the daemon's /api/model answers with, for the viewer's tests: binary glTF in game
// space (Z up, one unit a tile) with the game's material state in each material's extras. It is a loveseat-sized box
// with a textured body, a blended screen, a drop-shadow slab, a Null group and a mirror's bounding box.

type Group = {
  positions: number[];
  normals: number[];
  uvs: number[];
  indices: number[];
};

/** An axis-aligned box with per-face normals and Direct3D-style UVs. */
function box(min: [number, number, number], max: [number, number, number]): Group {
  const g: Group = { positions: [], normals: [], uvs: [], indices: [] };
  const [x0, y0, z0] = min;
  const [x1, y1, z1] = max;
  // Each face: its normal and four corners, counter-clockwise seen from outside.
  const faces: [[number, number, number], [number, number, number][]][] = [
    [
      [1, 0, 0],
      [
        [x1, y0, z0],
        [x1, y1, z0],
        [x1, y1, z1],
        [x1, y0, z1],
      ],
    ],
    [
      [-1, 0, 0],
      [
        [x0, y1, z0],
        [x0, y0, z0],
        [x0, y0, z1],
        [x0, y1, z1],
      ],
    ],
    [
      [0, 1, 0],
      [
        [x1, y1, z0],
        [x0, y1, z0],
        [x0, y1, z1],
        [x1, y1, z1],
      ],
    ],
    [
      [0, -1, 0],
      [
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y0, z1],
        [x0, y0, z1],
      ],
    ],
    [
      [0, 0, 1],
      [
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y1, z1],
        [x0, y1, z1],
      ],
    ],
    [
      [0, 0, -1],
      [
        [x0, y1, z0],
        [x1, y1, z0],
        [x1, y0, z0],
        [x0, y0, z0],
      ],
    ],
  ];
  const uv = [
    [0, 1],
    [1, 1],
    [1, 0],
    [0, 0],
  ];
  for (const [n, corners] of faces) {
    const base = g.positions.length / 3;
    corners.forEach((c, i) => {
      g.positions.push(...c);
      g.normals.push(...n);
      g.uvs.push(...uv[i]);
    });
    g.indices.push(base, base + 1, base + 2, base, base + 2, base + 3);
  }
  return g;
}

/** What a group's material says, as the daemon writes it. */
type Material = {
  subset: string;
  type: string;
  properties: Record<string, string>;
  shadow?: boolean;
  hidden?: boolean;
  /** A group the viewer hides by default: a Null material, or a mirror's bounding box with no material. */
  helper?: "null" | "bounds";
  order?: number;
  textures?: Record<string, { url: string }>;
};

/** The texture URL the fixture's materials name; the mock serves it as a PNG. */
export const TEXTURE_URL = "/api/image?key=plumb%3ATXTR%2F1C0532FA%2FFF000002%2F00000002&mip=0";

const floats = (a: number[]) => Buffer.from(new Float32Array(a).buffer);

const bounds = (a: number[]) => {
  const min = [Infinity, Infinity, Infinity];
  const max = [-Infinity, -Infinity, -Infinity];
  for (let i = 0; i < a.length; i += 3)
    for (let k = 0; k < 3; k++) {
      min[k] = Math.min(min[k], a[i + k]);
      max[k] = Math.max(max[k], a[i + k]);
    }
  return { min, max };
};

const chunk = (type: string, data: Buffer) => {
  const h = Buffer.alloc(8);
  h.writeUInt32LE(data.length, 0);
  h.write(type, 4, "ascii");
  return Buffer.concat([h, data]);
};

/** The model for `colour` (a swatch family, or none for the default). */
export function testGlb(colour?: string): Buffer {
  const dark = colour === "{B2}";
  const groups: [Group, Material][] = [
    [
      box([-0.4, -0.4, 0], [1.4, 0.4, 0.9]),
      {
        subset: "body",
        type: "StandardMaterial",
        properties: {
          stdMatDiffCoef: dark ? "0.2" : "0.8",
          stdMatSpecCoef: "0.5",
          stdMatSpecPower: "20",
          stdMatBaseTextureEnabled: "true",
        },
        textures: { stdMatBaseTextureName: { url: TEXTURE_URL } },
      },
    ],
    [
      box([0, -0.41, 0.4], [1, -0.4, 0.8]),
      {
        subset: "screen",
        type: "StandardMaterial",
        properties: { stdMatAlphaBlendMode: "blend", stdMatAlphaMultiplier: "0.8", stdMatDiffCoef: "1,0.5,0" },
        order: 17,
      },
    ],
    [
      box([-1.5, -1.5, 0.001], [2.5, 1.5, 0.002]),
      {
        subset: "groundshadow",
        type: "StandardMaterial",
        properties: { stdMatAlphaBlendMode: "blend", stdMatDiffCoef: "0", stdMatUntexturedDiffAlpha: "0.4" },
        shadow: true,
        order: 17,
      },
    ],
    [box([5, 5, 5], [6, 6, 6]), { subset: "nothing", type: "Null", properties: {}, hidden: true, helper: "null" }],
    // The wall shadow of the object's north side, which the game shows only where a wall runs along it (the model
    // gives it a node of its own, above the rest).
    [
      box([-0.5, 0.45, 0], [1.5, 0.46, 1]),
      {
        subset: "northwallshadow",
        type: "StandardMaterial",
        properties: { stdMatAlphaBlendMode: "blend" },
        shadow: true,
      },
    ],
    // A mirror's bounding box, around the whole object: an opaque white cube if it were drawn as a surface.
    [box([-0.6, -0.5, -0.1], [1.6, 0.5, 1.1]), { subset: "subset0", type: "", properties: {}, helper: "bounds" }],
  ];

  const bin: Buffer[] = [];
  let length = 0;
  const bufferViews: object[] = [];
  const accessors: object[] = [];
  const add = (data: Buffer, target: number, accessor: object) => {
    const pad = (4 - (data.length % 4)) % 4;
    bufferViews.push({ buffer: 0, byteOffset: length, byteLength: data.length, target });
    accessors.push({ bufferView: bufferViews.length - 1, ...accessor });
    bin.push(data, Buffer.alloc(pad));
    length += data.length + pad;
    return accessors.length - 1;
  };

  const primitives = groups.map(([g], i) => {
    const position = add(floats(g.positions), 34962, {
      componentType: 5126,
      count: g.positions.length / 3,
      type: "VEC3",
      ...bounds(g.positions),
    });
    const normal = add(floats(g.normals), 34962, { componentType: 5126, count: g.normals.length / 3, type: "VEC3" });
    const uv = add(floats(g.uvs), 34962, { componentType: 5126, count: g.uvs.length / 2, type: "VEC2" });
    const indices = add(Buffer.from(new Uint16Array(g.indices).buffer), 34963, {
      componentType: 5123,
      count: g.indices.length,
      type: "SCALAR",
    });
    return {
      attributes: { POSITION: position, NORMAL: normal, TEXCOORD_0: uv },
      indices,
      material: i,
    };
  });
  // The material is read from the TXMT in extras; the standard slots stay empty. Primitive `i` is group `i`.
  const metas = groups.map(([, m]) => m);
  const primitivesOf = (shadow: boolean) =>
    primitives.filter((_, i) => (metas[i].subset === "northwallshadow") === shadow);

  const json = {
    asset: { version: "2.0", generator: "plumb test fixture" },
    scene: 0,
    scenes: [{ nodes: [0] }],
    // As in the game's models, a hidden group's node (the directional wall shadow) can have the object's other
    // nodes under it: hiding it must not hide them.
    nodes: [
      { name: "shadow_holder", mesh: 0, children: [1] },
      { name: "loveseat_cres", mesh: 1 },
    ],
    meshes: [
      {
        name: "shadow",
        primitives: primitivesOf(true),
      },
      {
        name: "loveseat",
        primitives: primitivesOf(false),
      },
    ],
    materials: metas.map((m, group) => ({
      name: m.subset,
      pbrMetallicRoughness: { baseColorFactor: [1, 1, 1, 1] },
      extras: {
        plumb: {
          subset: m.subset,
          group,
          order: m.order ?? 0,
          shadow: m.shadow ?? false,
          hidden: m.hidden ?? false,
          helper: m.helper ?? null,
          materialName: m.helper === "bounds" ? "mirrorboundingboxmaterial" : `${m.subset}_txmt`,
          // A group whose material the install lacks has none.
          txmt:
            m.helper === "bounds"
              ? null
              : {
                  key: `plumb:TXMT/1C0532FA/FF000001/0000000${group}`,
                  name: `${m.subset}_txmt`,
                  type: m.type,
                  properties: m.properties,
                },
          textures: m.textures ?? {},
        },
      },
    })),
    accessors,
    bufferViews,
    buffers: [{ byteLength: length }],
  };

  const jsonBytes = Buffer.from(JSON.stringify(json));
  const jsonPad = Buffer.alloc((4 - (jsonBytes.length % 4)) % 4, 0x20);
  const jsonChunk = Buffer.concat([jsonBytes, jsonPad]);
  const binChunk = Buffer.concat(bin);
  const header = Buffer.alloc(12);
  header.write("glTF", 0, "ascii");
  header.writeUInt32LE(2, 4);
  header.writeUInt32LE(12 + 8 + jsonChunk.length + 8 + binChunk.length, 8);
  return Buffer.concat([header, chunk("JSON", jsonChunk), chunk("BIN\0", binChunk)]);
}
