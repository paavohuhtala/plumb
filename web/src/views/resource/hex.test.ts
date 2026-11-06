import { expect, test } from "vitest";
import { asciiChar, hexByte, moveCursor, offsetText, valuesAt } from "./hex";

test("bytes read as hex and printable ASCII, offsets as wide as the resource needs", () => {
  expect(hexByte(0x0a)).toBe("0A");
  expect(asciiChar(0x41)).toBe("A");
  expect(asciiChar(0x00)).toBe(".");
  expect(offsetText(0x10, 0x200)).toBe("0010");
  expect(offsetText(0x10, 0x123456)).toBe("000010");
});

test("values at an offset are little-endian, and those running past the end are null", () => {
  const bytes = new Uint8Array([0x00, 0x00, 0x80, 0x3f, 0xff]);
  expect(valuesAt(bytes, 0)).toMatchObject({ u8: 0, u16: 0, u32: 0x3f800000, f32: 1 });
  expect(valuesAt(bytes, 4)).toMatchObject({ u8: 255, i8: -1, u16: null, u32: null, f32: null });
  expect(valuesAt(bytes, 2)).toMatchObject({ u16: 0x3f80, i16: 0x3f80, u32: null });
});

test("the cursor moves by byte, row and page, and stays within the bytes", () => {
  expect(moveCursor(5, "ArrowRight", 100, 10)).toBe(6);
  expect(moveCursor(5, "ArrowDown", 100, 10)).toBe(21);
  expect(moveCursor(5, "ArrowUp", 100, 10)).toBe(0);
  expect(moveCursor(5, "PageDown", 100, 10)).toBe(99);
  expect(moveCursor(5, "End", 100, 10)).toBe(99);
  expect(moveCursor(5, "x", 100, 10)).toBeNull();
});
