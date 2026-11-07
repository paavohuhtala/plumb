// Where the camera starts and the tile grid under the object. All in game axes (Z up, one unit a tile).
import { THUMBNAIL_VIEW, type Vec3 } from "./lighting";

export type Bounds = { min: Vec3; max: Vec3 };

/** Whether there is nothing to frame: no vertices, which Box3 reports as an infinite inverted box. */
export const emptyBounds = (b: Bounds) => [...b.min, ...b.max].some((v) => !Number.isFinite(v));

export type CameraFit = { position: Vec3; target: Vec3; near: number; far: number; distance: number };

/** The game's object thumbnail camera for `bounds` (all the model's geometry, shadow groups included): the box's
 *  bottom raised to the floor, its centre the target, then
 *  `d = max(max(sx, sz) / (2 tan(fov/2)), 0.01)` and a distance `D = sy/2 + d` along the view direction.
 *  Sizes are in game axes: x across, y deep, z high. `aspect` is the viewport's width over height; a narrow one
 *  backs off to keep the width in frame. The near and far planes leave room to zoom, where the game's own are
 *  `0.8 d` and `1.2 D`. */
export function fitCamera(
  bounds: Bounds,
  aspect: number,
  view: { direction: Vec3; fov: number } = THUMBNAIL_VIEW,
): CameraFit {
  const min: Vec3 = [bounds.min[0], bounds.min[1], Math.max(bounds.min[2], 0)];
  const max: Vec3 = [bounds.max[0], bounds.max[1], Math.max(bounds.max[2], min[2])];
  const size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
  const target: Vec3 = [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2, (min[2] + max[2]) / 2];
  const half = Math.tan((view.fov * Math.PI) / 360);
  const d = Math.max(Math.max(size[0], size[2]) / (2 * half) / Math.min(aspect, 1), 0.01);
  const distance = size[1] / 2 + d;
  return {
    target,
    distance,
    position: [
      target[0] + view.direction[0] * distance,
      target[1] + view.direction[1] * distance,
      target[2] + view.direction[2] * distance,
    ],
    near: d * 0.05,
    far: distance * 30,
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
