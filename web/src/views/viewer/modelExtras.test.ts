import { describe, expect, it } from "vitest";
import { readModelMaterial, standardTextures, textureFor } from "./modelExtras";

describe("readModelMaterial", () => {
  it("reads the group's name, flags, the TXMT and its textures", () => {
    const m = readModelMaterial({
      subset: "seat",
      order: 2,
      shadow: true,
      plumb: {
        txmt: {
          key: "plumb:TXMT/1C0532FA/1",
          type: "StandardMaterial",
          properties: { stdMatDiffCoef: "0.8" },
        },
        textures: {
          stdMatBaseTextureName: { url: "/api/texture?key=a" },
          stdMatEnvCubeTextureName: { faces: ["a", "b", "c", "d", "e", "f"] },
        },
      },
    });
    expect(m).toMatchObject({
      subset: "seat",
      type: "StandardMaterial",
      key: "plumb:TXMT/1C0532FA/1",
      order: 2,
      shadow: true,
      hidden: false,
      properties: { stdMatDiffCoef: "0.8" },
    });
    expect(textureFor(m, "base")).toEqual({ url: "/api/texture?key=a" });
    expect(textureFor(m, "env")).toHaveProperty("faces");
    expect(textureFor(m, "normalMap")).toBeUndefined();
  });

  it("takes a dotted key, property lists and bare URL strings", () => {
    const m = readModelMaterial({
      "plumb.txmt": { type: "Null", properties: [{ name: "a", value: "1" }] },
      hidden: true,
      plumb: { textures: { STDMATBASETEXTURENAME: "/api/texture?key=b" } },
    });
    expect(m).toMatchObject({ type: "Null", hidden: true, properties: { a: "1" } });
    expect(textureFor(m, "base")).toEqual({ url: "/api/texture?key=b" });
  });

  it("falls back to a plain StandardMaterial for anything missing", () => {
    expect(readModelMaterial(undefined)).toEqual({
      subset: "",
      type: "StandardMaterial",
      key: undefined,
      properties: {},
      order: 0,
      shadow: false,
      hidden: false,
      textures: {},
    });
  });
});

describe("standardTextures", () => {
  const json = {
    materials: [{ pbrMetallicRoughness: { baseColorTexture: { index: 0 } }, normalTexture: { index: 1 } }, {}],
    textures: [{ source: 1 }, { source: 0 }],
    images: [{ uri: "/api/texture?key=n" }, { uri: "/api/texture?key=b" }],
  };
  it("finds the base colour and normal textures' URLs", () => {
    expect(standardTextures(json, 0)).toEqual({
      stdMatBaseTextureName: { url: "/api/texture?key=b" },
      stdMatNormalMapTextureName: { url: "/api/texture?key=n" },
    });
  });
  it("finds nothing in a material without them", () => {
    expect(standardTextures(json, 1)).toEqual({});
    expect(standardTextures(json, 5)).toEqual({});
  });
});
