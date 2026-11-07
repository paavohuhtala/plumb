import { describe, expect, it } from "vitest";
import { emptyBounds, fitCamera, gridExtent, gridLines, type Bounds } from "./fit";
import { THUMBNAIL_VIEW, viewDirection } from "./lighting";

const loveseat: Bounds = { min: [-0.46, -0.4, 0], max: [1.47, 0.4, 0.9] };

describe("fitCamera", () => {
  it("looks at the middle of the bounds from the view's direction", () => {
    const fit = fitCamera(loveseat, THUMBNAIL_VIEW, 1.5);
    expect(fit.target[0]).toBeCloseTo(0.505, 5);
    expect(fit.target[2]).toBeCloseTo(0.45, 5);
    const d = viewDirection(THUMBNAIL_VIEW.azimuth, THUMBNAIL_VIEW.elevation);
    fit.position.forEach((p, i) => expect(p).toBeCloseTo(fit.target[i] + d[i] * fit.distance, 5));
  });

  it("frames the bounding sphere by the narrower of the two angles", () => {
    const wide = fitCamera(loveseat, THUMBNAIL_VIEW, 2);
    const tall = fitCamera(loveseat, THUMBNAIL_VIEW, 0.5);
    const radius = Math.hypot(1.93, 0.8, 0.9) / 2;
    // Wide: the vertical angle decides, so the sphere fills 1/1.1 of the frame's height.
    expect(wide.distance * Math.sin((THUMBNAIL_VIEW.fov * Math.PI) / 360)).toBeCloseTo(radius * 1.1, 5);
    expect(tall.distance).toBeGreaterThan(wide.distance);
  });

  it("keeps the object between the near and far planes", () => {
    const fit = fitCamera(loveseat, THUMBNAIL_VIEW, 1);
    expect(fit.near).toBeGreaterThan(0);
    expect(fit.near).toBeLessThan(fit.distance);
    expect(fit.far).toBeGreaterThan(fit.distance * 2);
  });

  it("copes with a flat or empty object", () => {
    const flat = fitCamera({ min: [0, 0, 0], max: [0, 0, 0] }, THUMBNAIL_VIEW, 1);
    expect(Number.isFinite(flat.distance) && flat.distance > 0).toBe(true);
    expect(emptyBounds({ min: [Infinity, Infinity, Infinity], max: [-Infinity, -Infinity, -Infinity] })).toBe(true);
    expect(emptyBounds(loveseat)).toBe(false);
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
