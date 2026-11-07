import { describe, expect, it } from "vitest";
import { isDirectionalShadow, readModelMaterial, standardTextures, textureFor } from "./modelExtras";

describe("readModelMaterial", () => {
  it("reads the group's index and flags, the TXMT and its textures as the daemon writes them", () => {
    const m = readModelMaterial({
      plumb: {
        subset: "seat",
        group: 3,
        order: 17,
        shadow: true,
        hidden: false,
        txmt: {
          key: "plumb:TXMT/1C0532FA/FF000001/00000004",
          name: "seat_txmt",
          type: "StandardMaterial",
          properties: { stdMatDiffCoef: "0.8,0.8,0.8" },
        },
        textures: {
          stdMatBaseTextureName: { url: "/api/image?key=a&mip=0", ktx: "/api/image?key=a&fmt=ktx", width: 8 },
          stdMatEnvCubeTextureName: { faces: ["a", "b", "c", "d", "e", "f"] },
        },
      },
    });
    expect(m).toMatchObject({
      subset: "seat",
      type: "StandardMaterial",
      key: "plumb:TXMT/1C0532FA/FF000001/00000004",
      group: 3,
      order: 17,
      shadow: true,
      hidden: false,
      properties: { stdMatDiffCoef: "0.8,0.8,0.8" },
    });
    expect(textureFor(m, "base")).toEqual({ url: "/api/image?key=a&mip=0", ktx: "/api/image?key=a&fmt=ktx" });
    expect(textureFor(m, "env")).toHaveProperty("faces");
    expect(textureFor(m, "normalMap")).toBeUndefined();
  });

  it("takes property lists and bare URL strings, names in any case", () => {
    const m = readModelMaterial({
      plumb: {
        hidden: true,
        txmt: { type: "Null", properties: [{ name: "a", value: "1" }] },
        textures: { STDMATBASETEXTURENAME: "/api/image?key=b" },
      },
    });
    expect(m).toMatchObject({ type: "Null", hidden: true, properties: { a: "1" } });
    expect(textureFor(m, "base")).toEqual({ url: "/api/image?key=b" });
  });

  it("falls back to a plain StandardMaterial for anything missing", () => {
    expect(readModelMaterial(undefined)).toEqual({
      subset: "",
      type: "StandardMaterial",
      key: undefined,
      properties: {},
      order: undefined,
      group: 0,
      shadow: false,
      hidden: false,
      textures: {},
    });
  });
});

describe("isDirectionalShadow", () => {
  it("names the four wall shadows by side, not the ground or plain wall shadow", () => {
    for (const s of ["northwallshadow", "SouthWallShadow", "eastwallshadow", "westwallshadow"])
      expect(isDirectionalShadow(s)).toBe(true);
    for (const s of ["groundshadow", "wallshadow", "shadow"]) expect(isDirectionalShadow(s)).toBe(false);
  });
});

describe("standardTextures", () => {
  const json = {
    materials: [{ pbrMetallicRoughness: { baseColorTexture: { index: 0 } }, normalTexture: { index: 1 } }, {}],
    textures: [{ source: 1 }, { source: 0 }],
    images: [{ uri: "/api/image?key=n" }, { uri: "/api/image?key=b" }],
  };
  it("finds the base colour and normal textures' URLs", () => {
    expect(standardTextures(json, 0)).toEqual({
      stdMatBaseTextureName: { url: "/api/image?key=b" },
      stdMatNormalMapTextureName: { url: "/api/image?key=n" },
    });
  });
  it("finds nothing in a material without them", () => {
    expect(standardTextures(json, 1)).toEqual({});
    expect(standardTextures(json, 5)).toEqual({});
  });
});
