import { describe, expect, it } from "vitest";
import {
  DAYLIGHT_RIG,
  THUMBNAIL_VIEW,
  gameToScene,
  sceneToGame,
  shade,
  shaderLights,
  thumbnailRig,
  unlit,
  vertexDiffuse,
  vertexSpecular,
  type ShaderLights,
  type Vec3,
} from "./lighting";

const near = (v: readonly number[]) => v.map((x) => Math.round(x * 1e5) / 1e5 + 0);

describe("the shader's light constants", () => {
  it("add only what exceeds the ambient, as logged from the game", () => {
    const { ambient, colours } = shaderLights(DAYLIGHT_RIG);
    expect(near(ambient)).toEqual(near([0.5, 0.5, 0.5]));
    // sun: 2 * ((0.97, 0.94, 0.83) - 0.5)
    expect(near(colours[0])).toEqual(near([0.94, 0.88, 0.66]));
  });

  it("are colour times intensity where the ambient is none, as in the thumbnail rig", () => {
    const { ambient, colours } = shaderLights(thumbnailRig());
    expect(near(ambient)).toEqual(near([0, 0, 0]));
    expect(near(colours[0])).toEqual(near([1.6, 1.6, 1.408]));
    expect(colours).toHaveLength(5);
  });
});

describe("the thumbnail rig", () => {
  const rig = thumbnailRig();
  const light = (name: string) => rig.lights.find((l) => l.name === name)!;

  it("has five lights in world space with nearly unit directions", () => {
    expect(rig.lights.map((l) => l.name)).toEqual(["key", "rightfill", "bottomfill", "rightrim", "eyefill"]);
    for (const l of rig.lights) expect(Math.hypot(...l.direction)).toBeCloseTo(1, 1);
    expect(light("key").direction).toEqual([0.62, 0.69, 0.37]);
    expect(light("bottomfill").direction).toEqual([0, 0, -1]);
  });
  it("lights from the front and above with the key, from below with the bottom fill, from behind with the rim", () => {
    // The camera is on the +Y front side; behind is -Y.
    expect(light("key").direction[1]).toBeGreaterThan(0);
    expect(light("key").direction[2]).toBeGreaterThan(0);
    expect(light("rightrim").direction[1]).toBeLessThan(0);
  });
  it("lets the eyefill be switched off", () => {
    expect(thumbnailRig({ eyefill: false }).lights.map((l) => l.name)).not.toContain("eyefill");
  });
  it("puts the camera on the front side, 30 degrees up and 20 toward -X", () => {
    const [x, y, z] = THUMBNAIL_VIEW.direction;
    expect(Math.hypot(x, y, z)).toBeCloseTo(1, 3);
    expect((Math.asin(z) * 180) / Math.PI).toBeCloseTo(30, 0);
    expect((Math.atan2(-x, y) * 180) / Math.PI).toBeCloseTo(20, 0);
  });
});

describe("the vertex terms", () => {
  const lights: ShaderLights = { ambient: [0.5, 0.5, 0.5], directions: [[0, 0, 1]], colours: [[1, 0.5, 0]] };
  const m = { diffCoef: [0.8, 0.8, 0.8] as Vec3, emissive: [0.1, 0, 0] as Vec3 };

  it("light a surface facing the light by its colour over the ambient, times the coefficient", () => {
    // ((1, 0.5, 0) + 0.5) * 0.8 + (0.1, 0, 0)
    expect(near(vertexDiffuse([0, 0, 1], lights, m))).toEqual(near([1.3, 0.8, 0.4]));
  });
  it("leave only the ambient on a surface facing away, and never subtract", () => {
    expect(near(vertexDiffuse([0, 0, -1], lights, m))).toEqual(near([0.5, 0.4, 0.4]));
  });
  it("don't clamp: a light beyond the ambient is brighter than the texture", () => {
    const sun = shaderLights(DAYLIGHT_RIG);
    const lit = vertexDiffuse(
      sun.directions[0],
      { ...sun, directions: [sun.directions[0]], colours: [sun.colours[0]] },
      {
        diffCoef: [1, 1, 1],
        emissive: [0, 0, 0],
      },
    );
    expect(lit[0]).toBeGreaterThan(1);
  });
  it("give no specular without a power, and the light colour times the coefficient at the mirror angle", () => {
    const spec = { specCoef: [0.5, 0.5, 0.5] as Vec3, specPower: 0 };
    expect(near(vertexSpecular([0, 0, 1], [0, 0, 1], lights, spec))).toEqual(near([0, 0, 0]));
    expect(near(vertexSpecular([0, 0, 1], [0, 0, 1], lights, { ...spec, specPower: 20 }))).toEqual(
      near([0.5, 0.25, 0]),
    );
  });
  it("fall off with the power's 0.4 scaling away from the mirror angle", () => {
    // An eye 30 degrees off the normal reflects to 30 degrees off the light: cos 30 to the power 20 * 0.4 = 8.
    const eye: Vec3 = [Math.sin(Math.PI / 6), 0, Math.cos(Math.PI / 6)];
    const s = vertexSpecular(
      [0, 0, 1],
      eye,
      { ...lights, colours: [[1, 1, 1]] },
      { specCoef: [1, 1, 1], specPower: 20 },
    );
    expect(s[0]).toBeCloseTo(Math.cos(Math.PI / 6) ** 8, 5);
  });
});

describe("the pixel terms", () => {
  it("light the texture, then add specular and environment", () => {
    expect(near(shade([0.5, 1, 0], [2, 1, 1], [0.1, 0.1, 0.1], [0, 0, 0.25]))).toEqual(near([1.1, 1.1, 0.35]));
  });
  it("draw unlit materials as the texture times diffuse plus emissive coefficients", () => {
    expect(near(unlit([1, 0.5, 0.25], { diffCoef: [0.8, 0.8, 0.8], emissive: [0.2, 0.2, 0.2] }))).toEqual(
      near([1, 0.5, 0.25]),
    );
  });
});

describe("axes", () => {
  it("turn game space into the scene's with one -90 degree rotation about X", () => {
    expect(gameToScene([1, 2, 3])).toEqual([1, 3, -2]);
    expect(sceneToGame(gameToScene([4, -5, 6]))).toEqual([4, -5, 6]);
  });
});
