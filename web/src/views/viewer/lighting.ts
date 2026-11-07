// The game's lighting for a model, as plain maths the shader mirrors line for line (gameMaterial.ts): the light rigs,
// the shader's light constants, and the StandardMaterial vertex terms. Rig directions are in game axes (right-handed,
// Z up) and point toward the light. See docs/research/r5-previews.md, Lighting and StandardMaterial.

export type Vec3 = readonly [number, number, number];

export type RigLight = { name: string; direction: Vec3; colour: Vec3; intensity: number };

export type Rig = {
  id: "thumbnail" | "daylight";
  /** The ambient light as colour times intensity. */
  ambient: Vec3;
  lights: readonly RigLight[];
};

/** The object thumbnail camera, as the game builds it (r5-previews.md, Thumbnails): on the +Y front side of the
 *  object, 30 degrees above the horizon and turned 20 degrees toward -X, with a square 19.75 degree projection. The
 *  fov is fitted to silhouettes, not read from the exe; the rest is from RE. The viewer's default view is this. */
export const THUMBNAIL_VIEW = {
  /** The unit vector from the object toward the camera, in game axes. */
  direction: [-0.296, 0.814, 0.5] as Vec3,
  /** Vertical field of view in degrees. */
  fov: 19.75,
} as const;

/** The thumbnail rig, from the game's LightRig. The lights are in world space (the object's own space) and do not
 *  follow the camera. Directions point toward the light, in game axes; colours and intensities are the rig's LGHT
 *  resources. */
const THUMBNAIL_LIGHTS: readonly RigLight[] = [
  { name: "key", direction: [0.62, 0.69, 0.37], colour: [1, 1, 0.88], intensity: 1.6 },
  { name: "rightfill", direction: [-0.98, 0, 0.19], colour: [1, 0.95, 0.85], intensity: 0.7 },
  { name: "bottomfill", direction: [0, 0, -1], colour: [0.9, 0.9, 1], intensity: 0.8 },
  { name: "rightrim", direction: [-0.24, -0.97, 0], colour: [0.88, 0.9, 1], intensity: 0.5 },
  { name: "eyefill", direction: [-0.23, 0.92, -0.31], colour: [0.88, 0.9, 1], intensity: 0.3 },
];

/** Open in the game: whether objects receive the eyefill (its light group is `Sims`, the others' `Practical`), and
 *  whether a rig without ambient is plain colour times intensity (it is taken to be). Switch the first here. */
export const THUMBNAIL_RIG_OPTIONS = { eyefill: true };

export const normalize = (v: Vec3): Vec3 => {
  const n = Math.hypot(v[0], v[1], v[2]) || 1;
  return [v[0] / n, v[1] / n, v[2] / n];
};

export const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

/** The thumbnail rig: up to five directional lights, no ambient. */
export function thumbnailRig(options: { eyefill: boolean } = THUMBNAIL_RIG_OPTIONS): Rig {
  return {
    id: "thumbnail",
    ambient: [0, 0, 0],
    lights: THUMBNAIL_LIGHTS.filter((l) => options.eyefill || l.name !== "eyefill"),
  };
}

/** The lot's daylight (`Lighting.txt`, final daytime state): game axes, from the file. */
export const DAYLIGHT_RIG: Rig = {
  id: "daylight",
  ambient: [0.5, 0.5, 0.5],
  lights: [
    { name: "sun", direction: normalize([1.5, 1.2, 2]), colour: [0.97, 0.94, 0.83], intensity: 2 },
    { name: "sky", direction: normalize([-1.5, -1.2, 2]), colour: [0.8, 0.8, 0.73], intensity: 0.5 },
    { name: "fill", direction: normalize([1, 1, -1]), colour: [1, 0.8, 0.9], intensity: 0.5 },
  ],
};

/** What the vertex shader is given for a rig (CONFIRMED in game): the ambient, and for each directional light
 *  `intensity * (colour - ambient)`, so a light adds only what exceeds the ambient. Not clamped. */
export type ShaderLights = { ambient: Vec3; directions: Vec3[]; colours: Vec3[] };

export function shaderLights(rig: Rig): ShaderLights {
  // The ambient colour is the white ambient light's own colour; a rig stores it as colour times intensity.
  const a = rig.ambient;
  return {
    ambient: a,
    directions: rig.lights.map((l) => normalize(l.direction)),
    colours: rig.lights.map((l) => [
      l.intensity * (l.colour[0] - a[0]),
      l.intensity * (l.colour[1] - a[1]),
      l.intensity * (l.colour[2] - a[2]),
    ]),
  };
}

/** The StandardMaterial terms that don't depend on the texture. */
export type Lit = { diffCoef: Vec3; emissive: Vec3; specCoef: Vec3; specPower: number };

const times = (a: Vec3, b: Vec3): Vec3 => [a[0] * b[0], a[1] * b[1], a[2] * b[2]];

/** `diffuse = (sum max(N.L_i, 0) * lightColor_i + ambient) * diffCoef + emissive`, unclamped. `normal` is a unit
 *  vector in the rig's axes. */
export function vertexDiffuse(normal: Vec3, lights: ShaderLights, m: Pick<Lit, "diffCoef" | "emissive">): Vec3 {
  let sum: Vec3 = lights.ambient;
  lights.directions.forEach((d, i) => {
    const n = Math.max(dot(normal, d), 0);
    const c = lights.colours[i];
    sum = [sum[0] + n * c[0], sum[1] + n * c[1], sum[2] + n * c[2]];
  });
  const lit = times(sum, m.diffCoef);
  return [lit[0] + m.emissive[0], lit[1] + m.emissive[1], lit[2] + m.emissive[2]];
}

/** `spec = sum pow(max(R.L_i, 0), specPower * 0.4) * lightColor_i * specCoef`, where R is the view vector
 *  reflected about the normal. The light colour's `.w`, which scales the specular, is taken as 1 (INFERRED). */
export function vertexSpecular(
  normal: Vec3,
  toEye: Vec3,
  lights: ShaderLights,
  m: Pick<Lit, "specCoef" | "specPower">,
): Vec3 {
  if (m.specPower === 0) return [0, 0, 0];
  const k = 2 * dot(normal, toEye);
  const r: Vec3 = [k * normal[0] - toEye[0], k * normal[1] - toEye[1], k * normal[2] - toEye[2]];
  let s: Vec3 = [0, 0, 0];
  lights.directions.forEach((d, i) => {
    const p = Math.max(dot(r, d), 0) ** (m.specPower * 0.4);
    const c = lights.colours[i];
    s = [s[0] + p * c[0], s[1] + p * c[1], s[2] + p * c[2]];
  });
  return times(s, m.specCoef);
}

/** The lit colour of a pixel: `base * diffuse + spec + env * envCoef`. */
export function shade(base: Vec3, diffuse: Vec3, spec: Vec3, env: Vec3 = [0, 0, 0]): Vec3 {
  return [
    base[0] * diffuse[0] + spec[0] + env[0],
    base[1] * diffuse[1] + spec[1] + env[1],
    base[2] * diffuse[2] + spec[2] + env[2],
  ];
}

/** The unlit colour: `tex * (diffCoef + emissiveCoef)`, for materials with lighting off or no normals. */
export const unlit = (base: Vec3, m: Pick<Lit, "diffCoef" | "emissive">): Vec3 => [
  base[0] * (m.diffCoef[0] + m.emissive[0]),
  base[1] * (m.diffCoef[1] + m.emissive[1]),
  base[2] * (m.diffCoef[2] + m.emissive[2]),
];

/** Game axes to the viewer's scene axes (the root's -90 degree turn about X): (x, y, z) to (x, z, -y). */
export const gameToScene = (v: Vec3): Vec3 => [v[0], v[2], -v[1]];

/** And back. */
export const sceneToGame = (v: Vec3): Vec3 => [v[0], -v[2], v[1]];
