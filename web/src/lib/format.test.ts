import { expect, test } from "vitest";
import { count, hex, hexDigits, listCount, num } from "./format";

test("a list cut short by the daemon says how much it shows of how many", () => {
  expect(listCount(12, 12, 12, "resource")).toBe("12 resources");
  expect(listCount(3, 12, 12, "resource")).toBe("3 of 12");
  expect(listCount(10000, 10000, 12345, "resource")).toBe("First 10,000 of 12,345 resources");
  expect(listCount(40, 10000, 12345, "resource")).toBe("40 of the first 10,000, 12,345 in all");
});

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
