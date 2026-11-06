import { expect, test } from "vitest";
import { slotName, swatch, thumbMip } from "./material";

test("colours are three or four floats, clamped; anything else has no swatch", () => {
  expect(swatch("1,1,1,1")).toBe("rgba(255, 255, 255, 1)");
  expect(swatch("0.5, 0, 2")).toBe("rgba(128, 0, 255, 1)");
  expect(swatch("0.4")).toBeNull();
  expect(swatch("true")).toBeNull();
});

test("texture slots read by name", () => {
  expect(slotName("stdMatBaseTextureName")).toBe("Base");
  expect(slotName("stdMatNormalMapTextureName")).toBe("Normal map");
  expect(slotName("baseTextureName")).toBe("Base");
});

test("a thumbnail uses the smallest level at least its size", () => {
  const mips = [
    { width: 512, height: 512 },
    { width: 256, height: 256 },
    { width: 128, height: 128 },
    { width: 64, height: 64 },
  ];
  expect(thumbMip(mips, 128)).toBe(2);
  expect(thumbMip(mips, 1024)).toBe(0);
  expect(thumbMip([{ width: 32, height: 32 }], 128)).toBe(0);
});
