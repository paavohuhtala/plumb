import { describe, expect, it } from "vitest";
import { drawOrder, familyOf, helperSpec, parseMaterial, vec3 } from "./materialSpec";

describe("parseMaterial", () => {
  it("takes the shader text's defaults for a bare StandardMaterial", () => {
    const m = parseMaterial("StandardMaterial", {});
    expect(m).toMatchObject({
      family: "standard",
      lit: true,
      diffCoef: [1, 1, 1],
      emissive: [0, 0, 0],
      specCoef: [0, 0, 0],
      specPower: 0,
      envCoef: [0, 0, 0],
      envReflection: false,
      alphaMode: "none",
      alphaTest: false,
      alphaMultiplier: 1,
      untexturedAlpha: 1,
      cull: "front",
      order: 0,
    });
    expect(m.alphaRef).toBeCloseTo(127 / 255, 6);
  });

  it("reads typical object properties, names in any case", () => {
    const m = parseMaterial("StandardMaterial", {
      stdmatdiffcoef: "0.8",
      stdMatSpecCoef: "0.5, 0.5, 0.5",
      stdMatSpecPower: "20",
      stdMatEnvCubeCoef: "(0.2,0.2,0.2)",
      stdMatEnvCubeMode: "reflection",
      stdMatAlphaTestEnabled: "true",
      stdMatAlphaRefValue: "255",
    });
    expect(m.diffCoef).toEqual([0.8, 0.8, 0.8]);
    expect(m.specCoef).toEqual([0.5, 0.5, 0.5]);
    expect(m.specPower).toBe(20);
    expect(m.envCoef).toEqual([0.2, 0.2, 0.2]);
    expect(m.envReflection).toBe(true);
    expect(m.alphaTest).toBe(true);
    expect(m.alphaRef).toBe(1);
  });

  it("draws blended materials after opaque ones of the same layer", () => {
    expect(drawOrder(0, 0, "none")).toBe(0);
    expect(drawOrder(0, 0, "blend")).toBe(17);
    expect(drawOrder(2, 3, "none")).toBe(39);
    expect(drawOrder(2, 3, "additive")).toBe(56);
    expect(parseMaterial("StandardMaterial", { stdMatLayer: "1", stdMatAlphaBlendMode: "blend" }).order).toBe(35);
  });

  it("reads the blend modes", () => {
    for (const mode of ["blend", "additive", "addNoSrcAlphaScale"] as const)
      expect(parseMaterial("StandardMaterial", { stdMatAlphaBlendMode: mode }).alphaMode).toBe(mode);
    expect(parseMaterial("StandardMaterial", { stdMatAlphaBlendMode: "weird" }).alphaMode).toBe("none");
  });

  it("draws additive materials unlit, and unlit when lighting is off", () => {
    expect(parseMaterial("StandardMaterial", { stdMatAlphaBlendMode: "additive" }).lit).toBe(false);
    expect(parseMaterial("StandardMaterial", { stdMatLightingEnabled: "false" }).lit).toBe(false);
    expect(parseMaterial("StandardMaterial", { stdMatAlphaBlendMode: "blend" }).lit).toBe(true);
  });

  it("maps the cull mode: clockwise is the front face, none is both", () => {
    expect(parseMaterial("StandardMaterial", { stdMatCullMode: "none" }).cull).toBe("none");
    expect(parseMaterial("StandardMaterial", { stdMatCullMode: "cullCounterClockwise" }).cull).toBe("back");
    expect(parseMaterial("StandardMaterial", { stdMatCullMode: "cullClockwise" }).cull).toBe("front");
  });

  it("draws unknown material types as StandardMaterial, and skips Null", () => {
    expect(familyOf("SimStandardMaterial")).toBe("standard");
    expect(familyOf("SomethingNew")).toBe("standard");
    expect(familyOf("Null")).toBe("null");
    expect(parseMaterial("PhongBase", { stdMatDiffCoef: "0.5" }).diffCoef).toEqual([0.5, 0.5, 0.5]);
  });

  it("draws a mirror's live reflection as dark polished glass, not nothing", () => {
    const m = parseMaterial("SimpleMirrorReflection", {});
    expect(m.family).toBe("mirror");
    expect(m).toMatchObject({ lit: true, alphaMode: "none", specPower: 60 });
    expect(m.diffCoef.every((c) => c > 0 && c < 0.4)).toBe(true);
    expect(m.specCoef[0]).toBeGreaterThan(0.5);
  });

  it("draws a helper group as a flat translucent tint over the object", () => {
    expect(helperSpec()).toMatchObject({ lit: false, alphaMode: "blend", cull: "none", untexturedAlpha: 0.3 });
  });

  it("draws floors and walls as the raw texture, a floor at its scale", () => {
    const floor = parseMaterial("Floor", {
      stdMatDiffCoef: "0.8",
      floorMaterialScaleU: "2",
      floorMaterialScaleV: "0.5",
    });
    expect(floor).toMatchObject({ family: "raw", lit: false, diffCoef: [1, 1, 1], alphaMode: "none" });
    expect(floor.uvScale).toEqual([0.5, 2]);
    expect(parseMaterial("Wallpaper", {}).uvScale).toEqual([1, 1]);
  });
});

describe("vec3", () => {
  it("reads one value for all channels, and falls back on nonsense", () => {
    expect(vec3("0.8", [0, 0, 0])).toEqual([0.8, 0.8, 0.8]);
    expect(vec3("1,2,3", [0, 0, 0])).toEqual([1, 2, 3]);
    expect(vec3("red", [7, 7, 7])).toEqual([7, 7, 7]);
    expect(vec3(undefined, [7, 7, 7])).toEqual([7, 7, 7]);
  });
});
