import { expect, test } from "vitest";
import type { PatternSummary } from "../../api/PatternSummary";
import { PATTERN_PATHS, patternKindOf, withPatterns } from "../../lib/catalog";
import {
  filterPatterns,
  guidText,
  packOf,
  scaleText,
  sortPatterns,
  subsortName,
  subsortsOf,
  swatchStyle,
} from "./patterns";

const pattern = (name: string, extra: Partial<PatternSummary> = {}): PatternSummary => ({
  uri: `plumb:pattern/floor/${name}`,
  kind: "floor",
  source: "xobj",
  name,
  description: null,
  pattern: null,
  guid: null,
  price: null,
  subsort: "carpet",
  surface: "cpet",
  listed: true,
  deprecated: false,
  material: `floor_${name.toLowerCase()}`,
  material_key: null,
  texture_key: null,
  texture_name: null,
  scale_u: 1,
  scale_v: 1,
  resource: null,
  pack: "Base",
  layer: "game",
  rel: "Res/Catalog/Patterns/catpatterns.bundle.package",
  provenance: null,
  mod_name: null,
  ...extra,
});

test("values read as the catalog writes them", () => {
  expect(subsortName("lino")).toBe("Lino");
  expect(subsortName("")).toBe("Other");
  expect(guidText(pattern("a", { guid: 0xcc1b64a }))).toBe("0x0CC1B64A");
  expect(guidText(pattern("a"))).toBeNull();
  expect(scaleText(pattern("a", { scale_u: 2, scale_v: 2 }))).toBe("2");
  expect(scaleText(pattern("a", { scale_u: 1.5, scale_v: 2 }))).toBe("1.5 × 2");
  expect(packOf(pattern("a", { layer: "user", pack: "User" }))).toBe("Downloads");
  expect(packOf(pattern("a", { pack: "EP2" }))).toBe("EP2");
});

test("a list shows what the catalog offers, and narrows by subsort, pack and text", () => {
  const list = [
    pattern("Harvest", { guid: 0xcc1b64a, pattern: "harvest_old" }),
    pattern("Slate", { subsort: "tile", pack: "EP2" }),
    pattern("Old Slate", { subsort: "tile", listed: false, deprecated: true }),
  ];
  const names = (f: Partial<Parameters<typeof filterPatterns>[1]>) =>
    filterPatterns(list, { text: "", subsort: "", pack: "", hidden: false, ...f }).map((p) => p.name);
  expect(names({})).toEqual(["Harvest", "Slate"]);
  expect(names({ hidden: true })).toEqual(["Harvest", "Slate", "Old Slate"]);
  expect(names({ subsort: "tile" })).toEqual(["Slate"]);
  expect(names({ pack: "EP2" })).toEqual(["Slate"]);
  expect(names({ text: "0x0CC1B64A" })).toEqual(["Harvest"]);
  expect(names({ text: "HARVEST_OLD" })).toEqual(["Harvest"]);
  expect(names({ text: "slate", hidden: true })).toEqual(["Slate", "Old Slate"]);
  expect(subsortsOf(list)).toEqual([
    ["carpet", 1],
    ["tile", 2],
  ]);
});

test("a list sorts by name, subsort or pack, ties by name", () => {
  const list = [
    pattern("b", { subsort: "tile", pack: "EP10" }),
    pattern("a", { subsort: "tile", pack: "EP2" }),
    pattern("c", { subsort: "carpet" }),
  ];
  const sorted = (sort: Parameters<typeof sortPatterns>[1]) => sortPatterns(list, sort).map((p) => p.name);
  expect(sorted("name")).toEqual(["a", "b", "c"]);
  expect(sorted("subsort")).toEqual(["c", "a", "b"]);
  expect(sorted("pack")).toEqual(["c", "a", "b"]);
});

test("a floor swatch repeats its texture every scale tiles across a patch two tiles wide; a wall is one segment", () => {
  expect(swatchStyle(pattern("a"), 72)).toEqual({ width: 72, height: 72, backgroundSize: "50% 50%" });
  expect(swatchStyle(pattern("a", { scale_u: 2, scale_v: 2 }), 72).backgroundSize).toBe("100% 100%");
  expect(swatchStyle(pattern("a", { scale_u: 0.5, scale_v: 4 }), 72).backgroundSize).toBe("25% 200%");
  expect(swatchStyle(pattern("a", { kind: "wall" }), 72)).toEqual({
    width: 36,
    height: 72,
    backgroundSize: "100% 100%",
  });
});

test("Floors and Walls join Build mode in the category tree, counted as the catalog offers them", () => {
  const roots = [
    { path: "buy", name: "Buy mode", count: 1, children: [] },
    {
      path: "build",
      name: "Build mode",
      count: 2,
      children: [{ path: "build/garden", name: "Garden", count: 2, children: [] }],
    },
  ];
  const tree = withPatterns(roots, { floor: 670, wall: 1547 });
  expect(tree[0]).toBe(roots[0]);
  expect(tree[1].count).toBe(2);
  expect(tree[1].children.map((c) => [c.path, c.name, c.count])).toEqual([
    ["build/garden", "Garden", 2],
    ["build/floors", "Floors", 670],
    ["build/walls", "Walls", 1547],
  ]);
  expect(patternKindOf(PATTERN_PATHS.floor)).toBe("floor");
  expect(patternKindOf("build/walls")).toBe("wall");
  expect(patternKindOf("build/garden")).toBeUndefined();
});
