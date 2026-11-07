import { describe, expect, it } from "vitest";
import {
  emptyBounds,
  fitCamera,
  gridExtent,
  gridLines,
  modelCamera,
  rotate,
  type Bounds,
  type ModelCamera,
} from "./fit";
import { THUMBNAIL_VIEW } from "./lighting";

const loveseat: Bounds = { min: [-0.46, -0.4, 0], max: [1.47, 0.4, 0.9] };

describe("fitCamera", () => {
  it("looks at the middle of the bounds from the thumbnail camera's direction", () => {
    const fit = fitCamera(loveseat, 1);
    expect(fit.target[0]).toBeCloseTo(0.505, 5);
    expect(fit.target[2]).toBeCloseTo(0.45, 5);
    const d = THUMBNAIL_VIEW.direction;
    fit.position.forEach((p, i) => expect(p).toBeCloseTo(fit.target[i] + d[i] * fit.distance, 5));
  });

  it("is the game's distance: half the depth plus what fits the larger of width and height", () => {
    // Width 1.93 over height 0.9: the width decides. d = 1.93 / (2 tan(19.75 / 2 degrees)), D = 0.8 / 2 + d.
    const d = 1.93 / (2 * Math.tan((19.75 * Math.PI) / 360));
    expect(fitCamera(loveseat, 1).distance).toBeCloseTo(0.4 + d, 6);
    // A tall object is fitted by its height.
    const tall: Bounds = { min: [0, 0, 0], max: [0.5, 1, 3] };
    expect(fitCamera(tall, 1).distance).toBeCloseTo(0.5 + 3 / (2 * Math.tan((19.75 * Math.PI) / 360)), 6);
  });

  it("raises a box below the floor to it, and backs off for a narrow viewport", () => {
    const sunk: Bounds = { min: [-0.5, -0.5, -1], max: [0.5, 0.5, 1] };
    expect(fitCamera(sunk, 1).target[2]).toBeCloseTo(0.5, 6);
    expect(fitCamera(loveseat, 0.5).distance).toBeGreaterThan(fitCamera(loveseat, 1).distance);
    expect(fitCamera(loveseat, 3).distance).toBeCloseTo(fitCamera(loveseat, 1).distance, 6);
  });

  it("keeps the object between the near and far planes", () => {
    const fit = fitCamera(loveseat, 1);
    expect(fit.near).toBeGreaterThan(0);
    expect(fit.near).toBeLessThan(fit.distance);
    expect(fit.far).toBeGreaterThan(fit.distance * 2);
  });

  it("copes with a flat or empty object", () => {
    const flat = fitCamera({ min: [0, 0, 0], max: [0, 0, 0] }, 1);
    expect(Number.isFinite(flat.distance) && flat.distance > 0).toBe(true);
    expect(emptyBounds({ min: [Infinity, Infinity, Infinity], max: [-Infinity, -Infinity, -Infinity] })).toBe(true);
    expect(emptyBounds(loveseat)).toBe(false);
  });
});

const near = (v: readonly number[]) => v.map((x) => Math.round(x * 1e6) / 1e6 + 0);

describe("rotate", () => {
  it("keeps a vector under the identity", () => expect(rotate([0, 0, 0, 1], [1, 2, 3])).toEqual([1, 2, 3]));
  it("turns +Y a quarter about +Z to -X", () => {
    const s = Math.SQRT1_2;
    expect(near(rotate([0, 0, s, s], [0, 1, 0]))).toEqual(near([-1, 0, 0]));
  });
});

describe("modelCamera", () => {
  // The Tragic Stock-n-Stack Cube's thumbnail camera, as the daemon reads it from its CRES.
  const camera: ModelCamera = {
    translation: [-1.9507, 2.9473, 1.8647],
    rotation: [-0.0546, 0.179, -0.9395, 0.2858],
    fov: 0.6962,
  };
  const cube: Bounds = { min: [-0.55, -0.56, 0], max: [0.55, 0.56, 1] };

  it("sits where the model puts it and looks along its rotation of +Y, at the box's centre", () => {
    const fit = modelCamera(camera, cube);
    expect(fit.position).toEqual(camera.translation);
    const d = rotate(camera.rotation, [0, 1, 0]);
    fit.target.forEach((t, i) => expect(t).toBeCloseTo(camera.translation[i] + d[i] * fit.distance, 6));
    // The game's camera for this cube looks at the middle of its box, 3.8 away.
    expect(fit.distance).toBeCloseTo(3.79, 1);
    const toCentre = [0, 0, 0.5].map((c, i) => c - camera.translation[i]);
    const len = Math.hypot(...toCentre);
    toCentre.forEach((c, i) => expect(c / len).toBeCloseTo(d[i], 1));
  });

  it("takes the camera's field of view in degrees, else the default", () => {
    expect(modelCamera(camera, cube).fov).toBeCloseTo(39.89, 1);
    expect(modelCamera({ ...camera, fov: undefined }, cube).fov).toBe(THUMBNAIL_VIEW.fov);
  });

  it("keeps a camera that has the box behind it at a distance to look from", () => {
    const behind = modelCamera({ translation: [0, 5, 0], rotation: [0, 0, 0, 1] }, { min: [0, 6, 0], max: [1, 7, 1] });
    expect(behind.distance).toBeGreaterThan(0);
    expect(behind.near).toBeLessThan(behind.far);
  });
});

describe("the tile grid", () => {
  it("spans the whole tiles an object covers, with a tile around it", () => {
    // The loveseat covers tiles 0 and 1 along X (the lead tile is centred on the origin).
    expect(gridExtent(loveseat)).toEqual({ x0: -1, x1: 2, y0: -1, y1: 1 });
  });

  it("is at least three tiles on a side", () => {
    expect(gridExtent({ min: [-0.1, -0.1, 0], max: [0.1, 0.1, 0.5] })).toEqual({ x0: -1, x1: 1, y0: -1, y1: 1 });
  });

  it("draws every tile edge at floor level, on half-integers", () => {
    const lines = gridLines({ min: [-0.4, -0.4, 0], max: [0.4, 0.4, 1] });
    // Three tiles each way: four lines per direction, two points of three numbers each.
    expect(lines).toHaveLength(8 * 6);
    expect(lines.filter((_, i) => i % 3 === 2).every((z) => z === 0)).toBe(true);
    expect(lines.filter((_, i) => i % 3 !== 2).every((v) => Math.abs(v * 2 - Math.round(v * 2)) === 0)).toBe(true);
    expect(Math.max(...lines)).toBe(1.5);
    expect(Math.min(...lines)).toBe(-1.5);
  });
});
