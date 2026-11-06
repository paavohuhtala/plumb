import { describe, expect, it } from "vitest";
import type { Swatch } from "../../api/Swatch";
import { bySubset, mipFor, shortNames } from "./Colours";

describe("shortNames", () => {
  it("drops the words all names share, and the suffix", () =>
    expect(shortNames(["tvcenterexpedit_frame_white_txmt", "tvcenterexpedit_frame_blackbrown_txmt"])).toEqual([
      "white",
      "blackbrown",
    ]));
  it("cuts only at an underscore", () => expect(shortNames(["tv_red", "tv_rose"])).toEqual(["red", "rose"]));
  it("keeps a lone name whole", () => expect(shortNames(["tv_cheap_wood_txmt"])).toEqual(["tv_cheap_wood"]));
});

describe("mipFor", () => {
  const mips = [
    { width: 256, height: 128 },
    { width: 128, height: 64 },
    { width: 64, height: 32 },
    { width: 32, height: 16 },
  ];
  it("picks the smallest level still big enough", () => expect(mipFor(mips, 48)).toBe(2));
  it("falls back to the largest level", () => expect(mipFor(mips, 512)).toBe(0));
  it("takes level 0 without mips", () => expect(mipFor([], 48)).toBe(0));
});

const swatch = (family: string, subset: string, def: boolean): Swatch => ({
  family,
  default: def,
  materials: [{ key: family, model: "m", subset, material: family, material_key: null }],
});

describe("bySubset", () => {
  it("groups swatches by subset, the default first", () =>
    expect(
      bySubset([swatch("black", "frame", false), swatch("tv", "contents", true), swatch("white", "frame", true)]).map(
        ([subsets, list]) => [subsets, list.map((s) => s.family)],
      ),
    ).toEqual([
      ["frame", ["white", "black"]],
      ["contents", ["tv"]],
    ]));
});
