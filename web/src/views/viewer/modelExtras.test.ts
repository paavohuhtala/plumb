import { describe, expect, it } from "vitest";
import {
  groupShown,
  isDirectionalShadow,
  readModelCamera,
  readModelMaterial,
  standardTextures,
  textureFor,
} from "./modelExtras";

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
      helper: "unresolved",
      resolved: false,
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

const read = (plumb: Record<string, unknown>) => readModelMaterial({ plumb });

describe("helper groups", () => {
  it("take the daemon's helper kind, and none where it says null", () => {
    expect(read({ subset: "subset0", helper: "bounds" }).helper).toBe("bounds");
    expect(read({ subset: "wall", helper: null, txmt: { type: "StandardMaterial" } }).helper).toBeUndefined();
  });
  it("are worked out where the model doesn't say: Null, a mirror's bounding box, no material", () => {
    expect(read({ hidden: true, txmt: { type: "Null" } }).helper).toBe("null");
    expect(read({ subset: "subset0", materialName: "mirrorboundingboxmaterial" }).helper).toBe("bounds");
    expect(read({ subset: "unknown", materialName: "" }).helper).toBe("unresolved");
    expect(read({ subset: "seat", txmt: { type: "StandardMaterial" } }).helper).toBeUndefined();
  });
  it("are hidden until their toggle, with the shadows as the Shadows toggle's, the directional ones never", () => {
    const off = { shadows: false, helpers: false };
    const helper = { subset: "subset0", shadow: false, helper: "bounds" as const };
    expect(groupShown(helper, off)).toBe(false);
    expect(groupShown(helper, { ...off, helpers: true })).toBe(true);
    const ground = { subset: "groundshadow", shadow: true };
    expect(groupShown(ground, off)).toBe(false);
    expect(groupShown(ground, { ...off, shadows: true })).toBe(true);
    expect(groupShown({ subset: "southwallshadow", shadow: true }, { shadows: true, helpers: true })).toBe(false);
    expect(groupShown({ subset: "seat", shadow: false }, off)).toBe(true);
  });
});

const asset = (c: unknown) => ({ extras: { plumb: { thumbnailCamera: c } } });

describe("readModelCamera", () => {
  it("reads the camera a model names", () => {
    expect(readModelCamera(asset({ translation: [1, 2, 3], rotation: [0, 0, 0, 1], fov: 0.7, cres: "x" }))).toEqual({
      translation: [1, 2, 3],
      rotation: [0, 0, 0, 1],
      fov: 0.7,
    });
    expect(readModelCamera(asset({ translation: [1, 2, 3], rotation: [0, 0, 0, 1], fov: null }))).toEqual({
      translation: [1, 2, 3],
      rotation: [0, 0, 0, 1],
    });
  });
  it("is nothing without one, or with a malformed one", () => {
    expect(readModelCamera(asset(null))).toBeUndefined();
    expect(readModelCamera(asset({ translation: [1, 2], rotation: [0, 0, 0, 1] }))).toBeUndefined();
    expect(readModelCamera({})).toBeUndefined();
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
