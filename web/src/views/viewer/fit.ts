// Where the camera starts and the tile grid under the object. All in game axes (Z up, one unit a tile).
import { viewDirection, type Vec3 } from "./lighting";

export type Bounds = { min: Vec3; max: Vec3 };

/** Whether there is nothing to frame: no vertices, which Box3 reports as an infinite inverted box. */
export const emptyBounds = (b: Bounds) => [...b.min, ...b.max].some((v) => !Number.isFinite(v));

/** Margin around the object in the frame, as a multiple of its bounding sphere. */
const MARGIN = 1.1;

export type CameraFit = { position: Vec3; target: Vec3; near: number; far: number; distance: number };

/** A camera at `azimuth` and `elevation` degrees that frames the bounds' sphere in a view `fov` degrees tall and
 *  `aspect` wide over tall. */
export function fitCamera(
  bounds: Bounds,
  view: { azimuth: number; elevation: number; fov: number },
  aspect: number,
): CameraFit {
  const mid = (i: number) => (bounds.min[i] + bounds.max[i]) / 2;
  const target: Vec3 = [mid(0), mid(1), mid(2)];
  const radius = Math.max(
    Math.hypot(bounds.max[0] - bounds.min[0], bounds.max[1] - bounds.min[1], bounds.max[2] - bounds.min[2]) / 2,
    0.1,
  );
  const vertical = (view.fov * Math.PI) / 180;
  // The narrower of the two angles decides: a tall window fits by its width.
  const horizontal = 2 * Math.atan(Math.tan(vertical / 2) * Math.max(aspect, 0.01));
  const distance = (radius * MARGIN) / Math.sin(Math.min(vertical, horizontal) / 2);
  const d = viewDirection(view.azimuth, view.elevation);
  return {
    target,
    distance,
    position: [target[0] + d[0] * distance, target[1] + d[1] * distance, target[2] + d[2] * distance],
    near: radius * 0.02,
    far: (distance + radius) * 20,
  };
}

/** The tiles that cover `lo` to `hi`, with a tile of margin and at least three, grown evenly. */
function around(lo: number, hi: number): [number, number] {
  let a = Math.floor(lo + 0.5) - 1;
  let b = Math.ceil(hi - 0.5) + 1;
  while (b - a + 1 < 3) {
    a -= 1;
    if (b - a + 1 < 3) b += 1;
  }
  return [a, b];
}

/** The grid's extent in tiles: whole tiles around the bounds, at least 3 by 3, with a tile of margin. The lead
 *  tile's centre is the origin, so tiles span half-integers. */
export function gridExtent(bounds: Bounds): { x0: number; x1: number; y0: number; y1: number } {
  const [x0, x1] = around(bounds.min[0], bounds.max[0]);
  const [y0, y1] = around(bounds.min[1], bounds.max[1]);
  // Tile indices; the edges run from the first tile's lower edge to the last one's upper edge.
  return { x0, x1, y0, y1 };
}

/** Line segments (pairs of x, y, z) along every tile edge of the grid, at floor level. */
export function gridLines(bounds: Bounds): Float32Array {
  const { x0, x1, y0, y1 } = gridExtent(bounds);
  const lines: number[] = [];
  for (let x = x0; x <= x1 + 1; x++) lines.push(x - 0.5, y0 - 0.5, 0, x - 0.5, y1 + 0.5, 0);
  for (let y = y0; y <= y1 + 1; y++) lines.push(x0 - 0.5, y - 0.5, 0, x1 + 0.5, y - 0.5, 0);
  return new Float32Array(lines);
}
