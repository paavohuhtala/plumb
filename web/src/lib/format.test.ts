import { expect, test } from "vitest";
import { count, hex, hexDigits, num } from "./format";

test("numbers group the English way, and counts take the plural", () => {
  expect(num(1234567)).toBe("1,234,567");
  expect(count(1, "package")).toBe("1 package");
  expect(count(1234, "package")).toBe("1,234 packages");
  expect(count(0, "key differs", "keys differ")).toBe("0 keys differ");
});

test("hex is upper case and padded", () => {
  expect(hexDigits(0x7f2785fb)).toBe("7F2785FB");
  expect(hexDigits(0x12)).toBe("00000012");
  expect(hex(0x1a)).toBe("0x001A");
  expect(hex(0x1a, 2)).toBe("0x1A");
});
